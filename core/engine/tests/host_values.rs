//! `HostHooks::is_same_host_value`: two objects of a host can be one value.

use boa_engine::{
    Context, JsData, JsObject, JsValue, Source,
    context::{ContextBuilder, HostHooks},
    js_string,
    property::Attribute,
};
use boa_gc::{Finalize, Trace};
use std::rc::Rc;

#[derive(Debug, PartialEq, Trace, Finalize, JsData)]
struct Color(u32);

struct Hooks;

impl HostHooks for Hooks {
    fn is_same_host_value(&self, x: &JsObject, y: &JsObject, _: &mut Context) -> bool {
        match (x.downcast_ref::<Color>(), y.downcast_ref::<Color>()) {
            (Some(x), Some(y)) => *x == *y,
            _ => false,
        }
    }
}

fn eval(mut context: Context, source: &str) -> bool {
    for (name, color) in [("red", 1), ("sameRed", 1), ("blue", 2)] {
        let color = JsObject::from_proto_and_data(None, Color(color));
        context
            .register_global_property(js_string!(name), color, Attribute::all())
            .expect("a fresh global");
    }
    let value = context.eval(Source::from_bytes(source)).expect(source);
    assert!(value.is_boolean(), "{source} is no boolean");
    value == JsValue::new(true)
}

fn with_hooks(source: &str) -> bool {
    let context = ContextBuilder::new().host_hooks(Rc::new(Hooks)).build();
    eval(context.expect("a context"), source)
}

#[test]
fn equal_host_values_are_equal() {
    for source in [
        "red == sameRed",
        "red === sameRed",
        "!(red != sameRed)",
        "!(red !== sameRed)",
        "Object.is(red, sameRed)",
        "[blue, red].indexOf(sameRed) === 1",
        "[red, blue].lastIndexOf(sameRed) === 0",
        "[blue, red].includes(sameRed)",
        "(() => { switch (red) { case blue: return false; case sameRed: return true; default: return false } })()",
    ] {
        assert!(with_hooks(source), "{source}");
        assert!(
            !eval(Context::default(), source),
            "{source}, without the hook"
        );
    }
}

#[cfg(feature = "experimental")]
#[test]
fn an_iterator_finds_an_equal_host_value() {
    assert!(with_hooks("[blue, red].values().includes(sameRed)"));
}

#[test]
fn other_objects_keep_their_identity() {
    for source in [
        "red != blue",
        "red !== blue",
        "red === red",
        "red !== {}",
        "({}) !== red",
        "({}) != ({})",
        "red !== null && red != undefined && red !== 1",
        "[blue, {}].indexOf(red) === -1",
        "new Set([red, sameRed]).size === 2",
        "!new Map([[red, 1]]).has(sameRed)",
    ] {
        assert!(with_hooks(source), "{source}");
        assert!(
            eval(Context::default(), source),
            "{source}, without the hook"
        );
    }
}
