//! The `RangeError` of ECMAScript code that has reached the recursion limit, or filled the stack.
#![allow(unused_crate_dependencies)]

use boa_engine::{
    Context, JsResult, JsValue, Source,
    context::{ContextBuilder, HostHooks},
    error::{EngineError, RuntimeLimitError},
};
use std::{cell::Cell, rc::Rc};

fn eval(context: &mut Context, source: &str) -> JsResult<JsValue> {
    context.eval(Source::from_bytes(source))
}

/// A context with the function `f`, which calls itself without an end.
fn context() -> Context {
    let mut context = Context::default();
    context.runtime_limits_mut().set_recursion_limit(64);
    eval(&mut context, "function f() { f(); }").expect("a function");
    context
}

/// What the function with this body returns, as a text.
#[track_caller]
fn answer(context: &mut Context, body: &str) -> String {
    let answer = eval(context, &format!("String((function () {{ {body} }})())"));
    let answer = answer.unwrap_or_else(|error| panic!("{body}: {error}"));
    answer.as_string().expect(body).to_std_string_escaped()
}

#[test]
fn it_is_an_exception_like_any_other() {
    for (body, expected) in [
        (
            "try { f(); } catch (e) { return [e.name, e.message, e instanceof RangeError]; }",
            "RangeError,Maximum call stack size exceeded.,true",
        ),
        (
            "var log = []; try { try { f(); } finally { log.push('finally'); } }
             catch (e) { log.push(e.name); } return log;",
            "finally,RangeError",
        ),
        ("try { f(); } finally { return 5; }", "5"),
        (
            "try { try { f(); } catch (e) { throw e; } } catch (e) { return e.name; }",
            "RangeError",
        ),
        (
            "var log = []; try { try { f(); } catch { log.push('catch'); f(); } finally { log.push('finally'); } }
             catch (e) { log.push(e.name); } return log;",
            "catch,finally,RangeError",
        ),
        (
            "try { try { f(); } finally { f(); } } catch (e) { return e.name; }",
            "RangeError",
        ),
        (
            "function* g() { try { yield 1; f(); } catch (e) { yield e.name; } finally { yield 2; } }
             return [...g()];",
            "1,RangeError,2",
        ),
        (
            "function* g() { yield 1; f(); yield 2; } var i = g(); i.next();
             try { i.next(); } catch (e) { return [e.name, i.next().done]; }",
            "RangeError,true",
        ),
        (
            "var closed = 0, it = { [Symbol.iterator]() { return this; },
                next() { return { done: false }; }, return() { closed++; return {}; } };
             try { for (var x of it) f(); } catch {} try { var [y = f()] = it; } catch {} return closed;",
            "2",
        ),
        // The limit is there again, whatever the code did about the last error.
        (
            "var n = 0; for (var i = 0; i < 300; i++) {
                try { f(1, 2, 3); } catch { n++; continue; } finally { n++; } } return n;",
            "600",
        ),
        (
            "function sum(n) { return n && n + sum(n - 1); } try { f(); } catch { return sum(50); }",
            "1275",
        ),
    ] {
        let context = &mut context();
        assert_eq!(answer(context, body), expected, "{body}");
        assert_eq!(answer(context, "return [1, 2].map(x => x + 1);"), "2,3");
    }
}

/// The deepest functions have no room to call another one. Their handlers run all the same, and the
/// error goes up to where there is room.
#[test]
fn handlers_run_at_every_level() {
    for (body, expected) in [
        (
            "var n = 0; function g() { try { g(); } catch { n++; } } g(); return n;",
            "1",
        ),
        (
            "var log = []; function g() { try { g(); } catch (e) { log.push(e.name); } } g(); return log;",
            "RangeError",
        ),
        (
            "var n = 0; function h() { n++; } function g() { try { g(); } catch { h(); } } g(); return n;",
            "1",
        ),
        (
            "var n = 0; function g() { try { g(); } catch { [2, 1].sort((a, b) => a - b); n++; } }
             g(); return n;",
            "1",
        ),
        (
            "var calls = 0, n = 0; function g() { calls++; try { g(); } finally { n++; } }
             try { g(); } catch (e) { return [e.name, calls > 50, calls === n]; }",
            "RangeError,true,true",
        ),
        (
            "var n = 0; function g() { try { g(); } catch (e) { n++; throw new TypeError(n); } }
             try { g(); } catch (e) { return [e.name, n > 50]; }",
            "TypeError,true",
        ),
    ] {
        assert_eq!(answer(&mut context(), body), expected, "{body}");
    }
}

