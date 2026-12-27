use boa_macros::js_str;
use indoc::indoc;

use crate::{
    Context, JsNativeErrorKind, Source, TestAction, builtins::function::OrdinaryFunction,
    run_test_actions,
};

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

/// The text of a direct `eval` can name the function expression around it, though nothing else there does.
#[test]
fn direct_eval_sees_the_name_of_a_function_expression() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const functions = {
                "function": b => [`(function f(n, m = @) { ${b} })`, "whole(0)"],
                "generator": b => [`(function* f(n, m = @) { ${b} })`, "whole(0).next()"],
                "async function": b => [`(async function f(n, m = @) { ${b} })`, "whole(0)"],
                "async generator": b => [`(async function* f(n, m = @) { ${b} })`, "whole(0).next()"],
            };
            const bodies = {
                "itself": "got = eval('f')",
                "arrow": "got = (() => eval('f'))()",
                "object method": "got = { m() { return eval('f') } }.m()",
                "class method": "got = new (class { m() { return eval('f') } })().m()",
                "field": "got = new (class { m = eval('f') })().m",
                "function in it": "got = (function () { return eval('f') })()",
                "function with a name in it": "got = (function g() { return eval('f') })()",
                "block": "{ let x = 1; got = eval('f') }",
                "loop": "for (let i = 0; i < 1; i++) { got = eval('f') }",
                "catch": "try { throw 1 } catch (e) { got = eval('f') }",
                "eval in the text": "got = eval(`eval('f')`)",
                "called by its name": "if (n) got = whole; else { const next = eval('f(1)'); if (next && next.next) next.next() }",
                "default": "got = m",
            };
            // An `eval` that sees no name of its own finds what stands in the next environment.
            const places = {
                "nothing around it": code => code,
                "a captured name": code => `const other = "other"; const keep = () => other; ${code}`,
                "a function": code => `return (function (other) { const keep = () => other; ${code} })("other")`,
                "a block": code => `{ let other = "other"; const keep = () => other; ${code} }`,
                "another f": code => `const f = "other"; const keep = () => f; { ${code} }`,
            };
            const wrong = [];
            let count = 0;
            for (const [kind, make] of Object.entries(functions))
                for (const [where, body] of Object.entries(bodies))
                    for (const [place, around] of Object.entries(places))
                        for (const strict of ["", "'use strict'; "]) {
                            const [text, call] = make(body);
                            const whole = text.replace("@", where === "default" ? "eval('f')" : "0");
                            const code = `${strict}${around(`let got = 0; const whole = ${whole}; ${call}; return got === whole ? "right" : typeof got;`)}`;
                            let got;
                            try { got = new Function(code)() } catch (e) { got = e.name }
                            count += 1;
                            if (got !== "right") wrong.push(`${strict}${kind}, ${where}, ${place}: ${got}`);
                        }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 4 * 13 * 5 * 2),
        TestAction::run(indoc! {r#"
            const rows = [
                ["return (function f(n) { return n ? eval('f(n - 1)') + 1 : 0 })(5)", 5],
                // A name inside hides it.
                ["return (function f(f) { return eval('f') })(7)", 7],
                ["return (function f() { var f; return eval('typeof f') })()", "undefined"],
                ["return (function f() { let f = 7; return eval('f') })()", 7],
                ["return (function f() { function f() { return 7 } return eval('f()') })()", 7],
                ["return (function f() { eval('var f = 7'); return eval('f') })()", 7],
                // It can't be written.
                ["return (function f() { eval('f = 7'); return eval('typeof f') })()", "function"],
                ["return (function f() { 'use strict'; return eval('f = 7') })()", "TypeError"],
                // It is no name outside.
                ["(function f() { return eval('f') })(); return typeof f", "undefined"],
                ["const f = 7; (function f() { return eval('f') })(); return f", 7],
                ["return (function f() { return (0, eval)('typeof f') })()", "undefined"],
            ];
            const run = code => { try { return new Function(code)() } catch (e) { return e.name } };
            const other = rows.filter(([code, wanted]) => run(code) !== wanted).map(([code]) => `${code}: ${run(code)}`);
        "#}),
        TestAction::assert_eq("other.join('; ')", js_str!("")),
        TestAction::assert_eq("rows.length", 11),
    ]);
}

/// An `eval` around a function expression can't see its name, so the function gets no environment for it.
#[test]
fn a_function_expression_keeps_its_name_for_the_evals_inside() {
    let context = &mut Context::default();
    for (source, kept) in [
        ("(function g() {})", false),
        (
            "(function f() { eval(''); return function g() {} })()",
            false,
        ),
        (
            "(function f() { eval(''); return function* g() {} })()",
            false,
        ),
        ("(function g() { return eval('g') })", true),
        ("(function g(a = eval('g')) {})", true),
        ("(function g() { return () => eval('g') })", true),
        (
            "(function g() { return function () { return eval('g') } })",
            true,
        ),
        (
            "(function g() { return { m() { return eval('g') } } })",
            true,
        ),
        ("(function g() { return class { a = eval('g') } })", true),
    ] {
        let function = context.eval(Source::from_bytes(source)).expect(source);
        let function = function.as_object().expect(source);
        let function = function
            .downcast_ref::<OrdinaryFunction>()
            .expect("a function of a script");
        assert_eq!(
            function.codeblock().has_binding_identifier(),
            kept,
            "{source}"
        );
    }
}

