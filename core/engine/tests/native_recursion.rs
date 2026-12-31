//! Recursion that goes through native code alone: no ECMAScript function is called on the way that
//! would count.
#![allow(unused_crate_dependencies)]

use boa_engine::{
    Context, JsValue, NativeFunction, Source,
    builtins::promise::PromiseState,
    context::{ContextBuilder, HostHooks},
    js_string,
    object::builtins::JsPromise,
};
use std::{cell::Cell, rc::Rc};

/// What the function with this body returns or throws, as a text.
#[track_caller]
fn answer(context: &mut Context, body: &str) -> String {
    let source = format!(
        "(function () {{
            try {{ return String((function () {{ {body} }})()); }} catch (e) {{ return e.name; }}
        }})()"
    );
    let answer = context.eval(Source::from_bytes(&source));
    let answer = answer.unwrap_or_else(|error| panic!("{body}: {error}"));
    answer.as_string().expect(body).to_std_string_escaped()
}

/// Native functions that call themselves through what they were given.
const FUNCTIONS: [&str; 25] = [
    "var h = {}, p = new Proxy(function () {}, h); h.apply = p; return p();",
    "var h = {}, p = new Proxy(function () {}, h); h.apply = p.bind(); return p();",
    "var o = {}; Object.defineProperty(o, 'x', { get: Reflect.get.bind(null, o, 'x') }); return o.x;",
    "var o = {}; Object.defineProperty(o, 'x', { set: Reflect.set.bind(null, o, 'x', 1) }); o.x = 1;",
    "var o = {}; o[Symbol.toPrimitive] = String.bind(null, o); return String(o);",
    "var o = {}; o.toJSON = JSON.stringify.bind(null, o); return JSON.stringify(o);",
    "var o = {}; o[Symbol.iterator] = Array.from.bind(Array, o); return Array.from(o);",
    "var o = {}; o.next = Iterator.prototype.toArray.bind(o); return o.next();",
    "var a = [1]; a.join = a.toString; return String(a);",
    "var a = [2, 1], args = []; args.push(Reflect.apply.bind(null, a.toSorted, a, args)); return a.toSorted(args[0]);",
    "var a = [1], args = []; args.push(Reflect.apply.bind(null, a.forEach, a, args)); return a.forEach(args[0]);",
    "var a = [1], args = []; args.push(Reflect.apply.bind(null, a.map, a, args)); return a.map(args[0]);",
    "var a = [1, 2], args = []; args.push(Reflect.apply.bind(null, a.reduce, a, args)); return a.reduce(args[0]);",
    "var args = ['a']; args.push(Reflect.apply.bind(null, 'a'.replace, 'a', args)); return 'a'.replace('a', args[1]);",
    "class A extends Array {} Object.defineProperty(A, Symbol.species, { get: Reflect.get.bind(null, A, Symbol.species) }); return new A(1).concat();",
    "var o = {}; Object.defineProperty(o, Symbol.isConcatSpreadable, { get: [].concat.bind(o) }); return [].concat(o);",
    "var r = /a/; r.exec = RegExp.prototype.test.bind(r); return r.test('a');",
    "var o = {}; Object.defineProperty(o, 'cause', { get: Error.bind(null, 'x', o) }); return new Error('x', o);",
    "var d = {}, o = {}; Object.defineProperty(d, 'value', { get: Object.defineProperty.bind(null, o, 'x', d) }); return Object.defineProperty(o, 'x', d);",
    "var o = {}; Object.defineProperty(o, 'x', { enumerable: true, get: Object.assign.bind(null, {}, o) }); return Object.assign({}, o);",
    "var o = {}; Object.defineProperty(o, 'length', { get: Reflect.construct.bind(null, Date, o) }); return Reflect.construct(Date, o);",
    // No call is nested in another here: the getter has returned the next object by then.
    "function more() { return { get a() { return more(); } }; } return JSON.stringify(more());",
    "function more() { var a = []; Object.defineProperty(a, 0, { get: more }); return a; } return more().flat(Infinity);",
    "return JSON.parse('[0, 0]', function (key, value) { if (key === '0') this[1] = [0, 0]; return value; });",
    "var it = [1].values(); for (var i = 0; i < 100000; i++) it = it.map(x => x); return it.next().value;",
];

