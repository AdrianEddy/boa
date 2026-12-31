//! A native proxy answers a script as a `Proxy` with the same traps does.

use std::cell::Cell;

use boa_gc::{Finalize, Trace, force_collect};

use super::{NativeProxyTraps, ProxyParts};
use crate::{
    Context, JsArgs, JsData, JsNativeError, JsObject, JsResult, JsValue, NativeFunction, Source,
    builtins::OrdinaryObject,
    js_string,
    object::{ReadForChange, builtins::JsProxy},
    property::{Attribute, PropertyDescriptor, PropertyKey},
    string::JsString,
};

// ---- the same handler, asked by a script's `Proxy` and by native traps ----

/// Calls the handler's method, or that of `Reflect` if the handler has none. The handler is the proxy's state.
fn handler(
    name: JsString,
    proxy: ProxyParts<'_>,
    arguments: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let reflect = context.intrinsics().objects().reflect();
    let own = proxy.state.has_property(name.clone(), context)?;
    let holder = if own { proxy.state } else { &reflect };
    let method = holder.get(name, context)?;
    let mut all = vec![JsValue::from(proxy.target.clone())];
    all.extend_from_slice(arguments);
    method.call(&holder.clone().into(), &all, context)
}

static BY_HANDLER: NativeProxyTraps = NativeProxyTraps {
    get: Some(|proxy, key, receiver, context| {
        handler(
            js_string!("get"),
            proxy,
            &[key.clone().into(), receiver.clone()],
            context,
        )
    }),
    get_for_change: None,
    set: Some(|proxy, key, value, receiver, context| {
        let arguments = [key.clone().into(), value.clone(), receiver.clone()];
        Ok(handler(js_string!("set"), proxy, &arguments, context)?.to_boolean())
    }),
    has: Some(|proxy, key, context| {
        Ok(handler(js_string!("has"), proxy, &[key.clone().into()], context)?.to_boolean())
    }),
    delete: Some(|proxy, key, context| {
        let answer = handler(
            js_string!("deleteProperty"),
            proxy,
            &[key.clone().into()],
            context,
        )?;
        Ok(answer.to_boolean())
    }),
    own_keys: Some(|proxy, context| {
        handler(js_string!("ownKeys"), proxy, &[], context)?
            .create_list_from_array_like(&[], context)?
            .iter()
            .map(|key| key.to_property_key(context))
            .collect()
    }),
    get_own_property: Some(|proxy, key, context| {
        let name = js_string!("getOwnPropertyDescriptor");
        let answer = handler(name, proxy, &[key.clone().into()], context)?;
        if answer.is_undefined() {
            return Ok(None);
        }
        answer.to_property_descriptor(context).map(Some)
    }),
    define_own_property: Some(|proxy, key, descriptor, context| {
        let descriptor =
            OrdinaryObject::from_property_descriptor(Some(descriptor.clone()), context)?;
        let arguments = [key.clone().into(), descriptor];
        Ok(handler(js_string!("defineProperty"), proxy, &arguments, context)?.to_boolean())
    }),
    prevent_extensions: Some(|proxy, context| {
        Ok(handler(js_string!("preventExtensions"), proxy, &[], context)?.to_boolean())
    }),
    set_prototype_of: Some(|proxy, prototype, context| {
        let prototype = prototype.map_or_else(JsValue::null, |prototype| prototype.clone().into());
        Ok(handler(js_string!("setPrototypeOf"), proxy, &[prototype], context)?.to_boolean())
    }),
};

const PRELUDE: &str = r#"
    const fixed = (value) => Object.defineProperty({}, "x", { value, writable: false, configurable: false, enumerable: true });
    const kept = (value) => Object.defineProperty({}, "x", { value, writable: true, configurable: false, enumerable: true });
    const closed = (object) => Object.preventExtensions(object);
    const show = (value) => {
        if (typeof value === "symbol") return value.toString();
        if (typeof value === "function") return "a function";
        if (typeof value !== "object" || value === null) return typeof value + " " + String(value);
        if (Array.isArray(value)) return "[" + Array.from(value, show).join(", ") + "]";
        return "{" + Reflect.ownKeys(value).map((key) => String(key) + ": " + show(value[key])).join(", ") + "}";
    };
    const attempt = (act) => {
        try { return show(act()); } catch (error) { return error.name + ": " + error.message; }
    };
