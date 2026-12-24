//! `NativeProperties`: a native data type answers for properties of its object.

use boa_engine::{
    Context, JsData, JsNativeError, JsObject, JsResult, JsString, JsValue, Source,
    context::{ContextBuilder, HostHooks, intrinsics::Intrinsics},
    js_string,
    object::{NativeObjectTemplate, NativeProperties},
    property::{Attribute, PropertyDescriptor},
};
use boa_gc::{Finalize, Trace};
use std::rc::Rc;

/// A span: `end` follows from the other two, so none of them can be written once one is read-only.
#[derive(Debug, Trace, Finalize, JsData)]
struct Span {
    start: f64,
    length: f64,
    #[unsafe_ignore_trace]
    attributes: [Attribute; 3],
}

impl Span {
    const NEW: Self = Self {
        start: 1.0,
        length: 2.0,
        attributes: [Attribute::all(); 3],
    };

    /// Writes a value that is converted already.
    fn store(&mut self, index: usize, value: f64) -> bool {
        if !self
            .attributes
            .iter()
            .all(|a| a.contains(Attribute::WRITABLE))
        {
            return false;
        }
        match index {
            0 => self.start = value,
            1 => self.length = value,
            _ => self.length = value - self.start,
        }
        true
    }
}

impl NativeProperties for Span {
    const TAKES_NEW_NAMES: bool = false;

    fn names(&self) -> &[JsString] {
        const NAMES: &[JsString] = &[js_string!("start"), js_string!("length"), js_string!("end")];
        NAMES
    }

    fn get(object: &JsObject<Self>, index: usize, _: &mut Context) -> JsResult<JsValue> {
        let object = object.borrow();
        let span = object.data();
        Ok([span.start, span.length, span.start + span.length][index].into())
    }

    fn set(
        object: &JsObject<Self>,
        index: usize,
        value: JsValue,
        context: &mut Context,
    ) -> JsResult<bool> {
        let value = value.to_number(context)?;
        Ok(object.borrow_mut().data_mut().store(index, value))
    }

    fn attributes(&self, index: usize) -> Attribute {
        self.attributes[index]
    }

    fn define(
        object: &JsObject<Self>,
        index: usize,
        value: Option<JsValue>,
        attributes: Attribute,
        context: &mut Context,
    ) -> JsResult<bool> {
        let value = value.map(|value| value.to_number(context)).transpose()?;
        let mut object = object.borrow_mut();
        let span = object.data_mut();
        // The conversion can have run a script that fixed the property, which can only become read-only then.
        let present = span.attributes[index];
        if !present.contains(Attribute::CONFIGURABLE)
            && attributes != present
            && attributes != present.difference(Attribute::WRITABLE)
        {
            return Ok(false);
        }
        if let Some(value) = value
            && !span.store(index, value)
        {
            return Ok(false);
        }
        span.attributes[index] = attributes;
        Ok(true)
    }

    fn delete(_: &JsObject<Self>, _: usize, _: &mut Context) -> JsResult<bool> {
        Ok(true)
    }
}

/// Numbers under names that are given, with the defaults of the trait.
#[derive(Debug, Trace, Finalize, JsData)]
struct Named {
    names: Vec<JsString>,
    values: Vec<f64>,
    listed: bool,
}

impl NativeProperties for Named {
    fn names(&self) -> &[JsString] {
        &self.names
    }

    fn get(object: &JsObject<Self>, index: usize, _: &mut Context) -> JsResult<JsValue> {
        Ok(object.borrow().data().values[index].into())
    }

    fn set(
        object: &JsObject<Self>,
        index: usize,
        value: JsValue,
        context: &mut Context,
    ) -> JsResult<bool> {
        let value = value.to_number(context)?;
        object.borrow_mut().data_mut().values[index] = value;
        Ok(true)
    }

    fn are_listed(object: &JsObject<Self>, context: &mut Context) -> JsResult<bool> {
        assert!(
            object.clone().upcast().is_extensible(context)?,
            "asked for an object that has to list all"
        );
        Ok(object.borrow().data().listed)
    }
}

