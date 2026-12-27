use crate::{
    Context, JsNativeErrorKind, JsString, JsValue, NativeFunction, TestAction, js_string,
    run_test_actions,
};
use boa_macros::js_str;
use indoc::indoc;

#[test]
fn property_accessor_member_expression_dot_notation_on_string_literal() {
    run_test_actions([TestAction::assert_eq(
        "typeof 'asd'.matchAll",
        js_str!("function"),
    )]);
}

#[test]
fn property_accessor_member_expression_bracket_notation_on_string_literal() {
    run_test_actions([TestAction::assert_eq(
        "typeof 'asd'['matchAll']",
        js_str!("function"),
    )]);
}

#[test]
fn short_circuit_evaluation() {
    run_test_actions([
        // OR operation
        TestAction::assert("true || true"),
        TestAction::assert("true || false"),
        TestAction::assert("false || true"),
        TestAction::assert("!(false || false)"),
        // short circuiting OR.
        TestAction::assert_eq(
            indoc! {r#"
                function add_one_a(counter) {
                    counter.value += 1;
                    return true;
                }
                let counter_a = { value: 0 };
                add_one_a(counter_a) || add_one_a(counter_a);
                counter_a.value
            "#},
            1,
        ),
        TestAction::assert_eq(
            indoc! {r#"
                function add_one_b(counter) {
                    counter.value += 1;
                    return false;
                }
                let counter_b = { value: 0 };
                add_one_b(counter_b) || add_one_b(counter_b);
                counter_b.value
            "#},
            2,
        ),
        // AND operation
        TestAction::assert("true && true"),
        TestAction::assert("!(true && false)"),
        TestAction::assert("!(false && true)"),
        TestAction::assert("!(false && false)"),
        // short circuiting AND
        TestAction::assert_eq(
            indoc! {r#"
                function add_one_c(counter) {
                    counter.value += 1;
                    return true;
                }
                let counter_c = { value: 0 };
                add_one_c(counter_c) && add_one_c(counter_c);
                counter_c.value
            "#},
            2,
        ),
        TestAction::assert_eq(
            indoc! {r#"
                function add_one_d(counter) {
                    counter.value += 1;
                    return false;
                }
                let counter_d = { value: 0 };
                add_one_d(counter_d) && add_one_d(counter_d);
                counter_d.value
            "#},
            1,
        ),
    ]);
}

#[test]
fn tilde_operator() {
    run_test_actions([
        // float
        TestAction::assert_eq("~(-1.2)", 0),
        // numeric
        TestAction::assert_eq("~1789", -1790),
        // nan
        TestAction::assert_eq("~NaN", -1),
        // object
        TestAction::assert_eq("~{}", -1),
        // boolean true
        TestAction::assert_eq("~true", -2),
        // boolean false
        TestAction::assert_eq("~false", -1),
    ]);
}

#[test]
fn assign_operator_precedence() {
    run_test_actions([TestAction::assert_eq(
        indoc! {r#"
            let a = 1;
            a = a + 1;
            a
        "#},
        2,
    )]);
}

#[test]
fn unary_pre() {
    run_test_actions([
        TestAction::assert_eq("{ let a = 5; ++a; a }", 6),
        TestAction::assert_eq("{ let b = 5; --b; b }", 4),
        TestAction::assert_eq("{ const c = { a: 5 }; ++c.a; c['a'] }", 6),
        TestAction::assert_eq("{ const d = { a: 5 }; --d['a']; d.a }", 4),
        TestAction::assert_eq("{ let e = 5; ++e }", 6),
        TestAction::assert_eq("{ let f = 5; --f }", 4),
        TestAction::assert_eq("{ let g = 2147483647; ++g }", 2_147_483_648_i64),
        TestAction::assert_eq("{ let h = -2147483648; --h }", -2_147_483_649_i64),
        TestAction::assert_eq(
            indoc! {r#"
                let i = {[Symbol.toPrimitive]() { return 123; }};
                ++i
            "#},
            124,
        ),
        TestAction::assert_eq(
            indoc! {r#"
                let j = {[Symbol.toPrimitive]() { return 123; }};
                ++j
            "#},
            124,
        ),
    ]);
}

#[test]
fn invalid_unary_access() {
    run_test_actions([
        TestAction::assert_native_error(
            "++[]",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 1",
        ),
        TestAction::assert_native_error(
            "[]++",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 3",
        ),
        TestAction::assert_native_error(
            "--[]",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 1",
        ),
        TestAction::assert_native_error(
            "[]--",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 3",
        ),
    ]);
}

#[test]
fn unary_operations_on_this() {
    // https://tc39.es/ecma262/#sec-assignment-operators-static-semantics-early-errors
    run_test_actions([
        TestAction::assert_native_error(
            "++this",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 1",
        ),
        TestAction::assert_native_error(
            "--this",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 1",
        ),
        TestAction::assert_native_error(
            "this++",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 5",
        ),
        TestAction::assert_native_error(
            "this--",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 5",
        ),
    ]);
}

#[test]
fn typeofs() {
    run_test_actions([
        TestAction::assert_eq("typeof String()", js_str!("string")),
        TestAction::assert_eq("typeof 5", js_str!("number")),
        TestAction::assert_eq("typeof 0.5", js_str!("number")),
        TestAction::assert_eq("typeof undefined", js_str!("undefined")),
        TestAction::assert_eq("typeof true", js_str!("boolean")),
        TestAction::assert_eq("typeof null", js_str!("object")),
        TestAction::assert_eq("typeof {}", js_str!("object")),
        TestAction::assert_eq("typeof Symbol()", js_str!("symbol")),
        TestAction::assert_eq("typeof function(){}", js_str!("function")),
    ]);
}

#[test]
fn typeof_edge_cases() {
    run_test_actions([
        TestAction::assert_eq("typeof notDeclared", js_str!("undefined")),
        TestAction::assert_eq(
            indoc! {r#"
                function f() {
                    return typeof x;
                    var x = 1;
                }
                f();
            "#},
            js_str!("undefined"),
        ),
        TestAction::assert_native_error(
            indoc! {r#"
                function f() {
                    return typeof x;
                    let x = 1;
                }
                f();
            "#},
            JsNativeErrorKind::Reference,
            "access of uninitialized binding",
        ),
        TestAction::assert_native_error(
            indoc! {r#"
                function f() {
                    return typeof x;
                    const x = 1;
                }
                f();
            "#},
            JsNativeErrorKind::Reference,
            "access of uninitialized binding",
        ),
    ]);
}

#[test]
fn unary_post() {
    run_test_actions([
        TestAction::assert_eq("{ let a = 5; a++; a }", 6),
        TestAction::assert_eq("{ let b = 5; b--; b }", 4),
        TestAction::assert_eq("{ const c = { a: 5 }; c.a++; c['a'] }", 6),
        TestAction::assert_eq("{ const d = { a: 5 }; d['a']--; d.a }", 4),
        TestAction::assert_eq("{ let e = 5; e++ }", 5),
        TestAction::assert_eq("{ let f = 5; f-- }", 5),
        TestAction::assert_eq("{ let g = 2147483647; g++; g }", 2_147_483_648_i64),
        TestAction::assert_eq("{ let h = -2147483648; h--; h }", -2_147_483_649_i64),
        TestAction::assert_eq(
            indoc! {r#"
                let i = {[Symbol.toPrimitive]() { return 123; }};
                i++
            "#},
            123,
        ),
        TestAction::assert_eq(
            indoc! {r#"
                let j = {[Symbol.toPrimitive]() { return 123; }};
                j--
            "#},
            123,
        ),
    ]);
}

/// A step of a variable that lives in a register: it is worth a number whatever the variable held, and leaves the variable
/// alone where the conversion throws.
#[test]
fn unary_steps_of_a_local() {
    run_test_actions([
        TestAction::assert_eq("(() => { let a = '4'; return a++ })()", 4),
        TestAction::assert_eq("(() => { let a = '4'; return a-- })()", 4),
        TestAction::assert_eq("(() => { let a = '4'; const b = a++; return a + b })()", 9),
        TestAction::assert_eq("(() => { let a = '4'; return ++a })()", 5),
        TestAction::assert_eq("(() => { let a = 1.5; return a++ + a })()", 4),
        TestAction::assert_eq("(() => { let a = 4; a = a++; return a })()", 4),
        TestAction::assert_eq(
            "(() => { let a = Symbol(); try { a++ } catch {} return typeof a })()",
            js_str!("symbol"),
        ),
        TestAction::assert_eq(
            "(() => { let a = { valueOf() { throw 1 } }; let n = 0; try { n = a-- } catch {} return typeof a + n })()",
            js_str!("object0"),
        ),
        TestAction::assert_eq(
            "(() => { let a = { valueOf() { throw 1 } }; try { --a } catch {} return typeof a })()",
            js_str!("object"),
        ),
    ]);
}

/// A step of a property of `super`, by name and by key: before the operand it is worth the new value, after it the old one.
#[test]
fn unary_steps_of_a_super_property() {
    const CLASSES: &str = "class A { get x() { return 4 } set x(v) { s += v + ' ' } } let s = '';";
    for (step, value) in [
        ("super.x++", "5 4"),
        ("super['x']++", "5 4"),
        ("super['x']--", "3 4"),
        ("++super['x']", "5 5"),
        ("--super['x']", "3 3"),
        ("super[(s += 'k ', 'x')]++", "k 5 4"),
    ] {
        run_test_actions([TestAction::assert_eq(
            format!(
                "{CLASSES} class B extends A {{ m() {{ const v = {step}; return s + v }} }} new B().m()"
            ),
            JsString::from(value),
        )]);
    }
}

#[test]
fn unary_void() {
    run_test_actions([
        TestAction::assert_eq("{ const a = 0; void a }", JsValue::undefined()),
        TestAction::assert_eq(
            indoc! {r#"
                let a = 0;
                const test = () => a = 42;
                const b = void test() + '';
                a + b
            "#},
            js_str!("42undefined"),
        ),
    ]);
}

#[test]
fn unary_delete() {
    run_test_actions([
        TestAction::assert("{ var a = 5; !(delete a) && a === 5 }"),
        TestAction::assert("{ const a = { b: 5 }; delete a.b && a.b === undefined }"),
        TestAction::assert("{ const a = { b: 5 }; delete a.c && a.b === 5 }"),
        TestAction::assert("{ const a = { b: 5 }; delete a['b'] && a.b === undefined }"),
        TestAction::assert("{ const a = { b: 5 }; !(delete a) }"),
        TestAction::assert("delete []"),
        TestAction::assert("delete function(){}"),
        TestAction::assert("delete delete delete 1"),
    ]);
}

#[test]
fn delete_this() {
    let make = |code: &str| {
        format!("new (class extends Object {{ constructor() {{ {code} }} }})(); 'made'")
    };
    let mut actions = vec![TestAction::assert(
        "delete this && delete (this) && (function () { return delete this })()",
    )];
    for early in [
        "delete this",
        "delete (this)",
        "delete (1 && this)",
        "(() => delete this)()",
    ] {
        actions.push(TestAction::assert_native_error(
            make(&format!("{early}; super()")),
            JsNativeErrorKind::Reference,
            "Must call super constructor in derived class before accessing 'this' or returning from derived constructor",
        ));
        actions.push(TestAction::assert_eq(
            make(&format!("super(); {early}")),
            js_str!("made"),
        ));
    }
    // It is `true`, which a derived constructor can't return.
    actions.push(TestAction::assert_native_error(
        make("super(); return delete this"),
        JsNativeErrorKind::Type,
        "derived constructor can only return an Object or undefined",
    ));
    run_test_actions(actions);
}

#[test]
fn delete_behind_a_private_member() {
    let class = |operand: &str| {
        format!(
            "new (class {{ #b = {{ c: 1, f() {{ return 1 }} }}; #drop() {{ delete this.#b.c }} f() {{ return [delete {operand}, 'c' in this.#b] }} }})().f().join()"
        )
    };
    for (operand, result) in [
        ("this?.#b.c", "true,false"),
        ("this.#b?.c", "true,false"),
        ("this?.#b?.c", "true,false"),
        ("this?.#b['c']", "true,false"),
        ("this?.#b?.['c']", "true,false"),
        ("this?.#b.f()", "true,true"),
        ("this?.#drop()", "true,false"),
        ("this.#drop?.()", "true,false"),
        // The value of a comma is no property.
        ("(0, this?.#b)", "true,true"),
        ("(0, this.#b)", "true,true"),
    ] {
        run_test_actions([TestAction::assert_eq(class(operand), js_string!(result))]);
    }
}

#[test]
fn delete_through_brackets() {
    for (source, left) in [
        ("delete (a.b)", "c d"),
        ("delete ((a['b']))", "c d"),
        ("delete (a?.b)", "c d"),
        ("delete ((a)?.['b'])", "c d"),
        ("delete ((a?.b))", "c d"),
        ("delete (a?.c.d)", "b,c "),
        // The value of a comma is no property.
        ("delete (0, a?.b)", "b,c d"),
    ] {
        run_test_actions([TestAction::assert_eq(
            format!(
                "const a = {{ b: 1, c: {{ d: 1 }} }}; {source} + ' ' + Object.keys(a) + ' ' + Object.keys(a.c)"
            ),
            js_string!(format!("true {left}").as_str()),
        )]);
    }
    for source in [
        "let ran = 0; delete (null?.[ran = 1]) && ran === 0",
        "let ran = 0; const a = { get b() { ran = 1 } }; delete (a?.b) && ran === 0 && !('b' in a)",
        "const a = Object.defineProperty({}, 'b', { value: 1 }); delete (a?.b) === false && 'b' in a",
        "const a = Object.defineProperty({}, 'b', { value: 1 });
         (() => { 'use strict'; try { delete (a?.b) } catch (e) { return e instanceof TypeError } })()",
        "const a = new (class { #b = { c: 1 }; f() { return delete (this?.#b.c) && !('c' in this.#b) } })(); a.f()",
    ] {
        run_test_actions([TestAction::assert(source)]);
    }
}

#[test]
fn delete_optional_chaining() {
    run_test_actions([
        // Basic: delete o?.prop actually removes the property descriptor.
        TestAction::assert(indoc! {r#"
            var o = { a: 1 };
            delete o?.a === true
                && Object.getOwnPropertyDescriptor(o, "a") === undefined
        "#}),
        // Chain: delete o?.a.b removes nested property descriptor, keeps sibling.
        TestAction::assert(indoc! {r#"
            var o = { a: { b: 1, c: 2 } };
            delete o?.a.b === true
                && Object.getOwnPropertyDescriptor(o.a, "b") === undefined
                && o.a.c === 2
        "#}),
        // Multiple optional: delete o?.a?.b
        TestAction::assert(indoc! {r#"
            var o = { a: { b: 1 } };
            delete o?.a?.b === true
                && Object.getOwnPropertyDescriptor(o.a, "b") === undefined
        "#}),
        // Null base short-circuits to true without error.
        TestAction::assert("delete null?.a === true"),
        // Undefined base short-circuits to true without error.
        TestAction::assert("delete undefined?.a === true"),
        // Null in the middle with ?. short-circuits to true.
        TestAction::assert(indoc! {r#"
            var o = { a: null };
            delete o?.a?.b === true
        "#}),
        // Computed property: delete o?.["key"]
        TestAction::assert(indoc! {r#"
            var o = { x: 1 };
            delete o?.["x"] === true
                && Object.getOwnPropertyDescriptor(o, "x") === undefined
        "#}),
        // Computed property in chain: delete o?.a["b"]
        TestAction::assert(indoc! {r#"
            var o = { a: { b: 1 } };
            delete o?.a["b"] === true
                && Object.getOwnPropertyDescriptor(o.a, "b") === undefined
        "#}),
        // Non-existent property returns true.
        TestAction::assert(indoc! {r#"
            var o = { a: 1 };
            delete o?.nonExistent === true
                && Object.getOwnPropertyDescriptor(o, "a") !== undefined
        "#}),
        // Delete from function return value.
        TestAction::assert(indoc! {r#"
            function f() { return { x: 1 }; }
            delete f()?.x === true
        "#}),
        // Deeply nested optional chain.
        TestAction::assert(indoc! {r#"
            var o = { a: { b: { c: { d: 1 } } } };
            delete o?.a?.b?.c?.d === true
                && Object.getOwnPropertyDescriptor(o.a.b.c, "d") === undefined
        "#}),
    ]);
}

#[test]
fn comma_operator() {
    run_test_actions([
        TestAction::assert_eq(
            indoc! {r#"
                var a, b;
                b = 10;
                a = (b++, b);
                a
            "#},
            11,
        ),
        TestAction::assert_eq(
            indoc! {r#"
                var a, b;
                b = 10;
                a = (b += 5, b /= 3, b - 3);
                a
            "#},
            2,
        ),
    ]);
}

#[test]
fn assignment_to_non_assignable() {
    // Relates to the behaviour described at
    // https://tc39.es/ecma262/#sec-assignment-operators-static-semantics-early-errors
    // Tests all assignment operators as per [spec] and [mdn]
    //
    // [mdn]: https://developer.mozilla.org/en-US/docs/Web/JavaScript/Guide/Expressions_and_Operators#Assignment
    // [spec]: https://tc39.es/ecma262/#prod-AssignmentOperator

    run_test_actions(
        [
            "3 -= 5", "3 *= 5", "3 /= 5", "3 %= 5", "3 &= 5", "3 ^= 5", "3 |= 5", "3 += 5", "3 = 5",
        ]
        .into_iter()
        .map(|src| {
            TestAction::assert_native_error(
                src,
                JsNativeErrorKind::Syntax,
                "Invalid left-hand side in assignment at line 1, col 3",
            )
        }),
    );
}

#[test]
fn assignment_to_non_assignable_ctd() {
    run_test_actions(
        [
            "(()=>{})() -= 5",
            "(()=>{})() *= 5",
            "(()=>{})() /= 5",
            "(()=>{})() %= 5",
            "(()=>{})() &= 5",
            "(()=>{})() ^= 5",
            "(()=>{})() |= 5",
            "(()=>{})() += 5",
            "(()=>{})() = 5",
        ]
        .into_iter()
        .map(|src| {
            TestAction::assert_native_error(
                src,
                JsNativeErrorKind::Syntax,
                "Invalid left-hand side in assignment at line 1, col 12",
            )
        }),
    );
}

#[test]
fn multicharacter_assignment_to_non_assignable() {
    // Relates to the behaviour described at
    // https://tc39.es/ecma262/#sec-assignment-operators-static-semantics-early-errors
    run_test_actions(["3 **= 5", "3 <<= 5", "3 >>= 5"].into_iter().map(|src| {
        TestAction::assert_native_error(
            src,
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 3",
        )
    }));
}

#[test]
fn multicharacter_assignment_to_non_assignable_ctd() {
    run_test_actions(
        ["(()=>{})() **= 5", "(()=>{})() <<= 5", "(()=>{})() >>= 5"]
            .into_iter()
            .map(|src| {
                TestAction::assert_native_error(
                    src,
                    JsNativeErrorKind::Syntax,
                    "Invalid left-hand side in assignment at line 1, col 12",
                )
            }),
    );
}

#[test]
fn multicharacter_bitwise_assignment_to_non_assignable() {
    run_test_actions(
        ["3 >>>= 5", "3 &&= 5", "3 ||= 5", "3 ??= 5"]
            .into_iter()
            .map(|src| {
                TestAction::assert_native_error(
                    src,
                    JsNativeErrorKind::Syntax,
                    "Invalid left-hand side in assignment at line 1, col 3",
                )
            }),
    );
}

#[test]
fn multicharacter_bitwise_assignment_to_non_assignable_ctd() {
    run_test_actions(
        [
            "(()=>{})() >>>= 5",
            "(()=>{})() &&= 5",
            "(()=>{})() ||= 5",
            "(()=>{})() ??= 5",
        ]
        .into_iter()
        .map(|src| {
            TestAction::assert_native_error(
                src,
                JsNativeErrorKind::Syntax,
                "Invalid left-hand side in assignment at line 1, col 12",
            )
        }),
    );
}

#[test]
fn assign_to_array_decl() {
    run_test_actions([
        TestAction::assert_native_error(
            "[1] = [2]",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 5",
        ),
        TestAction::assert_native_error(
            "[3, 5] = [7, 8]",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 8",
        ),
        TestAction::assert_native_error(
            "[6, 8] = [2]",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 8",
        ),
        TestAction::assert_native_error(
            "[6] = [2, 9]",
            JsNativeErrorKind::Syntax,
            "Invalid left-hand side in assignment at line 1, col 5",
        ),
    ]);
}

#[test]
fn assign_to_object_decl() {
    run_test_actions([TestAction::assert_native_error(
        "{a: 3} = {a: 5};",
        JsNativeErrorKind::Syntax,
        "unexpected token '=', primary expression at line 1, col 8",
    )]);
}

#[test]
fn assignmentoperator_lhs_not_defined() {
    run_test_actions([TestAction::assert_native_error(
        "a += 5",
        JsNativeErrorKind::Reference,
        "a is not defined",
    )]);
}

#[test]
fn assignmentoperator_rhs_throws_error() {
    run_test_actions([TestAction::assert_native_error(
        "let a; a += b",
        JsNativeErrorKind::Reference,
        "b is not defined",
    )]);
}

#[test]
fn instanceofoperator_rhs_not_object() {
    run_test_actions([TestAction::assert_native_error(
        "let s = new String(); s instanceof 1",
        JsNativeErrorKind::Type,
        "right-hand side of 'instanceof' should be an object, got `number`",
    )]);
}

#[test]
fn instanceofoperator_rhs_not_callable() {
    run_test_actions([TestAction::assert_native_error(
        "let s = new String(); s instanceof {}",
        JsNativeErrorKind::Type,
        "right-hand side of 'instanceof' is not callable",
    )]);
}

#[test]
fn logical_nullish_assignment() {
    run_test_actions([
        TestAction::assert_eq("{ let a = undefined; a ??= 10; a }", 10),
        TestAction::assert_eq("{ let a = 20; a ??= 10; a }", 20),
    ]);
}

#[test]
fn logical_assignment() {
    run_test_actions([
        TestAction::assert("{ let a = false; a &&= 10; !a }"),
        TestAction::assert_eq("{ let a = 20; a &&= 10; a }", 10),
        TestAction::assert_eq("{ let a = null; a ||= 10; a }", 10),
        TestAction::assert_eq("{ let a = 20; a ||= 10; a }", 20),
    ]);
}

#[test]
fn conditional_op() {
    run_test_actions([TestAction::assert_eq("1 === 2 ? 'a' : 'b'", js_str!("b"))]);
}

#[test]
fn delete_variable_in_strict() {
    // Checks as per https://tc39.es/ecma262/#sec-delete-operator-static-semantics-early-errors
    // that delete on a variable name is an error in strict mode code.
    run_test_actions([TestAction::assert_native_error(
        indoc! {r#"
            'use strict';
            let x = 10;
            delete x;
        "#},
        JsNativeErrorKind::Syntax,
        "cannot delete variables in strict mode at line 3, col 1",
    )]);
}

#[test]
fn delete_non_configurable() {
    run_test_actions([TestAction::assert_native_error(
        "'use strict'; delete Boolean.prototype",
        JsNativeErrorKind::Type,
        "Cannot delete property",
    )]);
}

#[test]
fn delete_non_configurable_in_function() {
    run_test_actions([TestAction::assert_native_error(
        indoc! {r#"
            function t() {
                'use strict';
                delete Boolean.prototype;
            }
            t()
        "#},
        JsNativeErrorKind::Type,
        "Cannot delete property",
    )]);
}

#[test]
fn delete_after_strict_function() {
    run_test_actions([TestAction::assert_eq(
        indoc! {r#"
            function t() {
                'use strict';
            }
            t()
            delete Boolean.prototype;
        "#},
        false,
    )]);
}

#[test]
fn delete_in_function_global_strict() {
    run_test_actions([TestAction::assert_native_error(
        indoc! {r#"
            'use strict'
            function a(){
                delete Boolean.prototype;
            }
            a();
        "#},
        JsNativeErrorKind::Type,
        "Cannot delete property",
    )]);
}

#[test]
fn delete_in_function_in_strict_function() {
    run_test_actions([TestAction::assert_eq(
        indoc! {r#"
            function a(){
                return delete Boolean.prototype;
            }
            function b(){
                'use strict';
                return a();
            }
            b();
        "#},
        false,
    )]);
}

#[test]
fn delete_in_strict_function_returned() {
    run_test_actions([TestAction::assert_native_error(
        indoc! {r#"
            function a() {
                'use strict';
                return function () {
                    delete Boolean.prototype;
                }
            }
            a()();
        "#},
        JsNativeErrorKind::Type,
        "Cannot delete property",
    )]);
}

#[test]
fn ops_at_the_end() {
    let msg = "abrupt end";

    let mut actions = vec![TestAction::assert_eq("var a, b=3; a = b ++", 3)];

    let abrupt_op_sources = [
        // there was a bug with different behavior with and without space at the end;
        // so few lines are almost the same except for ending space
        "var a, b=3; a = b **",
        "var a, b=3; a = b ** ",
        "var a, b=3; a = b *",
        "var a, b=3; a = b * ",
        "var a, b=3; a /= b *",
        "var a, b=3; a /= b * ",
        "var a, b=3; a = b /",
        "var a, b=3; a = b / ",
        "var a, b=3; a = b +",
        "var a, b=3; a = b -",
        "var a, b=3; a = b ||",
        "var a, b=3; a = b || ",
        "var a, b=3; a = b ==",
        "var a, b=3; a = b ===",
    ];

    for source in abrupt_op_sources {
        actions.push(TestAction::assert_native_error(
            source,
            JsNativeErrorKind::Syntax,
            msg,
        ));
    }

    actions.push(TestAction::assert_eq("var a, b=3; a = b --", 3));

    run_test_actions(actions);
}

#[test]
fn regex_slash_eq() {
    run_test_actions([
        TestAction::assert_eq("+/=/", JsValue::nan()),
        TestAction::assert_eq("var a = 5; /=/; a", 5),
        TestAction::assert_eq("x = () => /=/;\n\"a=b\".match(x())[0]", js_str!("=")),
    ]);
}

mod in_operator {
    use super::*;

    #[test]
    fn property_in_object() {
        run_test_actions([TestAction::assert("'a' in {a: 'x'}")]);
    }

    #[test]
    fn property_in_property_chain() {
        run_test_actions([TestAction::assert("'toString' in {}")]);
    }

    #[test]
    fn property_not_in_object() {
        run_test_actions([TestAction::assert("!('b' in {a: 'a'})")]);
    }

    #[test]
    fn number_in_array() {
        // Note: this is valid because the LHS is converted to a prop key with ToPropertyKey
        // and arrays are just fancy objects like {'0': 'a'}
        run_test_actions([TestAction::assert("0 in ['a']")]);
    }

    #[test]
    fn symbol_in_object() {
        run_test_actions([TestAction::assert(indoc! {r#"
                var sym = Symbol('hi');
                sym in { [sym]: 'hello' }
            "#})]);
    }

    #[test]
    fn should_type_error_when_rhs_not_object() {
        run_test_actions([TestAction::assert_native_error(
            "'fail' in undefined",
            JsNativeErrorKind::Type,
            "right-hand side of 'in' should be an object, got `undefined`",
        )]);
    }
}

/// `NaN` comparison, both via numeric literals (fast path) and
/// via `Number` object properties (slow path through `abstract_relation`).
///
#[test]
fn nan_comparisons() {
    run_test_actions([
        TestAction::assert("!(NaN == NaN)"),
        TestAction::assert("NaN != NaN"),
        TestAction::assert("!(NaN === NaN)"),
        TestAction::assert("NaN !== NaN"),
        TestAction::assert("!(NaN < 1)"),
        TestAction::assert("!(NaN > 1)"),
        TestAction::assert("!(NaN <= 1)"),
        TestAction::assert("!(NaN >= 1)"),
        TestAction::assert("!(1 < NaN)"),
        TestAction::assert("!(1 > NaN)"),
        TestAction::assert("!(1 <= NaN)"),
        TestAction::assert("!(1 >= NaN)"),
        TestAction::assert("!(NaN < NaN)"),
        TestAction::assert("!(NaN > NaN)"),
        TestAction::assert("!(NaN <= NaN)"),
        TestAction::assert("!(NaN >= NaN)"),
        TestAction::assert("!(NaN < Infinity)"),
        TestAction::assert("!(NaN > -Infinity)"),
        TestAction::assert("!(NaN < -Infinity)"),
        TestAction::assert("!(NaN > Infinity)"),
        TestAction::assert("!(new Number(NaN) < 1)"),
        TestAction::assert("!(new Number(NaN) > 1)"),
        TestAction::assert("!(new Number(NaN) <= 1)"),
        TestAction::assert("!(new Number(NaN) >= 1)"),
        TestAction::assert("!(1 < new Number(NaN))"),
        TestAction::assert("!(1 > new Number(NaN))"),
        TestAction::assert("!(1 <= new Number(NaN))"),
        TestAction::assert("!(1 >= new Number(NaN))"),
        TestAction::assert("Number.isNaN(NaN)"),
        TestAction::assert("Number.isNaN(0/0)"),
        TestAction::assert("!Number.isNaN(undefined)"),
        TestAction::assert("!Number.isNaN('NaN')"),
    ]);
}

#[test]
fn bigint_mixed_type_operations() {
    const MIXED_MSG: &str = "cannot mix BigInt and other types, use explicit conversions";
    run_test_actions([
        TestAction::assert_native_error("1n + 1", JsNativeErrorKind::Type, MIXED_MSG),
        TestAction::assert_native_error("1n - 1", JsNativeErrorKind::Type, MIXED_MSG),
        TestAction::assert_native_error("1n * 2", JsNativeErrorKind::Type, MIXED_MSG),
        TestAction::assert_native_error("4n / 2", JsNativeErrorKind::Type, MIXED_MSG),
        TestAction::assert_native_error("5n % 2", JsNativeErrorKind::Type, MIXED_MSG),
        TestAction::assert_native_error("2n ** 3", JsNativeErrorKind::Type, MIXED_MSG),
        TestAction::assert_native_error("1 + 1n", JsNativeErrorKind::Type, MIXED_MSG),
        TestAction::assert_eq("'hello' + 1n", js_str!("hello1")),
        TestAction::assert_eq("1n + 'hello'", js_str!("1hello")),
        TestAction::assert_native_error(
            indoc! {r#"
                let numObj = { valueOf() { return 42; }, toString() { return "42"; } };
                1n + numObj
            "#},
            JsNativeErrorKind::Type,
            MIXED_MSG,
        ),
        TestAction::assert("1n < 2"),
        TestAction::assert("!(1n > 2)"),
        TestAction::assert("1n <= 1"),
        TestAction::assert("2n >= 2"),
        TestAction::assert("(2n + 3n) === 5n"),
        TestAction::assert("(10n - 4n) === 6n"),
        TestAction::assert("(3n * 4n) === 12n"),
        TestAction::assert("(10n / 3n) === 3n"),
        TestAction::assert("(10n % 3n) === 1n"),
        TestAction::assert("(2n ** 10n) === 1024n"),
    ]);
}

#[test]
fn ushr_bigint_type_error() {
    run_test_actions([
        TestAction::assert_native_error(
            "1n >>> 0n",
            JsNativeErrorKind::Type,
            "BigInts have no unsigned right shift, use >> instead",
        ),
        TestAction::assert_native_error(
            "255n >>> 4n",
            JsNativeErrorKind::Type,
            "BigInts have no unsigned right shift, use >> instead",
        ),
        TestAction::assert("(8n >> 2n) === 2n"),
        TestAction::assert("(-1n >> 63n) === -1n"),
        TestAction::assert("(1n << 4n) === 16n"),
    ]);
}

#[test]
fn instanceof_custom_has_instance() {
    run_test_actions([
        TestAction::assert(indoc! {r#"
            class AlwaysTrue {
                static [Symbol.hasInstance](_instance) {
                    return true;
                }
            }
            ({} instanceof AlwaysTrue)
        "#}),
        TestAction::assert(indoc! {r#"
            class AlwaysFalse {
                static [Symbol.hasInstance](_instance) {
                    return false;
                }
            }
            let obj = new AlwaysFalse();
            !(obj instanceof AlwaysFalse)
        "#}),
        TestAction::assert(indoc! {r#"
            const EvenNumber = {
                [Symbol.hasInstance](value) {
                    return typeof value === 'number' && value % 2 === 0;
                }
            };
            (2 instanceof EvenNumber) && !(3 instanceof EvenNumber)
        "#}),
        TestAction::assert_native_error(
            indoc! {r#"
                class Throws {
                    static [Symbol.hasInstance](_instance) {
                        throw new TypeError("hasInstance threw");
                    }
                }
                ({} instanceof Throws)
            "#},
            JsNativeErrorKind::Type,
            "hasInstance threw",
        ),
        TestAction::assert_native_error(
            "let s = new String(); s instanceof {}",
            JsNativeErrorKind::Type,
            "right-hand side of 'instanceof' is not callable",
        ),
        TestAction::assert_native_error(
            "42 instanceof 'not-a-constructor'",
            JsNativeErrorKind::Type,
            "right-hand side of 'instanceof' should be an object, got `string`",
        ),
        TestAction::assert(indoc! {r#"
            const Truthy = {
                [Symbol.hasInstance]() { return 1; }
            };
            ({} instanceof Truthy)
        "#}),
        TestAction::assert(indoc! {r#"
            const Falsy = {
                [Symbol.hasInstance]() { return 0; }
            };
            !({} instanceof Falsy)
        "#}),
    ]);
}

/// A logical assignment that is skipped leaves the assignment around it its own target.
#[test]
fn skipped_logical_assignment_in_another_assignment() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            // For each operator: a value that skips the assignment, and one that doesn't.
            const operators = { "??=": [7, null], "||=": [7, 0], "&&=": [0, 7] };

            // Where the name `n` of the assignment and the name `out` around it live.
            const places = {
                global: body => (0, eval)(`n = init; out = "old"; ${body}; [out, n]`),
                object: body => new Function("scope", "init",
                    `with (scope) { n = init; out = "old"; ${body}; return [out, n]; }`)({ n: 0, out: 0 }, init),
                captured: body => new Function("init",
                    `let n = init, out = "old"; (() => { ${body}; })(); return [out, n];`)(init),
                local: body => new Function("init",
                    `let n = init, out = "old"; ${body}; return [out, n];`)(init),
                variable: body => new Function("init",
                    `var n = init, out = "old"; (() => n + out)(); ${body}; return [out, n];`)(init),
                generator: body => new Function("init",
                    `let n = init, out = "old"; const g = (function* () { ${body}; })(); g.next(); g.next(); return [out, n];`)(init),
            };

            // What stands around it, and what `out` is then, from the value of the assignment.
            const same = value => value;
            const around = {
                "out = (N)": same,
                "out = same(N)": same,
                "out += (N)": value => "old" + value,
                "out = 1 + (N)": value => 1 + value,
                "out = [N][0]": same,
                "[out] = [N]": same,
                "[out = (N)] = []": same,
                "({ a: out } = { a: N })": same,
                "({ a: out = (N) } = {})": same,
                "out = (out &&= (N))": same,
                "out = ((N), (N))": same,
                "for (out of [N]) ;": same,
            };
            const inGenerator = { "out = [yield, N][1]": same, "out = (yield (N), N)": same };

            var n, out, init;
            const wrong = [];
            let count = 0;
            for (const [operator, [skipping, taking]] of Object.entries(operators)) {
                for (const [place, run] of Object.entries(places)) {
                    const forms = place === "generator" ? { ...around, ...inGenerator } : around;
                    for (const [form, value] of Object.entries(forms)) {
                        for (init of [skipping, taking]) {
                            count += 1;
                            const after = init === skipping ? skipping : 9;
                            const wanted = [value(after), after].join();
                            const got = run(form.replaceAll("N", `n ${operator} 9`)).join();
                            if (got !== wanted) {
                                wrong.push(`${place}: ${form}, ${operator} on ${init}: ${got}, not ${wanted}`);
                            }
                        }
                    }
                }
            }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 3 * 2 * (6 * 12 + 2)),
    ]);
}

/// `waiting()` tells a script how many assignments in its function wait for their value.
fn register_waiting(context: &mut Context) {
    let waiting = NativeFunction::from_fn_ptr(|_, _, context| {
        Ok(context.vm.frame().binding_stack.len().into())
    });
    context
        .register_global_callable(js_string!("waiting"), 0, waiting)
        .expect("the global object is extensible");
}

/// The names that wait for their assignment are gone when it is skipped, however often.
#[test]
fn skipped_logical_assignments_leave_no_locator() {
    run_test_actions([
        TestAction::inspect_context(register_waiting),
        TestAction::run(indoc! {r#"
            var n = 1, z = 0;
            function skip(times) {
                for (let i = 0; i < times; i++) {
                    n ??= 2;
                    n ||= 2;
                    z &&= 2;
                }
                return waiting();
            }
        "#}),
        TestAction::assert_eq("skip(10_000)", 0),
        TestAction::assert_eq("n + z", 1),
        // The one of the assignment around it still waits.
        TestAction::assert_eq("n = (n ??= 2, waiting()); n", 1),
    ]);
}

/// The names that wait for their assignment are gone when an exception leaves it.
#[test]
fn assignments_that_throw_leave_no_locator() {
    run_test_actions([
        TestAction::inspect_context(register_waiting),
        TestAction::run(indoc! {r#"
            var n = 1, m = 2;
            const fail = () => { throw 1; };
            const failing = { valueOf: fail };
            let closed = 0;
            function* values() { try { yield 1; yield; } finally { closed += 1; } }

            const forms = [
                "n = fail()",
                "n = null.x",
                "n += fail()",
                "n = m = fail()",
                "m = failing; m++",
                "n &&= fail()",
                "[n = fail()] = []",
                // The handler of the pattern closes the iterator and throws on.
                "n = ([m, m = fail()] = values())",
            ].map(form => new Function("fail", "failing", "values",
                `for (let i = 0; i < 10; i++) {
                    try { ${form}; } catch {}
                }
                n = 5; m = 6;
                return [waiting(), n, m].join();`));
        "#}),
        TestAction::assert_eq(
            "forms.map(form => form(fail, failing, values)).join(' ')",
            js_str!("0,5,6 0,5,6 0,5,6 0,5,6 0,5,6 0,5,6 0,5,6 0,5,6"),
        ),
        TestAction::assert_eq("closed", 10),
    ]);
}

/// The assignments of a caller wait for the function that they called, whatever it catches.
#[test]
fn a_caught_exception_leaves_the_assignments_of_the_callers() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            var n = 1, m = 2, o = 3;
            const fail = () => { throw 1; };
            const catching = () => { try { m = fail(); } catch { return 7; } };
            function* yielding() { try { m = fail(); } catch { yield 8; } }

            n = catching() + (o ??= 9);
            const first = [n, m, o].join();
            [n = catching()] = yielding();
            const second = [n, m, o].join();
        "#}),
        TestAction::assert_eq("first", js_str!("10,2,3")),
        TestAction::assert_eq("second", js_str!("8,2,3")),
    ]);
}

/// A generator and an async function keep the assignments that wait where they stop. They can go on with an exception, or with
/// the generator's `return()`.
#[test]
fn assignments_that_wait_in_a_generator_or_an_async_function() {
    run_test_actions([
        TestAction::inspect_context(register_waiting),
        TestAction::run(indoc! {r#"
            var n = 1, m = 2;
            function* values() { yield 1; yield; }
            const forms = [
                "n = STOP",
                "n += STOP",
                "n = m = STOP",
                "n &&= STOP",
                "n = (m ??= 3) + STOP",
                "[n = STOP] = []",
                "n = ([m, m = STOP] = values())",
            ];
            const functionOf = (kind, stop) => form => new Function("values", "fail", "take", `return ${kind} () {
                for (let i = 0; i < 10; i++) {
                    try { ${form.replace("STOP", stop)}; } catch {}
                }
                for (let i = 0; i < 10; i++) {
                    try { ${form.replace("STOP", stop)}; } catch {} finally { continue; }
                }
                n = 5; m = 6;
                return [waiting(), n, m].join();
            }`)(values, () => Promise.reject(1), () => new Promise(done => done(1)));

            const generated = ["(yield)", "(yield* values())"].flatMap(stop => forms.map(functionOf("function*", stop))).map(f => {
                const generator = f();
                generator.next();
                for (let i = 0; i < 10; i++) generator.throw(1);
                for (let i = 0; i < 9; i++) generator.return(1);
                return generator.return(1).value;
            });

            const awaited = [];
            ["(await fail())", "(await take())"].flatMap(stop => forms.map(functionOf("async function", stop)))
                .reduce((before, f) => before.then(f).then(value => awaited.push(value)), Promise.resolve());
        "#}),
        TestAction::inspect_context(|context| context.run_jobs().unwrap()),
        TestAction::assert_eq("generated.length", 14),
        TestAction::assert_eq(
            "generated.filter(result => result !== '0,5,6').join(' ')",
            js_str!(""),
        ),
        TestAction::assert_eq("awaited.length", 14),
        TestAction::assert_eq(
            "awaited.filter(result => result !== '0,5,6').join(' ')",
            js_str!(""),
        ),
    ]);
}

/// Each operator gives the same number for integers as for floats, and where the optimizer folds it.
#[test]
fn integer_and_float_operands_agree() {
    const BINARY: &[&str] = &["+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>", ">>>"];
    const NUMBERS: &[&str] = &[
        "0",
        "1",
        "-1",
        "2",
        "-2",
        "3",
        "-5",
        "31",
        "33",
        "2147483647",
        "-2147483647",
        "~2147483647",
    ];

    // A script is optimized, and the body of a `new Function` isn't.
    let mut folded = Vec::new();
    for x in NUMBERS {
        folded.extend(["-", "+", "~"].map(|operator| format!("{operator} {x}")));
        for y in NUMBERS {
            folded.extend(BINARY.iter().map(|operator| format!("{x} {operator} {y}")));
        }
    }
    let folded = folded
        .iter()
        .map(|expression| format!("['{expression}', {expression}]"))
        .collect::<Vec<_>>()
        .join(",");

    run_test_actions([
        TestAction::run(format!(
            "const operators = {BINARY:?}, texts = {NUMBERS:?}, folded = new Map([{folded}]);"
        )),
        TestAction::run(indoc! {r#"
            const numbers = texts.map(text => new Function(`return ${text} | 0`)());
            const asFloat = x => x + 0.5 - 0.5;

            const wrong = [];
            const compare = (what, got, wanted) => {
                if (!Object.is(got, wanted)) {
                    wrong.push(`${what} is ${Object.is(got, -0) ? "-0" : got}`);
                }
            };

            for (const operator of operators) {
                const binary = new Function("x", "y", `return x ${operator} y`);
                const compound = new Function("x", "y", `x ${operator}= y; return x`);
                numbers.forEach((x, i) => numbers.forEach((y, j) => {
                    const wanted = binary(asFloat(x), asFloat(y));
                    const text = `${texts[i]} ${operator} ${texts[j]}`;
                    compare(`${text}, folded,`, folded.get(text), wanted);
                    compare(text, binary(x, y), wanted);
                    compare(`${text}, compound,`, compound(x, y), wanted);
                    compare(`${text}, the second a float,`, binary(x, asFloat(y)), wanted);
                }));
            }

            for (const operator of ["-", "+", "~", "++", "--"]) {
                const unary = new Function("x", `return ${operator}x`);
                numbers.forEach((x, i) => {
                    const wanted = unary(asFloat(x));
                    const text = `${operator} ${texts[i]}`;
                    compare(text, unary(x), wanted);
                    if (operator.length === 1) compare(`${text}, folded,`, folded.get(text), wanted);
                });
            }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq(
            "folded.size",
            NUMBERS.len() * (3 + NUMBERS.len() * BINARY.len()),
        ),
        TestAction::assert("Object.is(numbers[11] % -1, -0)"),
        TestAction::assert("Object.is(~2147483647 % -1, -0)"),
        TestAction::assert("Object.is(0 / -5, -0)"),
        TestAction::assert_eq("-~2147483647", 2_147_483_648_i64),
    ]);
}

/// The left operand of an operator has the value that a variable had before the right one assigned to it.
#[test]
fn left_operand_is_read_before_the_right_one() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const operators = ["+", "-", "*", "/", "%", "**", "&", "|", "^", "<<", ">>", ">>>", "==", "!=", "===", "!==", "<", "<=", ">", ">=", "in", "instanceof"];
            const assignments = [
                "x++", "++x", "x--", "--x", "x = 5", "x += 3", "x **= 2", "x &&= 7", "x ||= 7", "x ??= 7", "(x = 4)", "-x--", "+(x = '3')",
                "(0, x = 7)", "x && (x = 9)", "x ? x++ : 0", "id(x++)", "id(...[x++])", "new Number(x++)", "tag`${x = 2}`", "`${x++}`",
                "o[x = 1]", "o?.[x = 1]", "o[1] = x++", "o[x = 1] = 3", "o[x = 1]++", "{ k: x++ }.k", "{ [x++]: 8 }[6]", "[x++, 1]", "[x] = [7]",
                "[x = 8] = []", "[...x] = [7]", "{ x } = { x: 7 }", "{ k: x } = { k: 7 }", "{ x = 3 } = {}", "{ ...x } = { 6: 1 }", "{ [x = 'k']: x } = { k: 3 }",
                "(class { static [x = 'k'] = 4 }).k", "(0, class extends (x = Object) {})", "x = { 6: 1 }", "x = [1, 2]", "x = class { static [Symbol.hasInstance]() { return true } }",
                "delete o[x = 1]", "typeof (x = 1)", "(() => x)(x = 5)", "x + x++", "x++ + x++", "(yield x++)", "y = x++", "(x => x)(x = 3)", "(function (x) { return x++ })(1)",
            ];
            const id = value => value, tag = (texts, value) => value;

            const show = value => typeof value + (typeof value === "function" ? "" : JSON.stringify(value) ?? String(value));
            const run = body => {
                try {
                    const o = [10, 20, 30];
                    const running = new Function("id", "tag", "o", `return (function* () { let x = 6, y = 0; ${body} })()`)(id, tag, o);
                    let step = running.next();
                    while (!step.done) step = running.next(step.value);
                    return step.value.map(show).join();
                } catch (e) {
                    return e.name;
                }
            };

            const wrong = [];
            let count = 0;
            for (const operator of operators) {
                for (const assignment of assignments) {
                    const form = `x ${operator} (${assignment})`;
                    // The same with a variable for each operand.
                    const apart = `const left = x, right = (${assignment}), value = left ${operator} right;`;
                    for (const [got, wanted] of [
                        [`return [${form}, x, y];`, `${apart} return [value, x, y];`],
                        [`return [${form} ? 1 : 2, x, y];`, `${apart} return [value ? 1 : 2, x, y];`],
                    ].map(bodies => bodies.map(run))) {
                        count += 1;
                        if (got !== wanted) wrong.push(`${form}: ${got}, not ${wanted}`);
                    }
                }
            }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 22 * 51 * 2),
    ]);
}

/// Whatever else reads a variable before a later part of the expression or the statement assigns to it.
#[test]
fn a_variable_is_read_where_it_stands() {
    run_test_actions([
        TestAction::run(indoc! {r##"
            const wrong = [];
            const value = (body, wanted) => {
                const got = String(new Function(body)());
                if (got !== wanted) wrong.push(`${body}: ${got}, not ${wanted}`);
            };
            value("let x = 1; return [x, x++, x, ++x, x = 9, x].join()", "1,1,2,3,9,9");
            value("let x = 1; return [...[x], ...[x++], x].join()", "1,1,2");
            value("let x = 1; const f = (...values) => values.join(); return f(x, x++, x) + ' ' + f(x, ...[x = 7], x)", "1,1,2 2,7,7");
            value("let x = 1; class C { constructor(...values) { this.values = values.join() } } return new C(x, x++, x).values", "1,1,2");
            value("let x = 1; class C { constructor(...values) { this.values = values.join() } } class D extends C { constructor(x) { super(x, x++, x) } } return new D(4).values", "4,4,5");
            value("let x = 1; return `${x}${x++}${x}${x = 9}${x}`", "11299");
            value("let x = 1; const tag = (texts, ...values) => values.join(); return tag`${x}${x++}${x}`", "1,1,2");
            value("let x = 1; return Object.entries({ a: x, b: x++, [x]: x = 7, c: x }).join(' ')", "2,7 a,1 b,1 c,7");
            value("let x = 0; const a = [10, 20, 30]; return a[x] + a[++x] + a[x]", "50");
            value("let x = 1; return x + new (class { [x = 5]() {} })()[5].length", "1");
            value("let x = [1, 2], y = x; return x[(x = [3, 4], 1)] + ' ' + x + ' ' + y", "2 3,4 1,2");
            value("let x = 0; const a = [10, 20, 30]; a[x] = x = 2; a[x] += x++; return a.join() + ' ' + x", "2,20,32 3");
            value("let x = 0; const a = [1, 2, 3]; a[x++] = a[x]; a[x] = x++ + x; return a.join()", "2,3,3");
            value("let x = { k: 1 }; const y = x; x.k = x = { k: 5 }; return [x.k, y.k === x].join()", "5,true");
            value("let x = { k: 1 }; const y = x; x.k += (x = { k: 5 }).k; return [x.k, y.k].join()", "5,6");
            value("let x = { f(value) { return this === y && value === x } }; const y = x; return x.f(x = 3)", "true");
            value("let x = { f(value) { return this === y && value === x } }; const y = x; return x['f'](x = 3) + ' ' + y?.f(x = 4)", "true true");
            value("let x = value => value + 1; return x(x = 5) + ' ' + x", "6 5");
            value("let x = class { constructor(value) { this.value = value } }; return new x(x = 5).value + ' ' + x", "5 5");
            value("let x = 5; x += x++; return x", "10");
            value("let x = 5; x = x++ + x; return x", "11");
            value("let x = 5; x -= x = 2; return x", "3");
            value("let x = 5; const y = x += x++ + ++x; return [x, y].join()", "17,17");
            value("let x = 1, y = 2; [x, y] = [y, x]; [x, y] = [y + x, x++ + y]; return [x, y].join()", "3,3");
            value("let x = 1, y = 2; ({ x, y } = { x: y, y: x }); return [x, y].join()", "2,1");
            value("let x = 1; const { a, b = x++, c = x } = { a: x }; return [a, b, c, x].join()", "1,1,2,2");
            value("let x = 1; try { return x } finally { x = 5 }", "1");
            value("let x = 1; try { return x + (x = 4) } finally { x = 5 }", "5");
            value("let x = 1; const y = () => 2; for (const z of [0]) { try { return x } finally { x = y() } }", "1");
            value("let x = 1; switch (x) { case x = 2: return 'two'; case x = 1: return 'one ' + x }", "one 1");
            value("let x = 1; const y = x ? x + (x = 5) : x; return [x, y].join()", "5,6");
            value("let x = 1; const y = x && x + (x = 5); return [x, y].join()", "5,6");
            value("let x = 0, y = 0; for (; x < x++ + 1 && y < 5; y++); return [x, y].join()", "6,5");
            value("let x = 0, y = 0; while (x <= (x += 1) - 1 && y < 5) y++; return [x, y].join()", "6,5");
            value("let x = 0; do x += 2; while (x > (x -= 1) && x < 5); return x", "5");
            value("let x = [1, 2, 3], y = ''; for (const z of x) { x = [9]; y += z } return y", "123");
            value("let x = { a: 1, b: 2 }, y = ''; for (const z in x) { x = {}; y += z } return y", "ab");
            value("let x = 1; const y = (x, x = x + 1, x) + x; return y", "4");
            value("let x = 'a'; return x + (x = 'b') + x + (x += 'c') + x", "abbbcbc");
            value("let x = 1, y = 2; return x + (y + (x = 5) + (y = 7) * x) + y", "50");
            value("let x = 1n; return String(x - (x += 3n)) + (x < (x = 5n))", "-3true");
            value("var x = 1; return x + x++ + x", "4");
            value("const x = 1; try { return x + (x = 2) } catch (e) { return e.name + x }", "TypeError1");
            value("let x = 1; return ((x, y) => x + x++ + y + y--)(x, x++) + ' ' + x", "4 2");
            value("let x = 2; return ((y = x + (x = 5)) => y)() + ' ' + x", "7 5");
            value("let x = 2; return ((y, z = y + (y = 5)) => [y, z].join())(1)", "5,6");
            value("let x = 1; const f = () => x; return x + (x = 5) + f()", "11");
            value("let x = 1; eval('0'); return x + (x = 5)", "6");
            value("let x = 1; with ({ x: 3 }) return x + (x = 5)", "8");
            value("return (function (x) { return x + (arguments[0] = 5) + x })(1)", "11");
            value("return (function (x) { return x + (x = 5) + arguments[0] })(1)", "11");
            value("const f = function* () { let x = 1; const y = x + (yield x++) + x; return y }(); f.next(); return f.next(7).value", "10");
        "##}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
    ]);
}

/// `1 && value` is the value, not the name or the property that it comes from, also where the constant makes the choice early.
#[test]
fn a_constant_choice_gives_a_value() {
    run_test_actions([
        TestAction::assert_eq(
            "(() => { const o = { f() { 'use strict'; return this === o } }; return [(1 && o.f)(), (0 || o.f)(), (null ?? o.f)(), (1 && o['f'])(), (1 && (o.f))(), (1 && o?.f)(), (1 && o.f)?.()].join() })()",
            js_str!("false,false,false,false,false,false,false"),
        ),
        TestAction::assert_eq(
            "(() => { const o = { f() { return this === o } }; with (o) return [(1 && f)(), (0 || f)(), f()].join() })()",
            js_str!("false,false,true"),
        ),
        TestAction::assert_eq(
            "(() => { let name = 1; return [(1 && eval)('typeof name'), (0 || eval)('typeof name'), (null ?? (eval))('typeof name'), eval('typeof name')].join() })()",
            js_str!("undefined,undefined,undefined,number"),
        ),
        TestAction::assert_eq(
            "{ let x = 1; eval(); (function Map() { return (1 && eval)('typeof Map') })() }",
            js_str!("function"),
        ),
        TestAction::assert_eq(
            "[() => typeof (1 && nothing), () => typeof (0 || nothing), () => typeof (null ?? nothing), () => typeof (nothing)].map(f => { try { return f() } catch (e) { return e.name } }).join()",
            js_str!("ReferenceError,ReferenceError,ReferenceError,undefined"),
        ),
        TestAction::assert_eq(
            "(() => { const o = { f: 1 }; return [delete (1 && o.f), 'f' in o, delete (0 || o.f), 'f' in o, delete (o.f), 'f' in o].join() })()",
            js_str!("true,true,true,true,true,false"),
        ),
        // To delete a private property is a SyntaxError and `super.x` a ReferenceError, but not to delete their values.
        TestAction::assert_eq(
            "[new (class { #x; y = delete (1 && this.#x) })().y, new (class { #x; y = delete (1 && this?.#x) })().y, ({ m() { return delete (0 || super.x) } }).m()].join()",
            js_str!("true,true,true"),
        ),
        TestAction::assert_eq(
            "[({ ['x']: 1 && function () {} }).x, ({ ['x']: 0 || (() => {}) }).x, ({ ['x']: null ?? class {} }).x, ({ ['x']: 1 && (function () {}) }).x,
              new (class { x = 1 && (() => {}) })().x, (class { static ['x'] = 0 || class {} }).x, ({ ['x']: 1 && function y() {} }).x, ({ ['x']: (function () {}) }).x
             ].map(f => `[${f.name}]`).join()",
            js_str!("[],[],[],[],[],[],[y],[x]"),
        ),
        TestAction::assert_eq(
            "[1 && 2, 0 && 2, 0 || 2, 1 || 2, null ?? 2, 1 ?? 2, (1 && (() => 3))(), 1 && [4][0]].join()",
            js_str!("2,0,2,1,2,1,3,4"),
        ),
    ]);
}

/// `x ** 2` isn't `x * x`: it reads and converts `x` once, and a `BigInt` can't be mixed with a number.
#[test]
fn a_square_reads_its_operand_once() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            let reads = 0, calls = 0, next = 2, x = 3;
            const holder = { get read() { reads++; return 4 } };
            const counted = { valueOf() { calls++; return 3 } }, rising = { valueOf() { return next++ } }, big = BigInt(3);
            const half = 1.5, least = -2147483648, text = "3", none = undefined, zero = -0;
        "#}),
        TestAction::assert_eq("[counted ** 2, calls].join()", js_str!("9,1")),
        TestAction::assert_eq("[rising ** 2, next].join()", js_str!("4,3")),
        TestAction::assert_eq(
            "let square; with (holder) square = read ** 2; [square, reads].join()",
            js_str!("16,1"),
        ),
        TestAction::assert_native_error(
            "big ** 2",
            JsNativeErrorKind::Type,
            "cannot mix BigInt and other types, use explicit conversions",
        ),
        TestAction::assert_eq("x **= 2", 9),
        TestAction::assert_eq(
            "[half ** 2, half ** 3, least ** 2, text ** 2, none ** 2, 1 / zero ** 2, x ** 2].join()",
            js_str!("2.25,3.375,4611686018427388000,9,NaN,Infinity,81"),
        ),
    ]);
}
