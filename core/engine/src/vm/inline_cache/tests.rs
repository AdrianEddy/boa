use boa_gc::{Finalize, Gc, Trace};
use boa_parser::Source;
use indoc::indoc;

use crate::{
    Context, JsData, JsObject, JsResult, JsString, JsValue, TestAction,
    builtins::{OrdinaryObject, function::OrdinaryFunction},
    js_string,
    object::{
        NativeObjectTemplate, NativeProperties, ObjectInitializer,
        internal_methods::InternalMethodPropertyContext, shape::slot::SlotAttributes,
    },
    property::{Attribute, PropertyDescriptor, PropertyKey},
    run_test_actions,
    vm::CodeBlock,
};

#[test]
fn get_own_property_internal_method() {
    let context = &mut Context::default();

    let o = context
        .intrinsics()
        .templates()
        .ordinary_object()
        .create(OrdinaryObject, Vec::default());

    let property: PropertyKey = js_string!("prop").into();
    let value = 100;

    o.set(property.clone(), value, true, context)
        .expect("should not fail");

    let context = &mut InternalMethodPropertyContext::new(context);

    assert_eq!(context.slot().index, 0);
    assert_eq!(context.slot().attributes, SlotAttributes::empty());

    o.__get_own_property__(&property, context)
        .expect("should not fail");

    assert!(
        !context.slot().in_prototype(),
        "Since it's an owned property, the prototype bit should not be set"
    );

    assert!(
        context.slot().is_cacheable(),
        "Since it's an owned property, this should be cacheable"
    );

    let shape = o.borrow().shape().clone();

    let slot = shape.lookup(&property);

    assert!(slot.is_some(), "the property should be found in the object");

    let slot = slot.expect("the property should be found in the object");

    assert_eq!(context.slot().index, slot.index);
}

#[test]
fn get_internal_method() {
    let context = &mut Context::default();

    let o = context
        .intrinsics()
        .templates()
        .ordinary_object()
        .create(OrdinaryObject, Vec::default());

    let property: PropertyKey = js_string!("prop").into();
    let value = 100;

    o.set(property.clone(), value, true, context)
        .expect("should not fail");

    let context = &mut InternalMethodPropertyContext::new(context);

    assert_eq!(context.slot().index, 0);
    assert_eq!(context.slot().attributes, SlotAttributes::empty());

    o.__get__(&property, o.clone().into(), context)
        .expect("should not fail");

    assert!(
        !context.slot().in_prototype(),
        "Since it's an owned property, the prototype bit should not be set"
    );

    assert!(
        context.slot().is_cacheable(),
        "Since it's an owned property, this should be cacheable"
    );

    let shape = o.borrow().shape().clone();

    let slot = shape.lookup(&property);

    assert!(slot.is_some(), "the property should be found in the object");

    let slot = slot.expect("the property should be found in the object");

    assert_eq!(context.slot().index, slot.index);
}

#[test]
fn get_internal_method_in_prototype() {
    let context = &mut Context::default();

    let o = context
        .intrinsics()
        .templates()
        .ordinary_object()
        .create(OrdinaryObject, Vec::default());

    let property: PropertyKey = js_string!("prop").into();
    let value = 100;

    let prototype = context.intrinsics().constructors().object().prototype();

    prototype
        .set(property.clone(), value, true, context)
        .expect("should not fail");

    let context = &mut InternalMethodPropertyContext::new(context);

    assert_eq!(context.slot().index, 0);
    assert_eq!(context.slot().attributes, SlotAttributes::empty());

    o.__get__(&property, o.clone().into(), context)
        .expect("should not fail");

    assert!(
        context.slot().in_prototype(),
        "Since it's an prototype property, the prototype bit should not be set"
    );

    assert!(
        context.slot().is_cacheable(),
        "Since it's an prototype property, this should be cacheable"
    );

    let shape = prototype.borrow().shape().clone();

    let slot = shape.lookup(&property);

    assert!(slot.is_some(), "the property should be found in the object");

    let slot = slot.expect("the property should be found in the object");

    assert_eq!(context.slot().index, slot.index);
}