/// The recursion goes through native functions, operators and other parts of the engine.
#[test]
fn every_kind_of_recursion_throws_it() {
    for (code, call) in [
        ("function a() { b(); } function b() { a(); }", "a()"),
        ("var g = () => g() + 1;", "g()"),
        ("function g(x = g()) {}", "g()"),
        ("function g({ x = g({}) }) {}", "g({})"),
        ("function g(...x) { g(...x, 1); }", "g()"),
        ("function g() { [1].forEach(g); }", "g()"),
        ("function g() { return [2, 1].sort(g); }", "g()"),
        ("function g() { return [1, 2].reduce(g); }", "g()"),
        ("function g() { return Array.from([1], g); }", "g()"),
        ("function g() { return new Uint8Array(1).map(g); }", "g()"),
        (
            "var m = new Map([[1, 1]]); function g() { m.forEach(g); }",
            "g()",
        ),
        ("function g() { return 'a'.replace('a', g); }", "g()"),
        ("function g() { g.apply(null, []); }", "g()"),
        ("function g() { g.bind(null)(); }", "g()"),
        ("function G() { Reflect.construct(G, []); }", "new G()"),
        ("function G() { this.x = new G(); }", "new G()"),
        (
            "class A { constructor() { new B(); } } class B extends A {}",
            "new B()",
        ),
        ("class A { x = new A(); }", "new A()"),
        ("var o = { get x() { return this.x; } };", "o.x"),
        ("var o = { set x(v) { this.x = v; } };", "o.x = 1"),
        ("var o = { get x() { return { ...this }; } };", "o.x"),
        (
            "var o = { [Symbol.toPrimitive]() { return `${o}`; } };",
            "`${o}`",
        ),
        (
            "var o = { toJSON() { return JSON.stringify(o); } };",
            "JSON.stringify(o)",
        ),
        ("function g() { return JSON.parse('1', g); }", "g()"),
        ("var p = new Proxy({}, { get() { return p.x; } });", "p.x"),
        ("var p = new Proxy(f, { apply() { return p(); } });", "p()"),
        (
            "var C = { [Symbol.hasInstance](v) { return v instanceof C; } };",
            "({}) instanceof C",
        ),
        (
            "function* g() { for (const x of g()) yield x; }",
            "[...g()]",
        ),
        ("function* g() { yield* g(); }", "g().next()"),
        ("function g() { return g`x`; }", "g()"),
        ("function g() { eval('g()'); }", "g()"),
        (
            "var all = []; function* g(i) { if (i < 999) all[i + 1].next(); }
             for (var i = 0; i < 1000; i++) all.push(g(i));",
            "all[0].next()",
        ),
        ("globalThis.code = 'eval(code)';", "(0, eval)(code)"),
    ] {
        let body = format!(
            "{code} try {{ {call}; }} catch (e) {{ return e.constructor === RangeError; }}"
        );
        assert_eq!(answer(&mut context(), &body), "true", "{code}");
        // Uncaught, it tells the host its limit.
        let context = &mut context();
        let error = eval(context, &format!("{code} {call}")).expect_err(code);
        assert_eq!(
            error.runtime_limit(),
            Some(RuntimeLimitError::Recursion),
            "{code}"
        );
        assert!(error.as_engine().is_none(), "{code}");
    }
}

