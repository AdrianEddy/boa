//! `ReadForChange`: a host's object is told whether a script is about to change the value that it reads.

use boa_engine::{
    Context, JsData, JsObject, JsResult, JsString, JsValue, NativeFunction, Source, js_string,
    object::{
        DynamicObjectTemplate, DynamicProperties, NativeObjectTemplate, NativeProperties,
        ReadForChange,
        builtins::{JsArray, JsProxy, JsProxyBuilder},
    },
    property::{Attribute, PropertyKey},
};
use boa_gc::{Finalize, Trace};

/// Notes a read of a host's object in the global `reads`, and its receiver in `receiver`.
fn note(
    key: &PropertyKey,
    receiver: &JsValue,
    change: Option<ReadForChange>,
    context: &mut Context,
) -> JsResult<()> {
    if matches!(key, PropertyKey::Symbol(_)) {
        return Ok(());
    }
    let entry = match change {
        None => format!("{key}"),
        Some(ReadForChange::Write) => format!("{key}:write"),
        Some(ReadForChange::Call) => format!("{key}:call"),
    };
    let global = context.global_object();
    let reads = global.get(js_string!("reads"), context)?;
    let reads = JsArray::from_object(reads.as_object().expect("the prelude makes it"))?;
    reads.push(js_string!(entry), context)?;
    global.set(js_string!("receiver"), receiver.clone(), true, context)?;
    Ok(())
}

fn get(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let key = arguments[1].to_property_key(context)?;
    note(&key, &arguments[2], None, context)?;
    object_in(arguments).get(key, context)
}

fn get_for_change(
    target: &JsObject,
    key: &PropertyKey,
    receiver: &JsValue,
    change: ReadForChange,
    context: &mut Context,
) -> JsResult<JsValue> {
    note(key, receiver, Some(change), context)?;
    target.get(key.clone(), context)
}

fn object_in(arguments: &[JsValue]) -> JsObject {
    arguments[0].as_object().expect("an object").clone()
}

fn host_of(target: JsObject) -> JsProxyBuilder {
    JsProxy::builder(target)
        .get(get)
        .get_for_change(get_for_change)
}

/// `host(target)`: a native proxy that notes each read.
fn host(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    Ok(host_of(object_in(arguments)).build(context)?.into())
}

/// `untold(target)`: the same without a function for the reads for a change.
fn untold(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let proxy = JsProxy::builder(object_in(arguments))
        .get(get)
        .build(context)?;
    Ok(proxy.into())
}

/// `strange(target)`: a native proxy that answers a read for a change with an object that the target doesn't have.
fn strange(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let proxy = JsProxy::builder(object_in(arguments))
        .get_for_change(|_, _, _, _, context| {
            Ok(JsObject::with_object_proto(context.intrinsics()).into())
        })
        .build(context)?;
    Ok(proxy.into())
}

/// `list(points)`: a native proxy that hands out copies of its points, but lets a script write the point in its place.
fn list(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    fn copy(target: &JsObject, key: &PropertyKey, context: &mut Context) -> JsResult<JsValue> {
        let value = target.get(key.clone(), context)?;
        let Some(point) = value.as_object() else {
            return Ok(value);
        };
        let copy = JsObject::with_object_proto(context.intrinsics());
        for name in [js_string!("x"), js_string!("move")] {
            let value = point.get(name.clone(), context)?;
            copy.set(name, value, true, context)?;
        }
        Ok(copy.into())
    }
    let proxy = JsProxy::builder(object_in(arguments))
        .get(|_, arguments, context| {
            let key = arguments[1].to_property_key(context)?;
            copy(&object_in(arguments), &key, context)
        })
        .get_for_change(|target, key, _, change, context| match change {
            ReadForChange::Write => target.get(key.clone(), context),
            ReadForChange::Call => copy(target, key, context),
        })
        .build(context)?;
    Ok(proxy.into())
}

/// `row(values)`: an object of a native type that finds its properties in another object, and notes each read.
#[derive(Debug, Trace, Finalize, JsData)]
struct Row(JsObject);

impl Row {
    fn values(object: &JsObject<Self>) -> JsObject {
        object.borrow().data().0.clone()
    }
}