#[test]
fn define_own_property_internal_method_non_existent_property() {
    let context = &mut Context::default();

    let o = context
        .intrinsics()
        .templates()
        .ordinary_object()
        .create(OrdinaryObject, Vec::default());

    let property: PropertyKey = js_string!("prop").into();
    let value = 100;

    o.set(property.clone(), value, true, context)
        .expect("should not fail");

    let context = &mut InternalMethodPropertyContext::new(context);

    assert_eq!(context.slot().index, 0);
    assert_eq!(context.slot().attributes, SlotAttributes::empty());

    o.__define_own_property__(
        &property,
        PropertyDescriptor::builder()
            .value(value)
            .writable(true)
            .configurable(true)
            .enumerable(true)
            .build(),
        context,
    )
    .expect("should not fail");

    assert!(
        !context.slot().in_prototype(),
        "Since it's an owned property, the prototype bit should not be set"
    );

    assert!(
        context.slot().is_cacheable(),
        "Since it's an owned property, this should be cacheable"
    );

    let shape = o.borrow().shape().clone();

    let slot = shape.lookup(&property);

    assert!(slot.is_some(), "the property should be found in the object");

    let slot = slot.expect("the property should be found in the object");

    assert_eq!(context.slot().index, slot.index);
}

#[test]
fn define_own_property_internal_method_existing_property_property() {
    let context = &mut Context::default();

    let o = context
        .intrinsics()
        .templates()
        .ordinary_object()
        .create(OrdinaryObject, Vec::default());

    let property: PropertyKey = js_string!("prop").into();
    let value = 100;

    o.set(property.clone(), value, true, context)
        .expect("should not fail");

    o.__define_own_property__(
        &property,
        PropertyDescriptor::builder()
            .value(value)
            .writable(true)
            .configurable(true)
            .enumerable(true)
            .build(),
        &mut context.into(),
    )
    .expect("should not fail");

    let context = &mut InternalMethodPropertyContext::new(context);

    assert_eq!(context.slot().index, 0);
    assert_eq!(context.slot().attributes, SlotAttributes::empty());

    o.__define_own_property__(
        &property,
        PropertyDescriptor::builder()
            .value(value + 100)
            .writable(true)
            .configurable(true)
            .enumerable(true)
            .build(),
        context,
    )
    .expect("should not fail");

    assert!(
        !context.slot().in_prototype(),
        "Since it's an owned property, the prototype bit should not be set"
    );

    assert!(
        context.slot().is_cacheable(),
        "Since it's an owned property, this should be cacheable"
    );

    let shape = o.borrow().shape().clone();

    let slot = shape.lookup(&property);

    assert!(slot.is_some(), "the property should be found in the object");

    let slot = slot.expect("the property should be found in the object");

    assert_eq!(context.slot().index, slot.index);
}

#[test]
fn set_internal_method() {
    let context = &mut Context::default();

    let o = context
        .intrinsics()
        .templates()
        .ordinary_object()
        .create(OrdinaryObject, Vec::default());

    let property: PropertyKey = js_string!("prop").into();
    let value = 100;

    o.set(property.clone(), value, true, context)
        .expect("should not fail");

    let context = &mut InternalMethodPropertyContext::new(context);

    assert_eq!(context.slot().index, 0);
    assert_eq!(context.slot().attributes, SlotAttributes::empty());

    o.__set__(property.clone(), value.into(), o.clone().into(), context)
        .expect("should not fail");

    assert!(
        !context.slot().in_prototype(),
        "Since it's an owned property, the prototype bit should not be set"
    );

    assert!(
        context.slot().is_cacheable(),
        "Since it's an owned property, this should be cacheable"
    );

    let shape = o.borrow().shape().clone();

    let slot = shape.lookup(&property);

    assert!(slot.is_some(), "the property should be found in the object");

    let slot = slot.expect("the property should be found in the object");

    assert_eq!(context.slot().index, slot.index);
}

