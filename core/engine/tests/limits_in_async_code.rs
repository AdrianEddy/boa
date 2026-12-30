//! The body of an async function, an async generator or a module with a top-level `await` can't turn
//! an error that ECMAScript code can't catch into a rejected promise, as it does with an exception.
//! The error ends the call or the job that ran the body, and what the body left behind still works.
#![allow(unused_crate_dependencies)]

use boa_engine::{
    Context, JsResult, JsString, JsValue, Module, Source,
    builtins::promise::PromiseState,
    context::ContextBuilder,
    error::{EngineError, RuntimeLimitError},
    js_string,
    module::MapModuleLoader,
};
use std::rc::Rc;

/// A context with the function `endless`, which reaches a limit, and the array `done`.
fn context() -> (Context, Rc<MapModuleLoader>) {
    let loader = Rc::new(MapModuleLoader::new());
    let mut context = ContextBuilder::new()
        .module_loader(loader.clone())
        .build()
        .expect("a context");
    context.runtime_limits_mut().set_loop_iteration_limit(128);
    eval(
        &mut context,
        "var done = []; function endless() { for (;;); }",
    )
    .expect("a script");
    (context, loader)
}

fn eval(context: &mut Context, source: &str) -> JsResult<JsValue> {
    context.eval(Source::from_bytes(source))
}

fn done(context: &mut Context) -> JsString {
    let done = eval(context, "done.join()").expect("the array");
    done.as_string().expect("a text")
}

#[track_caller]
fn assert_limit<T>(result: JsResult<T>, name: &str) {
    let Err(error) = result else {
        panic!("{name}: no error")
    };
    assert!(
        matches!(
            error.as_engine(),
            Some(EngineError::RuntimeLimit(RuntimeLimitError::LoopIteration))
        ),
        "{name}: {error}"
    );
}

#[test]
fn after_an_await_the_error_ends_the_job() {
    let (context, _) = &mut context();
    eval(
        context,
        "async function fulfilled() { await null; endless(); }
         async function rejected() { try { await Promise.reject(); } catch { endless(); } }
         async function* generator() { await null; endless(); }",
    )
    .expect("a script");
    for source in ["fulfilled()", "rejected()", "generator().next()"] {
        eval(context, source).expect(source);
        assert_limit(context.run_jobs(), source);
    }
}

/// The requests that wait for the generator are never answered. It is completed, and answers the
/// later ones as such.
#[test]
fn an_async_generator_is_completed() {
    let (context, _) = &mut context();
    eval(
        context,
        "async function* now() { endless(); }
         async function* later() { await null; endless(); }
         const report = name => result => done.push(name, result.value, result.done);
         const first = now(), second = now(), third = later();",
    )
    .expect("a script");
    assert_limit(eval(context, "first.next()"), "first");
    assert_limit(eval(context, "second.next()"), "second");
    eval(
        context,
        "third.next().then(report('running')); third.next().then(report('waiting'));",
    )
    .expect("two requests");
    assert_limit(context.run_jobs(), "third");

    eval(
        context,
        "first.next().then(report('first'));
         second.return(2).then(report('second'));
         third.return(3).then(report('third'));",
    )
    .expect("three requests");
    context.run_jobs().expect("three answers");
    assert_eq!(
        done(context),
        js_string!("first,,true,second,2,true,third,3,true")
    );
}

fn module(context: &mut Context, source: &str) -> Module {
    Module::parse(Source::from_bytes(source), None, context).expect(source)
}

fn link(context: &mut Context, module: &Module) {
    module.load(context);
    context.run_jobs().expect("the loading");
    module.link(context).expect("a linked module");
}

/// The first evaluation returns the error, or the job that went on after the `await` does. If the
/// module has ended, a second evaluation returns the error once more.
#[test]
fn the_error_ends_a_module() {
    let (context, _) = &mut context();
    for source in ["endless()", "endless(); await null;"] {
        let module = module(context, source);
        link(context, &module);
        assert_limit(module.evaluate(context), source);
        assert_limit(module.evaluate(context), source);
    }

    let source = "await null; endless();";
    let module = module(context, source);
    link(context, &module);
    module.evaluate(context).expect("a promise");
    assert_limit(context.run_jobs(), source);
}

/// Modules that wait for the same dependency are ready at the same time. One that fails doesn't stop
/// the others, and the ones that wait for it fail with it.
#[test]
fn the_error_ends_only_the_module_that_waited_and_its_parents() {
    for failing in ["endless()", "endless(); await null"] {
        let (context, loader) = &mut context();
        for (name, source) in [
            ("dependency", "await null; done.push('dependency')".into()),
            ("failing", format!("import 'dependency'; {failing}")),
        ] {
            let module = module(context, &source);
            loader.insert(name, module);
        }
        let mut roots = [
            "import 'failing'; done.push('parent')",
            "import 'dependency'; done.push('waiting'); await null; done.push('waited')",
            "import 'dependency'; done.push('last')",
        ]
        .map(|source| {
            let module = module(context, source);
            link(context, &module);
            module
        })
        .map(|module| {
            let promise = module.evaluate(context).expect("a promise");
            (module, promise)
        });
        assert_limit(context.run_jobs(), failing);
        context.run_jobs().expect("the other modules");
        assert_eq!(done(context), js_string!("dependency,waiting,last,waited"));

        let [(parent, _), waiting @ ..] = &mut roots;
        assert_limit(parent.evaluate(context), failing);
        for (_, promise) in waiting {
            assert!(matches!(promise.state(), PromiseState::Fulfilled(_)));
        }
    }
}