impl DynamicProperties for Row {
    type Found = ();

    fn find(
        object: &JsObject<Self>,
        key: &PropertyKey,
        context: &mut Context,
    ) -> JsResult<Option<()>> {
        let found = Self::values(object).has_own_property(key.clone(), context)?;
        Ok(found.then_some(()))
    }

    fn get(
        object: &JsObject<Self>,
        key: &PropertyKey,
        (): (),
        context: &mut Context,
    ) -> JsResult<JsValue> {
        note(key, &JsValue::undefined(), None, context)?;
        Self::values(object).get(key.clone(), context)
    }

    fn get_for_change(
        object: &JsObject<Self>,
        key: &PropertyKey,
        (): (),
        change: ReadForChange,
        context: &mut Context,
    ) -> JsResult<JsValue> {
        note(key, &JsValue::undefined(), Some(change), context)?;
        Self::values(object).get(key.clone(), context)
    }

    fn set(
        object: &JsObject<Self>,
        key: &PropertyKey,
        (): (),
        value: JsValue,
        context: &mut Context,
    ) -> JsResult<bool> {
        Self::values(object).set(key.clone(), value, false, context)
    }

    fn add(
        object: &JsObject<Self>,
        key: &PropertyKey,
        value: JsValue,
        context: &mut Context,
    ) -> JsResult<bool> {
        Self::values(object).set(key.clone(), value, false, context)
    }

    fn delete(
        object: &JsObject<Self>,
        key: &PropertyKey,
        (): (),
        context: &mut Context,
    ) -> JsResult<bool> {
        Self::values(object).delete_property_or_throw(key.clone(), context)
    }

    fn names(_: &JsObject<Self>, _: &mut Context) -> JsResult<Vec<JsString>> {
        Ok(Vec::new())
    }
}

#[allow(clippy::unnecessary_wraps)] // the signature of a native function
fn row(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let prototype = context.intrinsics().constructors().object().prototype();
    let template = DynamicObjectTemplate::<Row>::new(Some(prototype));
    Ok(template.create(Row(object_in(arguments))).into())
}

/// `holder(object)`: its native property `a` is the object.
#[derive(Debug, Trace, Finalize, JsData)]
struct Holder(JsObject);

impl NativeProperties for Holder {
    fn names(&self) -> &[JsString] {
        const NAMES: &[JsString] = &[js_string!("a")];
        NAMES
    }

    fn get(object: &JsObject<Self>, _: usize, context: &mut Context) -> JsResult<JsValue> {
        note(
            &js_string!("a").into(),
            &JsValue::undefined(),
            None,
            context,
        )?;
        Ok(object.borrow().data().0.clone().into())
    }

    fn set(_: &JsObject<Self>, _: usize, _: JsValue, _: &mut Context) -> JsResult<bool> {
        Ok(false)
    }
}

#[allow(clippy::unnecessary_wraps)] // the signature of a native function
fn holder(_: &JsValue, arguments: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let prototype = context.intrinsics().constructors().object().prototype();
    let template = NativeObjectTemplate::<Holder>::new(Some(prototype));
    Ok(template.create(Holder(object_in(arguments))).into())
}

/// `tree(make)` is an object from `make` that holds others from it. `m` is a method, `n` a number and `K` a class.
const PRELUDE: &str = r"
    var reads = [], receiver;
    function tree(make) {
        const c = make({ n: 1, m() { return 1 } });
        const b = make({ n: 1, m() { return c }, c, length: c });
        return make({ a: make({ n: 1, m() { return b }, K: class {}, b, c: b, length: b }), k: 'a' });
    }
    function say(text) { reads.push(text); return 'n' }
";

type Function = fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>;

fn new_context() -> Context {
    let mut context = Context::default();
    let functions: [(JsString, Function); 6] = [
        (js_string!("host"), host),
        (js_string!("untold"), untold),
        (js_string!("strange"), strange),
        (js_string!("list"), list),
        (js_string!("row"), row),
        (js_string!("holder"), holder),
    ];
    for (name, function) in functions {
        context
            .register_global_callable(name, 1, NativeFunction::from_fn_ptr(function))
            .expect("a new name");
    }
    context
        .eval(Source::from_bytes(PRELUDE))
        .expect("the prelude runs");
    context
}