fn get_codeblock(value: &JsValue) -> Option<(JsObject, Gc<CodeBlock>)> {
    let object = value.as_object()?.clone();
    let code = object.downcast_ref::<OrdinaryFunction>()?.code.clone();

    Some((object, code))
}

#[test]
fn set_property_by_name_set_inline_cache_on_property_load() -> JsResult<()> {
    let context = &mut Context::default();
    let function = context.eval(Source::from_bytes("(function (o) { return o.test; })"))?;
    let (function, code) = get_codeblock(&function).unwrap();

    assert_eq!(code.ic.len(), 1);
    assert_eq!(code.ic[0].entries.borrow().len(), 0);

    let o = ObjectInitializer::new(context)
        .property(js_string!("test"), 0, Attribute::all())
        .build();
    let o_shape = o.borrow().shape().clone();

    function.call(&JsValue::undefined(), &[o.clone().into()], context)?;

    assert_eq!(code.ic[0].entries.borrow().len(), 1);
    assert_eq!(
        code.ic[0].entries.borrow()[0]
            .shape
            .upgrade()
            .unwrap()
            .to_addr_usize(),
        o_shape.to_addr_usize()
    );

    Ok(())
}

#[test]
fn get_property_by_name_set_inline_cache_on_property_load() -> JsResult<()> {
    let context = &mut Context::default();
    let function = context.eval(Source::from_bytes("(function (o) { o.test = 30; })"))?;
    let (function, code) = get_codeblock(&function).unwrap();

    assert_eq!(code.ic.len(), 1);
    assert_eq!(code.ic[0].entries.borrow().len(), 0);

    let o = ObjectInitializer::new(context)
        .property(js_string!("test"), 0, Attribute::all())
        .build();
    let o_shape = o.borrow().shape().clone();

    function.call(&JsValue::undefined(), &[o.clone().into()], context)?;

    assert_eq!(code.ic[0].entries.borrow().len(), 1);
    assert_eq!(
        code.ic[0].entries.borrow()[0]
            .shape
            .upgrade()
            .unwrap()
            .to_addr_usize(),
        o_shape.to_addr_usize()
    );

    Ok(())
}

#[test]
fn test_polymorphic_inline_cache() -> JsResult<()> {
    let context = &mut Context::default();
    let function = context.eval(Source::from_bytes("(function (o) { return o.test; })"))?;
    let (function, code) = get_codeblock(&function).unwrap();

    assert_eq!(code.ic.len(), 1);
    assert_eq!(code.ic[0].entries.borrow().len(), 0);
    assert!(!code.ic[0].megamorphic.get());

    let shapes = vec![
        ObjectInitializer::new(context)
            .property(js_string!("test"), 1, Attribute::all())
            .build(),
        ObjectInitializer::new(context)
            .property(js_string!("a"), 2, Attribute::all())
            .property(js_string!("test"), 3, Attribute::all())
            .build(),
        ObjectInitializer::new(context)
            .property(js_string!("b"), 4, Attribute::all())
            .property(js_string!("test"), 5, Attribute::all())
            .build(),
        ObjectInitializer::new(context)
            .property(js_string!("c"), 6, Attribute::all())
            .property(js_string!("test"), 7, Attribute::all())
            .build(),
    ];

    for o in &shapes {
        function.call(&JsValue::undefined(), &[o.clone().into()], context)?;
    }

    assert_eq!(code.ic[0].entries.borrow().len(), 4);
    assert!(!code.ic[0].megamorphic.get());

    Ok(())
}

