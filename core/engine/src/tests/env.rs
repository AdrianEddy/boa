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

/// The text of a direct `eval` can name the `arguments` object of the function around it, though nothing else there does.
#[test]
fn direct_eval_sees_the_arguments_object() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            // Each is called with 7 and 8, or as its row says. `@` is the `eval`.
            const forms = {
                "function": "return (function () { return @ })(7, 8)",
                "declaration": "function f() { return @ } return f(7, 8)",
                "object method": "return { m() { return @ } }.m(7, 8)",
                "class method": "return new (class { m() { return @ } })().m(7, 8)",
                "static method": "return (class { static m() { return @ } }).m(7, 8)",
                "private method": "return new (class { #m() { return @ } n() { return this.#m(7, 8) } })().n()",
                "constructor": "return new (class { constructor() { this.m = @ } })(7, 8).m",
                "generator": "return (function* () { yield @ })(7, 8).next().value",
                "generator method": "return { *m() { yield @ } }.m(7, 8).next().value",
                "async function": "let r; (async function () { r = @ })(7, 8); return r",
                "async generator": "let r; (async function* () { r = @ })(7, 8).next(); return r",
                "arrow": "return (function () { return (() => @)(1) })(7, 8)",
                "arrow in an arrow": "return (function () { return (() => () => @)(1)(2) })(7, 8)",
                "arrow in a method": "return { m() { return (() => @)(1) } }.m(7, 8)",
                "arrow called later": "return (function () { return () => @ })(7, 8)(1)",
                "function in a function": "return (function () { return (function () { return @ })(7, 8) })(1)",
                "default": "return (function (a, b, c = @) { return c })(7, 8)",
                "arrow in a default": "return (function (a, b, c = () => @) { return c() })(7, 8)",
                "key of a parameter": "return (function (a, b, { [@]: c } = { '2:7': '2:7' }) { return c })(7, 8)",
                "block": "return (function () { { let x = 1; return @ } })(7, 8)",
                "loop": "return (function () { for (let i = 0; ; i++) { return @ } })(7, 8)",
                "catch": "return (function () { try { throw 1 } catch (e) { return @ } })(7, 8)",
                "function text": "return new Function(`return ${text}`)(7, 8)",
            };
            const texts = {
                "the name": "eval(\"arguments.length + ':' + arguments[0]\")",
                "in parentheses": "(eval)(\"arguments.length + ':' + arguments[0]\")",
                "an eval in the text": "eval(\"eval('arguments.length') + ':' + eval('arguments[0]')\")",
                "an arrow in the text": "eval(\"(() => arguments.length + ':' + arguments[0])(1)\")",
                "a text from elsewhere": "eval(text.slice(6, -2))",
            };
            const text = texts["the name"];
            const run = code => { try { return new Function("text", code)(text) } catch (e) { return e.name } };
            const wrong = [];
            let count = 0;
            for (const [form, code] of Object.entries(forms))
                for (const [spelling, call] of Object.entries(texts))
                    // Strict code has another kind of `arguments` object.
                    for (const strict of ["", "'use strict'; "]) {
                        count += 1;
                        const got = run(strict + code.replace("@", () => call));
                        if (got !== "2:7") wrong.push(`${strict}${form}, ${spelling}: ${got}`);
                    }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 23 * 5 * 2),
        TestAction::run(indoc! {r#"
            const rows = [
                // Other bindings of that name.
                ["return (function (arguments) { return eval('arguments') })(7)", 7],
                ["return (function (arguments = 5) { return eval('arguments') })()", 5],
                ["return (function ({ arguments }) { return eval('arguments') })({ arguments: 3 })", 3],
                ["return (function () { var arguments; return eval('arguments[0]') })(7)", 7],
                ["return (function () { var r = eval('arguments[0]'); var arguments = 4; return r + arguments })(7)", 11],
                ["return (function () { let arguments = 4; return eval('arguments') })(7)", 4],
                ["return (function (a = 1) { let arguments = 4; return eval('arguments') })(7)", 4],
                ["return (function () { { let arguments = 4; eval('arguments') } return eval('arguments[0]') })(7)", 7],
                ["return (function () { function arguments() { return 6 } return eval('arguments()') })(7)", 6],
                // A function of that name in a block: the `eval` sees what the name itself does.
                ["const block = '{ function arguments() {} } return '; return new Function(block + \"eval('typeof arguments')\")(7) === new Function(block + 'typeof arguments')(7)", true],
                ["return (function () { eval('var arguments = 5'); return arguments })(7)", 5],
                ["return (function () { eval('var arguments = 5'); return eval('arguments') })(7)", 5],
                ["return (function () { with ({}) { return eval('arguments[0]') } })(7)", 7],
                ["return (function () { with ({ arguments: [1] }) { return eval('arguments[0]') } })(7)", 1],
                // It is one object, and tied to the parameters like the one that the function names itself.
                ["return (function () { return eval('arguments') === eval('arguments') })(7)", true],
                ["return (function () { return eval('arguments') === arguments })(7)", true],
                ["return (function f() { return eval('arguments.callee === f') })(7)", true],
                ["return (function (a) { eval('arguments[0] = 5'); return a })(7)", 5],
                ["return (function (a) { a = 5; return eval('arguments[0]') })(7)", 5],
                ["return (function (a) { eval('a = 5'); return eval('arguments[0]') })(7)", 5],
                ["return (function (a) { 'use strict'; a = 5; return eval('arguments[0]') })(7)", 7],
                ["return (function (a = 1) { a = 5; return eval('arguments[0]') })(7)", 7],
                ["return (function () { eval('arguments = 3'); return eval('arguments') })(7)", 3],
                ["return (function () { 'use strict'; return eval('arguments = 3') })(7)", "SyntaxError"],
                ["return (function () { return eval('delete arguments') })(7)", false],
                ["return (function f(n) { return n ? f(n - 1) + eval('arguments[0]') : 0 })(3)", 6],
                // An `eval` that isn't a direct one, and a place without a function.
                ["return (function () { return (0, eval)('typeof arguments') })(7)", "undefined"],
                ["return (function (eval) { return eval('arguments') })(x => 'called with ' + x)", "called with arguments"],
                ["return (0, eval)(\"(() => eval('typeof arguments'))(7)\")", "undefined"],
                ["return (function () { return new (class { f = eval('1') })().f })(7)", 1],
                ["return (function () { return new (class { f = eval('arguments') })().f })(7)", "SyntaxError"],
            ];
            const other = rows.filter(([code, wanted]) => run(code) !== wanted).map(([code]) => `${code}: ${run(code)}`);
        "#}),
        TestAction::assert_eq("other.join('; ')", js_str!("")),
        TestAction::assert_eq("rows.length", 31),
    ]);
}