/// The result of a script as a string, or its error.
fn run(source: &str, context: &mut Context) -> String {
    match context.eval(Source::from_bytes(source)) {
        Ok(value) => value.display().to_string(),
        // Without the place.
        Err(error) => {
            let error = error.to_string();
            error.split(" (").next().unwrap_or_default().to_owned()
        }
    }
}

/// How a script reads `o`, which is `object`.
fn reads(source: &str, object: &str, context: &mut Context) -> String {
    let source = format!("reads = []; (function (o) {{ {source} }})({object}); reads.join(' ')");
    run(&source, context).trim_matches('"').to_owned()
}

fn assert_reads(cases: &[(&str, &str)]) {
    let context = &mut new_context();
    for (source, expected) in cases {
        for object in ["tree(host)", "tree(row)"] {
            assert_eq!(
                reads(source, object, context),
                *expected,
                "{source} with {object}"
            );
        }
    }
}

#[test]
fn a_member_that_is_written() {
    assert_reads(&[
        ("o.a.n = 1", "a:write"),
        ("o['a'].n = 1", "a:write"),
        ("o.a['n'] = 1", "a:write"),
        ("o['a']['n'] = 1", "a:write"),
        ("(o.a).n = 1", "a:write"),
        ("((o.a.b)).n = 1", "a:write b:write"),
        ("((o.a).b.c).n = 1", "a:write b:write c:write"),
        ("o.a.length.n = 1", "a:write length:write"),
        ("o.a['length'].n = 1", "a:write length:write"),
        ("o[o.k].n = 1", "k a:write"),
        ("o.a.n = o.a.n", "a:write a n"),
        ("eval('o.a.n = 1')", "a:write"),
        // The member itself is read for its value.
        ("o.a.n += 1", "a:write n"),
        ("o.a['n'] **= 1", "a:write n"),
        ("o.a.n ??= 1", "a:write n"),
        ("o.a.n &&= 1", "a:write n"),
        ("o.a.n ||= 1", "a:write n"),
        ("o.a.n++", "a:write n"),
        ("--o.a['n']", "a:write n"),
        // Patterns and loops.
        ("[o.a.n] = [1]", "a:write"),
        ("[...o.a.n] = [1]", "a:write"),
        ("[o.a.n = 2] = []", "a:write"),
        ("({ x: o.a.n } = { x: 1 })", "a:write"),
        ("({ x: o.a.b['n'] = 1 } = {})", "a:write b:write"),
        ("({ ...o.a.n } = {})", "a:write"),
        ("for (o.a.n of [1, 2]);", "a:write a:write"),
        ("for (o.a.n in { x: 1 });", "a:write"),
        // An optional chain is no target, but can be the object of one.
        ("(o?.a).n = 1", "a:write"),
        ("(o?.a.b).n = 1", "a:write b:write"),
        ("(o.a?.b).c.n = 1", "a:write b:write c:write"),
        // The result of a call is written as it is.
        ("o.a.m().n = 1", "a:call m"),
        ("o.a.m().c.n = 1", "a:call m c:write"),
        ("(o?.a.m().c).n = 1", "a:call m c:write"),
    ]);
}

#[test]
fn a_member_that_is_deleted() {
    assert_reads(&[
        ("delete o.a", ""),
        ("delete o?.a", ""),
        ("delete o.a.b", "a:write"),
        ("delete o.a['b']", "a:write"),
        ("delete (o.a.b)", "a:write"),
        ("delete o?.a.b", "a:write"),
        ("delete o.a?.b", "a:write"),
        ("delete (o.a?.['b'])", "a:write"),
        ("delete o?.a.b.c", "a:write b:write"),
        ("delete (o?.a).b?.c", "a:write b:write"),
        ("delete o?.a.m()", "a:call m"),
        ("delete o?.a.m().n", "a:call m"),
    ]);
}