#[test]
fn test_megamorphic_inline_cache() -> JsResult<()> {
    let context = &mut Context::default();
    let function = context.eval(Source::from_bytes("(function (o) { return o.test; })"))?;
    let (function, code) = get_codeblock(&function).unwrap();

    let shapes = vec![
        ObjectInitializer::new(context)
            .property(js_string!("test"), 1, Attribute::all())
            .build(),
        ObjectInitializer::new(context)
            .property(js_string!("a"), 1, Attribute::all())
            .property(js_string!("test"), 1, Attribute::all())
            .build(),
        ObjectInitializer::new(context)
            .property(js_string!("b"), 1, Attribute::all())
            .property(js_string!("test"), 1, Attribute::all())
            .build(),
        ObjectInitializer::new(context)
            .property(js_string!("c"), 1, Attribute::all())
            .property(js_string!("test"), 1, Attribute::all())
            .build(),
        ObjectInitializer::new(context)
            .property(js_string!("d"), 1, Attribute::all())
            .property(js_string!("test"), 1, Attribute::all())
            .build(),
    ];

    for o in &shapes {
        function.call(&JsValue::undefined(), &[o.clone().into()], context)?;
    }

    assert_eq!(code.ic[0].entries.borrow().len(), 0);
    assert!(code.ic[0].megamorphic.get());

    // Regression check: repeated miss should remain empty
    let o6 = ObjectInitializer::new(context)
        .property(js_string!("e"), 1, Attribute::all())
        .property(js_string!("test"), 1, Attribute::all())
        .build();
    function.call(&JsValue::undefined(), &[o6.clone().into()], context)?;
    assert_eq!(code.ic[0].entries.borrow().len(), 0);
    assert!(code.ic[0].megamorphic.get());

    Ok(())
}

#[test]
fn prototype_property_deleted_after_cached_load() {
    run_test_actions([
        TestAction::run(
            r#"
                var p = { a: 1, x: 50 };
                var o = Object.create(p);
                function get(v) { return v.x; }
                get(o);
                delete p.a;
            "#,
        ),
        // The cached slot index now points past the end of the prototype's storage.
        TestAction::assert_eq("get(o)", 50),
        TestAction::run("delete p.x"),
        TestAction::assert_eq("get(o) === undefined", true),
    ]);
}

#[test]
fn prototype_property_redefined_after_cached_load() {
    run_test_actions([
        TestAction::run(
            r#"
                var p = { x: 1 };
                var o = Object.create(p);
                function get(v) { return v.x; }
                get(o);
                Object.defineProperty(p, "x", { get() { return 2; }, configurable: true });
            "#,
        ),
        TestAction::assert_eq("get(o)", 2),
        TestAction::run(r#"Object.defineProperty(p, "x", { value: 3, configurable: true });"#),
        TestAction::assert_eq("get(o)", 3),
    ]);
}

#[test]
fn proxy_is_not_answered_from_the_place_of_a_plain_object() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const text = o => o.toString();
            text({});
            text({});

            const constructorOf = o => o.constructor;
            constructorOf({});
            constructorOf({});

            // The setter is in the prototype, so `{}` keeps its shape.
            const seen = [];
            Object.defineProperty(Object.prototype, "name", {
                set(value) { seen.push("setter " + value); },
                configurable: true,
            });
            const setName = (o, value) => { o.name = value; };
            setName({}, 1);
            setName({}, 2);
            const proxy = new Proxy({}, {
                set(target, key, value) {
                    seen.push("handler " + value);
                    return true;
                },
            });
            setName(proxy, 3);
            delete Object.prototype.name;
        "#}),
        TestAction::assert_eq(
            r#"text(new Proxy({}, { get: () => () => "handler" }))"#,
            js_string!("handler"),
        ),
        TestAction::assert_eq("constructorOf(new Proxy({ constructor: 5 }, {}))", 5),
        TestAction::assert_eq("seen.join()", js_string!("setter 1,setter 2,handler 3")),
        // The other way round.
        TestAction::assert_eq("text({})", js_string!("[object Object]")),
    ]);
}

#[test]
fn typed_array_is_not_answered_from_the_place_of_a_plain_object() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const infinity = o => o.Infinity;
            Uint8Array.prototype.Infinity = 1;
            infinity(Object.create(Uint8Array.prototype));
        "#}),
        TestAction::assert_eq("infinity(Object.create(Uint8Array.prototype))", 1),
        TestAction::assert_eq("infinity(new Uint8Array(1))", JsValue::undefined()),
    ]);
}