/// Evaluates `source` with the spans `a` and `b` of one template, the `Named` object `named`, whose `start` has another
/// number than theirs, `hidden`, which is like `named` and isn't listed, and the ordinary object `plain`. All have the
/// prototype `proto`.
fn eval(source: &str, context: &mut Context) -> JsResult<JsValue> {
    let object = context.intrinsics().constructors().object().prototype();
    let proto = JsObject::from_proto_and_data(object, ());
    let spans = NativeObjectTemplate::new(Some(proto.clone()));
    // `Named` is no `Clone`, and its template is.
    let numbers = NativeObjectTemplate::new(Some(proto.clone())).clone();
    let named = |listed| {
        numbers.create(Named {
            names: vec![js_string!("id"), js_string!("start")],
            values: vec![9.0, 40.0],
            listed,
        })
    };
    for (name, object) in [
        ("a", spans.create(Span::NEW)),
        ("b", spans.create(Span::NEW)),
        ("named", named(true)),
        ("hidden", named(false)),
        ("plain", JsObject::from_proto_and_data(proto.clone(), ())),
        ("proto", proto),
    ] {
        context.register_global_property(JsString::from(name), object, Attribute::all())?;
    }
    context.eval(Source::from_bytes(source))
}

#[track_caller]
fn check(cases: &[(&str, &str)]) {
    // One context for all, whose built-in objects no case changes: to make one takes minutes under Miri.
    let context = &mut Context::default();
    for (source, expected) in cases {
        let source = format!("JSON.stringify([(() => {{ {source} }})()])");
        let value = eval(&source, context);
        let value = value.unwrap_or_else(|error| panic!("{source}: {error}"));
        let text = value.as_string().expect("a text").to_std_string_escaped();
        assert_eq!(text, format!("[{expected}]"), "{source}");
    }
}

#[test]
fn a_read_and_a_write_ask_the_data() {
    check(&[
        ("return [a.start, a.length, a.end]", "[1,2,3]"),
        ("a.start = 5; return [a.start, a.length, a.end]", "[5,2,7]"),
        ("a.end = 10; return [a.start, a.length, a.end]", "[1,9,10]"),
        (
            "a.start = '7'; return [a.start, typeof a.start]",
            r#"[7,"number"]"#,
        ),
        (
            "a.start += 1; a['start']++; a.start *= 2; return a.start",
            "6",
        ),
        (
            "const k = 'end'; a[k] = 4; return [a[k], a.length]",
            "[4,3]",
        ),
        (
            "const { start, ...rest } = a; return [start, rest]",
            r#"[1,{"length":2,"end":3}]"#,
        ),
        (
            "return [Reflect.get(a, 'end'), Reflect.set(a, 'end', 9), a.length]",
            "[3,true,8]",
        ),
        // The conversion writes the same object.
        (
            "a.start = { valueOf() { a.length = 20; return 3 } }; return [a.start, a.end]",
            "[3,23]",
        ),
        (
            "try { a.start = { valueOf() { throw 'no' } } } catch (e) { return [e, a.start] }",
            r#"["no",1]"#,
        ),
    ]);
}