"#;

/// Runs a page that makes its proxies by `make(target, handler)`.
fn play(page: &str, native: bool) -> String {
    let context = &mut Context::default();
    let make = if native {
        NativeFunction::from_fn_ptr(|_, arguments, context| {
            let target = arguments.get_or_undefined(0).as_object().expect("a target");
            let handler = arguments.get_or_undefined(1).as_object();
            Ok(JsProxy::native(target, handler, &BY_HANDLER, context).into())
        })
    } else {
        NativeFunction::from_fn_ptr(|_, arguments, context| {
            let proxy = context.intrinsics().constructors().proxy().constructor();
            proxy.construct(arguments, None, context).map(Into::into)
        })
    };
    context
        .register_global_callable(js_string!("make"), 2, make)
        .expect("a new global");
    context
        .eval(Source::from_bytes(PRELUDE))
        .expect("the prelude");
    let page = format!("attempt(() => {{ {page} }})");
    context
        .eval(Source::from_bytes(&page))
        .unwrap_or_else(|error| panic!("{page}: {error}"))
        .to_string(context)
        .expect("a text")
        .to_std_string_escaped()
}

#[track_caller]
fn same(pages: &[(&str, &str)]) {
    for (page, wanted) in pages {
        let script = play(page, false);
        assert_eq!(script, *wanted, "a script's Proxy: {page}");
        assert_eq!(play(page, true), script, "a native proxy: {page}");
    }
}

#[test]
fn an_answer_against_a_fixed_target_is_refused() {
    same(&[
        ("return make(fixed(1), { get: () => 1 }).x", "number 1"),
        (
            "return make(fixed(1), { get: () => 2 }).x",
            "TypeError: Proxy trap returned unexpected data descriptor",
        ),
        ("return make(kept(1), { get: () => 2 }).x", "number 2"),
        (
            "return make(Object.defineProperty({}, 'x', { set() {} }), { get: () => 2 }).x",
            "TypeError: Proxy trap returned unexpected accessor descriptor",
        ),
        (
            "return Reflect.set(make(fixed(1), { set: () => true }), 'x', 1)",
            "boolean true",
        ),
        (
            "return Reflect.set(make(fixed(1), { set: () => true }), 'x', 2)",
            "TypeError: Proxy trap set unexpected data descriptor",
        ),
        (
            "return Reflect.set(make(Object.defineProperty({}, 'x', { get() {} }), { set: () => true }), 'x', 2)",
            "TypeError: Proxy trap set unexpected accessor descriptor",
        ),
        (
            "return Reflect.set(make({}, { set: () => false }), 'x', 2)",
            "boolean false",
        ),
        (
            "'use strict'; make({}, { set: () => false }).x = 2",
            "TypeError: cannot set non-writable property: x",
        ),
        (
            "return 'x' in make(fixed(1), { has: () => false })",
            "TypeError: Proxy trap returned unexpected property",
        ),
        (
            "return 'x' in make(closed({ x: 1 }), { has: () => false })",
            "TypeError: Proxy trap returned unexpected property",
        ),
        (
            "return 'x' in make({ x: 1 }, { has: () => false })",
            "boolean false",
        ),
        (
            "return Reflect.deleteProperty(make(fixed(1), { deleteProperty: () => true }), 'x')",
            "TypeError: Proxy trap failed to delete property",
        ),
        (
            "return Reflect.deleteProperty(make(closed({ x: 1 }), { deleteProperty: () => true }), 'x')",
            "TypeError: Proxy trap failed to delete property",
        ),
        (
            "return Reflect.deleteProperty(make({ x: 1 }, { deleteProperty: () => true }), 'x')",
            "boolean true",
        ),
        (
            "return Reflect.deleteProperty(make({ x: 1 }, { deleteProperty: () => false }), 'x')",
            "boolean false",
        ),
    ]);
}