#[test]
fn array_length_is_set_by_the_array() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const setLength = (array, length) => { array.length = length; };

            const arrays = [[1, 2], [3, 4], [5, 6]];
            for (const array of arrays) {
                array.length = 0;
            }

            const again = [];
            for (let i = 0; i < 3; i++) {
                again.push(1, 2, 3);
                setLength(again, 1);
            }

            const text = [1, 2, 3];
            setLength(text, "2");

            const frozen = Object.freeze([1, 2]);
            setLength(frozen, 0);
        "#}),
        TestAction::assert_eq(
            "arrays.map(array => Object.keys(array).length).join()",
            js_string!("0,0,0"),
        ),
        TestAction::assert_eq("again.join()", js_string!("1")),
        TestAction::assert("!(1 in again)"),
        TestAction::assert("text.length === 2"),
        TestAction::assert_eq("text.join()", js_string!("1,2")),
        TestAction::assert_eq("frozen.join()", js_string!("1,2")),
        TestAction::assert_native_error(
            "setLength([1], -1)",
            crate::JsNativeErrorKind::Range,
            "bad length for array",
        ),
        TestAction::assert_native_error(
            "setLength([1], 1.5)",
            crate::JsNativeErrorKind::Range,
            "bad length for array",
        ),
    ]);
}

#[test]
fn no_place_is_cached_for_an_object_with_methods_of_its_own() -> JsResult<()> {
    let context = &mut Context::default();

    let get = context.eval(Source::from_bytes("(function (o) { return o.name; })"))?;
    let (get, get_code) = get_codeblock(&get).unwrap();
    let set = context.eval(Source::from_bytes("(function (o) { o.length = 1; })"))?;
    let (set, set_code) = get_codeblock(&set).unwrap();

    let proxy = context.eval(Source::from_bytes("new Proxy({ name: 1 }, {})"))?;
    let array = context.eval(Source::from_bytes("[1, 2]"))?;

    get.call(&JsValue::undefined(), &[proxy], context)?;
    assert_eq!(get_code.ic[0].entries.borrow().len(), 0);

    set.call(&JsValue::undefined(), &[array], context)?;
    assert_eq!(set_code.ic[0].entries.borrow().len(), 0);

    Ok(())
}

#[test]
fn super_property_is_written_to_the_receiver() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            class A {}
            A.prototype.name = "a";
            class B extends A {
                setName(value) {
                    super.name = value;
                }
            }
            class C extends B {
                setOther(value) {
                    super.name = value;
                }
            }

            const b = new B();
            // `super` and `this` are the same object.
            B.prototype.setName.call(A.prototype, 1);
            b.setName(2);

            const c = new C();
            // The property is in the prototype of `super`, which is `this`.
            C.prototype.setOther.call(A.prototype, 3);
            C.prototype.setOther.call(B.prototype, 4);
            c.setOther(5);
        "#}),
        TestAction::assert_eq("A.prototype.name", 3),
        TestAction::assert_eq("B.prototype.name", 4),
        TestAction::assert_eq("b.name", 2),
        TestAction::assert_eq("c.name", 5),
        TestAction::assert("Object.hasOwn(b, 'name') && Object.hasOwn(c, 'name')"),
        TestAction::run(indoc! {r#"
            const prototype = [1, 2];
            const heir = {
                __proto__: prototype,
                setFirst(value) {
                    super[0] = value;
                },
            };
            heir.setFirst(9);
        "#}),
        TestAction::assert_eq("prototype.join()", js_string!("1,2")),
        TestAction::assert_eq("heir[0]", 9),
    ]);
}

#[test]
fn setter_that_becomes_undefined_refuses_a_value() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const set = (o, value) => { "use strict"; o.name = value; };
            const own = { get name() { return 1; }, set name(value) {} };
            const heir = Object.create(own);
            set(own, 2);
            set(own, 2);
            set(heir, 2);
            set(heir, 2);
            Object.defineProperty(own, "name", { set: undefined });
        "#}),
        TestAction::assert_native_error(
            "set(own, 3)",
            crate::JsNativeErrorKind::Type,
            "cannot set non-writable property: name",
        ),
        TestAction::assert_native_error(
            "set(heir, 3)",
            crate::JsNativeErrorKind::Type,
            "cannot set non-writable property: name",
        ),
    ]);
}