/// So does code that fills the stack before it has reached the recursion limit.
#[test]
fn a_full_stack_throws_it() {
    let context = &mut context();
    context.runtime_limits_mut().set_recursion_limit(usize::MAX);
    context.runtime_limits_mut().set_stack_size_limit(4096);
    let body = "function g(a, b, c, d) { return g(d, c, b, a); }
                try { g(1, 2, 3, 4); } catch (e) { return e; }";
    assert_eq!(
        answer(context, body),
        "RangeError: Maximum call stack size exceeded."
    );
    let error = eval(context, "f()").expect_err("a full stack");
    assert_eq!(error.runtime_limit(), Some(RuntimeLimitError::StackSize));
}

/// The names of the promises that were settled, each with its value or the name of its error.
#[track_caller]
fn settled(source: &str) -> String {
    let context = &mut context();
    let source = format!(
        "var log = [];
         function watch(promise) {{ promise.then(v => log.push(v), e => log.push('! ' + e.name)); }}
         {source}"
    );
    eval(context, &source).expect(&source);
    context.run_jobs().expect(&source);
    answer(context, "return log;")
}

#[test]
fn it_rejects_a_promise() {
    for (source, expected) in [
        ("watch(new Promise(() => f()));", "! RangeError"),
        ("watch(Promise.resolve().then(f)); watch(Promise.resolve(1));", "1,! RangeError"),
        ("watch((async () => f())());", "! RangeError"),
        ("watch((async () => { await null; f(); })());", "! RangeError"),
        (
            "watch((async () => { try { await null; f(); } catch (e) { return e.name; } })());",
            "RangeError",
        ),
        ("async function g() { await g(); } watch(g());", "! RangeError"),
        (
            "async function g() { try { await g(); } catch { return 1; } return 2; } watch(g());",
            "2",
        ),
        (
            "async function* g() { yield 1; f(); } var i = g();
             watch(i.next().then(r => r.value)); watch(i.next()); watch(i.next().then(r => r.done));",
            "! RangeError,1,true",
        ),
        (
            "watch((async () => { for await (const x of [1]) f(); })());",
            "! RangeError",
        ),
        (
            "watch(Promise.resolve({ get then() { return this.then; } }));",
            "! RangeError",
        ),
        (
            "function g() { import('nothing').catch(() => {}); g(); } watch(new Promise(g));",
            "! RangeError",
        ),
    ] {
        assert_eq!(settled(source), expected, "{source}");
    }
}

/// A host that lets code catch the error a number of times.
struct Patient {
    left: Cell<u32>,
}

impl HostHooks for Patient {
    fn is_runtime_limit_catchable(&self, _: RuntimeLimitError, _: &mut Context) -> bool {
        let left = self.left.get();
        self.left.set(left.saturating_sub(1));
        left > 0
    }
}

/// These call `g` once more for every call that has failed, 2^60 times.
#[test]
fn a_host_can_end_code_that_catches_it_without_an_end() {
    for (again, after) in [
        ("function g() { try { g(); } catch { g(); } }", "0"),
        ("function g() { try { g(); } finally { g(); } }", "0"),
        // The jobs call it again, after the script.
        (
            "async function g() { try { await g(); } catch { await g(); } }",
            "1",
        ),
    ] {
        let host = Rc::new(Patient {
            left: Cell::new(1000),
        });
        let context = &mut ContextBuilder::new()
            .host_hooks(host.clone())
            .build()
            .expect("a context");
        context.runtime_limits_mut().set_recursion_limit(64);
        let source = format!(
            "var after = 0; {again} try {{ g(); }} catch {{ after++; }} finally {{ after++; }}"
        );
        let result = eval(context, &source).and_then(|_| context.run_jobs());
        let error = result.expect_err(again);
        assert_eq!(
            error.as_engine(),
            Some(&EngineError::RuntimeLimit(RuntimeLimitError::Recursion)),
            "{again}"
        );
        assert_eq!(host.left.get(), 0, "{again}");
        assert_eq!(answer(context, "return after;"), after, "{again}");
        host.left.set(1);
        let body = "function f() { f(); } try { f(); } catch (e) { return e.name; }";
        assert_eq!(answer(context, body), "RangeError", "{again}");
    }
}