/// Objects that convert themselves through native functions.
const CONVERSIONS: [&str; 8] = [
    "var e = new Error('x'); e.message = e; return String(e);",
    "var a = new Error('a'), b = new Error('b'); a.message = b; b.message = a; return a + '';",
    "var e = new TypeError('x'); e.name = e; return `${e}`;",
    "var o = {}; o.toString = String.bind(null, o); return String(o);",
    "var o = {}; o.valueOf = Number.bind(null, o); return +o;",
    "var o = {}; o.valueOf = BigInt.bind(null, o); return BigInt(o);",
    "var o = {}; o.toString = Reflect.get.bind(null, {}, o); return ({})[o];",
    "var r = { toString: RegExp.prototype.toString, flags: '' }; r.source = r; return String(r);",
];

/// Everything that can be asked of a proxy.
const QUESTIONS: [&str; 13] = [
    "p.x",
    "p.x = 1",
    "'x' in p",
    "delete p.x",
    "Object.keys(p)",
    "Object.getPrototypeOf(p)",
    "Object.setPrototypeOf(p, null)",
    "Object.isExtensible(p)",
    "Object.preventExtensions(p)",
    "Object.getOwnPropertyDescriptor(p, 'x')",
    "Object.defineProperty(p, 'x', { value: 1 })",
    "p()",
    "new p()",
];

/// Each of them ends at the limit, whether the host knows how much native stack is left or not.
#[test]
fn it_throws_a_range_error() {
    let own_proxy = "var h = {}, p = new Proxy(function () {}, h); Object.setPrototypeOf(h, p);";
    let bodies = FUNCTIONS
        .iter()
        .chain(&CONVERSIONS)
        .map(ToString::to_string)
        .chain(QUESTIONS.map(|question| format!("{own_proxy} return {question};")))
        .chain(["p.x", "p.x = 1", "'x' in p"].map(|question| {
            format!(
                "var t = {{}}, p = new Proxy(t, {{}}); Object.setPrototypeOf(t, p); return {question};"
            )
        }))
        .chain(["p.x", "Object.keys(p)", "Object.getPrototypeOf(p)"].map(|question| {
            format!("var p = () => 1; for (var i = 0; i < 100000; i++) p = new Proxy(p, {{}}); return {question};")
        }));
    for body in bodies {
        let context = &mut Context::default();
        assert_eq!(answer(context, &body), "RangeError", "{body}");
        assert_eq!(
            answer(context, "return [1, 2].map(x => x + 1);"),
            "2,3",
            "{body}"
        );
    }
}

/// Of the functions that settle a promise some are called also where there is no room. A long chain
/// of them ends all the same.
#[test]
fn a_chain_of_functions_that_settle_promises_ends() {
    for (body, expected) in [
        // Each resolving function reads the `then` of a proxy whose trap is the next one.
        (
            "var last, target = {};
             for (var i = 0; i < 100000; i++) {
                 last = Promise.withResolvers();
                 target = new Proxy(target, { get: last.resolve });
             }
             var first = Promise.withResolvers(); first.resolve(target);
             last.resolve(1); return 'settled';",
            "settled",
        ),
        // Each function that a combinator gives to `then` calls the one before it at its end.
        (
            "var next = () => {};
             function C(executor) { executor(next, next); }
             C.resolve = value => value;
             for (var i = 0; i < 100000; i++) {
                 var given; Promise.all.call(C, [{ then(element) { given = element; } }]); next = given;
             }
             return next(1);",
            "RangeError",
        ),
    ] {
        assert_eq!(answer(&mut Context::default(), body), expected, "{body}");
    }
}

/// A proxy that its own target inherits from: whichever of the two is asked for a name that nobody has, the answer goes round.
/// What the target has itself, and what asks the target alone, has an end.
#[test]
fn a_ring_of_a_proxy_and_its_target_ends() {
    let ring = "var t = { own: 5 }, p = new Proxy(t, {}); Object.setPrototypeOf(t, p);";
    for question in [
        "t.x",
        "t.x = 1",
        "'x' in t",
        "String(t)",
        "String(p)",
        "JSON.stringify(p)",
        "Object.create(p).x",
        "Reflect.get(p, 'x')",
        "Reflect.has(p, 'x')",
        "Function('p', 'with (p) { return x; }')(p)",
    ] {
        let context = &mut Context::default();
        let body = format!("{ring} return {question};");
        assert_eq!(answer(context, &body), "RangeError", "{question}");
        let body = format!(
            "{ring} return [p.own, Object.keys(p), delete p.x, Object.getPrototypeOf(p) === p, Object.getOwnPropertyDescriptor(p, 'x')];"
        );
        assert_eq!(
            answer(context, &body),
            "5,own,true,true,",
            "after {question}"
        );
    }
}