#[test]
fn a_member_that_is_called() {
    assert_reads(&[
        ("o.a.m()", "a:call m"),
        ("o['a'].m()", "a:call m"),
        ("o.a['m']()", "a:call m"),
        ("o.a.m(...[])", "a:call m"),
        ("(o.a).m()", "a:call m"),
        ("(o.a.m)()", "a:call m"),
        ("o.a.b.m()", "a:call b:call m"),
        ("o.a.length.m()", "a:call length:call m"),
        ("o.a.m(o.a.c)", "a:call m a c"),
        ("o.a.m().m()", "a:call m m"),
        ("o.a.m().c.m()", "a:call m c:call m"),
        ("o?.a.m()", "a:call m"),
        ("o.a?.m()", "a:call m"),
        ("o.a.m?.()", "a:call m"),
        ("o.a?.['m']?.()", "a:call m"),
        ("(o?.a.m)()", "a:call m"),
        ("(o?.a).m()", "a:call m"),
        ("o?.a.b.m()", "a:call b:call m"),
        ("o.a?.b.c.m()", "a:call b:call c:call m"),
        ("(o?.a)?.b.m()", "a:call b:call m"),
        ("o?.a.m().c.m()", "a:call m c:call m"),
        ("o?.a.m().c.n", "a:call m c n"),
        ("o.a.m`x`", "a:call m"),
        ("(o.a.m)`x`", "a:call m"),
        ("(o?.a.m)`x`", "a:call m"),
        ("o.a.b.m`x`", "a:call b:call m"),
    ]);
}

#[test]
fn every_other_read() {
    assert_reads(&[
        ("o.a", "a"),
        ("o.a.b", "a b"),
        ("o?.a?.b", "a b"),
        ("o.a.length", "a length"),
        ("const a = o.a; a.n = 1; a.m()", "a m"),
        ("const { a } = o; a.n = 1", "a"),
        ("const { a: { b } } = o; b.n = 1", "a b"),
        ("(a => { a.n = 1 })(o.a)", "a"),
        ("[o.a][0].n = 1", "a"),
        ("({ x: o.a }).x.n = 1", "a"),
        ("(0, o.a).n = 1", "a"),
        ("(o.a || 0).n = 1", "a"),
        ("(1 && o.a).m()", "a m"),
        ("(o.a ?? 0).n++", "a n"),
        ("(true ? o.a : 0).n = 1", "a"),
        ("let a; (a = o.a).n = 1", "a"),
        ("(() => o.a)().n = 1", "a"),
        ("new o.a.K()", "a K"),
        ("new (o.a).K", "a K"),
        ("'b' in o.a", "a"),
        // A name isn't read as a member, and `this` isn't read at all.
        ("with (o) { a.n = 1; a.m() }", "a a m"),
        ("with (o) { a.b.n = 1 }", "a b:write"),
        (
            "(function () { this.n = 1; this.b.n = 1 }).call(o.a)",
            "a b:write",
        ),
        (
            "({ __proto__: o, f() { super.a.n = 1; super['a'].m() } }).f()",
            "a a m",
        ),
        (
            "({ __proto__: o, f() { super.a.b.n = 1 } }).f()",
            "a b:write",
        ),
        (
            "new (class { #o = o; f() { this.#o.n = 1; this.#o.a.n = 1 } })().f()",
            "a:write",
        ),
        // A getter gives its value as any other function does.
        ("({ get x() { return o.a } }).x.n = 1", "a"),
        ("({ get x() { return o.a } }).x.m()", "a m"),
    ]);
    // A private member isn't written through its object.
    let source =
        "(class K { #q; static f() { const o = host({ a: new K() }); o.a.#q = 1; o.a.#q } }).f()";
    assert_eq!(reads(source, "0", &mut new_context()), "a a");
    for change in ["o?.a.#q.m()", "(o?.a.#q).n = 1", "delete o?.a.#q.n"] {
        let source = format!(
            "(class K {{ #q = {{ m() {{}} }}; static f() {{ const o = host({{ a: new K() }}); {change} }} }}).f()"
        );
        assert_eq!(reads(&source, "0", &mut new_context()), "a", "{change}");
    }
}

