//! What still runs in the last call that the recursion limit allows, and what the limit ends.
#![allow(unused_crate_dependencies)]

use boa_engine::{
    Context, JsResult, JsValue, NativeFunction, Source,
    builtins::promise::PromiseState,
    error::{EngineError, RuntimeLimitError},
    js_string,
    object::builtins::JsPromise,
};

fn eval(context: &mut Context, source: &str) -> JsResult<JsValue> {
    context.eval(Source::from_bytes(source))
}

#[track_caller]
fn assert_limit(result: JsResult<JsValue>, name: &str) {
    let error = result.expect_err(name);
    assert!(
        matches!(
            error.as_engine(),
            Some(EngineError::RuntimeLimit(RuntimeLimitError::Recursion))
        ),
        "{name}: {error}"
    );
}

/// Calls `function down(n)`, which calls itself `n` times, as deep as the limit allows.
///
/// The script is the first level, and `down(n)` makes n + 1 calls.
#[track_caller]
fn last_call(down: &str) -> (Context, JsValue) {
    let mut context = Context::default();
    context.runtime_limits_mut().set_recursion_limit(64);
    eval(&mut context, down).expect(down);
    let value = eval(&mut context, "down(62)").expect(down);
    let more = "function more(n) { return n > 0 ? more(n - 1) : 0; } more(62)";
    eval(&mut context, more).expect(more);
    assert_limit(eval(&mut context, "more(63)"), "one call more");
    (context, value)
}

#[track_caller]
fn assert_fulfilled(context: &mut Context, promise: &JsValue, name: &str) {
    context.run_jobs().expect(name);
    let promise = JsPromise::from_object(promise.as_object().expect(name)).expect(name);
    assert_eq!(promise.state(), PromiseState::Fulfilled(7.into()), "{name}");
}

#[test]
fn a_native_function_runs_in_the_last_call() {
    for (expression, value) in [
        ("Math.max(1, 2)", 2),
        ("[3].concat(4).length", 2),
        ("new Map([[1, 2]]).size", 1),
        ("Reflect.apply(Math.max, null, [1, 2])", 2),
        ("[1, 2].join().length", 3),
        ("[0, 7].find(Number)", 7),
    ] {
        let down = format!("function down(n) {{ return n > 0 ? down(n - 1) : {expression}; }}");
        assert_eq!(last_call(&down).1, value.into(), "{expression}");
    }
}

/// The functions that make and settle a promise are native too, and the specification says that
/// they can't fail.
#[test]
fn a_promise_is_made_and_settled_in_the_last_call() {
    for expression in [
        "Promise.resolve(7)",
        "Promise.all([7]).then(all => all[0])",
        "Promise.reject(7).catch(reason => reason)",
        "import('nothing').catch(() => 7)",
    ] {
        let down = format!("function down(n) {{ return n > 0 ? down(n - 1) : {expression}; }}");
        let (mut context, promise) = last_call(&down);
        assert_fulfilled(&mut context, &promise, expression);
    }

    let down = "async function down(n) { return n > 0 ? down(n - 1) : 7; }";
    let (mut context, promise) = last_call(down);
    assert_fulfilled(&mut context, &promise, down);
}

/// None of these calls an ECMAScript function to go one level deeper.
#[test]
fn code_that_native_functions_start_counts_too() {
    let mut context = Context::default();
    context.runtime_limits_mut().set_recursion_limit(64);
    let run = NativeFunction::from_fn_ptr(|_, _, context| eval(context, "run()"));
    context
        .register_global_callable(js_string!("run"), 0, run)
        .expect("a fresh global");
    for (name, source) in [
        (
            "generators",
            "const all = [];
             function* resume(i) { if (i < 200) all[i + 1].next(); }
             for (let i = 0; i <= 200; i++) all.push(resume(i));
             all[0].next()",
        ),
        ("eval", "var code = 'eval(code)'; eval(code)"),
        ("scripts", "run()"),
    ] {
        assert_limit(eval(&mut context, source), name);
        let sum = eval(&mut context, "[1, 2].map(x => x + 1).join()");
        assert_eq!(sum.expect(name), js_string!("2,3").into(), "{name}");
    }
}
