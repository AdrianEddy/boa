//! `DynamicProperties`: the names of a native object come and go, and its data type is asked for them each time.

use boa_engine::{
    Context, JsArgs, JsData, JsObject, JsResult, JsString, JsValue, Module, NativeFunction, Source,
    js_string,
    native_function::NativeFunctionPointer,
    object::{DynamicObjectTemplate, DynamicProperties, builtins::JsArray},
    property::{Attribute, PropertyKey},
};
use boa_gc::{Finalize, Trace};

/// Values under names, in the order in which they came. Writes down what it is asked.
///
/// The name says what a property is like: `fixed` can't be written or deleted, `const` can't be written, `quiet` isn't enumerable,
/// a `number` converts what it is given, `lazy` calls the function that it holds, `kept` refuses to be deleted, and `never` to be
/// created.
#[derive(Debug, Default, Trace, Finalize, JsData)]
struct Bag {
    entries: Vec<(JsString, JsValue)>,
    /// Called at each search, but not for one of its own.
    on_find: Option<JsObject>,
    #[unsafe_ignore_trace]
    asked: Vec<String>,
}

fn is(key: &PropertyKey, word: &str) -> bool {
    key.to_string().contains(word)
}

fn name(key: &PropertyKey) -> JsString {
    js_string!(key.to_string())
}

impl Bag {
    fn note(object: &JsObject<Self>, what: &str, key: &PropertyKey) {
        let mut object = object.borrow_mut();
        object.data_mut().asked.push(format!("{what} {key}"));
    }

    fn position(object: &JsObject<Self>, key: &PropertyKey) -> Option<usize> {
        let name = name(key);
        let object = object.borrow();
        object.data().entries.iter().position(|(n, _)| *n == name)
    }

    fn convert(key: &PropertyKey, value: JsValue, context: &mut Context) -> JsResult<JsValue> {
        if is(key, "number") {
            Ok(value.to_number(context)?.into())
        } else {
            Ok(value)
        }
    }
}

impl DynamicProperties for Bag {
    type Found = usize;

    fn find(
        object: &JsObject<Self>,
        key: &PropertyKey,
        context: &mut Context,
    ) -> JsResult<Option<usize>> {
        Self::note(object, "find", key);
        let on_find = object.borrow_mut().data_mut().on_find.take();
        if let Some(on_find) = on_find {
            let result = on_find.call(&JsValue::undefined(), &[name(key).into()], context);
            object.borrow_mut().data_mut().on_find = Some(on_find);
            result?;
        }
        Ok(Self::position(object, key))
    }

    fn get(
        object: &JsObject<Self>,
        key: &PropertyKey,
        found: usize,
        context: &mut Context,
    ) -> JsResult<JsValue> {
        Self::note(object, "get", key);
        let value = object.borrow().data().entries[found].1.clone();
        match value.as_object() {
            Some(function) if is(key, "lazy") => {
                function.call(&object.clone().upcast().into(), &[], context)
            }
            _ => Ok(value),
        }
    }

    fn set(
        object: &JsObject<Self>,
        key: &PropertyKey,
        _: usize,
        value: JsValue,
        context: &mut Context,
    ) -> JsResult<bool> {
        Self::note(object, "set", key);
        let value = Self::convert(key, value, context)?;
        if let Some(found) = Self::position(object, key) {
            object.borrow_mut().data_mut().entries[found].1 = value;
        }
        Ok(true)
    }

    fn add(
        object: &JsObject<Self>,
        key: &PropertyKey,
        value: JsValue,
        context: &mut Context,
    ) -> JsResult<bool> {
        Self::note(object, "add", key);
        if is(key, "never") {
            return Ok(false);
        }
        let value = Self::convert(key, value, context)?;
        let found = Self::position(object, key);
        let mut object = object.borrow_mut();
        let entries = &mut object.data_mut().entries;
        match found {
            Some(found) => entries[found].1 = value,
            None => entries.push((name(key), value)),
        }
        Ok(true)
    }

    fn delete(
        object: &JsObject<Self>,
        key: &PropertyKey,
        found: usize,
        _: &mut Context,
    ) -> JsResult<bool> {
        Self::note(object, "delete", key);
        if is(key, "kept") {
            return Ok(false);
        }
        object.borrow_mut().data_mut().entries.remove(found);
        Ok(true)
    }

    fn names(object: &JsObject<Self>, _: &mut Context) -> JsResult<Vec<JsString>> {
        let mut object = object.borrow_mut();
        let bag = object.data_mut();
        bag.asked.push("names".into());
        Ok(bag.entries.iter().map(|(name, _)| name.clone()).collect())
    }

    fn attributes(_: &JsObject<Self>, key: &PropertyKey, _: &usize) -> Attribute {
        let mut attributes = Attribute::all();
        attributes.set(Attribute::WRITABLE, !is(key, "fixed") && !is(key, "const"));
        attributes.set(Attribute::CONFIGURABLE, !is(key, "fixed"));
        attributes.set(Attribute::ENUMERABLE, !is(key, "quiet"));
        attributes
    }
}

/// `bag(prototype, values, on_find)`
fn bag(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let mut bag = filled(args.get_or_undefined(1), context)?;
    bag.on_find = args.get_or_undefined(2).as_object();
    let bags = DynamicObjectTemplate::new(args.get_or_undefined(0).as_object());
    Ok(bags.create(bag).into())
}

