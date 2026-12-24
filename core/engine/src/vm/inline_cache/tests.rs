use boa_gc::Gc;
use boa_parser::Source;
use indoc::indoc;

use crate::{
    Context, JsObject, JsResult, JsValue, TestAction,
    builtins::{OrdinaryObject, function::OrdinaryFunction},
    js_string,
    object::{
        ObjectInitializer, internal_methods::InternalMethodPropertyContext,
        shape::slot::SlotAttributes,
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
