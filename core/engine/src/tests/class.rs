use crate::{TestAction, run_test_actions};
use boa_macros::js_str;
use indoc::indoc;

#[test]
fn class_field_initializer_name_static() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            class C {
                static a = function() {};
                static ["b"] = function() {};
                static #c = function() {};
                static c = this.#c
            }
        "#}),
        TestAction::assert_eq("C.a.name", js_str!("a")),
        TestAction::assert_eq("C.b.name", js_str!("b")),
        TestAction::assert_eq("C.c.name", js_str!("#c")),
    ]);
}

#[test]
fn class_field_initializer_name() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            class C {
                a = function() {};
                ["b"] = function() {};
                #c = function() {};
                c = this.#c
            }
            let c = new C();
        "#}),
        TestAction::assert_eq("c.a.name", js_str!("a")),
        TestAction::assert_eq("c.b.name", js_str!("b")),
        TestAction::assert_eq("c.c.name", js_str!("#c")),
    ]);
}

#[test]
fn class_superclass_from_regex_error() {
    run_test_actions([TestAction::assert_native_error(
        "class A extends /=/ {}",
        crate::JsNativeErrorKind::Type,
        "superclass must be a constructor",
    )]);
}

// https://github.com/boa-dev/boa/issues/3055
#[test]
fn class_can_access_super_from_static_initializer() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            class a {
                static field = "super field";
            }

            class b extends a {
                static #field = super.field;
                static get field() {
                    return this.#field;
                }
            }

            class c extends a {
                static field = super.field;
            }

        "#}),
        TestAction::assert_eq("a.field", js_str!("super field")),
        TestAction::assert_eq("b.field", js_str!("super field")),
        TestAction::assert_eq("c.field", js_str!("super field")),
    ]);
}

// https://github.com/boa-dev/boa/issues/4400
#[test]
fn class_in_constructor() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            class C {
                constructor() {
                    class D {}
                    this.v = D.name.toString()
                }
            }
            let c = new C()

        "#}),
        TestAction::assert_eq("c.v", js_str!("D")),
    ]);
}

// https://github.com/boa-dev/boa/issues/4555
#[test]
fn nested_class_in_class_expression_constructor() {
    run_test_actions([TestAction::run(
        "new (class { constructor() { class D {} } })();",
    )]);
}

// https://github.com/boa-dev/boa/issues/4555
#[test]
fn nested_class_in_static_block() {
    run_test_actions([TestAction::run("(class { static { class D {} } });")]);
}

#[test]
fn property_initializer_reference_escaped_variable() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            function run() {
                const x = "D";
                class C {
                    a = x;
                    static b = x;
                    #c = x;
                    static #d = x;

                    getC() { return this.#c }
                    static getD() { return C.#d }
                }
                return C
            }
            var Z = run();
            var z = new Z();
        "#}),
        TestAction::assert_eq("z.a", js_str!("D")),
        TestAction::assert_eq("Z.b", js_str!("D")),
        TestAction::assert_eq("z.getC()", js_str!("D")),
        TestAction::assert_eq("Z.getD()", js_str!("D")),
    ]);
}

#[test]
fn private_field_initializer_reference_non_escaped_variable() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            function outer() {
                let x = 1;
                class C {
                    #p = x;
                    m() { return this.#p; }
                }
                return new C().m();
            }
        "#}),
        TestAction::assert_eq("outer()", 1),
    ]);
}

// https://github.com/boa-dev/boa/issues/4605
#[test]
fn class_boolean_literal_method_names() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            class A {
                true() { return 1; }
                false() { return 2; }
                null() { return 3; }
            }
            var a = new A();
        "#}),
        TestAction::assert_eq("a.true()", 1),
        TestAction::assert_eq("a.false()", 2),
        TestAction::assert_eq("a.null()", 3),
    ]);
}

// https://github.com/boa-dev/boa/issues/4605
#[test]
fn class_boolean_literal_static_method_names() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            class B {
                static true() { return 10; }
                static false() { return 20; }
            }
        "#}),
        TestAction::assert_eq("B.true()", 10),
        TestAction::assert_eq("B.false()", 20),
    ]);
}

// https://github.com/boa-dev/boa/issues/4605
#[test]
fn class_boolean_literal_getter_setter_names() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            class C {
                get true() { return this._true; }
                set true(v) { this._true = v; }
                get false() { return this._false; }
                set false(v) { this._false = v; }
            }
            var c = new C();
            c.true = 42;
            c.false = 84;
        "#}),
        TestAction::assert_eq("c.true", 42),
        TestAction::assert_eq("c.false", 84),
    ]);
}

