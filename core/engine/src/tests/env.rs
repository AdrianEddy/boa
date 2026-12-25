use boa_macros::js_str;
use indoc::indoc;

use crate::{JsNativeErrorKind, TestAction, run_test_actions};

#[test]
// https://github.com/boa-dev/boa/issues/2317
fn fun_block_eval_2317() {
    run_test_actions([
        TestAction::assert_eq(
            indoc! {r#"
                (function(y){
                    {
                        eval("var x = 'inner';");
                    }
                    return y + x;
                })("arg");
            "#},
            js_str!("arginner"),
        ),
        TestAction::assert_eq(
            indoc! {r#"
                (function(y = "default"){
                    {
                        eval("var x = 'inner';");
                    }
                    return y + x;
                })();
            "#},
            js_str!("defaultinner"),
        ),
    ]);
}

#[test]
// https://github.com/boa-dev/boa/issues/2719
fn with_env_not_panic() {
    run_test_actions([TestAction::assert_native_error(
        indoc! {r#"
            with({ p1:1,  }) {k[oa>>2]=d;}
            {
            let a12345678901234567890123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890 = 1,
                b = "";
            }
        "#},
        JsNativeErrorKind::Reference,
        "k is not defined",
    )]);
}

#[test]
// https://github.com/boa-dev/boa/issues/4350
fn indirect_eval_function_var_binding_4350() {
    run_test_actions([TestAction::assert_eq(
        indoc! {r#"
            var t = [];

            var s1 = `
            function core() { t.push(1) }

            core.prototype.a = function () { t.push(2) }
            core.prototype.b = function () { t.push(3) }
            `;
            var s2 = `
            function core() { t.push(1) }

            core.prototype.a = function () { t.push(2) }
            core.prototype.b = function () { t.push(3) }
            var core = new core();
            `;
            var s3 = `
            function core() { t.push(1) }
            var core = new core();
            `;

            function run_ctx(s) {
                (1,eval)(s);
            }

            function test() {
                run_ctx(s1);
                var core1 = new core();

                run_ctx(s2);
                var core2 = core;

                run_ctx(s3);
                var core3 = core;
                return [core1, core2, core3].toString();
            }

            test();
        "#},
        js_str!("[object Object],[object Object],[object Object]"),
    )]);
}

#[test]
// https://github.com/boa-dev/boa/issues/5333
fn eval_created_bindings_can_be_deleted_5333() {
    run_test_actions([
        TestAction::assert_eq(
            indoc! {r#"
                (function() {
                    var initial = null;
                    var deleted = null;
                    var postDeletion;
                    eval('initial = x; deleted = delete x; postDeletion = function() { x; }; var x;');
                    try {
                        postDeletion();
                        return 'no throw';
                    } catch (e) {
                        return String(initial) + ':' + String(deleted) + ':' + e.name;
                    }
                }());
            "#},
            js_str!("undefined:true:ReferenceError"),
        ),
        TestAction::assert_eq(
            indoc! {r#"
                (function() {
                    var initial;
                    var deleted = null;
                    var postDeletion;
                    eval('initial = f; deleted = delete f; postDeletion = function() { f; }; function f() { return 33; }');
                    try {
                        postDeletion();
                        return 'no throw';
                    } catch (e) {
                        return typeof initial + ':' + String(initial()) + ':' + String(deleted) + ':' + e.name;
                    }
                }());
            "#},
            js_str!("function:33:true:ReferenceError"),
        ),
        TestAction::assert_eq(
            indoc! {r#"
                (function() {
                    delete globalThis.x;
                    eval('delete x; var x = 1;');
                    var result = typeof globalThis.x + ':' + String(globalThis.x);
                    delete globalThis.x;
                    return result;
                }());
            "#},
            js_str!("number:1"),
        ),
        TestAction::assert_eq(
            indoc! {r#"
                (function() {
                    delete globalThis.x;
                    var result = eval('var x = delete x; x;');
                    var global = globalThis.x;
                    delete globalThis.x;
                    return String(result) + ':' + String(global);
                }());
            "#},
            js_str!("true:true"),
        ),
        TestAction::assert_eq(
            indoc! {r#"
                (function() {
                    delete globalThis.x;
                    var x = 'outer';
                    var result = (function() {
                        return eval('var x = delete x; x;');
                    }());
                    var global = globalThis.x;
                    delete globalThis.x;
                    return String(result) + ':' + String(x) + ':' + String(global);
                }());
            "#},
            js_str!("true:true:undefined"),
        ),
        TestAction::assert_eq(
            indoc! {r#"
                (function() {
                    delete globalThis.x;
                    eval('var x; delete x;');
                    eval('var x = 2;');
                    var result = String(x) + ':' + String(globalThis.x);
                    delete globalThis.x;
                    return result;
                }());
            "#},
            js_str!("2:undefined"),
        ),
        TestAction::assert_eq(
            indoc! {r#"
                (function() {
                    delete globalThis.f;
                    eval('function f() {}; delete f;');
                    eval('function f() { return 2; }');
                    var result = String(f()) + ':' + String(globalThis.f);
                    delete globalThis.f;
                    return result;
                }());
            "#},
            js_str!("2:undefined"),
        ),
    ]);
}

/// A direct `eval` in a method, in the value of a field or in a static block sees the names of the function around it, though
/// nothing else there uses them.
#[test]
fn direct_eval_in_a_method_sees_the_names_around_it() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const forms = {
                "object method": "return { m() { return eval('x') } }.m()",
                "object method's key": "return Object.keys({ [eval('x')]() {} })[0]",
                "object getter": "return { get m() { return eval('x') } }.m",
                "object method's parameter": "return { m(a = eval('x')) { return a } }.m()",
                "class method": "return new (class { m() { return eval('x') } })().m()",
                "class method's key": "return Object.getOwnPropertyNames((class { [eval('x')]() {} }).prototype)[1]",
                "class method's parameter": "return new (class { m(a = eval('x')) { return a } })().m()",
                "static method": "return (class { static m() { return eval('x') } }).m()",
                "getter": "return new (class { get m() { return eval('x') } })().m",
                "private method": "return new (class { #m() { return eval('x') } n() { return this.#m() } })().n()",
                "constructor": "return new (class { constructor() { this.m = eval('x') } })().m",
                "field": "return new (class { m = eval('x') })().m",
                "field's key": "return Object.keys(new (class { [eval('x')] = 1 })())[0]",
                "static field": "return (class { static m = eval('x') }).m",
                "private field": "return new (class { #m = eval('x'); n() { return this.#m } })().n()",
                "static block": "let r; (class { static { r = eval('x') } }); return r",
                "heritage": "return new (class extends eval('(class { m() { return x } })') {})().m()",
                "method's arrow": "return new (class { m() { return (() => eval('x'))() } })().m()",
                "method in a method": "return new (class { m() { return { n() { return eval('x') } } } })().m().n()",
                "class in a field": "return new (class { m = class { static n = eval('x') } })().m.n",
                "accessor's setter": "let r; ({ set m(v) { r = eval('x') } }).m = 1; return r",
                "generator method": "return [...{ *m() { yield eval('x') } }.m()][0]",
            };
            const places = {
                "a let": f => `let x = "x"; ${f}`,
                "a const": f => `const x = "x"; ${f}`,
                "a parameter": f => `return (function (x) { ${f} })("x")`,
                "a block": f => `{ let x = "x"; ${f} }`,
                "a loop": f => `for (const x of ["x"]) { ${f} }`,
                "a counting loop": f => `for (let x = "x"; ;) { ${f} }`,
                "a switch": f => `switch (0) { case 0: let x = "x"; ${f} }`,
                "a catch": f => `try { throw "x" } catch (x) { ${f} }`,
                "a var": f => `var x = "x"; ${f}`,
            };
            const wrong = [];
            let count = 0;
            for (const [form, code] of Object.entries(forms))
                for (const [place, make] of Object.entries(places)) {
                    count += 1;
                    let got;
                    try { got = new Function(make(code))() } catch (e) { got = e }
                    if (got !== "x") wrong.push(`${form}, ${place}: ${got}`);
                }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 22 * 9),
    ]);
}