/// A constant outside doesn't stand in the way of a write to what hides it: an object of a `with`, or a `var` of a direct `eval`.
#[test]
fn a_write_to_what_hides_a_constant() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            // Each writes to `x`, which is 1 where the write goes, and says what `x` is then.
            const writes = {
                "x = 2": 2, "x += 2": 3, "x -= 2": -1, "x++": 2, "++x": 2, "x--": 0, "(x) = 2": 2, "x &&= 2": 2, "x ||= 2": 1, "x ??= 2": 1,
                "[x] = [2]": 2, "[...x] = [2]": "2", "({ x } = { x: 2 })": 2, "({ a: x = 2 } = {})": 2, "({ ...x } = { a: 2 })": "[object Object]",
                "for (x of [2]);": 2, "for (x in { k: 1 });": "k", "for ([x] of [[2]]);": 2,
                "(() => { x = 2 })()": 2, "(() => { x++ })()": 2, "eval('x = 2')": 2, "{ let y = 1; x = 2 }": 2, "x = x + 1": 2,
            };
            // How something hides the constant, and what the constant is afterwards.
            const places = {
                "with": w => `const o = { x: 1 }; with (o) { ${w} } return [o.x, x]`,
                "with a function": w => `const o = { x: 1 }; (function () { with (o) { ${w} } })(); return [o.x, x]`,
                "a function in a with": w => `const o = { x: 1 }; with (o) (function () { ${w} })(); return [o.x, x]`,
                "two withs": w => `const o = { x: 1 }; with (o) with ({}) { ${w} } return [o.x, x]`,
                "a proxy": w => `const o = { x: 1 }; with (new Proxy(o, {})) { ${w} } return [o.x, x]`,
                "an eval": w => `let seen; (function () { eval("var x = 1"); ${w}; seen = x })(); return [seen, x]`,
            };
            const constants = {
                "const": code => [`const x = 0; ${code}`, 0],
                "a const in a block": code => [`{ const x = 0; { ${code} } }`, 0],
                "a function's name": code => [`return (function x() { ${code} })()`, "function"],
            };
            const wrong = [];
            let count = 0;
            for (const [write, wanted] of Object.entries(writes))
                for (const [place, inside] of Object.entries(places))
                    for (const [constant, around] of Object.entries(constants)) {
                        const [code, kept] = around(inside(write));
                        count += 1;
                        let got;
                        try {
                            const [hidden, outside] = new Function(code)();
                            got = `${hidden} ${typeof outside === "function" ? "function" : outside}`;
                        } catch (e) { got = e }
                        if (got !== `${wanted} ${kept}`) wrong.push(`${constant}, ${place}, ${write}: ${got}`);
                    }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 23 * 6 * 3),
        TestAction::run(indoc! {r#"
            const rows = [
                // Nothing hides the constant, so it is refused as ever, once the right side has run.
                ["const x = 0; with ({}) x = 2", "TypeError"],
                ["const x = 0; with ({}) for (x of [2]);", "TypeError"],
                ["const x = 0; with ({ x: 1, [Symbol.unscopables]: { x: true } }) x = 2", "TypeError"],
                ["const o = { x: 1 }; with (o) { const x = 0; try { x = 2 } catch (e) { return e.name + o.x } }", "TypeError1"],
                ["const x = 0; let ran = 0; try { with ({}) x = (ran = 1) } catch (e) { return e.name + ran }", "TypeError1"],
                ["const x = 0; let closed = 0; const it = { [Symbol.iterator]: () => ({ next: () => ({ value: 1 }), return() { closed++; return {} } }) }; try { with ({}) for (x of it); } catch (e) { return e.name + closed }", "TypeError1"],
                ["const x = 1; with ({}) x ||= 2; return x", 1],
                ["const x = 0; (() => { x = 2 })()", "TypeError"],
                // A function's own name ignores the write, and strict code doesn't.
                ["return (function f() { f = 2; return typeof f })()", "function"],
                ["return (function f() { with ({}) f = 2; return typeof f })()", "function"],
                ["return (function f() { 'use strict'; f = 2 })()", "TypeError"],
                ["return (function f() { (function () { 'use strict'; f = 2 })() })()", "TypeError"],
                // The object decides how it is written.
                ["const x = 0; let got; const o = { set x(value) { got = value } }; with (o) x = 2; return got", 2],
                ["const x = 0, o = Object.freeze({ x: 1 }); with (o) x = 2; return o.x", 1],
                ["const x = 0, o = Object.freeze({ x: 1 }); with (o) (() => { 'use strict'; x = 2 })()", "TypeError"],
                ["const x = 0, o = { x: 1 }; with (o) return (x = 2) + (x += 1) + x++ + ++x", 13],
            ];
            const run = code => { try { return new Function(code)() } catch (e) { return e.name } };
            const other = rows.filter(([code, wanted]) => run(code) !== wanted).map(([code]) => `${code}: ${run(code)}`);
        "#}),
        TestAction::assert_eq("other.join('; ')", js_str!("")),
        TestAction::assert_eq("rows.length", 16),
        // The same for a constant of a script.
        TestAction::run(
            "const constant = 0, object = { constant: 1 }; with (object) constant = 2;",
        ),
        TestAction::assert_eq("[object.constant, constant].join()", js_str!("2,0")),
    ]);
}
