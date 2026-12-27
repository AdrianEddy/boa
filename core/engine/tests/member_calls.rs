//! `HostHooks::call_member_that_is_no_function`: a host's object holds a member that a script can call through the object only.

use std::rc::Rc;

use boa_engine::{
    Context, JsData, JsNativeError, JsObject, JsResult, JsValue, Source, Trace,
    context::{ContextBuilder, HostHooks},
    js_string,
    property::Attribute,
};
use boa_gc::Finalize;

/// A bell belongs to an object, and rings when it is called through that object.
#[derive(Debug, Trace, Finalize, JsData)]
struct Bell {
    owner: JsObject,
}

struct Bells;

impl HostHooks for Bells {
    fn call_member_that_is_no_function(
        &self,
        value: &JsValue,
        this: &JsValue,
        arguments: &[JsValue],
        context: &mut Context,
    ) -> Option<JsResult<JsValue>> {
        let value = value.as_object()?;
        let bell = value.downcast_ref::<Bell>()?;
        if !JsObject::equals(&this.as_object()?, &bell.owner) {
            return None;
        }
        // An argument that can't be converted ends the call, and the conversion can run a script.
        Some((|| {
            let mut sum = 0.0;
            for argument in arguments {
                sum += argument.to_number(context)?;
            }
            if sum < 0.0 {
                return Err(JsNativeError::range().with_message("no such bell").into());
            }
            Ok(js_string!(format!("rang {} {sum}", arguments.len())).into())
        })())
    }
}

/// A context whose global `o` has a bell with the name `bell`, and `plain` has none of its own.
fn new_context(hooks: bool) -> Context {
    let builder = ContextBuilder::new();
    let mut context = if hooks {
        builder.host_hooks(Rc::new(Bells)).build()
    } else {
        builder.build()
    }
    .expect("a context");
    let owner = JsObject::with_object_proto(context.intrinsics());
    let bell = JsObject::from_proto_and_data(
        None,
        Bell {
            owner: owner.clone(),
        },
    );
    owner
        .set(js_string!("bell"), bell, true, &mut context)
        .expect("a new property");
    context
        .register_global_property(js_string!("o"), owner, Attribute::all())
        .expect("a new global name");
    context
}

fn run(source: &str, context: &mut Context) -> String {
    let source = format!(
        "(() => {{ try {{ return String({source}) }} catch (e) {{ return e.name + ': ' + e.message }} }})()"
    );
    let result = context
        .eval(Source::from_bytes(&source))
        .expect("every error is caught");
    result.display().to_string()
}

const REFUSED: &str = r#""TypeError: not a callable function""#;

#[test]
fn a_member_with_its_name_written_out_asks_the_host() {
    let context = &mut new_context(true);
    for source in [
        "o.bell(3)",
        "o['bell'](3)",
        "o['b\\u0065ll'](3)",
        "(o.bell)(3)",
        "((o['bell']))(3)",
        "(o)['bell'](3)",
        "o.bell?.(3)",
        "(o.bell)?.(3)",
        "o['bell']?.(3)",
        "o?.bell(3)",
        "o?.bell?.(3)",
        "o?.['bell'](3)",
        "(o?.bell)(3)",
        "(o?.bell)?.(3)",
        "({ o }).o.bell(3)",
        "({ o })?.o.bell(3)",
        "(() => o)().bell(3)",
        "[o].map(p => p.bell(3))[0]",
        "eval('o.bell(3)')",
    ] {
        assert_eq!(run(source, context), r#""rang 1 3""#, "{source}");
    }
    for (source, expected) in [
        ("o.bell()", r#""rang 0 0""#),
        ("o.bell(1, 2, 3)", r#""rang 3 6""#),
        ("o.bell(o.bell.length, 1)", r#""rang 2 NaN""#),
        ("[o.bell(1), o.bell(2)]", r#""rang 1 1,rang 1 2""#),
        ("delete o.bell?.(1)", r#""true""#),
        ("delete o?.bell(1)", r#""true""#),
        // The host's own error is the script's, and what was on the stack around the call is still there.
        ("1 + o.bell(-1)", r#""RangeError: no such bell""#),
        (
            "((a, b) => { try { o.bell(-1) } catch {} return a + b + o.bell(b) })(1, 2)",
            r#""3rang 1 2""#,
        ),
        (
            "o.bell({ valueOf: () => o.bell.nothing ?? 4 })",
            r#""rang 1 4""#,
        ),
        ("typeof o.bell", r#""object""#),
        // In a frame that can be left and entered again.
        (
            "[...(function* () { yield 1 + o.bell(3); try { yield o.bell(-1) } catch (e) { yield e.name } })()]",
            r#""1rang 1 3,RangeError""#,
        ),
        (
            "(() => { const got = []; (async () => { got.push(1 + o.bell(3)); try { o.bell(-1) } catch (e) { got.push(e.name) } })(); return got })()",
            r#""1rang 1 3,RangeError""#,
        ),
    ] {
        assert_eq!(run(source, context), expected, "{source}");
    }
}

#[test]
fn every_other_call_is_refused() {
    let context = &mut new_context(true);
    for source in [
        // It isn't called through an object.
        "(bell => bell(3))(o.bell)",
        "(0, o.bell)(3)",
        "(o.bell || 1)(3)",
        "(() => { with (o) return bell(3) })()",
        "o.bell`3`",
        "(o.bell)`3`",
        "[3].map(o.bell)",
        "Function.prototype.call.call(o.bell, o, 3)",
        "Reflect.apply(o.bell, o, [3])",
        // The key is worked out.
        "o['be' + 'll'](3)",
        "o?.['be' + 'll'](3)",
        "o['be' + 'll']?.(3)",
        "o[true ? 'bell' : ''](3)",
        "o[('bell')](3)",
        "o[(0, 'bell')](3)",
        "(() => { const key = 'bell'; return o[key](3) })()",
        "(key => o[key](3))('bell')",
        "o?.[(() => 'bell')()](3)",
        "o[`bell`](3)",
        "o.bell(...[3])",
        "o.bell?.(...[3])",
        // It is another object's bell.
        "({ bell: o.bell }).bell(3)",
        "Object.create(o).bell(3)",
        "new Proxy(o, {}).bell(3)",
        "({ __proto__: o, run() { return super.bell(3) } }).run()",
        // It is no bell.
        "o.nothing(3)",
        "o.bell.nothing(3)",
        "'text'.length(3)",
        "o.bell(3)(4)",
    ] {
        let refused = run(source, context);
        assert!(
            refused.starts_with(r#""TypeError: "#),
            "{source}: {refused}"
        );
    }
    assert_eq!(
        run("new o.bell(3)", context),
        r#""TypeError: not a constructor""#
    );
    // Without the hook the member is refused as ever.
    let context = &mut new_context(false);
    for source in ["o.bell(3)", "o['bell']?.(3)", "o?.nothing(3)"] {
        assert_eq!(run(source, context), REFUSED, "{source}");
    }
}
