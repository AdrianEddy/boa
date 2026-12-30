use std::{
    cell::{Cell, RefCell},
    pin::pin,
    rc::Rc,
};

use futures_lite::future;

use indoc::indoc;

use crate::{
    Context, JsNativeError, JsResult, JsValue, Source, TestAction,
    context::{ContextBuilder, time::FixedClock},
    error::{EngineError, RuntimeLimitError},
    job::{
        GenericJob, IntervalJob, Job, JobExecutor, NativeAsyncJob, NativeJob, SimpleJobExecutor,
        TimeoutJob,
    },
    js_string, run_test_actions_with,
};

#[test]
fn test_async_job_not_blocking_event_loop() {
    let clock = Rc::new(FixedClock::default());
    let context = &mut ContextBuilder::default()
        .clock(clock.clone())
        .build()
        .unwrap();

    run_test_actions_with(
        [TestAction::inspect_context_async(async move |ctx| {
            let executor = ctx.downcast_job_executor::<SimpleJobExecutor>().unwrap();
            let ctx = &RefCell::new(ctx);

            let mut event_loop = pin!(future::poll_once(executor.run_jobs_async(ctx)));

            // There are no jobs in our queue. Push
            // an async job that will consistently yield to the executor.
            ctx.borrow_mut().enqueue_job(
                NativeAsyncJob::new(async |_| {
                    loop {
                        future::yield_now().await;
                    }
                })
                .into(),
            );

            // Then, start the event loop
            assert!(event_loop.as_mut().await.is_none());

            let checker = Rc::new(Cell::new(false));
            {
                let checker = checker.clone();
                // At this point, the event loop should have yielded again to the async executor.
                // Thus, enqueue a generic job that should resolve in the next loop.
                let realm = ctx.borrow().realm().clone();
                ctx.borrow_mut().enqueue_job(
                    GenericJob::new(
                        move |_| {
                            checker.set(true);
                            Ok(JsValue::undefined())
                        },
                        realm,
                    )
                    .into(),
                );
            }

            // Next iteration of the event loop
            assert!(event_loop.as_mut().await.is_none());

            // At this point, our generic job should have been executed.
            assert!(checker.get());
        })],
        context,
    );
}

/// A job that fails doesn't take the ones behind it along: the next run goes on with them, before
/// the ones that were added in the meantime.
#[test]
fn a_failing_promise_job_leaves_the_others_in_the_queue() {
    let context = &mut Context::default();
    context.runtime_limits_mut().set_loop_iteration_limit(128);
    run_test_actions_with(
        [TestAction::run(indoc! {r#"
            let done = [];
            function endless() { for (;;); }
            const settled = Promise.resolve();
            settled.then(() => done.push("first"));
            settled.then(() => { Promise.resolve().then(() => done.push("last")); endless(); });
            settled.then(() => done.push("second"));
            settled.then(endless);
            settled.then(() => done.push("third"));
        "#})],
        context,
    );
    for expected in ["first", "first,second"] {
        let error = context.run_jobs().expect_err(expected);
        assert!(
            matches!(
                error.as_engine(),
                Some(EngineError::RuntimeLimit(RuntimeLimitError::LoopIteration))
            ),
            "{error}"
        );
        let done = context.eval(Source::from_bytes("done.join()")).unwrap();
        assert_eq!(done, js_string!(expected).into());
    }
    context.run_jobs().unwrap();
    let done = context.eval(Source::from_bytes("done.join()")).unwrap();
    assert_eq!(done, js_string!("first,second,third,last").into());
}

/// The same for the other kinds of jobs. An interval that fails ends.
#[test]
fn a_failing_job_leaves_the_timeouts_and_the_generic_jobs_in_the_queue() {
    fn job(
        done: &Rc<RefCell<Vec<&'static str>>>,
        name: &'static str,
    ) -> impl Fn(&mut Context) -> JsResult<JsValue> + use<> {
        let done = done.clone();
        move |_| {
            done.borrow_mut().push(name);
            if name.starts_with("failing") {
                return Err(JsNativeError::error().with_message(name).into());
            }
            Ok(JsValue::undefined())
        }
    }

    let clock = Rc::new(FixedClock::from_millis(0));
    let context = &mut ContextBuilder::new().clock(clock.clone()).build().unwrap();
    let done = Rc::default();
    let realm = context.realm().clone();
    let jobs: [Job; 7] = [
        TimeoutJob::new(NativeJob::new(job(&done, "timeout 1")), 1).into(),
        TimeoutJob::new(NativeJob::new(job(&done, "failing timeout 2")), 2).into(),
        TimeoutJob::new(NativeJob::new(job(&done, "timeout 2")), 2).into(),
        IntervalJob::from_duration(
            job(&done, "failing interval 3"),
            std::time::Duration::from_millis(3),
        )
        .into(),
        TimeoutJob::new(NativeJob::new(job(&done, "timeout 4")), 4).into(),
        GenericJob::new(job(&done, "failing generic"), realm.clone()).into(),
        GenericJob::new(job(&done, "generic"), realm).into(),
    ];
    for job in jobs {
        context.enqueue_job(job);
    }
    clock.forward(10);

    let mut errors = Vec::new();
    while let Err(error) = context.run_jobs() {
        let error = error.as_native().expect("the job's own error");
        errors.push(error.message().to_string());
        clock.forward(10);
    }
    assert_eq!(
        errors,
        ["failing timeout 2", "failing interval 3", "failing generic"]
    );
    assert_eq!(
        *done.borrow(),
        [
            "timeout 1",
            "failing timeout 2",
            "timeout 2",
            "failing interval 3",
            "timeout 4",
            "failing generic",
            "generic"
        ]
    );
}

/// An async job that hasn't started yet stays in the queue too, whether a timeout fails before its
/// turn or the async job in front of it.
#[test]
fn a_failing_job_leaves_the_unstarted_async_jobs_in_the_queue() {
    let clock = Rc::new(FixedClock::from_millis(0));
    let context = &mut ContextBuilder::new().clock(clock.clone()).build().unwrap();
    let done = Rc::new(RefCell::new(Vec::new()));
    for (name, fails) in [("first", true), ("second", false), ("third", false)] {
        let done = done.clone();
        context.enqueue_job(
            NativeAsyncJob::new(async move |_| {
                done.borrow_mut().push(name);
                if fails {
                    return Err(JsNativeError::error().with_message(name).into());
                }
                Ok(JsValue::undefined())
            })
            .into(),
        );
    }
    let timeout = NativeJob::new(|_| Err(JsNativeError::error().with_message("timeout").into()));
    context.enqueue_job(TimeoutJob::new(timeout, 1).into());
    clock.forward(10);

    for expected in ["timeout", "first"] {
        let error = context.run_jobs().expect_err(expected);
        assert_eq!(
            error.as_native().expect("its own error").message(),
            expected
        );
    }
    assert_eq!(*done.borrow(), ["first"]);
    context.run_jobs().unwrap();
    assert_eq!(*done.borrow(), ["first", "second", "third"]);
}