#[test]
fn a_list_of_keys_is_checked() {
    let missing = "TypeError: Proxy trap failed to return all non-configurable property keys";
    same(&[
        (
            "return Reflect.ownKeys(make({}, { ownKeys: () => ['b', '1', 'a'] }))",
            "[string b, string 1, string a]",
        ),
        (
            "return Reflect.ownKeys(make({}, { ownKeys: () => ['a', 'a'] }))",
            "TypeError: Proxy trap result contains duplicate string property keys",
        ),
        (
            "return Reflect.ownKeys(make({}, { ownKeys: () => ['1', '2', '1'] }))",
            "TypeError: Proxy trap result contains duplicate string property keys",
        ),
        (
            "return Reflect.ownKeys(make({}, { ownKeys: () => [Symbol.iterator, Symbol.iterator] }))",
            "TypeError: Proxy trap result contains duplicate symbol property keys",
        ),
        (
            "return Reflect.ownKeys(make(fixed(1), { ownKeys: () => ['a'] }))",
            missing,
        ),
        (
            "return Reflect.ownKeys(make([], { ownKeys: () => ['0'] }))",
            missing,
        ),
        (
            "return Reflect.ownKeys(make([], { ownKeys: () => ['0', 'length'] }))",
            "[string 0, string length]",
        ),
        (
            "return Reflect.ownKeys(make(closed({ x: 1 }), { ownKeys: () => [] }))",
            "TypeError: Proxy trap failed to return all configurable property keys",
        ),
        (
            "return Reflect.ownKeys(make(closed({ x: 1 }), { ownKeys: () => ['x', 'y'] }))",
            "TypeError: Proxy trap failed to return all property keys",
        ),
        (
            "return Reflect.ownKeys(make(closed({ x: 1 }), { ownKeys: () => ['x'] }))",
            "[string x]",
        ),
    ]);
}

#[test]
fn a_description_is_checked_and_completed() {
    let of = |target: &str, answer: &str| {
        format!(
            "return Object.getOwnPropertyDescriptor(make({target}, {{ getOwnPropertyDescriptor: () => ({answer}) }}), 'x')"
        )
    };
    let pages = [
        (
            of("fixed(1)", "undefined"),
            "TypeError: Proxy trap result is undefined and target result is not configurable",
        ),
        (
            of("closed({ x: 1 })", "undefined"),
            "TypeError: Proxy trap result is undefined and target is not extensible",
        ),
        (of("{ x: 1 }", "undefined"), "undefined undefined"),
        (
            of("{}", "{ configurable: true }"),
            "{value: undefined undefined, writable: boolean false, enumerable: boolean false, configurable: boolean true}",
        ),
        (
            of("{}", "{ value: 5, enumerable: true, configurable: true }"),
            "{value: number 5, writable: boolean false, enumerable: boolean true, configurable: boolean true}",
        ),
        (
            of("{}", "{ value: 5 }"),
            "TypeError: Proxy trap result is not configurable and target result is undefined",
        ),
        (
            of("closed({})", "{ value: 5, configurable: true }"),
            "TypeError: Proxy trap returned unexpected property",
        ),
        (
            of("kept(5)", "{ value: 5, enumerable: true, writable: false }"),
            "TypeError: Proxy trap result is writable and not configurable while target result is not configurable",
        ),
    ];
    for (page, wanted) in &pages {
        same(&[(page, wanted)]);
    }
}

