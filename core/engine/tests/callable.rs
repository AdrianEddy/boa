//! Which objects can be called or constructed, asked by a script and by a host.
//!
//! The question has to be asked from another crate, as here, and in an optimized build too: a compiler may make several copies of a
//! function, so an answer that depends on a function's address can be right in one build and wrong in the next.
//! `CARGO_INCREMENTAL=0 CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo test --release` builds the
//! engine as an application's dependency is built.

use boa_engine::{
    Context, JsArgs, JsData, JsObject, JsResult, JsString, JsValue, Module, NativeFunction, Source,
    builtins::promise::PromiseState,
    js_string,
    object::{NativeObjectTemplate, NativeProperties, builtins::JsFunction},
    property::Attribute,
};
use boa_gc::{Finalize, Trace};

/// A host's data without any methods of its own.
#[derive(Debug, Trace, Finalize, JsData)]
struct Held;

#[derive(Debug, Trace, Finalize, JsData)]
struct Size;

impl NativeProperties for Size {
    fn names(&self) -> &[JsString] {
        const NAMES: &[JsString] = &[js_string!("width")];
        NAMES
    }

    fn get(_: &JsObject<Self>, _: usize, _: &mut Context) -> JsResult<JsValue> {
        Ok(7.into())
    }

    fn set(_: &JsObject<Self>, _: usize, _: JsValue, _: &mut Context) -> JsResult<bool> {
        Ok(false)
    }
}

mod row {
    use super::*;
    use boa_engine::{
        object::{DynamicObjectTemplate, DynamicProperties},
        property::PropertyKey,
    };

    #[derive(Debug, Trace, Finalize, JsData)]
    struct Row;

    impl DynamicProperties for Row {
        type Found = ();

        fn find(_: &JsObject<Self>, key: &PropertyKey, _: &mut Context) -> JsResult<Option<()>> {
            Ok((key.to_string() == "name").then_some(()))
        }

        fn get(_: &JsObject<Self>, _: &PropertyKey, (): (), _: &mut Context) -> JsResult<JsValue> {
            Ok(js_string!("Ann").into())
        }

        fn set(
            _: &JsObject<Self>,
            _: &PropertyKey,
            (): (),
            _: JsValue,
            _: &mut Context,
        ) -> JsResult<bool> {
            Ok(false)
        }

        fn add(_: &JsObject<Self>, _: &PropertyKey, _: JsValue, _: &mut Context) -> JsResult<bool> {
            Ok(false)
        }

        fn delete(_: &JsObject<Self>, _: &PropertyKey, (): (), _: &mut Context) -> JsResult<bool> {
            Ok(false)
        }

        fn names(_: &JsObject<Self>, _: &mut Context) -> JsResult<Vec<JsString>> {
            Ok(vec![js_string!("name")])
        }
    }

    pub(super) fn new() -> JsObject {
        DynamicObjectTemplate::new(None).create(Row)
    }
}

/// `host(value)`: what a host is told, 1 for something that can be called and 2 more for a constructor.
#[expect(clippy::unnecessary_wraps, reason = "a native function has this type")]
fn host(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let value = args.get_or_undefined(0);
    let object = value.as_object().expect("an object");
    let callable = object.is_callable();
    assert_eq!(value.is_callable(), callable);
    assert_eq!(value.as_callable().is_some(), callable);
    assert_eq!(value.as_constructor().is_some(), object.is_constructor());
    let constructor = object.is_constructor();
    assert_eq!(JsFunction::from_object(object).is_some(), callable);
    Ok((i32::from(callable) + 2 * i32::from(constructor)).into())
}