/// A native function finds the same room as ever after a recursion was refused.
#[test]
fn the_count_goes_back() {
    let context = &mut Context::default();
    let body = "var n = 0, h = {}, p = new Proxy({}, h); Object.setPrototypeOf(h, p);
        var o = {}; Object.defineProperty(o, 'x', { get: Reflect.get.bind(null, o, 'x') });
        for (var i = 0; i < 1000; i++) { try { p.x; } catch { n++; } try { o.x; } catch { n++; } }
        return n;";
    assert_eq!(answer(context, body), "2000");
}

#[test]
fn a_host_can_set_the_limit() {
    let context = &mut Context::default();
    // Two calls for each array: its `toString`, and the `join` that this calls.
    let nested = |levels| {
        format!("var a = [1]; for (var i = 1; i < {levels}; i++) a = [a]; return String(a);")
    };
    for limit in [512, 40] {
        context
            .runtime_limits_mut()
            .set_native_recursion_limit(limit);
        assert_eq!(answer(context, &nested(limit / 2)), "1", "{limit}");
        assert_eq!(answer(context, &nested(limit / 2 + 1)), "RangeError");
    }
    let calls = "function f(n) { return n && f(n - 1); } return f(400);";
    assert_eq!(answer(context, calls), "0");
}

/// A host whose native stack is low when a test says so.
#[derive(Default)]
struct Switch(Cell<bool>);

impl HostHooks for Switch {
    fn is_native_stack_low(&self) -> bool {
        self.0.get()
    }
}

/// A context in which `fill()` makes the native stack low, and its host.
fn switched() -> (Context, Rc<Switch>) {
    let host = Rc::new(Switch::default());
    let mut context = ContextBuilder::new()
        .host_hooks(host.clone())
        .build()
        .expect("a context");
    let fill = host.clone();
    // SAFETY: the closure captures nothing that the garbage collector traces.
    let fill = unsafe {
        NativeFunction::from_closure(move |_, _, _| {
            fill.0.set(true);
            Ok(JsValue::undefined())
        })
    };
    context
        .register_global_callable(js_string!("fill"), 0, fill)
        .expect("a fresh global");
    (context, host)
}

#[test]
fn a_native_call_from_native_code_asks_the_host() {
    for (body, expected) in [
        ("fill(); return Math.max(1, 2);", "2"),
        ("fill(); return [1, 2].join();", "1,2"),
        ("fill(); return [1].map(Number);", "RangeError"),
        (
            "var o = new Proxy({ x: 1 }, {}); fill(); return o.x;",
            "RangeError",
        ),
        (
            "var p = new Proxy(function (a) { return this.x + a; }, { apply: Reflect.apply }); return p.call({ x: 1 }, 2);",
            "3",
        ),
        ("fill(); return JSON.stringify(1);", "1"),
        ("fill(); return JSON.stringify([]);", "RangeError"),
        ("fill(); return Reflect.construct(Date, []);", "RangeError"),
    ] {
        let (mut context, host) = switched();
        assert_eq!(answer(&mut context, body), expected, "{body}");
        host.0.set(false);
        assert_eq!(answer(&mut context, "return [1].map(Number);"), "1");
    }
}

/// What makes and settles a promise can't fail by the specification, so it doesn't ask.
#[test]
fn a_promise_is_settled_without_room() {
    for (source, expected) in [
        (
            "fill(); Promise.resolve(7)",
            PromiseState::Fulfilled(7.into()),
        ),
        (
            "fill(); Promise.reject(7)",
            PromiseState::Rejected(7.into()),
        ),
        (
            "(async () => { fill(); return 7; })()",
            PromiseState::Fulfilled(7.into()),
        ),
        (
            "(async () => { fill(); throw 7; })()",
            PromiseState::Rejected(7.into()),
        ),
        (
            "new Promise(resolve => { fill(); resolve(7); })",
            PromiseState::Fulfilled(7.into()),
        ),
        (
            "var p = (async function* () { fill(); return 7; })().next(); empty(); p.then(r => r.value)",
            PromiseState::Fulfilled(7.into()),
        ),
    ] {
        let (mut context, host) = switched();
        let empty = host.clone();
        // SAFETY: the closure captures nothing that the garbage collector traces.
        let empty = unsafe {
            NativeFunction::from_closure(move |_, _, _| {
                empty.0.set(false);
                Ok(JsValue::undefined())
            })
        };
        context
            .register_global_callable(js_string!("empty"), 0, empty)
            .expect("a fresh global");
        let promise = context.eval(Source::from_bytes(source)).expect(source);
        host.0.set(false);
        context.run_jobs().expect(source);
        let promise = promise.as_object().expect(source);
        let promise = JsPromise::from_object(promise).expect(source);
        assert_eq!(promise.state(), expected, "{source}");
    }
}