#[test]
fn a_host_that_hands_out_copies() {
    let context = &mut new_context();
    let points = "[{ x: 1, move(by) { return this.x += by } }]";
    for (source, expected) in [
        ("l[0].x = 9; l[0].x", "9"),
        ("l[0].x += 4; l[0].x", "5"),
        ("[l[0].x] = [7]; l[0].x", "7"),
        ("delete l[0].x; l[0].x", "undefined"),
        ("const p = l[0]; p.x = 9; p.x * 10 + l[0].x", "91"),
        ("l[0].move(5) * 10 + l[0].x", "61"),
        ("l.length", "1"),
        ("l.length.toFixed(1)", "\"1.0\""),
    ] {
        let source = format!("{{ const l = list({points}); {source} }}");
        assert_eq!(run(&source, context), expected, "{source}");
    }
}

#[test]
fn through_other_objects() {
    let context = &mut new_context();
    for (source, expected) in [
        // Without a trap a proxy is read as its target is, and an object without the property as its prototype is.
        ("new Proxy(o, {}).a.n = 1", "a:write"),
        (
            "new Proxy(new Proxy(o, {}), { get: undefined }).a.m()",
            "a:call m",
        ),
        ("Object.create(o).a.n = 1", "a:write"),
        ("Object.create(new Proxy(o, {})).a.m()", "a:call m"),
        (
            "new Proxy({}, { get get() { o.k; return () => ({}) } }).x.n = 1",
            "k",
        ),
    ] {
        for object in ["tree(host)", "tree(row)"] {
            assert_eq!(
                reads(source, object, context),
                expected,
                "{source} with {object}"
            );
        }
    }
    // A script that reads for itself reads the value.
    for (source, expected) in [
        (
            "new Proxy(o, { get: (...all) => Reflect.get(...all) }).a.n = 1",
            "a",
        ),
        ("new Proxy(o, { get: (it, key) => it[key] }).a.m()", "a m"),
    ] {
        assert_eq!(reads(source, "tree(host)", context), expected, "{source}");
    }
    assert_eq!(
        reads("o.a.n = 1; o.a.m(); o.a", "tree(untold)", context),
        "a a m a"
    );
    assert_eq!(
        run(
            "{ const heir = Object.create(tree(host)); heir.a.n = 1; receiver === heir }",
            context
        ),
        "true"
    );
}

#[test]
fn a_proxy_of_a_script_is_read_as_ever() {
    let context = &mut new_context();
    for source in [
        "p.a.n = 1",
        "p.a['n'] = 1",
        "p['a'].n = 1",
        "p.a.n += 1",
        "p.a.n ??= 1",
        "p.a.n++",
        "delete p.a.n",
        "delete p?.a.n",
        "[p.a.n] = [1]",
        "({ x: p.a.n } = { x: 1 })",
        "for (p.a.n of [1]);",
        "p.a.m()",
        "p?.a.m()",
        "p.a?.m()",
        "p.a.m`x`",
        "(p.a).m()",
    ] {
        let source = format!(
            "{{
                const calls = [];
                const p = new Proxy({{ a: {{ n: 1, m() {{}} }} }}, {{
                    get(...all) {{
                        calls.push(all.length === 3 && all[1] === 'a' && all[2] === p);
                        return Reflect.get(...all);
                    }}
                }});
                {source};
                String(calls)
            }}"
        );
        assert_eq!(run(&source, context), "\"true\"", "{source}");
    }
}

#[test]
fn the_read_stays_where_it_was() {
    assert_reads(&[
        ("o.a[say('key')] = say('value')", "a:write key value"),
        ("o.a[say('key')] += say('value')", "a:write key n value"),
        ("o.a.b[say('key')] = o.a.n", "a:write b:write key a n"),
        ("o[say('x'), 'a'].m(say('argument'))", "x a:call m argument"),
        ("[o.a[say('key')]] = [say('value')]", "value a:write key"),
    ]);
}

#[test]
fn an_answer_is_checked_against_the_target() {
    let context = &mut new_context();
    for (source, expected) in [
        ("strange({ a: {} }).a.n = 1", "1"),
        ("strange(Object.freeze({ a: {} })).a", "[object Object]"),
        (
            "strange(Object.freeze({ a: {} })).a.n = 1",
            "TypeError: Proxy trap returned unexpected data descriptor",
        ),
        (
            "strange(Object.defineProperty({}, 'a', { set() {} })).a.n = 1",
            "TypeError: Proxy trap returned unexpected accessor descriptor",
        ),
    ] {
        let source = format!("String({source})");
        assert_eq!(
            run(&source, context).trim_matches('"'),
            expected,
            "{source}"
        );
    }
}