#[test]
fn a_change_of_shape_is_checked() {
    let define = |target: &str, answer: &str, descriptor: &str| {
        format!(
            "return Reflect.defineProperty(make({target}, {{ defineProperty: () => {answer} }}), 'x', {descriptor})"
        )
    };
    let pages = [
        (
            define("{}", "true", "{ value: 1, configurable: true }"),
            "boolean true",
        ),
        (define("{}", "false", "{ value: 1 }"), "boolean false"),
        (
            define("closed({})", "true", "{ value: 1 }"),
            "TypeError: Proxy trap failed to set property",
        ),
        (
            define("{}", "true", "{ value: 1, configurable: false }"),
            "TypeError: Proxy trap failed to set property",
        ),
        (
            define("fixed(1)", "true", "{ value: 2 }"),
            "TypeError: Proxy trap set property to unexpected value",
        ),
        (
            define("{ x: 1 }", "true", "{ value: 1, configurable: false }"),
            "TypeError: Proxy trap set property with unexpected configurable field",
        ),
        (
            define(
                "kept(1)",
                "true",
                "{ value: 1, configurable: false, writable: false }",
            ),
            "TypeError: Proxy trap set property with unexpected writable field",
        ),
    ];
    for (page, wanted) in &pages {
        same(&[(page, wanted)]);
    }
    same(&[
        (
            "return Reflect.preventExtensions(make({}, { preventExtensions: () => true }))",
            "TypeError: Proxy trap failed to set extensible",
        ),
        (
            "return Reflect.preventExtensions(make({}, { preventExtensions: () => false }))",
            "boolean false",
        ),
        (
            "return Reflect.preventExtensions(make(closed({}), { preventExtensions: () => true }))",
            "boolean true",
        ),
        (
            "return Reflect.setPrototypeOf(make({}, { setPrototypeOf: () => true }), Array.prototype)",
            "boolean true",
        ),
        (
            "return Reflect.setPrototypeOf(make({}, { setPrototypeOf: () => false }), null)",
            "boolean false",
        ),
        (
            "return Reflect.setPrototypeOf(make(closed({}), { setPrototypeOf: () => true }), null)",
            "TypeError: Proxy trap failed to set prototype",
        ),
        (
            "return Reflect.setPrototypeOf(make(closed({}), { setPrototypeOf: () => true }), Object.prototype)",
            "boolean true",
        ),
    ]);
}

#[test]
fn a_trap_gets_its_key_receiver_and_value() {
    same(&[
        (
            "const seen = []; const p = make({}, { get: (t, key) => { seen.push(key); } });
             p[0]; p['0']; p[-0]; p['-0']; p['00']; p[1.5]; p[4294967294]; p[4294967295]; p.x; p['']; p[Symbol.iterator];
             return seen",
            "[string 0, string 0, string 0, string -0, string 00, string 1.5, string 4294967294, string 4294967295, \
             string x, string , Symbol(Symbol.iterator)]",
        ),
        (
            "const p = make({}, { get: (t, key, receiver) => receiver }); const child = Object.create(p);
             return [p.x === p, child.x === child, Reflect.get(p, 'x', 7)]",
            "[boolean true, boolean true, number 7]",
        ),
        (
            "const seen = []; const p = make({}, { set: (t, key, value, receiver) => seen.push(key, value, receiver === p) });
             p.a = 1; p[3] = 'b'; Object.create(p).c = null; return seen",
            "[string a, number 1, boolean true, string 3, string b, boolean true, string c, object null, boolean false]",
        ),
        (
            "const own = new Error('mine'); let caught;
             try { make({}, { get() { throw own; } }).x } catch (error) { caught = error; } return caught === own",
            "boolean true",
        ),
        (
            "const names = []; const all = new Proxy({}, { get: (t, name) => undefined, has: (t, name) => { names.push(name); return false; } });
             return names",
            "[]",
        ),
    ]);
}