/// `twins(prototype, values, others)`: two bags of one template, so that they have the same shape.
fn twins(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let bags = DynamicObjectTemplate::new(args.get_or_undefined(0).as_object());
    let first = bags.create(filled(args.get_or_undefined(1), context)?);
    let second = bags.create(filled(args.get_or_undefined(2), context)?);
    Ok(JsArray::from_iter([first.into(), second.into()], context).into())
}

/// `scope(values)`, whose prototype stays `null`.
fn scope(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let scopes = DynamicObjectTemplate::with_immutable_prototype(None);
    let bag = filled(args.get_or_undefined(0), context)?;
    // `Bag` is no `Clone`, and its template is.
    Ok(scopes.clone().create(bag).into())
}

fn filled(values: &JsValue, context: &mut Context) -> JsResult<Bag> {
    let mut bag = Bag::default();
    let Some(values) = values.as_object() else {
        return Ok(bag);
    };
    for key in values.own_property_keys(context)? {
        let value = values.get(key.clone(), context)?;
        bag.entries.push((name(&key), value));
    }
    Ok(bag)
}

/// `asked(bag)`: what the bag has been asked since the last time.
#[expect(clippy::unnecessary_wraps, reason = "a native function has this type")]
fn asked(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let object = args.get_or_undefined(0).as_object().expect("an object");
    let mut bag = object.downcast_mut::<Bag>().expect("a bag");
    let asked = std::mem::take(&mut bag.asked).join(", ");
    Ok(js_string!(asked).into())
}

/// One property `x`, which takes the attributes that it is given. `on_get` is called for its value and at its deletion.
#[derive(Debug, Trace, Finalize, JsData)]
struct Loose {
    value: JsValue,
    #[unsafe_ignore_trace]
    attributes: Attribute,
    on_get: Option<JsObject>,
}

impl DynamicProperties for Loose {
    type Found = ();

    fn find(_: &JsObject<Self>, key: &PropertyKey, _: &mut Context) -> JsResult<Option<()>> {
        Ok((key.to_string() == "x").then_some(()))
    }

    fn get(
        object: &JsObject<Self>,
        _: &PropertyKey,
        (): (),
        context: &mut Context,
    ) -> JsResult<JsValue> {
        let on_get = object.borrow_mut().data_mut().on_get.take();
        if let Some(on_get) = on_get {
            on_get.call(&JsValue::undefined(), &[], context)?;
        }
        Ok(object.borrow().data().value.clone())
    }

    fn set(
        object: &JsObject<Self>,
        _: &PropertyKey,
        (): (),
        value: JsValue,
        _: &mut Context,
    ) -> JsResult<bool> {
        object.borrow_mut().data_mut().value = value;
        Ok(true)
    }

    fn add(_: &JsObject<Self>, _: &PropertyKey, _: JsValue, _: &mut Context) -> JsResult<bool> {
        Ok(false)
    }

    fn delete(
        object: &JsObject<Self>,
        key: &PropertyKey,
        (): (),
        context: &mut Context,
    ) -> JsResult<bool> {
        // The property stays, and says that it went.
        Self::get(object, key, (), context)?;
        Ok(true)
    }

    fn names(_: &JsObject<Self>, _: &mut Context) -> JsResult<Vec<JsString>> {
        Ok(vec![js_string!("x")])
    }

    fn attributes(object: &JsObject<Self>, _: &PropertyKey, (): &()) -> Attribute {
        object.borrow().data().attributes
    }

    fn define(
        object: &JsObject<Self>,
        _: &PropertyKey,
        (): (),
        value: Option<JsValue>,
        attributes: Attribute,
        _: &mut Context,
    ) -> JsResult<bool> {
        let mut object = object.borrow_mut();
        let loose = object.data_mut();
        let has_new_value = value.as_ref().is_some_and(|value| {
            loose.attributes.contains(Attribute::WRITABLE) || *value != loose.value
        });
        assert!(
            has_new_value || attributes != loose.attributes,
            "a definition that changes nothing stays with the engine"
        );
        loose.attributes = attributes;
        if let Some(value) = value {
            loose.value = value;
        }
        Ok(true)
    }
}

/// `loose(on_get)`
#[expect(clippy::unnecessary_wraps, reason = "a native function has this type")]
fn loose(_: &JsValue, args: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let object = DynamicObjectTemplate::new(None).create(Loose {
        value: 1.into(),
        attributes: Attribute::all(),
        on_get: args.get_or_undefined(0).as_object(),
    });
    Ok(object.into())
}

const HELPERS: &str = r"
    function thrown(f) { try { return f() } catch (error) { return error.name } }
    function steps(object, f) { asked(object); thrown(f); return asked(object) }
";

fn new_context() -> Context {
    let mut context = Context::default();
    let functions: [(&str, usize, NativeFunctionPointer); 5] = [
        ("bag", 3, bag),
        ("twins", 3, twins),
        ("scope", 1, scope),
        ("asked", 1, asked),
        ("loose", 1, loose),
    ];
    for (name, length, function) in functions {
        context
            .register_global_callable(name.into(), length, NativeFunction::from_fn_ptr(function))
            .expect("a new global name");
    }
    context
        .eval(Source::from_bytes(HELPERS))
        .expect("the helpers");
    context
}