const SCRIPT: &str = r#"
    const throws = f => { try { f(); return "" } catch (e) { return e.name } };
    const json = value => { try { return JSON.stringify([value]) } catch { return "" } };
    const objects = {
        "{}": {}, "null for its prototype": Object.create(null), "[]": [], "a class's": new (class { m() {} })(), "arguments": (function () { return arguments })(1),
        "Date": new Date(0), "Map": new Map(), "Error": new Error("e"), "RegExp": /a/, "Promise": Promise.resolve(1), "String": new String("s"),
        "Uint8Array": new Uint8Array(1), "a generator": (function* () {})(), "a held one": held, "a size": size, "globalThis": globalThis, "Math": Math, "a module's namespace": namespace,
        "a row": row,
    };
    for (const name of Object.keys(objects)) {
        objects[`a proxy of ${name}`] = new Proxy(objects[name], {});
        objects[`a proxy of a proxy of ${name}`] = new Proxy(objects[`a proxy of ${name}`], {});
        objects[`an heir of ${name}`] = Object.create(objects[name]);
    }
    const constructors = {
        "function": function () {}, "class": class {}, "Map": Map, "Function": Function("return 1"), "a class's of functions": new (class extends Function {})("return 1"),
        "a native one": Host,
    };
    const functions = {
        "arrow": () => 1, "method": { m() {} }.m, "async": async function () {}, "function*": function* () {}, "async arrow": async () => 1, "Math.max": Math.max, "eval": eval, "native": host,
        "getter": Object.getOwnPropertyDescriptor({ get x() { return 1 } }, "x").get,
    };
    for (const all of [constructors, functions])
        for (const name of Object.keys(all)) {
            all[`${name}, bound`] = all[name].bind(null);
            all[`a proxy of ${name}`] = new Proxy(all[name], {});
        }

    const arrays = ["[]", "a proxy of []", "a proxy of a proxy of []"];
    const wrong = [];
    let count = 0;
    const check = (all, code) => {
        for (const [name, value] of Object.entries(all)) {
            const got = [
                host(value), typeof value, /Function\]$/.test(Object.prototype.toString.call(value)), Object(value) === value, Array.isArray(value),
                json(value) === "[null]",
                throws(() => Reflect.construct(Object, [], value)), code === 0 ? throws(() => value()) : "", code === 3 ? "" : throws(() => new value()),
                throws(() => Object.defineProperty({}, "x", { get: value })), throws(() => [].map(value)),
            ].join();
            const kind = code === 0 ? "object" : "function", refused = code === 0 ? "TypeError" : "", unmade = code === 3 ? "" : "TypeError";
            const wanted = [
                code, kind, code !== 0, true, arrays.includes(name),
                code !== 0, unmade, refused, unmade, refused, refused,
            ].join();
            count += 1;
            if (got !== wanted) wrong.push(`${name}: ${got}, and not ${wanted}`);
        }
    };
    check(objects, 0);
    check(functions, 1);
    check(constructors, 3);

    // A revoked proxy stays what its target was and can't do it. A trap is asked for only where the target has the method.
    const revoked = target => { const { proxy, revoke } = Proxy.revocable(target, {}); revoke(); return proxy };
    let asked = [];
    const traps = { get apply() { asked.push("apply"); return () => 1 }, get construct() { asked.push("construct"); return () => ({}) } };
    const use = proxy => { asked = []; return [host(proxy), typeof proxy, throws(() => proxy()), throws(() => new proxy()), asked.join("+")].join() };
    for (const [name, got, wanted] of [
        ["a revoked proxy of {}", use(revoked({})), "0,object,TypeError,TypeError,"],
        ["a revoked proxy of an arrow", use(revoked(() => 1)), "1,function,TypeError,TypeError,"],
        ["a revoked proxy of a function", use(revoked(function () {})), "3,function,TypeError,TypeError,"],
        ["traps before {}", use(new Proxy({}, traps)), "0,object,TypeError,TypeError,"],
        ["traps before an arrow", use(new Proxy(() => 1, traps)), "1,function,,TypeError,apply"],
        ["traps before a function", use(new Proxy(function () {}, traps)), "3,function,,,apply+construct"],
    ]) {
        count += 1;
        if (got !== wanted) wrong.push(`${name}: ${got}, and not ${wanted}`);
    }
    with (size) if (width !== 7) wrong.push("a size in a with");
    with (row) if (name !== "Ann") wrong.push("a row in a with");
    [count, ...wrong].join("\n")
"#;

/// A context that has `host`, which is no constructor, and `Host`, which is one.
fn context() -> Context {
    let mut context = Context::default();
    let native = NativeFunction::from_fn_ptr(host);
    context
        .register_global_builtin_callable(js_string!("host"), 1, native.clone())
        .expect("a new global name");
    context
        .register_global_callable(js_string!("Host"), 1, native)
        .expect("a new global name");
    context
}

#[test]
fn a_script_and_a_host_are_told_what_can_be_called() {
    let context = &mut context();
    let source = Source::from_bytes("export const a = 1;");
    let module = Module::parse(source, None, context).expect("a module");
    let evaluated = module.load_link_evaluate(context);
    context.run_jobs().expect("no error");
    assert_eq!(
        evaluated.state(),
        PromiseState::Fulfilled(JsValue::undefined())
    );
    let namespace = module.namespace(context);
    let prototype = context.intrinsics().constructors().object().prototype();
    let held = JsObject::from_proto_and_data(prototype.clone(), Held);
    let size = NativeObjectTemplate::new(Some(prototype)).create(Size);
    let row = row::new();
    for (name, object) in [
        ("held", held),
        ("size", size),
        ("row", row),
        ("namespace", namespace),
    ] {
        context
            .register_global_property(JsString::from(name), object, Attribute::all())
            .expect("a new global name");
    }
    let told = context
        .eval(Source::from_bytes(SCRIPT))
        .expect("the script runs");
    let told = told.as_string().expect("a text").to_std_string_escaped();
    assert_eq!(told, (19 * 4 + 9 * 3 + 6 * 3 + 6).to_string());
}

/// `document.all` of old: it can be called, and `typeof` says "undefined" nevertheless.
#[cfg(feature = "annex-b")]
#[test]
fn an_object_that_passes_for_undefined_can_be_called() {
    use boa_engine::builtins::is_html_dda::IsHTMLDDA;

    let context = &mut context();
    let prototype = context.intrinsics().constructors().object().prototype();
    let all = JsObject::from_proto_and_data(prototype, IsHTMLDDA);
    context
        .register_global_property(js_string!("all"), all, Attribute::all())
        .expect("a new global name");
    let told = context
        .eval(Source::from_bytes(
            r#"
                const proxy = new Proxy(all, {});
                const made = value => { try { new value(); return "" } catch (e) { return e.name } };
                [host(all), typeof all, all(), made(all), host(proxy), typeof proxy, proxy(), made(proxy)].join()
            "#,
        ))
        .expect("the script runs");
    assert_eq!(
        told.as_string().expect("a text"),
        js_string!("1,undefined,,TypeError,1,function,,TypeError")
    );
}