#[test]
fn getter_and_setter_that_change_the_object_leave_no_wrong_place() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const get = o => o.name;
            const make = () => ({ a: 1, get name() { delete this.a; return "name"; }, b: 2 });
            const o1 = make();
            get(o1);

            const p = { a: 1, get name() { delete p.a; return "name"; } };
            const o2 = Object.create(p);
            get(o2);

            const set = (o, value) => { o.name = value; };
            const seen = [];
            const o3 = { a: 1, set name(value) { delete this.a; seen.push(value); } };
            set(o3, 1);
            set(o3, 2);
        "#}),
        TestAction::assert_eq("get(o1)", js_string!("name")),
        TestAction::assert_eq("get(o2)", js_string!("name")),
        TestAction::assert_eq("seen.join()", js_string!("1,2")),
    ]);
}

#[test]
fn getter_and_setter_that_replace_the_prototype_leave_no_wrong_place() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const get = o => o.name;
            const other = { wrong: "wrong", name: "other" };
            const make = () => {
                const o = Object.create({ get name() { Object.setPrototypeOf(o, other); return "first"; } });
                return o;
            };
            const o1 = make(), o2 = make();
            const itself = { get name() { Object.setPrototypeOf(this, other); return "itself"; } };

            const set = (o, value) => { o.name = value; };
            const seen = [];
            const p = {
                wrong: "wrong",
                set wrongly(value) { seen.push("wrong"); },
                set name(value) { seen.push("p" + value); },
            };
            const o3 = Object.create({
                set name(value) { seen.push("first" + value); Object.setPrototypeOf(o3, p); },
            });
            set(o3, 1);
            set(o3, 2);
            set(o3, 3);
        "#}),
        TestAction::assert_eq(
            "[get(o1), get(o1), get(o2), get(o1), get(o2)].join()",
            js_string!("first,other,first,other,other"),
        ),
        TestAction::assert_eq(
            "[get(itself), get(itself), get(itself)].join()",
            js_string!("itself,itself,itself"),
        ),
        TestAction::assert_eq("seen.join()", js_string!("first1,p2,p3")),
    ]);
}

#[test]
fn lazy_getter_is_called_once() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            let calls = 0;
            const get = o => o.name;
            const twice = o => {
                calls = 0;
                return [get(o), get(o), get(o), calls].join();
            };

            // It replaces itself, or it defines a property in front of the prototype's.
            const itself = {
                before: "before",
                get name() { calls++; delete this.name; return this.name = "value " + calls; },
                after: "after",
            };
            class A {
                get name() {
                    calls++;
                    Object.defineProperty(this, "name", { value: "value " + calls });
                    return this.name;
                }
            }

            // The same for a setter.
            class B {
                set name(value) {
                    Object.defineProperty(this, "name", { value });
                }
            }
            const set = (o, value) => { "use strict"; o.name = value; };
            const b = new B();
            set(b, 1);
        "#}),
        TestAction::assert_eq("twice(itself)", js_string!("value 1,value 1,value 1,1")),
        TestAction::assert_eq("twice(new A())", js_string!("value 1,value 1,value 1,1")),
        TestAction::assert_eq("twice(new A())", js_string!("value 1,value 1,value 1,1")),
        TestAction::assert_native_error(
            "set(b, 2)",
            crate::JsNativeErrorKind::Type,
            "cannot set non-writable property: name",
        ),
        TestAction::assert_eq("b.name", 1),
    ]);
}