/// Runs each source as the body of a function in sloppy code and compares its result as JSON.
fn check(cases: &[(&str, &str)]) {
    // One context for all, whose built-in objects no case changes: to make one takes minutes under Miri.
    let context = &mut new_context();
    for (source, expected) in cases {
        let source = format!("JSON.stringify([(() => {{ {source} }})()])");
        let value = context.eval(Source::from_bytes(&source));
        let value = value.unwrap_or_else(|error| panic!("{source}: {error}"));
        let text = value.as_string().expect("a text").to_std_string_escaped();
        assert_eq!(text, format!("[{expected}]"), "{source}");
    }
}

#[test]
fn a_question_is_one_search() {
    let of = |source: &str| {
        format!(
            "const o = bag(Object.prototype, {{ n: 1, fixed: 1 }}); return steps(o, () => {source})"
        )
    };
    let cases = [
        ("o.n", "find n, get n"),
        ("o['n']", "find n, get n"),
        ("o.m", "find m"),
        ("o[0]", "find 0"),
        ("o[0] = 2", "find 0, find 0, find 0, add 0"),
        (
            "(o[0] = 2, asked(o), o[0], o[0] = 3, delete o[0])",
            "find 0, get 0, find 0, set 0, find 0, delete 0, find 0",
        ),
        ("o.m()", "find m"),
        ("'n' in o", "find n"),
        ("'m' in o", "find m"),
        ("o.n = 2", "find n, set n"),
        ("o.n++", "find n, get n, find n, set n"),
        ("o.fixed = 2", "find fixed"),
        ("delete o.n", "find n, delete n, find n"),
        ("delete o.m", "find m"),
        ("delete o.fixed", "find fixed"),
        // [[Set]] asks, then the receiver's [[GetOwnProperty]] and its [[DefineOwnProperty]].
        ("o.m = 2", "find m, find m, find m, add m"),
        ("Reflect.getOwnPropertyDescriptor(o, 'n')", "find n, get n"),
        ("Reflect.getOwnPropertyDescriptor(o, 'm')", "find m"),
        ("Reflect.defineProperty(o, 'n', {})", "find n"),
        (
            "Reflect.defineProperty(o, 'n', { value: 2 })",
            "find n, set n, find n",
        ),
        ("Reflect.defineProperty(o, 'n', { get() {} })", "find n"),
        ("Reflect.defineProperty(o, 'm', { value: 2 })", "find m"),
        ("Reflect.ownKeys(o)", "names"),
        (
            "Object.keys(o)",
            "names, find n, get n, find fixed, get fixed",
        ),
        ("Object.create(o).n", "find n, get n"),
        ("Object.create(o).m", "find m"),
        ("Object.create(o).toString()", "find toString"),
        ("Object.create(o).n = 2", "find n, set n"),
        ("Object.create(o).m = 2", "find m"),
        ("Object.create(o).fixed = 2", "find fixed"),
        // The object answers for symbols like any other.
        (
            "(o[Symbol.iterator], o[Symbol.iterator] = 1, Symbol.iterator in o, delete o[Symbol.iterator])",
            "",
        ),
    ];
    let cases = cases.map(|(source, expected)| (of(source), format!("{expected:?}")));
    check(
        &cases
            .each_ref()
            .map(|(source, expected)| (&**source, &**expected)),
    );
}

#[test]
fn a_with_reads_a_name_by_one_search_and_writes_it_by_two() {
    let of = |source: &str| {
        format!(
            "const o = bag(null, {{ n: 1, fixed: 1 }}); let outer, converted = 0;
            const value = {{ valueOf() {{ converted++; return 1 }} }};
            const asked = steps(o, () => {{ with (o) {source} }});
            return converted ? 'converted' : asked"
        )
    };
    let cases = [
        ("n", "find n, get n"),
        ("(() => { 'use strict'; n })()", "find n, get n"),
        ("typeof n", "find n, get n"),
        ("typeof m", "find m"),
        ("outer", "find outer"),
        ("n = 2", "find n, find n, set n"),
        ("(() => { 'use strict'; n = 2 })()", "find n, find n, set n"),
        ("n += 1", "find n, get n, find n, set n"),
        ("n++", "find n, get n, find n, set n"),
        ("n ??= 2", "find n, get n"),
        ("n &&= 2", "find n, get n, find n, set n"),
        ("[n] = [2]", "find n, find n, set n"),
        ("outer = 2", "find outer"),
        ("delete n", "find n, find n, delete n, find n"),
        // A value that nobody takes isn't converted.
        ("fixed = value", "find fixed, find value, find fixed"),
        (
            "(() => { 'use strict'; fixed = value })()",
            "find fixed, find value, find fixed",
        ),
    ];
    let cases = cases.map(|(source, expected)| (of(source), format!("{expected:?}")));
    check(
        &cases
            .each_ref()
            .map(|(source, expected)| (&**source, &**expected)),
    );
    // An object that can't answer at once isn't asked in vain before the long way.
    check(&[
        (
            "const o = bag({}, { n: 1 }); return steps(o, () => { with (o) typeof m })",
            r#""find m""#,
        ),
        (
            "const o = bag(null, { n: 1 }); o[Symbol.iterator] = 0; return steps(o, () => { with (o) typeof m })",
            r#""find m""#,
        ),
    ]);
    // A write goes to the object's own name, whatever is behind the object or stored in it.
    check(&[
        (
            "const o = bag({ n: 0 }, { n: 1 }); return steps(o, () => { with (o) n = 2 })",
            r#""find n, find n, set n""#,
        ),
        (
            "const o = bag(null, { n: 1 }); o[Symbol.iterator] = 0; return steps(o, () => { with (o) n = 2 })",
            r#""find n, find n, set n""#,
        ),
    ]);
}