#[test]
fn what_the_builtins_see() {
    same(&[
        ("return Array.isArray(make([], {}))", "boolean true"),
        ("return Array.isArray(make({}, {}))", "boolean false"),
        (
            "return Object.prototype.toString.call(make([], {}))",
            "string [object Array]",
        ),
        (
            "return [0].concat(make([1, 2], {}))",
            "[number 0, number 1, number 2]",
        ),
        (
            "return JSON.stringify({ a: make([1, make({ b: 2 }, {})], {}) })",
            "string {\"a\":[1,{\"b\":2}]}",
        ),
        ("return [...make([1, 2], {})]", "[number 1, number 2]"),
        (
            "return { ...make({ a: 1, [Symbol.iterator]: 2 }, {}) }",
            "{a: number 1, Symbol(Symbol.iterator): number 2}",
        ),
        (
            "const keys = []; for (const key in make({ a: 1, 5: 2 }, {})) keys.push(key); return keys",
            "[string 5, string a]",
        ),
        (
            "const p = make([3, 1, 2], {}); p.sort(); p.push(9); return p",
            "[number 1, number 2, number 3, number 9]",
        ),
        (
            "const p = make([1, 2, 3], {}); p.length = 1; delete p[0]; return [p.length, 0 in p]",
            "[number 1, boolean false]",
        ),
        (
            "const p = make({}, {}); Object.freeze(p); return [Object.isFrozen(p), Object.isExtensible(p)]",
            "[boolean true, boolean false]",
        ),
        (
            "const p = make({}, {}); return [p instanceof Object, Object.getPrototypeOf(p) === Object.prototype]",
            "[boolean true, boolean true]",
        ),
        (
            "const p = make({ y: 4 }, {}); return Function('p', 'with (p) { return y }')(p)",
            "number 4",
        ),
        (
            "return make(make({ a: 1 }, {}), { has: () => true }).a",
            "number 1",
        ),
    ]);
}

#[test]
fn a_callable_target_is_called() {
    same(&[
        ("return typeof make(function () {}, {})", "string function"),
        ("return typeof make({}, {})", "string object"),
        (
            "return make(function (a, b) { return [this.z, a, b] }, {}).call({ z: 0 }, 1, 2)",
            "[number 0, number 1, number 2]",
        ),
        (
            "const F = make(function (a) { this.a = a; }, {}); return new F(3)",
            "{a: number 3}",
        ),
        (
            "const F = make(class { constructor() { return { own: new.target === F }; } }, {}); return new F()",
            "{own: boolean true}",
        ),
        (
            "return new (make(() => 1, {}))()",
            "TypeError: not a constructor",
        ),
        (
            "return make({}, {})()",
            "TypeError: not a callable function",
        ),
    ]);
}

// ---- tables of their own ----

fn evaluate(context: &mut Context, page: &str) -> JsValue {
    context
        .eval(Source::from_bytes(page))
        .unwrap_or_else(|error| panic!("{page}: {error}"))
}

fn install(proxy: JsProxy, context: &mut Context) {
    context
        .register_global_property(js_string!("p"), proxy, Attribute::all())
        .expect("a new global");
}

/// The target answers for each trap that isn't there.
#[test]
fn without_traps_the_target_answers() {
    let context = &mut Context::default();
    evaluate(context, PRELUDE);
    let target = evaluate(
        context,
        "var target = { a: 1, get self() { return this; } }; target",
    );
    let target = target.as_object().expect("the target");
    install(
        JsProxy::native(target, None, &NativeProxyTraps::NONE, context),
        context,
    );
    let answers = evaluate(
        context,
        "p.b = 2; Object.defineProperty(p, 'c', { value: 3 }); delete p.a;
         Object.setPrototypeOf(p, null); Object.preventExtensions(p);
         show([Reflect.ownKeys(target), 'b' in p, 'a' in p, p.c, p.self === p, Object.getPrototypeOf(target),
               Object.isExtensible(target), Object.getOwnPropertyDescriptor(p, 'b').value])",
    );
    let wanted = "[[string self, string b, string c], boolean true, boolean false, number 3, boolean true, object null, \
                  boolean false, number 2]";
    assert_eq!(answers, js_string!(wanted).into());
}