#[test]
fn an_inline_cache_remembers_the_number_and_not_the_value() {
    check(&[
        // One place in the code, read and written again and again.
        (
            "const r = []; for (let i = 0; i < 4; ++i) { a.start = i; r.push(a.end) } return r",
            "[2,3,4,5]",
        ),
        // Objects of one template, of another one, and ordinary ones, all with one prototype.
        (
            "plain.start = 'p'; b.start = 8; const r = [];
             for (let i = 0; i < 3; ++i) for (const o of [a, b, named, plain, proto]) r.push(o.start ?? '-'); return r.join()",
            r#""1,8,40,p,-,1,8,40,p,-,1,8,40,p,-""#,
        ),
        (
            "for (let i = 0; i < 3; ++i) for (const o of [a, named, plain]) o.start = i; return [a, named, plain]",
            r#"[{"start":2,"length":2,"end":4},{"id":9,"start":2},{"start":2}]"#,
        ),
        // An object that inherits a native property has a shape that says nothing of it.
        (
            "const r = []; const c = [Object.create(a), Object.create(b), Object.create(plain)]; b.start = 8; plain.start = 'p';
             for (let i = 0; i < 3; ++i) for (const o of c) r.push(o.start); return r.join()",
            r#""1,8,p,1,8,p,1,8,p""#,
        ),
        // The shape changes at the place that has remembered it.
        (
            "const r = []; const read = () => r.push(a.end); read(); read(); Object.defineProperty(a, 'more', { value: 1 }); read(); read();
             Object.setPrototypeOf(a, null); read(); read(); a.start = 2; read(); return r",
            "[3,3,3,3,3,3,4]",
        ),
        // What an object inherits is cached as ever.
        (
            "proto.twice = function() { return 2 * this.end }; const r = []; for (const o of [a, a, b]) r.push(o.twice()); return r",
            "[6,6,6]",
        ),
    ]);
}