/// An ordinary object, a proxy that passes everything on, and native objects without and with a prototype.
const FOUR: &str = "const four = values => [{ ...values }, new Proxy({ ...values }, {}), bag(null, values), bag(Object.prototype, values)];";

#[test]
fn a_write_in_a_with_whose_name_goes_meanwhile() {
    let cases = [
        // Sloppy code writes the name again, strict code gets an error.
        (
            "return four({ n: 0 }).map(o => { with (o) n = (delete o.n, 1); return o.n })",
            "[1,1,1,1]",
        ),
        (
            "return four({ n: 0 }).map(o => { with (o) return [thrown(() => { 'use strict'; n = (delete o.n, 1) }), 'n' in o] })",
            r#"[["ReferenceError",false],["ReferenceError",false],["ReferenceError",false],["ReferenceError",false]]"#,
        ),
        // It goes to that object, though there is another one of the name behind it.
        (
            "return four({ n: 0 }).map(o => { var n = 'outer'; with (o) n = (delete o.n, 1); return [o.n, n] })",
            r#"[[1,"outer"],[1,"outer"],[1,"outer"],[1,"outer"]]"#,
        ),
        (
            "return four({ n: 0 }).map(o => { var n = 'outer'; with (o) return [thrown(() => { 'use strict'; n = (delete o.n, 1) }), 'n' in o, n] })",
            r#"[["ReferenceError",false,"outer"],["ReferenceError",false,"outer"],["ReferenceError",false,"outer"],["ReferenceError",false,"outer"]]"#,
        ),
        // It is still there in the prototype.
        (
            "return [Object.create({ n: 5 }, { n: { value: 0, configurable: true } }), bag({ n: 5 }, { n: 0 })].map(o => {
                with (o) (() => { 'use strict'; n = (delete o.n, 1) })();
                return [o.n, Object.hasOwn(o, 'n')];
            })",
            "[[1,true],[1,true]]",
        ),
        // The value is worked out before the name is looked for.
        (
            "return four({ n: 0 }).map(o => { var n = 'outer'; const g = () => { delete o.n; return [1] }; with (o) [n] = g(); return [n, 'n' in o] })",
            "[[1,false],[1,false],[1,false],[1,false]]",
        ),
        (
            "return four({ n: 0 }).map(o => { var n = 'outer'; const g = () => { delete o.n; return [1] }; with (o) for (n of g()); return [n, 'n' in o] })",
            "[[1,false],[1,false],[1,false],[1,false]]",
        ),
        // The outer assignment keeps its name, whether the inner one is left out or not.
        (
            "return four({ n: undefined, y: 0 }).map(o => { with (o) y = (n ??= 1); return [o.n, o.y] })",
            "[[1,1],[1,1],[1,1],[1,1]]",
        ),
        (
            "return four({ n: 2, y: 0 }).map(o => { with (o) y = (n ??= 1); return [o.n, o.y] })",
            "[[2,2],[2,2],[2,2],[2,2]]",
        ),
        (
            "return four({ n: 2, y: 0 }).map(o => { with (o) y = (n ||= 1); return [o.n, o.y] })",
            "[[2,2],[2,2],[2,2],[2,2]]",
        ),
        (
            "return four({ n: 0, y: 3 }).map(o => { with (o) y = (n &&= 1); return [o.n, o.y] })",
            "[[0,0],[0,0],[0,0],[0,0]]",
        ),
    ];
    let cases = cases.map(|(source, expected)| (format!("{FOUR} {source}"), expected));
    check(
        &cases
            .each_ref()
            .map(|(source, expected)| (&**source, *expected)),
    );
}

#[test]
fn a_write_in_a_with_that_is_refused() {
    check(&[
        (
            "const o = bag(null, { fixed: 0 }); with (o) { fixed = 1; return [fixed, thrown(() => { 'use strict'; fixed = 1 }), fixed] }",
            r#"[0,"TypeError",0]"#,
        ),
        // The property goes while its new value is converted: there is nothing to write, and nothing is wrong.
        (
            "const o = bag(null, { number: 0 }), value = { valueOf() { delete o.number; return 1 } };
            with (o) return [thrown(() => { 'use strict'; number = value; return 'written' }), 'number' in o]",
            r#"["written",false]"#,
        ),
        // A new name that the type refuses.
        (
            "const o = bag(null, { never: 0 }); with (o) never = (delete o.never, 1); return 'never' in o",
            "false",
        ),
    ]);
}