/// A number that a proxy's own object has, not its target.
#[derive(Trace, Finalize, JsData)]
struct Number(#[unsafe_ignore_trace] Cell<i32>);

static COUNTER: NativeProxyTraps = NativeProxyTraps {
    get: Some(|proxy, key, _, context| {
        // Only the running read holds the proxy.
        force_collect();
        let PropertyKey::String(name) = key else {
            return Ok(JsValue::undefined());
        };
        if *name != js_string!("next") {
            return proxy.target.get(key.clone(), context);
        }
        let number = proxy.state.downcast_ref::<Number>().expect("the state");
        number.0.set(number.0.get() + 1);
        Ok(number.0.get().into())
    }),
    ..NativeProxyTraps::NONE
};

#[test]
fn a_trap_gets_the_state_and_both_outlive_a_collection() {
    let context = &mut Context::default();
    let counter = NativeFunction::from_fn_ptr(|_, _, context| {
        let target = evaluate(context, "[7, 8]").as_object().expect("an array");
        let state = JsObject::from_proto_and_data(None, Number(Cell::new(40)));
        Ok(JsProxy::native(target, Some(state), &COUNTER, context).into())
    });
    context
        .register_global_callable(js_string!("counter"), 0, counter)
        .expect("a new global");
    assert_eq!(evaluate(context, "counter().next"), 41.into());
    let page = "const c = counter(); [Array.isArray(c), c.next, c.next, c.length].join()";
    assert_eq!(evaluate(context, page), js_string!("true,41,42,2").into());
}

/// The words that a read for a change and a plain read leave in the target.
static CHANGES: NativeProxyTraps = NativeProxyTraps {
    get: Some(|proxy, key, _, context| note(proxy, key, "read", context)),
    get_for_change: Some(|proxy, key, _, change, context| {
        let word = match change {
            ReadForChange::Write => "write",
            ReadForChange::Call => "call",
        };
        note(proxy, key, word, context)
    }),
    ..NativeProxyTraps::NONE
};

fn note(
    proxy: ProxyParts<'_>,
    key: &PropertyKey,
    word: &str,
    context: &mut Context,
) -> JsResult<JsValue> {
    let told = proxy
        .target
        .get(js_string!("told"), context)?
        .to_string(context)?;
    let told = js_string!(&told, &js_string!(format!("{word} ")));
    proxy.target.set(js_string!("told"), told, true, context)?;
    proxy.target.get(key.clone(), context)
}

#[test]
fn a_read_for_a_change_has_a_trap_of_its_own() {
    static READS: NativeProxyTraps = NativeProxyTraps {
        get: CHANGES.get,
        ..NativeProxyTraps::NONE
    };
    let context = &mut Context::default();
    let target = evaluate(context, "var target = { told: '', o: { f() {} } }; target");
    let target = target.as_object().expect("the target");
    install(
        JsProxy::native(target.clone(), None, &CHANGES, context),
        context,
    );
    assert_eq!(
        evaluate(context, "p.o.x = 1; p.o.f(); p.o; target.told"),
        js_string!("write call read ").into()
    );

    install(JsProxy::native(target, None, &READS, context), context);
    assert_eq!(
        evaluate(context, "target.told = ''; p.o.x = 1; p.o.f(); target.told"),
        js_string!("read read ").into()
    );
}

// ---- errors ----

/// Asks the target's `make` for an answer, or throws if there is none.
fn made(target: &JsObject, context: &mut Context) -> JsResult<JsValue> {
    let make = target.get(js_string!("make"), context)?;
    let Some(make) = make.as_callable() else {
        return Err(JsNativeError::range()
            .with_message("nothing to make")
            .into());
    };
    make.call(&JsValue::undefined(), &[], context)
}

/// A page can't tell by `stack` which of the two kinds a proxy is.
#[test]
fn a_trap_is_in_the_stack_of_an_error() {
    static MADE: NativeProxyTraps = NativeProxyTraps {
        get: Some(|proxy, _, _, context| made(proxy.target, context)),
        ..NativeProxyTraps::NONE
    };
    let pages = [
        "var target = { make() { return new Error('made').stack; } }; target",
        "var target = {}; target",
    ];
    for page in pages {
        let stacks = [true, false].map(|native| {
            let context = &mut Context::default();
            let target = evaluate(context, page).as_object().expect("the target");
            let proxy = if native {
                JsProxy::native(target, None, &MADE, context)
            } else {
                JsProxy::builder(target)
                    .get(|_, arguments, context| {
                        made(&arguments[0].as_object().expect("the target"), context)
                    })
                    .build(context)
                    .expect("a proxy")
            };
            install(proxy, context);
            let page = "function outer() { return p.x; }
                        try { String(outer()); } catch (error) { error.name + error.message + error.stack; }";
            let stack = evaluate(context, page).to_string(context).expect("a text");
            stack.to_std_string_escaped()
        });
        assert!(stacks[0].contains("outer"), "{}", stacks[0]);
        // An error that the trap itself throws gets its stack where the script called.
        let made_inside = page.contains("make()");
        assert_eq!(stacks[0].contains("(native)"), made_inside, "{}", stacks[0]);
        assert_eq!(stacks[0], stacks[1]);
    }
}

// ---- a ring ----

static TO_THE_TARGET: NativeProxyTraps = NativeProxyTraps {
    get: Some(|proxy, key, _, context| proxy.target.get(key.clone(), context)),
    set: Some(|proxy, key, value, _, context| {
        proxy.target.set(key.clone(), value.clone(), false, context)
    }),
    has: Some(|proxy, key, context| proxy.target.has_property(key.clone(), context)),
    ..NativeProxyTraps::NONE
};

/// A target whose prototype is its own proxy: a name that nobody has goes round without an end. It ends with an error that a
/// script can catch, with traps and without, and the context is as before.
#[test]
fn a_ring_without_an_end_is_a_range_error() {
    let context = &mut Context::default();
    for (kind, traps) in [
        ("traps", &TO_THE_TARGET),
        ("no trap", &NativeProxyTraps::NONE),
    ] {
        let target = evaluate(context, "var target = { own: 5 }; target");
        let target = target.as_object().expect("the target");
        install(JsProxy::native(target, None, traps, context), context);
        evaluate(context, "Object.setPrototypeOf(target, p)");
        for act in [
            "p.x",
            "p.x = 1",
            "'x' in p",
            "Object.create(p).x",
            "target.x",
            "target.x = 1",
            "'x' in target",
        ] {
            let page = format!(
                "var caught = 'nothing'; try {{ {act} }} catch (e) {{ caught = e instanceof RangeError; }} caught"
            );
            assert_eq!(evaluate(context, &page), true.into(), "{kind}: {act}");
            let after = evaluate(context, "[1, 2].map(x => x + p.own).join()");
            assert_eq!(after, js_string!("6,7").into(), "{kind}: {act}");
        }
    }
}

/// A descriptor passes a native trap as it is, with the fields that the script has given and no others.
#[test]
fn a_definition_reaches_the_trap_as_it_is() {
    static FIELDS: NativeProxyTraps = NativeProxyTraps {
        define_own_property: Some(|proxy, key, descriptor, context| {
            let fields = [
                descriptor.value().is_some(),
                descriptor.writable().is_some(),
                descriptor.enumerable().is_some(),
                descriptor.configurable().is_some(),
            ];
            let told = js_string!(format!("{fields:?}"));
            let own = PropertyDescriptor::builder()
                .value(told)
                .configurable(true)
                .build();
            proxy
                .target
                .define_property_or_throw(key.clone(), own, context)
        }),
        ..NativeProxyTraps::NONE
    };
    let context = &mut Context::default();
    let target = JsObject::with_object_proto(context.intrinsics());
    install(JsProxy::native(target, None, &FIELDS, context), context);
    let page = "Object.defineProperty(p, 'x', { configurable: true, enumerable: undefined }); p.x";
    assert_eq!(
        evaluate(context, page),
        js_string!("[false, false, true, true]").into()
    );
}