/// The name of an element belongs to the code around the class, with everything that a function in it can reach.
#[test]
fn computed_name_of_a_class_element() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const elements = [
                "[KEY]() { return 7; }",
                "get [KEY]() { return 7; }",
                "set [KEY](value) { }",
                "*[KEY]() { yield 7; }",
                "async [KEY]() { return 7; }",
                "async *[KEY]() { yield 7; }",
                "[KEY] = 7;",
            ];
            const keys = [
                "'a'",
                "k",
                "(() => k)()",
                "(x => x)('a')",
                "(function (x) { return x; })('a')",
                "['a'].map(x => x)[0]",
                "(x => { const y = x; return () => y; })('a')()",
                "(class { static [(x => x)('b')]() { return 'a'; } }).b()",
                "({ [(x => x)('b')]() { return 'a'; } }).b()",
                "eval(\"'a'\")",
                "eval('(x => x)(k)')",
                "arguments[0]",
                "this.k",
                "super.k",
                "(() => super.k && this.k)()",
                "yield",
                "l = 'a'",
                "`${(x => x)(k)}`",
            ];
            class Base { get k() { return "a"; } }
            const run = text => {
                const Test = new Function("Base", `return class extends Base { *test() { const k = "a"; let l; ${text} } }`)(Base);
                const running = new Test().test("a");
                let step = running.next();
                while (!step.done) step = running.next("a");
                return step.value;
            };

            const wrong = [];
            let count = 0;
            for (const element of elements) {
                for (const place of ["", "static "]) {
                    for (const heritage of ["", "extends Base "]) {
                        for (const key of keys) {
                            const text = `class C ${heritage}{ ${place}${element.replace("KEY", key)} after() { return k; } }`;
                            const of = place ? "C" : element.includes("=") ? "new C()" : "C.prototype";
                            count += 1;
                            let got;
                            try {
                                got = run(`${text} return [Object.hasOwn(${of}, "a"), new C().after(), k].join();`);
                            } catch (e) {
                                got = e.name;
                            }
                            if (got !== "true,a,a") wrong.push(`${text}: ${got}`);
                        }
                    }
                }
            }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 7 * 2 * 2 * 18),
    ]);
}

/// A constructor of a class with a heritage can only return an object or undefined, whether it has used `this` or not. Any other
/// constructor ignores a primitive.
#[test]
fn what_a_constructor_returns() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const derived = {
                "super(); return 1": "TypeError", "super(); this.x = 1; return 1": "TypeError", "super(); if (this) return 0": "TypeError",
                "super(); this.x = 1; return null": "TypeError", "super(); this.x = 1; return 'text'": "TypeError", "super(); this.x = 1; return Symbol()": "TypeError",
                "super(); try { return 1 } finally { this.x = 1 }": "TypeError", "super(); this.x = 1; try { return 1 } catch { return {} }": "TypeError",
                "this === 1; super()": "ReferenceError", "return 1; super()": "TypeError", "return; super()": "ReferenceError",
                "(() => super())(); this.x = 1; return 1": "TypeError", "super(); eval('this.x = 1'); return 1": "TypeError",
                "super(); this.x = 1": "x", "super(); this.x = 1; return": "x", "super(); this.x = 1; return undefined": "x", "super(); this.x = 1; return void 1": "x",
                "super(); this.x = 1; return { y: 1 }": "y", "return { y: 1 }; super()": "y", "super(); this.x = 1; try { return 1 } finally { return { y: 1 } }": "y",
                "super(); this.x = 1; try { return 1 } finally { throw 2 }": "threw 2",
            };
            const base = {
                "return 1": "", "this.x = 1; return 1": "x", "this.x = 1; return null": "x", "this.x = 1; return Symbol()": "x", "this.x = 1": "x", "this.x = 1; return": "x",
                "this.x = 1; return { y: 1 }": "y", "this.x = 1; try { return 1 } finally { throw 2 }": "threw 2",
            };
            const kinds = [
                [derived, body => `new (class extends Object { constructor() { ${body} } })()`],
                [derived, body => `new (class extends (class {}) { constructor() { ${body} } })()`],
                [derived, body => `new (class extends (function () {}) { constructor() { ${body} } })()`],
                [derived, body => `Reflect.construct(class extends Object { constructor() { ${body} } }, [])`],
                [derived, body => `Reflect.construct(class extends Object { constructor() { ${body} } }, [], Object)`],
                [base, body => `new (class { constructor() { ${body} } })()`],
                [base, body => `new (function () { ${body} })()`],
                [base, body => `Reflect.construct(function () { ${body} }, [], class extends Object {})`],
            ];
            const wrong = [];
            let count = 0;
            for (const [bodies, make] of kinds)
                for (const [body, wanted] of Object.entries(bodies)) {
                    count += 1;
                    let got;
                    try {
                        const made = new Function(`return ${make(body)}`)();
                        got = made === Object(made) ? Object.keys(made).join() : `returned ${String(made)}`;
                    } catch (e) { got = e.name ?? `threw ${e}` }
                    if (got !== wanted) wrong.push(`${make(body)}: ${got}`);
                }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 5 * 21 + 3 * 8),
    ]);
}