#[test]
fn a_with_reads_what_the_object_answers() {
    check(&[
        // An error of the search comes through, wherever the name stands.
        (
            "const o = bag(null, { n: 1 }, name => { if (name === 'n') throw new RangeError() });
            with (o) return [thrown(() => n), thrown(() => typeof n), thrown(() => { n = 1 }), thrown(() => delete n), thrown(() => n())]",
            r#"["RangeError","RangeError","RangeError","RangeError","RangeError"]"#,
        ),
        (
            "with (bag(null, { lazy() { throw new RangeError() } })) return [thrown(() => lazy), thrown(() => typeof lazy)]",
            r#"["RangeError","RangeError"]"#,
        ),
        // A name without a value is there all the same.
        (
            "with (bag(null, { Math: undefined })) return [typeof Math, thrown(() => Math()), typeof Date]",
            r#"["undefined","TypeError","function"]"#,
        ),
        // `@@unscopables`, inherited, stored, and stored by the search itself.
        (
            "var n = 'outer'; const block = { [Symbol.unscopables]: { n: true } };
            const stored = bag(null, { n: 1, m: 2 }); stored[Symbol.unscopables] = { n: true };
            const late = bag(null, { n: 1, m: 2 }, () => { late[Symbol.unscopables] = { n: true } });
            return [bag(block, { n: 1, m: 2 }), stored, late].map(o => { with (o) return [n, m, typeof n] })",
            r#"[["outer",2,"string"],["outer",2,"string"],["outer",2,"string"]]"#,
        ),
        (
            "var n = 'outer'; const o = bag(null, { n: 1 }); o[Symbol.unscopables] = { n: true };
            with (o) { n = 'written'; n += '!' } return [n, o.n]",
            r#"["written!",1]"#,
        ),
        // What isn't the object's own may be its prototype's, also of one that the search has set.
        (
            "const o = bag(Object.prototype, {}); with (o) return [toString(), valueOf() === o]",
            r#"["[object Object]",true]"#,
        ),
        (
            "var n = 'outer'; const o = bag(null, {}, () => { Object.setPrototypeOf(o, { n: 'inherited' }) });
            with (o) return [n, typeof n]",
            r#"["inherited","string"]"#,
        ),
        // The place that a read has found is the one that is written, and the object is the `this` of a call.
        (
            "var n = 'outer'; const o = bag(null, { n: 1, f() { return this === o } });
            with (o) { n += 1; n++; return [o.n, f()].concat(((n) => n)('inner')) }",
            r#"[3,true,"inner"]"#,
        ),
        // Nothing is remembered: a name that comes later is found then.
        (
            "var late = 'outer'; const o = bag(null, {}); let read, type; with (o) { read = () => late; type = () => typeof absent }
            return [read(), type(), (o.late = 1, o.absent = 1, read()), type(), (delete o.late, delete o.absent, read()), type()]",
            r#"["outer","undefined",1,"number","outer","undefined"]"#,
        ),
        (
            "with (bag(null, { a: 'outer', b: 'outer' })) with (bag(null, { b: 'inner' })) return [a, b]",
            r#"["outer","inner"]"#,
        ),
        (
            "with (new Proxy(bag(null, { n: 1 }), {})) { n++; return [n, typeof m] }",
            r#"[2,"undefined"]"#,
        ),
        (
            "const o = scope({ n: 1 }); with (o) { n++; return [n, typeof toString] }",
            r#"[2,"function"]"#,
        ),
    ]);
}

#[test]
fn an_heir_reads_and_writes_the_object() {
    check(&[
        (
            "const o = bag(null, { n: 1 }), heir = Object.create(o); heir.n = 5; heir.m = 6;
            return [o.n, heir.n, Object.hasOwn(heir, 'n'), o.m, heir.m, Object.hasOwn(heir, 'm')]",
            "[5,5,false,null,6,true]",
        ),
        (
            "const o = bag(null, { fixed: 1 }), heir = Object.create(o); heir.fixed = 2;
            return [heir.fixed, Reflect.set(heir, 'fixed', 2), thrown(() => { 'use strict'; heir.fixed = 2 })]",
            r#"[1,false,"TypeError"]"#,
        ),
        // `super` starts at the object and keeps the receiver.
        (
            "const o = bag({ get me() { return this } }, { n: 1 });
            const heir = { __proto__: o, read() { return super.n }, write(value) { super.n = value; super.m = value }, me() { return super.me } };
            heir.write(4); return [o.n, heir.read(), Object.keys(heir), 'm' in o, heir.me() === heir, o.me === o]",
            r#"[4,4,["read","write","me","m"],false,true,true]"#,
        ),
        // A write that another object passes on reaches the type's `add` or `set`.
        (
            "const o = bag(null, { n: 1 }); return [Reflect.set({}, 'm', 2, o), Reflect.set({}, 'n', 3, o), o.m, o.n, Reflect.set({}, 'never', 1, o)]",
            "[true,true,2,3,false]",
        ),
        // An accessor behind the object gets the receiver, and no name is created.
        (
            "const o = bag({ set n(value) { this.seen = value } }, {}); o.n = 1; return [Object.keys(o), o.seen]",
            r#"[["seen"],1]"#,
        ),
        (
            "const o = bag(Object.freeze({ n: 0 }), {}); o.n = 1; return [o.n, Object.keys(o)]",
            "[0,[]]",
        ),
        (
            "const names = []; for (const name in Object.create(bag({ last: 1 }, { n: 1, quiet: 2 }))) names.push(name); return names",
            r#"["n","last"]"#,
        ),
    ]);
}

