use crate::{
    Context, JsArgs, JsExpect, JsNativeErrorKind, JsResult, JsValue, TestAction,
    builtins::function::{BoundFunction, OrdinaryFunction},
    error::JsNativeError,
    js_string,
    native_function::NativeFunction,
    object::{FunctionObjectBuilder, JsObject, builtins::JsArray},
    property::{Attribute, PropertyDescriptor},
    run_test_actions, run_test_actions_with,
};
use boa_gc::{Gc, GcRefCell, WeakGc};
use boa_macros::js_str;
use indoc::indoc;

#[allow(clippy::float_cmp)]
#[test]
fn arguments_object() {
    run_test_actions([
        TestAction::run(indoc! {r#"
                function jason(a, b) {
                    return arguments[0];
                }
            "#}),
        TestAction::assert_eq("jason(100, 6)", 100),
    ]);
}

#[test]
fn self_mutating_function_when_calling() {
    run_test_actions([
        TestAction::run(indoc! {r#"
                function x() {
                    x.y = 3;
                }
                x();
            "#}),
        TestAction::assert_eq("x.y", 3),
    ]);
}

#[test]
fn self_mutating_function_when_constructing() {
    run_test_actions([
        TestAction::run(indoc! {r#"
                function x() {
                    x.y = 3;
                }
                new x();
            "#}),
        TestAction::assert_eq("x.y", 3),
    ]);
}

#[test]
fn function_prototype() {
    run_test_actions([
        TestAction::assert_eq("Function.prototype.name", js_string!()),
        TestAction::assert_eq("Function.prototype.length", 0),
        TestAction::assert_eq("Function.prototype()", JsValue::undefined()),
        TestAction::assert_eq(
            "Function.prototype(1, '', new String(''))",
            JsValue::undefined(),
        ),
        TestAction::assert_native_error(
            "new Function.prototype()",
            JsNativeErrorKind::Type,
            "not a constructor",
        ),
    ]);
}

#[test]
fn function_prototype_call() {
    run_test_actions([TestAction::assert_eq(
        "Object.prototype.toString.call(new Error())",
        js_str!("[object Error]"),
    )]);
}

#[test]
fn function_prototype_call_throw() {
    run_test_actions([TestAction::assert_native_error(
        indoc! {r#"
            let call = Function.prototype.call;
            call(call)
        "#},
        JsNativeErrorKind::Type,
        "undefined is not a function",
    )]);
}

#[test]
fn function_prototype_call_multiple_args() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            function f(a, b) {
                this.a = a;
                this.b = b;
            }
            let o = {a: 0, b: 0};
            f.call(o, 1, 2);
        "#}),
        TestAction::assert_eq("o.a", 1),
        TestAction::assert_eq("o.b", 2),
    ]);
}

#[test]
fn function_prototype_apply() {
    run_test_actions([
        TestAction::run("const numbers = [6, 7, 3, 4, 2]"),
        TestAction::assert_eq("Math.max.apply(null, numbers)", 7),
        TestAction::assert_eq("Math.min.apply(null, numbers)", 2),
    ]);
}

#[test]
fn function_prototype_apply_on_object() {
    run_test_actions([
        TestAction::run(indoc! {r#"
                function f(a, b) {
                    this.a = a;
                    this.b = b;
                }
                let o = {a: 0, b: 0};
                f.apply(o, [1, 2]);
            "#}),
        TestAction::assert_eq("o.a", 1),
        TestAction::assert_eq("o.b", 2),
    ]);
}

#[test]
fn closure_capture_clone() {
    run_test_actions([
        TestAction::inspect_context(|ctx| {
            let string = js_string!("Hello");
            let object = JsObject::with_object_proto(ctx.intrinsics());
            object
                .define_property_or_throw(
                    js_string!("key"),
                    PropertyDescriptor::builder()
                        .value(js_string!(" world!"))
                        .writable(false)
                        .enumerable(false)
                        .configurable(false),
                    ctx,
                )
                .unwrap();

            let func = FunctionObjectBuilder::new(
                ctx.realm(),
                NativeFunction::from_copy_closure_with_captures(
                    |_, _, captures, context| {
                        let (string, object) = &captures;

                        let hw = js_string!(
                            string,
                            &object
                                .__get_own_property__(
                                    &js_string!("key").into(),
                                    &mut context.into()
                                )?
                                .and_then(|prop| prop.value().and_then(JsValue::as_string))
                                .ok_or_else(
                                    || JsNativeError::typ().with_message("invalid `key` property")
                                )?
                        );
                        Ok(hw.into())
                    },
                    (string, object),
                ),
            )
            .name(js_str!("closure"))
            .build();

            ctx.register_global_property(js_str!("closure"), func, Attribute::default())
                .unwrap();
        }),
        TestAction::assert_eq("closure()", js_str!("Hello world!")),
    ]);
}

/// Registers `made`. A call returns `[this, argument]`. `new` stores its `new.target` in `target`,
/// collects the garbage, and returns its argument, throws a `RangeError` for the argument "throw", or
/// returns what only its captures hold for the argument "kept".
fn register_function_with_construct() -> TestAction {
    TestAction::inspect_context(|ctx| {
        let call = NativeFunction::from_fn_ptr(|this, args, ctx| {
            let argument = args.get_or_undefined(0).clone();
            Ok(JsArray::from_iter([this.clone(), argument], ctx).into())
        });
        let kept = JsObject::with_object_proto(ctx.intrinsics());
        kept.create_data_property_or_throw(js_string!("n"), 7, ctx)
            .unwrap();
        let construct = NativeFunction::from_copy_closure_with_captures(
            |new_target, args, kept: &JsObject, ctx| {
                let target = js_string!("target");
                ctx.global_object()
                    .set(target, new_target.clone(), true, ctx)?;
                boa_gc::force_collect();
                let argument = args.get_or_undefined(0);
                match argument.as_string() {
                    Some(text) if text == js_str!("throw") => Err(JsNativeError::range()
                        .with_message("the constructor threw")
                        .into()),
                    Some(text) if text == js_str!("kept") => Ok(kept.clone().into()),
                    _ => Ok(argument.clone()),
                }
            },
            kept,
        );
        let made = FunctionObjectBuilder::new(ctx.realm(), call)
            .construct(construct)
            .name(js_str!("made"))
            .length(1)
            .build();
        ctx.register_global_property(js_str!("made"), made, Attribute::all())
            .unwrap();
        ctx.register_global_property(js_str!("target"), JsValue::undefined(), Attribute::all())
            .unwrap();
    })
}

#[test]
fn native_function_with_construct_is_called_with_its_this() {
    run_test_actions([
        register_function_with_construct(),
        TestAction::assert("const holder = { made }; holder.made(1)[0] === holder"),
        TestAction::assert("made(1)[0] === undefined && made(1)[1] === 1"),
        TestAction::assert("made.call('receiver')[0] === 'receiver'"),
        TestAction::assert("made.bind(holder)(2)[0] === holder"),
        TestAction::assert("[3].map(made, holder)[0][0] === holder"),
        TestAction::assert("target === undefined"),
    ]);
}

#[test]
fn native_function_with_construct_constructs() {
    run_test_actions([
        register_function_with_construct(),
        // No `prototype` yet: `Object.prototype` stands in.
        TestAction::assert("Object.getPrototypeOf(new made()) === Object.prototype"),
        TestAction::assert("target === made"),
        TestAction::run("made.prototype = { kind: 'k', constructor: made }"),
        TestAction::assert("new made() instanceof made && new made().kind === 'k'"),
        // An object is the result, a primitive isn't.
        TestAction::assert("const own = []; new made(own) === own"),
        TestAction::assert("typeof new made(5) === 'object' && new made(5).kind === 'k'"),
        TestAction::assert("new made('kept').n === 7"),
        TestAction::assert_native_error(
            "new made('throw')",
            JsNativeErrorKind::Range,
            "the constructor threw",
        ),
        TestAction::assert("made(1)[1] === 1"),
    ]);
}

/// The `prototype` is read once, after `construct`, and only for an object to be made.
#[test]
fn native_function_with_construct_reads_the_prototype_last() {
    run_test_actions([
        register_function_with_construct(),
        TestAction::run(indoc! {r#"
                const proto = {}, own = {}, read = [];
                Object.defineProperty(made, "prototype", {
                    get() { read.push(target === made); return proto; }
                });
            "#}),
        TestAction::assert("new made(own) === own"),
        TestAction::assert_native_error(
            "new made('throw')",
            JsNativeErrorKind::Range,
            "the constructor threw",
        ),
        TestAction::assert("read.length === 0"),
        TestAction::run("target = undefined"),
        TestAction::assert("Object.getPrototypeOf(new made(5)) === proto"),
        TestAction::assert("read.join() === 'true'"),
    ]);
}

#[test]
fn native_function_with_construct_gets_the_new_target() {
    run_test_actions([
        register_function_with_construct(),
        TestAction::run(indoc! {r#"
                made.prototype = { kind: "k" };
                class Sub extends made {
                    constructor() {
                        super(5);
                        this.own = this.kind;
                    }
                    twice() { return this.own + this.own; }
                }
                function Other() {}
            "#}),
        TestAction::assert("new Sub() instanceof Sub && new Sub() instanceof made"),
        TestAction::assert("new Sub().twice() === 'kk' && target === Sub"),
        TestAction::assert("Reflect.construct(made, [], Other) instanceof Other"),
        TestAction::assert("target === Other"),
        TestAction::assert("const bound = made.bind(null, 'kept'); new bound().n === 7"),
        TestAction::assert("target === made"),
        TestAction::assert("new (made.bind(null))() instanceof made.bind(null)"),
    ]);
}

#[test]
fn native_function_takes_the_later_of_constructor_and_construct() {
    run_test_actions([
        TestAction::inspect_context(|ctx| {
            let call = NativeFunction::from_fn_ptr(|this, _, ctx| {
                Ok(JsArray::from_iter([js_string!("call").into(), this.clone()], ctx).into())
            });
            let construct = NativeFunction::from_fn_ptr(|this, _, ctx| {
                Ok(JsArray::from_iter([js_string!("construct").into(), this.clone()], ctx).into())
            });
            let realm = ctx.realm().clone();
            let builder = || FunctionObjectBuilder::new(&realm, call.clone());
            let own = builder().constructor(true).construct(construct.clone());
            let shared = builder().construct(construct.clone()).constructor(true);
            let none = builder().construct(construct.clone()).constructor(false);
            let again = builder().constructor(false).construct(construct.clone());
            for (name, function) in [
                (js_str!("own"), own),
                (js_str!("shared"), shared),
                (js_str!("none"), none),
                (js_str!("again"), again),
            ] {
                ctx.register_global_property(name, function.build(), Attribute::all())
                    .unwrap();
            }
        }),
        TestAction::run(indoc! {r#"
                const holder = { own, shared, none, again };
                const is = (result, name, value) => result[0] === name && result[1] === value;
            "#}),
        TestAction::assert("is(new own(), 'construct', own) && is(holder.own(), 'call', holder)"),
        TestAction::assert("is(new again(), 'construct', again)"),
        TestAction::assert("is(holder.again(), 'call', holder)"),
        TestAction::assert("is(new shared(), 'call', shared)"),
        TestAction::assert("is(holder.shared(), 'call', undefined)"),
        TestAction::assert("is(holder.none(), 'call', holder)"),
        TestAction::assert_native_error("new none()", JsNativeErrorKind::Type, "not a constructor"),
    ]);
}

/// The captures of `construct` hold the function: the collector sees the cycle.
#[test]
fn native_function_with_construct_is_collected() {
    let context = &mut Context::default();
    let own = Gc::new(GcRefCell::new(None::<JsObject>));
    let weak = WeakGc::new(&own);
    let function = || NativeFunction::from_fn_ptr(|_, _, _| Ok(JsValue::undefined()));
    let made = FunctionObjectBuilder::new(context.realm(), function())
        .construct(NativeFunction::from_copy_closure_with_captures(
            |_, _, _, _| Ok(JsValue::undefined()),
            own.clone(),
        ))
        .build();
    *own.borrow_mut() = Some(made.into());
    drop(own);
    boa_gc::force_collect();
    assert!(weak.upgrade().is_none());
}

#[test]
fn function_constructor_early_errors_super() {
    run_test_actions([
        TestAction::assert_native_error(
            "Function('super()')()",
            JsNativeErrorKind::Syntax,
            "invalid `super` call",
        ),
        TestAction::assert_native_error(
            "Function('super.a')()",
            JsNativeErrorKind::Syntax,
            "invalid `super` reference",
        ),
    ]);
}

/// The body of the function sees the global environment, not the `with` that it's made in.
#[test]
fn function_constructor_in_a_with_statement() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            var name = "global";
            const bodies = {
                "const f = () => name; return f()": "global",
                "function f() { return name; } return f()": "global",
                "let f = g; return f()": "argument",
                "return g()": "argument",
                "return (h => h())(g)": "argument",
                "return g?.()": "argument",
                "const f = function () { return this; }; return String(f() === globalThis)": "true",
                "with ({ f() { return this.name; }, name: 'inner' }) { return f(); }": "inner",
                "const f = () => name; with ({ name: 'inner' }) { return f(); }": "global",
                "return eval('const f = () => name; f()')": "global",
                "return new Function('const f = () => name; return f()')()": "global",
                "return typeof hidden": "undefined",
            };

            const wrong = [];
            const kinds = [
                [Function, value => value],
                [(function* () {}).constructor, value => value.next().value],
            ];
            with ({ name: "outer", hidden: 1 }) {
                for (const [body, wanted] of Object.entries(bodies)) {
                    for (const [constructor, result] of kinds) {
                        const got = result(new constructor("g", body)(() => "argument"));
                        if (got !== wanted) wrong.push(`${constructor.name}: ${body}: ${got}`);
                    }
                }
            }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
    ]);
}

/// A native function learns from a function that it is given which `with` statements enclose it
/// where it was written, whoever hands it over, and without calling it.
#[test]
fn with_objects_of_a_function() {
    fn names(function: &JsObject, context: &mut Context) -> JsResult<JsValue> {
        let target = function
            .downcast_ref::<BoundFunction>()
            .map(|bound| bound.target_function().clone());
        if let Some(target) = target {
            return names(&target, context);
        }
        let objects: Option<Vec<JsObject>> = function
            .downcast_ref::<OrdinaryFunction>()
            .map(|function| function.with_objects().cloned().collect());
        let Some(objects) = objects else {
            return Ok(js_string!("no closure").into());
        };
        let mut names = Vec::new();
        for object in objects {
            let name = object.get(js_string!("name"), context)?;
            names.push(name.to_string(context)?.to_std_string_escaped());
        }
        Ok(js_string!(names.join(" in ")).into())
    }

    let context = &mut Context::default();
    context
        .register_global_callable(
            js_string!("scopesOf"),
            1,
            NativeFunction::from_copy_closure(|_, args, context| {
                let function = args
                    .get_or_undefined(0)
                    .as_object()
                    .js_expect("a function")?;
                names(&function, context)
            }),
        )
        .unwrap();
    run_test_actions_with(
        [
            TestAction::run(indoc! {r#"
                var a = { name: "a" }, b = { name: "b" };
                var closure, arrow, method, getter, generator, asynchronous, both;
                var asyncGenerator, theClass, strict, bound, boundTwice, made, evaluated;
                var declaredByEval, strictEval, inField, inStatic, hidden, derived, inDefault, named;
                var within, makes, inMethod, setter, awaits, blockOf;
                with (a) {
                    closure = function () {};
                    arrow = () => {};
                    method = { m() {} }.m;
                    makes = { m() { return () => {}; } };
                    setter = Object.getOwnPropertyDescriptor({ set s(v) {} }, "s").set;
                    awaits = async function () {};
                    { function inBlock() {} blockOf = inBlock; }
                    getter = Object.getOwnPropertyDescriptor({ get g() { return 1; } }, "g").get;
                    generator = function* () {};
                    asynchronous = async () => {};
                    asyncGenerator = async function* () {};
                    theClass = class {};
                    strict = function () { "use strict"; };
                    bound = closure.bind(b, 1);
                    boundTwice = bound.bind(b);
                    made = new Function("return 1");
                    evaluated = eval("() => {}");
                    eval("function byEval() {} declaredByEval = byEval;");
                    strictEval = eval("'use strict'; (function () {})");
                    inField = new (class { f = () => {}; })().f;
                    class Parts {
                        static { inStatic = () => {}; }
                        #hidden() {}
                        get() { return this.#hidden; }
                    }
                    hidden = new Parts().get();
                    derived = class extends Parts {};
                    inDefault = (function (f = () => {}) { return f; })();
                    named = (function itself() { return itself; })();
                    within = function () { with (b) { return scopesOf(() => {}); } };
                    with (b) { both = () => {}; }
                }
                b.borrowed = method;
                // Made while a method runs that is called from outside of the statement.
                with (b) { inMethod = makes.m(); }
                function declared() {}
                function inB(f) { with (b) { return scopesOf(f); } }
            "#}),
            TestAction::assert_eq("scopesOf(closure)", js_str!("a")),
            // Asked in another scope than the one it was written in.
            TestAction::assert_eq("inB(closure)", js_str!("a")),
            TestAction::assert_eq("inB(arrow)", js_str!("a")),
            TestAction::assert_eq("inB(method)", js_str!("a")),
            TestAction::assert_eq("inB(inMethod)", js_str!("a")),
            TestAction::assert_eq("inB(getter)", js_str!("a")),
            TestAction::assert_eq("inB(setter)", js_str!("a")),
            TestAction::assert_eq("inB(awaits)", js_str!("a")),
            TestAction::assert_eq("inB(blockOf)", js_str!("a")),
            TestAction::assert_eq("inB(generator)", js_str!("a")),
            TestAction::assert_eq("inB(asynchronous)", js_str!("a")),
            TestAction::assert_eq("inB(asyncGenerator)", js_str!("a")),
            TestAction::assert_eq("inB(theClass)", js_str!("a")),
            TestAction::assert_eq("inB(strict)", js_str!("a")),
            TestAction::assert_eq("inB(evaluated)", js_str!("a")),
            TestAction::assert_eq("inB(both)", js_str!("b in a")),
            TestAction::assert_eq("inB(declaredByEval)", js_str!("a")),
            TestAction::assert_eq("inB(strictEval)", js_str!("a")),
            TestAction::assert_eq("inB(inField)", js_str!("a")),
            TestAction::assert_eq("inB(inStatic)", js_str!("a")),
            TestAction::assert_eq("inB(hidden)", js_str!("a")),
            TestAction::assert_eq("inB(derived)", js_str!("a")),
            TestAction::assert_eq("inB(inDefault)", js_str!("a")),
            TestAction::assert_eq("inB(named)", js_str!("a")),
            // Another object's method now, and written where it was.
            TestAction::assert_eq("inB(b.borrowed)", js_str!("a")),
            // A statement of its own body is around what is written in it, not around itself.
            TestAction::assert_eq("inB(within)", js_str!("a")),
            TestAction::assert_eq("within()", js_str!("b in a")),
            // A bound function is asked for its target.
            TestAction::assert_eq("inB(bound)", js_str!("a")),
            TestAction::assert_eq("inB(boundTwice)", js_str!("a")),
            // Written in no `with` statement, or not in a script at all.
            TestAction::assert_eq("inB(declared)", js_str!("")),
            TestAction::assert_eq("inB(made)", js_str!("")),
            TestAction::assert_eq("inB(Math.max)", js_str!("no closure")),
            // Nor does a `Proxy` tell for its target.
            TestAction::assert_eq("inB(new Proxy(closure, {}))", js_str!("no closure")),
        ],
        context,
    );
}