// `new Object()` and the built-in objects have shapes of their own, which are changed in place.
#[test]
fn object_with_a_unique_shape_gets_or_changes_a_property() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const text = o => o.toString();
            text(Math);
            text(Math);
            const before = text(Math);
            Math.toString = () => "own";

            const set = (o, value) => { o.name = value; };
            Reflect.name = 0;
            set(Reflect, 1);
            set(Reflect, 2);
            Object.defineProperty(Reflect, "name", { writable: false });
            set(Reflect, 3);

            const plain = new Object();
            text(plain);
            text(plain);
            plain.toString = () => "own";
            plain.name = 0;
            set(plain, 1);
            set(plain, 2);
            Object.freeze(plain);
            set(plain, 3);

            const call = f => f.call(null, 1, 2);
            call(Math.max);
            call(Math.max);
            Math.max.call = () => "own";
        "#}),
        TestAction::assert_eq("before", js_string!("[object Math]")),
        TestAction::assert_eq("text(Math)", js_string!("own")),
        TestAction::assert_eq("Reflect.name", 2),
        TestAction::assert_eq("text(plain)", js_string!("own")),
        TestAction::assert_eq("plain.name", 2),
        TestAction::assert_eq("call(Math.max)", js_string!("own")),
        TestAction::assert_eq("call(Math.min)", 1),
    ]);
}

#[test]
fn native_property_inline_cache() -> JsResult<()> {
    #[derive(Debug, Trace, Finalize, JsData)]
    struct Pair;

    impl NativeProperties for Pair {
        fn names(&self) -> &[JsString] {
            const NAMES: &[JsString] = &[js_string!("other"), js_string!("test")];
            NAMES
        }

        fn get(_: &JsObject<Self>, index: usize, _: &mut Context) -> JsResult<JsValue> {
            Ok(index.into())
        }

        fn set(_: &JsObject<Self>, _: usize, _: JsValue, _: &mut Context) -> JsResult<bool> {
            Ok(true)
        }
    }

    let context = &mut Context::default();
    let pairs = NativeObjectTemplate::new(None);
    let proxy = context.eval(Source::from_bytes("(o) => new Proxy(o, {})"))?;
    let proxy = proxy.as_object().unwrap();

    // The read `test` and the write: the entry, and the value of the call.
    for (source, expected) in [
        ("(function (o) { return o.test; })", JsValue::new(1)),
        ("(function (o) { o.test = 5; })", JsValue::undefined()),
    ] {
        let function = context.eval(Source::from_bytes(source))?;
        let (function, code) = get_codeblock(&function).unwrap();

        // An object that inherits the property isn't remembered, nor is a proxy: their shapes say nothing of the property.
        let heir = JsObject::from_proto_and_data(pairs.create(Pair), OrdinaryObject);
        let proxy = proxy.call(&JsValue::undefined(), &[pairs.create(Pair).into()], context)?;
        for object in [heir.into(), proxy] {
            let value = function.call(&JsValue::undefined(), &[object], context)?;
            assert_eq!(value, expected);
            assert_eq!(code.ic[0].entries.borrow().len(), 0, "{source}");
        }

        // One entry serves all objects of a template.
        for _ in 0..3 {
            let pair = pairs.create(Pair);
            let value = function.call(&JsValue::undefined(), &[pair.into()], context)?;
            assert_eq!(value, expected);
        }
        let entries = code.ic[0].entries.borrow();
        assert_eq!(entries.len(), 1, "{source}");
        assert_eq!(entries[0].slot.index, 1);
        assert!(entries[0].slot.attributes.contains(SlotAttributes::NATIVE));
        drop(entries);

        // An object whose shape has become its own has an entry of its own, which stays right when the object gets an ordinary
        // property, as such a shape changes in place.
        let single = pairs.create(Pair);
        while !single.borrow().shape().is_unique() {
            assert!(single.set_prototype(Some(JsObject::with_null_proto())));
        }
        let own = single.borrow().shape().clone();
        for adds in [false, true] {
            if adds {
                single.create_data_property(js_string!("more"), 7, context)?;
            }
            for _ in 0..2 {
                let value =
                    function.call(&JsValue::undefined(), &[single.clone().into()], context)?;
                assert_eq!(value, expected);
            }
        }
        assert_eq!(single.borrow().shape().to_addr_usize(), own.to_addr_usize());
        let entries = code.ic[0].entries.borrow();
        assert_eq!(entries.len(), 2, "{source}");
        assert_eq!(entries[1].slot.index, 1);
        assert!(entries[1].slot.attributes.contains(SlotAttributes::NATIVE));
    }

    Ok(())
}