#[test]
fn a_prototype_can_be_replaced_but_not_by_a_ring() {
    check(&[
        (
            "const o = bag(Object.prototype, {}), p = { n: 1 }; o.__proto__ = p;
            return [Object.getPrototypeOf(o) === p, o.n, Reflect.ownKeys(o)]",
            "[true,1,[]]",
        ),
        (
            "const p = {}, o = bag(p, {}), q = bag(o, {});
            return [thrown(() => Object.setPrototypeOf(p, o)), Reflect.setPrototypeOf(p, q), Reflect.setPrototypeOf(o, o), Object.getPrototypeOf(p) === Object.prototype]",
            r#"["TypeError",false,false,true]"#,
        ),
        // The prototype of a scope stays, and so `__proto__` is a name like others in it.
        (
            "const o = scope({}); return [Reflect.setPrototypeOf(o, {}), Reflect.setPrototypeOf(o, null), Object.getPrototypeOf(o), (o.__proto__ = 1, Reflect.ownKeys(o))]",
            r#"[false,true,null,["__proto__"]]"#,
        ),
    ]);
}

#[test]
fn an_inline_cache_remembers_nothing_of_the_object() {
    check(&[
        // One place reads two objects of the same shape, one of which has the name.
        (
            "const read = o => o.toString, [a, b] = twins(Object.prototype, {}, { toString: 1 });
            return [read(a) === read(a), read(b), read(a) === Object.prototype.toString, read(b)]",
            "[true,1,true,1]",
        ),
        // One place writes them, and only one of them has a setter behind it.
        (
            "let calls = 0; const write = (o, value) => { o.n = value }, [a, b] = twins({ set n(value) { calls++ } }, {}, { n: 0 }), seen = [];
            for (const o of [a, b, a, b]) { write(o, 1); seen.push([calls, Object.hasOwn(o, 'n')]) } return seen",
            "[[1,false],[1,true],[2,false],[2,true]]",
        ),
        // The object is somebody's prototype and gets the name later.
        (
            "const read = o => o.n, o = bag({ n: 'behind' }, {}), heir = Object.create(o), seen = [];
            for (let i = 0; i < 6; i++) { if (i === 2) o.n = 1; if (i === 4) delete o.n; seen.push(read(heir)) }
            return seen",
            r#"["behind","behind",1,1,"behind","behind"]"#,
        ),
        (
            "const read = o => o.n, o = bag(null, {}), heir = Object.create(o), seen = [];
            for (let i = 0; i < 6; i++) { if (i === 2) o.n = 1; if (i === 4) delete o.n; seen.push(read(heir)) }
            return seen",
            "[null,null,1,1,null,null]",
        ),
        // The same for a write that finds a setter behind the object at first.
        (
            "let calls = 0; const write = (o, value) => { o.n = value };
            const o = bag({ set n(value) { calls++ } }, {}), heir = Object.create(o), seen = [];
            for (let i = 0; i < 6; i++) { if (i === 2) Reflect.defineProperty(o, 'n', { value: 0, writable: true, enumerable: true, configurable: true }); if (i === 4) delete o.n; write(heir, i); seen.push([calls, Object.hasOwn(o, 'n') && o.n]) }
            return seen",
            "[[1,false],[2,false],[2,2],[2,3],[3,false],[4,false]]",
        ),
        // `super` finds that setter for another receiver of the object's shape.
        (
            "let calls = 0; const [a, b] = twins({ set n(value) { calls++ } }, {}, { n: 0 });
            const home = { __proto__: null, write(value) { super.n = value } }, seen = [];
            for (const o of [a, b, a, b]) { Object.setPrototypeOf(home, o); home.write.call(o, 1); seen.push([calls, Object.hasOwn(o, 'n')]) }
            return seen",
            "[[1,false],[1,true],[2,false],[2,true]]",
        ),
        // A proxy, and an object behind the object, leave nothing either.
        (
            "const read = o => o.n, o = bag(null, { n: 1 }), proxy = new Proxy(o, {}), plain = Object.create(null);
            return [read(proxy), read(plain), read(o), read(plain), read(bag(null, {}))]",
            "[1,null,1,null,null]",
        ),
    ]);
}

#[test]
fn a_property_is_an_own_data_property() {
    check(&[
        (
            "return Object.getOwnPropertyDescriptors(bag(null, { n: 1, fixed: 2, const: 3, quiet: undefined }))",
            r#"{"n":{"value":1,"writable":true,"enumerable":true,"configurable":true},"fixed":{"value":2,"writable":false,"enumerable":true,"configurable":false},"const":{"value":3,"writable":false,"enumerable":true,"configurable":true},"quiet":{"writable":true,"enumerable":false,"configurable":true}}"#,
        ),
        (
            "const o = bag(Object.prototype, { n: 1, quiet: 2 }); return [JSON.stringify(o), { ...o }, Object.assign({}, o), Object.entries(o), o.hasOwnProperty('quiet'), o.propertyIsEnumerable('quiet')]",
            r#"["{\"n\":1}",{"n":1},{"n":1},[["n",1]],true,false]"#,
        ),
        (
            "const o = bag(null, {}); return [Object.assign(o, { a: 1, b: 2 }) === o, o, 'a' in o, delete o.a, 'a' in o, o.a, Object.keys(o)]",
            r#"[true,{"b":2},true,true,false,null,["b"]]"#,
        ),
        (
            "const o = bag(null, { fixed: 1, kept: 2 }); return [delete o.fixed, delete o.kept, thrown(() => { 'use strict'; delete o.fixed }), thrown(() => { 'use strict'; delete o.kept }), Object.keys(o)]",
            r#"[false,false,"TypeError","TypeError",["fixed","kept"]]"#,
        ),
        (
            "const o = bag(null, {}); o.never = 1; return ['never' in o, thrown(() => { 'use strict'; o.never = 1 }), Reflect.set(o, 'never', 1)]",
            r#"[false,"TypeError",false]"#,
        ),
        // The conversion of a value can create the property or take it away.
        (
            "const o = bag(null, { number: 0 }); o.number = { valueOf() { delete o.number; return 1 } }; const gone = 'number' in o;
            o.number = { valueOf() { o.number = 5; return 7 } }; return [gone, o.number, Object.keys(o)]",
            r#"[false,7,["number"]]"#,
        ),
    ]);
}