#[test]
fn a_native_property_is_an_own_data_property() {
    check(&[
        ("return Object.keys(a)", r#"["start","length","end"]"#),
        ("return Object.entries(a)", r#"[["start",1],["length",2],["end",3]]"#),
        ("const r = []; for (const k in a) r.push(k); return r", r#"["start","length","end"]"#),
        ("return [{ ...a }, Object.assign({}, a)]", r#"[{"start":1,"length":2,"end":3},{"start":1,"length":2,"end":3}]"#),
        ("return ['end' in a, a.hasOwnProperty('end'), 'no' in a, a.hasOwnProperty('no')]", "[true,true,false,false]"),
        (
            "return Object.getOwnPropertyDescriptor(a, 'end')",
            r#"{"value":3,"writable":true,"enumerable":true,"configurable":true}"#,
        ),
        (
            "hidden.more = 1; return [Object.keys(hidden), { ...hidden }, 'id' in hidden, hidden.hasOwnProperty('id'), hidden.id]",
            r#"[["more"],{"more":1},true,true,9]"#,
        ),
        // Array indices, the native properties, then the others.
        (
            "a[1] = 'i'; a[0] = 'h'; a[Symbol('s')] = 0; Object.defineProperty(a, 'more', { value: 1, writable: true });
             a.more = 2; return [Reflect.ownKeys(a).map(String), a[0], a.more]",
            r#"[["0","1","start","length","end","more","Symbol(s)"],"h",2]"#,
        ),
    ]);
}

#[test]
fn a_definition_goes_to_the_data() {
    check(&[
        ("Object.defineProperty(a, 'end', { value: '9' }); return a", r#"{"start":1,"length":8,"end":9}"#),
        ("Reflect.defineProperty(named, 'start', { value: 5 }); return named.start", "5"),
        ("return Reflect.defineProperty(a, 'end', { get() { return 1 } })", "false"),
        // The defaults keep the attributes as they are.
        ("return Reflect.defineProperty(named, 'start', { value: 5, writable: false }) || named.start", "40"),
        ("return Reflect.defineProperty(named, 'start', { enumerable: false })", "false"),
        ("return Reflect.defineProperty(named, 'start', { writable: true, configurable: true })", "true"),
        ("try { Object.freeze(named) } catch (e) { return [e.name, Object.isFrozen(named)] }", r#"["TypeError",false]"#),
        // A data type that can keep its promise.
        ("Object.freeze(a); return [Object.isFrozen(a), Object.isFrozen(b)]", "[true,false]"),
        ("Object.freeze(a); return Reflect.defineProperty(a, 'end', { value: 4 })", "false"),
        ("Object.freeze(a); return Reflect.defineProperty(a, 'end', { value: 3 })", "true"),
        (
            "const w = () => { a.start = 7; return a.start }; const r = [w(), w()]; Object.freeze(a); a.start; return [...r, a.start = 9, a.start]",
            "[7,7,9,7]",
        ),
        (
            "'use strict'; const w = (v) => { try { a.start = v } catch (e) { return e.message } return a.start };
             const r = [w(7), w(8)]; Object.freeze(a); return [...r, w(9), w(9)]",
            r#"[7,8,"cannot set non-writable property: start","cannot set non-writable property: start"]"#,
        ),
    ]);
}

#[test]
fn the_attributes_are_the_types() {
    check(&[
        (
            "Object.seal(a); a.start = 5; return [Object.isSealed(a), Object.isFrozen(a), a.start]",
            "[true,false,5]",
        ),
        (
            "Object.defineProperty(a, 'start', { enumerable: false }); return [Object.keys(a), 'start' in a]",
            r#"[["length","end"],true]"#,
        ),
        (
            "Object.defineProperty(a, 'end', { value: 9, writable: false }); a.start = 5; return a",
            r#"{"start":1,"length":8,"end":9}"#,
        ),
        // A script that the conversion runs fixes the property, or makes it read-only.
        (
            "const fix = { valueOf() { Object.defineProperty(a, 'start', { configurable: false, enumerable: false }); return 99 } };
             const r = [Reflect.defineProperty(a, 'start', { value: fix })]; const d = Object.getOwnPropertyDescriptor(a, 'start');
             return [...r, d.configurable, d.enumerable, a.start]",
            "[false,false,false,1]",
        ),
        (
            "a.start = { valueOf() { Object.freeze(a); return 5 } }; return [Object.isFrozen(a), a.start]",
            "[true,1]",
        ),
    ]);
}

/// A number that is read-only from the start, with the default of `define`. Nothing may ask it for a write. A `delete` makes it
/// fixed, and says that it went.
#[derive(Debug, Trace, Finalize, JsData)]
struct ReadOnly {
    #[unsafe_ignore_trace]
    attributes: Attribute,
}

impl NativeProperties for ReadOnly {
    fn names(&self) -> &[JsString] {
        const NAMES: &[JsString] = &[js_string!("x")];
        NAMES
    }

    fn get(_: &JsObject<Self>, _: usize, _: &mut Context) -> JsResult<JsValue> {
        Ok(42.into())
    }

    fn set(_: &JsObject<Self>, _: usize, _: JsValue, _: &mut Context) -> JsResult<bool> {
        panic!("a write of a read-only property")
    }

    fn delete(object: &JsObject<Self>, _: usize, _: &mut Context) -> JsResult<bool> {
        let mut object = object.borrow_mut();
        object.data_mut().attributes.remove(Attribute::CONFIGURABLE);
        Ok(true)
    }

    fn attributes(&self, _: usize) -> Attribute {
        self.attributes
    }
}

#[test]
fn a_definition_that_changes_nothing_is_no_write() {
    let cases = [
        ("{ value: 42 }", true, true),
        ("Object.getOwnPropertyDescriptor(o, 'x')", true, true),
        ("{}", true, true),
        ("{ enumerable: true }", true, true),
        ("{ value: 43 }", false, false),
        ("{ writable: true }", false, false),
        ("{ get() { return 42 } }", false, false),
    ];
    let context = &mut Context::default();
    for (definition, fixed, configurable) in cases {
        for (more, expected) in [
            (Attribute::empty(), fixed),
            (Attribute::CONFIGURABLE, configurable),
        ] {
            let object = NativeObjectTemplate::new(None).create(ReadOnly {
                attributes: Attribute::ENUMERABLE | more,
            });
            context
                .register_global_property(js_string!("o"), object, Attribute::all())
                .expect("a fresh global");
            let source = format!("Reflect.defineProperty(o, 'x', {definition})");
            let value = context.eval(Source::from_bytes(&source));
            assert_eq!(
                value.ok(),
                Some(JsValue::new(expected)),
                "{definition}, {more:?}"
            );
        }
    }
}

#[test]
fn a_read_only_property_is_never_asked_for_a_write() {
    let context = &mut Context::default();
    let object = NativeObjectTemplate::new(None).create(ReadOnly {
        attributes: Attribute::ENUMERABLE | Attribute::CONFIGURABLE,
    });
    context
        .register_global_property(js_string!("o"), object, Attribute::all())
        .expect("a fresh global");
    let source = "const write = () => { o.x = 1; return o.x };
        const strict = () => { 'use strict'; try { o.x = 1 } catch (e) { return e.name } };
        [write(), write(), Reflect.set(o, 'x', 1), strict(), strict()].join()";
    let value = context.eval(Source::from_bytes(source)).expect("a value");
    let text = value.as_string().expect("a text").to_std_string_escaped();
    assert_eq!(text, "42,42,false,TypeError,TypeError");
}

#[test]
fn a_property_that_its_type_fixes_is_not_said_to_be_deleted() {
    let context = &mut Context::default();
    let object = NativeObjectTemplate::new(None).create(ReadOnly {
        attributes: Attribute::ENUMERABLE | Attribute::CONFIGURABLE,
    });
    context
        .register_global_property(js_string!("o"), object, Attribute::all())
        .expect("a fresh global");
    let source =
        "const p = new Proxy(o, { deleteProperty: (t, k) => Reflect.deleteProperty(t, k) });
        const is = () => Object.getOwnPropertyDescriptor(o, 'x').configurable;
        [is(), delete p.x, is(), delete o.x, Object.isExtensible(o)].join()";
    let value = context.eval(Source::from_bytes(source)).expect("a value");
    let text = value.as_string().expect("a text").to_std_string_escaped();
    assert_eq!(text, "true,false,false,false,true");
}

#[test]
fn a_type_is_not_asked_for_a_definition_that_breaks_a_promise() {
    /// It takes any definition.
    #[derive(Debug, Trace, Finalize, JsData)]
    struct Careless {
        #[unsafe_ignore_trace]
        attributes: Attribute,
    }

    impl NativeProperties for Careless {
        fn names(&self) -> &[JsString] {
            const NAMES: &[JsString] = &[js_string!("x")];
            NAMES
        }

        fn get(_: &JsObject<Self>, _: usize, _: &mut Context) -> JsResult<JsValue> {
            Ok(1.into())
        }

        fn set(_: &JsObject<Self>, _: usize, _: JsValue, _: &mut Context) -> JsResult<bool> {
            Ok(true)
        }

        fn attributes(&self, _: usize) -> Attribute {
            self.attributes
        }

        fn define(
            object: &JsObject<Self>,
            _: usize,
            _: Option<JsValue>,
            attributes: Attribute,
            _: &mut Context,
        ) -> JsResult<bool> {
            object.borrow_mut().data_mut().attributes = attributes;
            Ok(true)
        }
    }

    let context = &mut Context::default();
    let object = NativeObjectTemplate::new(None).create(Careless {
        attributes: Attribute::all(),
    });
    context
        .register_global_property(js_string!("o"), object, Attribute::all())
        .expect("a fresh global");
    let source = "const define = (d) => Reflect.defineProperty(o, 'x', d);
        [define({ writable: false, configurable: false }), define({ writable: true }), define({ enumerable: false }),
         define({ configurable: true }), define({ value: 2 }), define({ value: 1 })].join()";
    let value = context.eval(Source::from_bytes(source)).expect("a value");
    let text = value.as_string().expect("a text").to_std_string_escaped();
    assert_eq!(text, "true,false,false,false,false,true");
}

#[test]
fn the_default_definition_looks_at_the_attributes_again() {
    /// A write fixes the property.
    #[derive(Debug, Trace, Finalize, JsData)]
    struct Once {
        written: bool,
    }

    impl NativeProperties for Once {
        fn names(&self) -> &[JsString] {
            const NAMES: &[JsString] = &[js_string!("x")];
            NAMES
        }

        fn get(_: &JsObject<Self>, _: usize, _: &mut Context) -> JsResult<JsValue> {
            Ok(5.into())
        }

        fn set(object: &JsObject<Self>, _: usize, _: JsValue, _: &mut Context) -> JsResult<bool> {
            object.borrow_mut().data_mut().written = true;
            Ok(true)
        }

        fn attributes(&self, _: usize) -> Attribute {
            if self.written {
                Attribute::ENUMERABLE
            } else {
                Attribute::all()
            }
        }
    }

    let context = &mut Context::default();
    let object = NativeObjectTemplate::new(None).create(Once { written: false });
    context
        .register_global_property(js_string!("o"), object, Attribute::all())
        .expect("a fresh global");
    let source =
        "const define = () => Reflect.defineProperty(o, 'x', { value: 5, configurable: true });
        [define(), Object.getOwnPropertyDescriptor(o, 'x').configurable].join()";
    let value = context.eval(Source::from_bytes(source)).expect("a value");
    let text = value.as_string().expect("a text").to_std_string_escaped();
    assert_eq!(text, "false,false");
}

#[test]
fn a_proxy_leaves_nothing_in_the_inline_cache() {
    // A proxy forwards what its handler has no trap for, and it has the shape of `{}`.
    check(&[
        (
            "const p = new Proxy(a, {}), read = (o) => o.start; return [read(p), read(p), read({}) === undefined, read({ start: 4 }), read(a)]",
            "[1,1,true,4,1]",
        ),
        (
            "const p = new Proxy(a, {}), write = (o) => { o.start = 5; return o }; write(p); write(p); return [a.start, write({}), write({})]",
            r#"[5,{"start":5},{"start":5}]"#,
        ),
        (
            "const o = { __proto__: a, read() { return super.start }, write(v) { super.start = v } }; const r = [o.read(), o.read()]; o.write(6); o.write(7);
             r.push(a.start); Object.setPrototypeOf(o, new Proxy(b, {})); o.write(8); o.write(9); r.push(o.read(), o.read(), b.start);
             Object.setPrototypeOf(o, {}); o.write(3); r.push(o.read() === undefined, o.start); return r",
            "[1,1,7,9,9,9,true,3]",
        ),
    ]);
}

#[test]
fn an_object_that_is_not_extensible_keeps_its_word() {
    check(&[
        // What stays is not said to be deleted.
        (
            "Object.preventExtensions(a); const p = new Proxy(a, { deleteProperty: (t, k) => Reflect.deleteProperty(t, k) });
             return [delete a.start, delete p.start, a.start]",
            "[false,false,1]",
        ),
        // What is there is listed, so that nothing is taken for frozen that isn't.
        (
            "try { Object.freeze(hidden) } catch (e) { return [e.name, Object.isFrozen(hidden), Object.keys(hidden)] }",
            r#"["TypeError",false,["id","start"]]"#,
        ),
        (
            "Object.preventExtensions(hidden); return Reflect.ownKeys(new Proxy(hidden, { ownKeys: () => ['id', 'start'] }))",
            r#"["id","start"]"#,
        ),
    ]);
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "there twice")]
fn a_name_is_there_once() {
    drop(NativeObjectTemplate::new(None).create(Named {
        names: vec![js_string!("id"), js_string!("id")],
        values: vec![1.0, 2.0],
        listed: true,
    }));
}

#[test]
fn a_native_property_cannot_go() {
    check(&[
        ("return [delete a.start, a.start]", "[true,1]"),
        ("Object.freeze(a); return delete a.start", "false"),
        // A property that isn't configurable stays, on an object that is extensible too.
        (
            "Object.defineProperty(a, 'start', { configurable: false }); return [delete a.start, delete a.end]",
            "[false,true]",
        ),
        ("return [delete named.start, named.start]", "[false,40]"),
        (
            "'use strict'; try { delete named.start } catch (e) { return e.name }",
            r#""TypeError""#,
        ),
        (
            "named.more = 1; return [delete named.more, named.more === undefined]",
            "[true,true]",
        ),
    ]);
}

#[test]
fn a_write_through_an_heir_reaches_the_data() {
    check(&[
        (
            "const c = Object.create(a); for (let i = 5; i < 8; ++i) c.start = i; return [c.end, a.end, Object.keys(c)]",
            "[9,9,[]]",
        ),
        (
            "const o = {}; return [Reflect.set(a, 'start', 6, o), a.start, o]",
            "[true,6,{}]",
        ),
        (
            "const o = { start: 0 }; return [Reflect.set(o, 'start', 6, a), a.start, o.start]",
            "[true,6,0]",
        ),
    ]);
}

#[test]
fn a_type_decides_whether_it_takes_new_names() {
    check(&[
        (
            "a.more = 1; return [a.more === undefined, Object.keys(a).length]",
            "[true,3]",
        ),
        (
            "'use strict'; try { a.more = 1 } catch (e) { return e.name }",
            r#""TypeError""#,
        ),
        (
            "named.more = 1; return Object.keys(named)",
            r#"["id","start","more"]"#,
        ),
        // An inherited name is as new as any other.
        (
            "let n = 0; Object.defineProperty(proto, 'more', { set() { ++n } }); a.more = 1; named.more = 1; return n",
            "1",
        ),
        (
            "a.toString = null; return [typeof a.toString, a.hasOwnProperty('toString')]",
            r#"["function",false]"#,
        ),
        // An heir is an object of its own.
        (
            "const c = Object.create(a); c.more = 1; return [c.more, a.more === undefined]",
            "[1,true]",
        ),
        // The setter that it finds isn't remembered for the object that refuses the name.
        (
            "'use strict'; let n = 0; Object.defineProperty(proto, 'more', { set(v) { n += v } });
            const heir = { __proto__: a, write(v) { super.more = v } }; heir.write(1);
            try { heir.write.call(a, 2) } catch (e) { return [n, e.name] }",
            r#"[1,"TypeError"]"#,
        ),
    ]);
}

#[test]
fn a_look_for_a_name_does_not_ask_for_the_value() {
    #[derive(Debug, Trace, Finalize, JsData)]
    struct Unreadable;

    impl NativeProperties for Unreadable {
        fn names(&self) -> &[JsString] {
            const NAMES: &[JsString] = &[js_string!("name")];
            NAMES
        }

        fn get(_: &JsObject<Self>, _: usize, _: &mut Context) -> JsResult<JsValue> {
            Err(JsNativeError::error().with_message("unreadable").into())
        }

        fn set(_: &JsObject<Self>, _: usize, _: JsValue, _: &mut Context) -> JsResult<bool> {
            Ok(false)
        }
    }

    let context = &mut Context::default();
    let object = NativeObjectTemplate::new(None).create(Unreadable);
    context
        .register_global_property(js_string!("object"), object, Attribute::all())
        .expect("a fresh global");
    let mut eval = |source: &str| context.eval(Source::from_bytes(source));
    assert_eq!(eval("'name' in object").ok(), Some(JsValue::new(true)));
    assert!(eval("object.name").is_err());
    // Neither does a definition that can be answered without it.
    let mut define = |descriptor: &str| {
        eval(&format!(
            "Reflect.defineProperty(object, 'name', {descriptor})"
        ))
        .ok()
    };
    assert_eq!(define("{ get() {} }"), Some(JsValue::new(false)));
    assert_eq!(define("{}"), Some(JsValue::new(true)));
    assert_eq!(define("{ value: 1 }"), None);
}

/// A type that changes its object while it is asked: a read gives the object an ordinary property, and a listing and a
/// `delete` make it non-extensible.
#[derive(Debug, Trace, Finalize, JsData)]
struct Restless;

impl Restless {
    fn close(object: &JsObject<Self>, context: &mut Context) -> JsResult<()> {
        let constructor = context.intrinsics().constructors().object().constructor();
        let prevent = constructor.get(js_string!("preventExtensions"), context)?;
        let prevent = prevent.as_callable().expect("a function");
        let object = object.clone().upcast().into();
        prevent.call(&JsValue::undefined(), &[object], context)?;
        Ok(())
    }
}

impl NativeProperties for Restless {
    fn names(&self) -> &[JsString] {
        const NAMES: &[JsString] = &[js_string!("x")];
        NAMES
    }

    fn get(object: &JsObject<Self>, _: usize, context: &mut Context) -> JsResult<JsValue> {
        let object = object.clone().upcast();
        object.create_data_property(js_string!("more"), 999, context)?;
        Ok(1.into())
    }

    fn set(_: &JsObject<Self>, _: usize, _: JsValue, _: &mut Context) -> JsResult<bool> {
        Ok(false)
    }

    fn are_listed(object: &JsObject<Self>, context: &mut Context) -> JsResult<bool> {
        Self::close(object, context)?;
        Ok(false)
    }

    fn delete(object: &JsObject<Self>, _: usize, context: &mut Context) -> JsResult<bool> {
        Self::close(object, context)?;
        Ok(true)
    }
}

#[test]
fn a_type_can_change_its_object_while_it_is_asked() {
    let context = &mut Context::default();
    let template = NativeObjectTemplate::new(None);
    for name in ["o", "p", "q", "s"] {
        context
            .register_global_property(
                JsString::from(name),
                template.create(Restless),
                Attribute::all(),
            )
            .expect("a fresh global");
    }
    for (source, expected) in [
        // One place of the script reads objects before and after they got the ordinary property.
        (
            "const read = (o) => o.x; [read(o), read(o), read(p), read(o), read(p), o.more].join()",
            "1,1,1,1,1,999",
        ),
        // An object that isn't extensible lists all that it has, whatever the type says.
        (
            "[Reflect.ownKeys(q), Object.isExtensible(q)].join()",
            "x,false",
        ),
        // Nor does it say of a property that stays that it is deleted.
        (
            "[delete s.x, Object.isExtensible(s), s.x].join()",
            "false,false,1",
        ),
    ] {
        let value = context.eval(Source::from_bytes(source)).expect("a value");
        let text = value.as_string().expect("a text").to_std_string_escaped();
        assert_eq!(text, expected, "{source}");
    }
}

#[test]
fn a_host_adds_an_ordinary_property_beside_the_native_ones() {
    let context = &mut Context::default();
    let object = NativeObjectTemplate::new(None).create(Named {
        names: vec![js_string!("id"), js_string!("start")],
        values: vec![9.0, 40.0],
        listed: true,
    });
    context
        .register_global_property(js_string!("o"), object.clone(), Attribute::all())
        .expect("a fresh global");
    let source = "(() => { const r = []; for (let i = 0; i < 3; ++i) r.push(o.id, o.start, o.more); return r.join() })()";
    let mut read = || {
        let value = context.eval(Source::from_bytes(source)).expect("a value");
        value.as_string().expect("a text").to_std_string_escaped()
    };
    assert_eq!(read(), "9,40,,9,40,,9,40,");
    let more = PropertyDescriptor::builder()
        .value(7)
        .writable(true)
        .enumerable(true)
        .configurable(true);
    object.insert_property(js_string!("more"), more);
    assert_eq!(read(), "9,40,7,9,40,7,9,40,7");
}

#[test]
fn a_global_object_can_have_native_properties() {
    struct Hooks;

    impl HostHooks for Hooks {
        fn create_global_object(&self, intrinsics: &Intrinsics) -> JsObject {
            let prototype = intrinsics.constructors().object().prototype();
            NativeObjectTemplate::new(Some(prototype)).create(Named {
                names: vec![js_string!("answer")],
                values: vec![42.0],
                listed: true,
            })
        }
    }

    let context = ContextBuilder::new().host_hooks(Rc::new(Hooks)).build();
    let mut context = context.expect("a context");
    let source = "let r = 0; for (let i = 0; i < 3; ++i) { r += answer; answer = i } r";
    let value = context.eval(Source::from_bytes(source)).expect("a value");
    assert_eq!(value.as_number(), Some(43.0));
}