#[test]
fn one_line_that_meets_many_objects() {
    let context = &mut new_context();
    let source = r"
        (() => {
            const write = o => { o.a.n = 2; o.a.length.n = 3; return o.a.m() };
            const plain = () => ({ a: { n: 1, m() { return this.n + this.length.n }, length: {} } });
            const seen = [];
            for (const make of [plain, plain, () => host(plain()), plain, () => row(plain()), () => holder(plain().a),
                () => holder(plain().a), () => holder(plain().a), () => Object.create(host(plain())), plain]) {
                reads = [];
                seen.push(`${write(make())} ${reads}`);
            }
            return seen.join('; ');
        })()
    ";
    let told = "5 a:write,a:write,a:call";
    let plain = "5 ";
    let native = "5 a,a,a";
    let expected = [
        plain, plain, told, plain, told, native, native, native, told, plain,
    ]
    .join("; ");
    assert_eq!(run(source, context), format!("\"{expected}\""));
}

#[test]
fn values_that_are_no_objects() {
    let context = &mut new_context();
    for (source, expected) in [
        ("'abc'.length.toFixed(1)", "\"3.0\""),
        ("'abc'['length'].toFixed(1)", "\"3.0\""),
        ("'abc'[1].at(0)", "\"b\""),
        ("[1, 2].length.toFixed(1)", "\"2.0\""),
        ("((a, b) => {}).length.toFixed(1)", "\"2.0\""),
        ("'abc'.length.n = 1", "1"),
        (
            "(() => { let i = 0; for (const it of ['ab', [1], 'abc']) i += +it.length.toFixed(); return i })()",
            "6",
        ),
    ] {
        assert_eq!(run(source, context), expected, "{source}");
    }
    for source in [
        "'use strict'; 'abc'.length.n = 1",
        "undefined.a.n = 1",
        "({}).a.n = 1",
        "({}).a.b.n = 1",
        "null.a.m()",
        "({}).a.m()",
        "delete ({}).a.n",
        "delete ({}).a[0]",
    ] {
        assert!(run(source, context).starts_with("TypeError"), "{source}");
    }
}

#[test]
fn a_proxy_from_target_and_handler() -> JsResult<()> {
    let context = &mut new_context();
    let handler = JsObject::with_object_proto(context.intrinsics());
    let global = context.global_object();
    for name in [js_string!("first"), js_string!("second")] {
        let target = context.eval(Source::from_bytes("({ a: { n: 1 } })"))?;
        let target = target.as_object().expect("an object").clone();
        let proxy = JsProxy::with_handler(target, handler.clone(), Some(get_for_change), context);
        global.set(name, proxy, true, context)?;
    }
    global.set(js_string!("handler"), handler, true, context)?;
    for (source, expected) in [
        ("first.a.n = 2; second.a.n = 3", "a:write a:write"),
        ("first.a.n", ""),
        ("reads.push(...Reflect.ownKeys(handler))", ""),
        (
            "handler.get = (it, key) => { say(key); return it[key] }; first.a.n; second.a.n = 1",
            "a a:write",
        ),
    ] {
        assert_eq!(reads(source, "0", context), expected, "{source}");
    }
    assert_eq!(run("first.a.n * 10 + second.a.n", context), "21");
    Ok(())
}

#[test]
fn a_revoked_proxy() -> JsResult<()> {
    let context = &mut new_context();
    let target = context.eval(Source::from_bytes("({ a: { n: 1 } })"))?;
    let target = target.as_object().expect("an object").clone();
    let proxy = host_of(target).build_revocable(context)?;
    context.register_global_property(js_string!("p"), (*proxy).clone(), Attribute::all())?;
    assert_eq!(reads("p.a.n = 1", "0", context), "a:write");
    proxy.revoke(context)?;
    for source in ["p.a.n = 1", "p.a.n", "p.a.m()"] {
        assert_eq!(
            run(&format!("reads = []; {source}"), context),
            "TypeError: Proxy object has empty handler and target"
        );
        assert_eq!(run("reads.length", context), "0");
    }
    Ok(())
}