#[test]
fn a_definition_goes_to_the_type() {
    check(&[
        // A field that is left out of a new property's descriptor means `false`.
        (
            "const o = bag(null, {}), all = { writable: true, enumerable: true, configurable: true };
            return [{}, { value: 1 }, { value: 1, writable: true }, { ...all, writable: false }, { get() {} }, { get() {}, enumerable: true, configurable: true }].map(d => Reflect.defineProperty(o, 'n', d))
                .concat('n' in o, Reflect.defineProperty(o, 'n', all), 'n' in o, typeof o.n, Reflect.defineProperty(o, 'm', { ...all, value: 1 }), o.m)",
            r#"[false,false,false,false,false,false,false,true,true,"undefined",true,1]"#,
        ),
        (
            "const o = bag(null, {}); return [thrown(() => Object.defineProperty(o, 'n', { value: 1 })), Reflect.defineProperty(o, 'never', { value: 1, writable: true, enumerable: true, configurable: true })]",
            r#"["TypeError",false]"#,
        ),
        // The default takes a value and no other attributes.
        (
            "const o = bag(null, { n: 1 });
            return [{}, { enumerable: true }, { value: 2 }, { value: 3, writable: true }, { value: 4, writable: false }, { enumerable: false }, { configurable: false }, { get() {} }, { set: undefined }].map(d => [Reflect.defineProperty(o, 'n', d), o.n])",
            "[[true,1],[true,1],[true,2],[true,3],[false,3],[false,3],[false,3],[false,3],[false,3]]",
        ),
        (
            "const o = bag(null, { const: 1 });
            return [{}, { value: 1 }, { value: 2 }, { value: 1, enumerable: false }, { writable: true }].map(d => [Reflect.defineProperty(o, 'const', d), o.const])",
            "[[true,1],[true,1],[false,1],[false,1],[false,1]]",
        ),
        (
            "const o = bag(null, { fixed: NaN, fixedZero: 0 });
            return [Reflect.defineProperty(o, 'fixed', { value: NaN }), Reflect.defineProperty(o, 'fixed', { value: 1 }), Reflect.defineProperty(o, 'fixedZero', { value: -0 }), Reflect.defineProperty(o, 'fixed', { configurable: true })]",
            "[true,false,false,false]",
        ),
        // A type that takes everything gets only what the present attributes allow, and what is left out stays.
        (
            "const o = loose(), d = () => Object.values(Object.getOwnPropertyDescriptor(o, 'x'));
            return [{ enumerable: false }, { enumerable: false }, { value: 2 }, { writable: false }, { writable: false }, { value: 2 }, { value: 3 }, { configurable: false }, { value: 3 }, { value: 4 }, { writable: true }, { enumerable: true }, { configurable: true }, { get() {} }].map(x => [Reflect.defineProperty(o, 'x', x), ...d()])",
            "[[true,1,true,false,true],[true,1,true,false,true],[true,2,true,false,true],[true,2,false,false,true],[true,2,false,false,true],[true,2,false,false,true],[true,3,false,false,true],[true,3,false,false,false],[true,3,false,false,false],[false,3,false,false,false],[false,3,false,false,false],[false,3,false,false,false],[false,3,false,false,false],[false,3,false,false,false]]",
        ),
    ]);
}

#[test]
fn a_definition_whose_reading_changes_the_property() {
    check(&[
        // The reading takes the property away: there is nothing left to define.
        (
            "const o = bag(null, { lazy_const() { delete o.lazy_const; return 1 } }); return [Reflect.defineProperty(o, 'lazy_const', { value: 2 }), 'lazy_const' in o]",
            "[false,false]",
        ),
        // So it is where the reading returns what is asked for.
        (
            "const o = bag(null, { lazy_const() { delete o.lazy_const; return 1 } }); return [Reflect.defineProperty(o, 'lazy_const', { value: 1 }), 'lazy_const' in o]",
            "[false,false]",
        ),
        // It fixes the property, whose value can't be changed then.
        (
            "return [1, 2].map(value => {
                const o = loose(() => { Reflect.defineProperty(o, 'x', { configurable: false }) });
                Reflect.defineProperty(o, 'x', { writable: false }); return [Reflect.defineProperty(o, 'x', { value }), o.x];
            })",
            "[[true,1],[false,1]]",
        ),
        // It gives the property another value and fixes it, and answers with that value.
        (
            "return [1, 2].map(value => {
                const o = loose(() => { Reflect.defineProperty(o, 'x', { value: 2, configurable: false }) });
                Reflect.defineProperty(o, 'x', { writable: false }); return [Reflect.defineProperty(o, 'x', { value }), o.x];
            })",
            "[[false,2],[true,2]]",
        ),
        // The conversion of the value takes the property away, or leaves it.
        (
            "return ['delete o.number', ''].map(code => {
                const o = bag(null, { number: 0 }); return [Reflect.defineProperty(o, 'number', { value: { valueOf: () => (code && delete o.number, 1) } }), 'number' in o];
            })",
            "[[false,false],[true,true]]",
        ),
        // The reading makes the property writable, which a definition without that field leaves as it is.
        (
            "const o = loose(() => { Reflect.defineProperty(o, 'x', { writable: true }) });
            Reflect.defineProperty(o, 'x', { writable: false }); return [Reflect.defineProperty(o, 'x', { value: 2 }), Object.getOwnPropertyDescriptor(o, 'x')]",
            r#"[true,{"value":2,"writable":true,"enumerable":true,"configurable":true}]"#,
        ),
    ]);
}

#[test]
fn a_deletion_that_leaves_the_property() {
    check(&[
        (
            "const o = loose(); return [Reflect.deleteProperty(o, 'x'), 'x' in o]",
            "[true,true]",
        ),
        // A script that the deletion runs fixes the property, which `true` would hide.
        (
            "const o = loose(() => { Reflect.defineProperty(o, 'x', { configurable: false }) });
            return [Reflect.deleteProperty(o, 'x'), 'x' in o, thrown(() => { 'use strict'; delete o.x })]",
            r#"[false,true,"TypeError"]"#,
        ),
    ]);
}

#[test]
fn array_indices_are_listed_first_and_symbols_last() {
    check(&[
        (
            "return [{}, bag(null, {})].map(o => {
                for (const name of ['b', Symbol.iterator, '10', 'a', '4294967295', '01', '9', '4294967294', '-1', '0']) o[name] = 1;
                return Reflect.ownKeys(o).map(String);
            })",
            r#"[["0","9","10","4294967294","b","a","4294967295","01","-1","Symbol(Symbol.iterator)"],["0","9","10","4294967294","b","a","4294967295","01","-1","Symbol(Symbol.iterator)"]]"#,
        ),
        // Reading a property takes away the one behind it.
        (
            "const make = () => { const o = bag(null, { lazy() { delete o.n; return 1 }, n: 2, m: 3 }); return o };
            return [Object.keys(make()), Object.entries(make()), { ...make() }, Object.assign({}, make()), JSON.stringify(make())]",
            r#"[["lazy","m"],[["lazy",1],["m",3]],{"lazy":1,"m":3},{"lazy":1,"m":3},"{\"lazy\":1,\"m\":3}"]"#,
        ),
        (
            "const o = bag(null, { a: 1, b: 2, c: 3 }), names = []; for (const name in o) { delete o.b; names.push(name) } return names",
            r#"["a","c"]"#,
        ),
    ]);
}

#[test]
fn symbols_are_ordinary_properties() {
    check(&[(
        "const o = bag(null, { n: 1 }), s = Symbol();
        o[s] = 1; Object.defineProperty(o, s, { writable: false }); o[s] = 2;
        const heir = Object.create(o), before = [o[s], heir[s], s in o, Object.getOwnPropertySymbols(o).length];
        const gone = [delete o[s], s in o]; with (o) return [before, gone, n]",
        "[[1,1,true,1],[true,false],1]",
    )]);
}

#[test]
fn an_object_whose_names_can_change_stays_extensible() {
    check(&[(
        "const o = bag(null, { fixed: 1 });
        return [thrown(() => Object.preventExtensions(o)), thrown(() => Object.seal(o)), thrown(() => Object.freeze(o)), Reflect.preventExtensions(o),
            Object.isExtensible(o), Object.isSealed(o), Object.isFrozen(o), (o.n = 1, o.n)]",
        r#"["TypeError","TypeError","TypeError",false,true,false,false,1]"#,
    )]);
}

#[test]
fn a_host_can_ask_whether_an_object_answers_for_itself() {
    let context = &mut new_context();
    for (source, expected) in [
        ("({ n: 1 })", false),
        ("[1]", false),
        ("Object.create(bag(null, {}))", false),
        ("new Proxy({}, {})", true),
        ("new Proxy(() => {}, {})", true),
        ("bag(null, {})", true),
        ("scope({})", true),
        ("new String('ab')", true),
        ("new Uint8Array(2)", true),
        ("(function (a) { return arguments })(1)", true),
        (
            "(function (a) { 'use strict'; return arguments })(1)",
            false,
        ),
        ("new Date()", false),
        ("() => {}", false),
    ] {
        let object = context.eval(Source::from_bytes(source)).expect(source);
        let object = object.as_object().expect(source);
        assert_eq!(object.answers_for_itself(), expected, "{source}");
    }
    let module = Module::parse(Source::from_bytes("export const f = 1"), None, context).unwrap();
    module.load_link_evaluate(context);
    context.run_jobs().unwrap();
    assert!(module.namespace(context).answers_for_itself());
}
