use crate::{JsNativeErrorKind, JsValue, TestAction, run_test_actions};
use boa_macros::js_str;
use indoc::indoc;

#[test]
fn object_spread() {
    run_test_actions([
        TestAction::run(indoc! {r#"
                var b = {x: -1, z: -3}
                var a = {x: 1, y: 2, ...b};
            "#}),
        TestAction::assert_eq("a.x", -1),
        TestAction::assert_eq("a.y", 2),
        TestAction::assert_eq("a.z", -3),
    ]);
}

#[test]
fn object_rest_excludes_nested_pattern_keys() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            let reads = 0;
            const source = {
                get b() {
                    reads++;
                    return { c: 2 };
                },
                d: 3,
            };
            const { b: { c } = {}, ...rest } = source;
        "#}),
        TestAction::assert_eq("c", 2),
        TestAction::assert_eq("rest.d", 3),
        TestAction::assert_eq(r#"Object.hasOwn(rest, "b")"#, false),
        TestAction::assert_eq("reads", 1),
        TestAction::run(indoc! {r#"
            const symbol = Symbol("nested");
            let conversions = 0;
            const key = {
                [Symbol.toPrimitive]() {
                    conversions++;
                    return symbol;
                },
            };
            let value, computedRest;
            ({ [key]: { value } = { value: 5 }, ...computedRest } = {
                [symbol]: undefined,
                keep: 4,
            });
        "#}),
        TestAction::assert_eq("value", 5),
        TestAction::assert_eq("computedRest.keep", 4),
        TestAction::assert_eq("Object.hasOwn(computedRest, symbol)", false),
        TestAction::assert_eq("conversions", 1),
    ]);
}

/// The rest leaves out every key of the pattern, wherever it goes itself, and each is read once.
#[test]
fn object_rest_into_a_name_or_a_property() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const targets = {
                "rest": () => rest,
                "o.rest": o => o.rest,
                "o['re' + 'st']": o => o.rest,
                "o.list[0]": o => o.list[0],
            };
            const elements = [
                "a", "a = 9", "a: b", "a: b = 9", "'a': b", "'a': b = 9", "['a']: b", "[key]: b",
                "a: o.b", "a: o.b = 9", "['a']: o.b", "[key]: o.b = 9",
                "a: { x }", "a: { x } = {}", "a: [x]", "a: [x] = []", "['a']: { x } = {}", "[key]: [x] = []", "a: { x, ...o.inner }",
            ];
            var a, b, x, key, rest;
            const wrong = [];
            let count = 0;
            for (const [target, read] of Object.entries(targets)) {
                for (const element of elements) {
                    count += 1;
                    let reads = 0, keys = 0;
                    const value = Object.assign([1], { x: 2 });
                    const source = { get a() { reads += 1; return value; }, c: 3 };
                    const o = { list: [] };
                    key = { toString() { keys += 1; return "a"; } };
                    new Function("o", "source", `({ ${element}, ...${target} } = source)`)(o, source);
                    const got = [Object.keys(read(o)), reads, keys].join();
                    const wanted = ["c", 1, element.includes("[key]") ? 1 : 0].join();
                    if (got !== wanted) wrong.push(`${element}, ...${target}: ${got}`);
                }
            }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 4 * 19),
    ]);
}

/// A property that takes the rest of an object is worked out before the source is copied, as every other target of a pattern is.
#[test]
fn object_rest_works_out_its_property_before_the_copy() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const targets = {
                "at('object').r": o => o.r, "at('object')[at('key')]": o => o.key, "(at('object').r)": o => o.r, "(at('object')[at('key')])": o => o.key,
                "at('object').list[at('key')]": o => o.list.key,
            };
            // What stands in front of the rest, its own steps, and the keys that are left for the rest.
            const elements = { "": [[], ["a", "b"]], "a, ": [["read a"], ["b"]], "[at('b')]: a, ": [["b", "read b"], ["a"]] };
            const wrong = [];
            let count = 0;
            for (const [target, read] of Object.entries(targets))
                for (const [element, [first, rest]] of Object.entries(elements)) {
                    const steps = [], o = { list: {} };
                    const source = new Proxy({ a: 1, b: 2 }, {
                        get(t, key) { steps.push(`read ${key}`); return t[key] },
                        getOwnPropertyDescriptor(t, key) { steps.push(`copy ${key}`); return Reflect.getOwnPropertyDescriptor(t, key) },
                    });
                    const at = name => { steps.push(name); return name === "object" ? o : name };
                    new Function("at", "source", `let a; ({ ${element}...${target} } = source)`)(at, source);
                    const place = target.includes("key") ? ["object", "key"] : ["object"];
                    const copy = rest.flatMap(key => [`copy ${key}`, `read ${key}`]);
                    count += 1;
                    if (steps.join() !== [...first, ...place, ...copy].join() || Object.keys(read(o)).join() !== rest.join()) wrong.push(`...${target} behind '${element}': ${steps}`);
                }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 5 * 3),
        TestAction::assert_eq(
            "(() => { const a = {}; ({ ...a[a.x = 0] } = a); return JSON.stringify(a) })()",
            js_str!(r#"{"0":{"x":0},"x":0}"#),
        ),
    ]);
}

/// What looks like a pattern and isn't one is an early error, and what stands beside it is still taken.
#[test]
fn literals_that_are_no_patterns() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            const refused = [
                // Nothing follows the rest of a pattern, not even a comma.
                "({ ...a, } = {})", "({ b, ...a, } = {})", "({ ...o.b, } = {})", "({ 0: { ...a, } } = [{}])", "[{ ...a, }] = [{}]", "for ({ ...a, } of []);",
                "({ ...a, }) => 0", "({ ...a, } = {}) => 0", "[...a, ] = []",
                // A property is no parameter, wherever it stands in the pattern.
                "({ a: o.b }) => 0", "({ 0: o.b }) => 0", "({ [a]: o['b'] }) => 0", "({ a: o.b = 1 }) => 0", "({ ...o.b }) => 0", "({ a: { b: o.b } }) => 0",
                "({ a: [o.b] }) => 0", "({ 0: [o.b] }) => 0", "([o.b]) => 0", "([o.b = 1]) => 0", "([...o.b]) => 0", "([[o.b]]) => 0", "([...[o.b]]) => 0",
                "({ a: o.b } = {}) => 0", "([o.b] = []) => 0", "({ a: { b: o.b } = {} }) => 0", "([[o.b] = []]) => 0", "(b, { a: o.b }) => 0", "(b, { a: o.b }, c) => 0",
                "async ({ a: o.b }) => 0", "(function ({ a: o.b }) {})", "(o.b) => 0", "(o.b = 1) => 0",
                // Nor is a name in parentheses.
                "((a)) => 0", "((a) = 1) => 0", "(b, (a)) => 0", "([(a)]) => 0", "([(a) = 1]) => 0", "([...(a)]) => 0", "([[(a)] = []]) => 0", "([((a)) = 1]) => 0",
                "({ a: (b) }) => 0", "({ a: (b) = 1 }) => 0", "({ ...(a) }) => 0", "({ a: { b: (c) = 1 } }) => 0", "({ a: { b: (c) = 1 } = {} } = {}) => 0",
                // A default has one spelling.
                "(a += 1) => 0", "(b, a ??= 1) => 0", "([a += 1]) => 0",
                // A pattern has no parentheses around it.
                "for (({ a }) of []);", "for (([a]) of []);", "for (({ 0: [a] }) of []);", "for ((({ a })) of []);", "for (({ a }) in {});", "for (([a]) in {});",
                "({ a }) = {}", "([a]) = []", "[([a])] = [[]]", "({ a: ({ b }) } = {})", "[...([a])] = []", "([([a])]) => 0",
            ];
            const taken = [
                "({ ...a })", "({ ...a, })", "({ ...a, b, })", "({ a, } = {})", "({ a: b, } = {})", "[a, ] = []", "[...[a, ]] = []", "({ a: { ...b, } })", "f({ ...a, })",
                "({ a: { ...b, }.c } = {})", "({ a = { ...b, } } = {})",
                "({ a: o.b } = {})", "([o.b] = [])", "({ a: b = o.b }) => 0", "({ [o.b]: a }) => 0", "({ a = o.b }) => 0", "([a = o.b]) => 0", "({ a } = o.b) => 0",
                "({ a = ({ b: o.b } = {}) }) => 0", "([a = ([o.b] = [])]) => 0", "({ a: { b } = o.b }) => 0",
                "((a) = 1)", "[(a) = 1] = []", "({ a: (b) = 1 } = {})", "(a = (b)) => 0", "(a = ((b) = 1)) => 0", "({ a = (b) }) => 0", "({ [(b)]: a }) => 0", "([a = ([(b) = 1] = [])]) => 0",
                "(a), (b, c) => 0", "f((a), ([b = (c)]) => 0)",
                "for ({ a } of []);", "for ([a] of []);", "for ((a) of []);", "for ((o.b) of []);", "for (((o.b)) in {});", "for ((a) in {});",
            ];
            const loads = code => { try { new Function("a", "b", "c", "f", "o", code); return true } catch (e) { return e.name } };
            const wrong = [...refused.filter(code => loads(code) !== "SyntaxError"), ...taken.filter(code => loads(code) !== true)];
        "#}),
        TestAction::assert_eq("wrong.join(' | ')", js_str!("")),
        TestAction::assert_eq("[refused.length, taken.length].join()", js_str!("60,37")),
    ]);
}

/// An object literal becomes a pattern with every kind of property name before every kind of target.
#[test]
fn object_pattern_takes_every_name_before_every_target() {
    run_test_actions([
        TestAction::run(indoc! {r#"
            // The names of the property `a`, and of the property `0`.
            const names = { a: ["a", "'a'", "['a']", "[key.a]"], 0: ["0", "'0'", "[0]", "[key[0]]", "0x0"] };
            const key = { a: "a", 0: "0" };
            // What a property has to hold so that 7 arrives.
            const targets = {
                "b": 7, "b = 9": 7, "o.b": 7, "o.b = 9": 7, "o['b']": 7,
                "[b]": [7], "[b] = [9]": [7], "[o.b]": [7], "[, ...[b]]": [1, 7],
                "(b)": 7, "((b)) = 9": 7, "(o.b)": 7, "[(b)]": [7], "{ x: (b) }": { x: 7 },
                "{ b }": { b: 7 }, "{ b = 9 }": { b: 7 }, "{ x: b }": { x: 7 }, "{ 0: b = 9 } = {}": [7], "{ [key.a]: [b] = [9] }": { a: [7] },
            };
            const places = {
                "assignment": pattern => `(${pattern} = source);`,
                "for of": pattern => `for (${pattern} of [source]);`,
                "elements": pattern => `[${pattern}] = [source];`,
                "parameter": pattern => `((${pattern}) => { o.b = b })(source);`,
            };
            const wrong = [];
            let count = 0;
            for (const [property, spellings] of Object.entries(names))
                for (const name of spellings)
                    for (const [target, value] of Object.entries(targets))
                        for (const [place, make] of Object.entries(places)) {
                            // A parameter is no property and has no parentheses.
                            if (place === "parameter" && /o|\(/.test(target)) continue;
                            for (const strict of ["", "'use strict'; "]) {
                                const code = `${strict}let b; ${make(`{ ${name}: ${target} }`)} return o.b ?? b`;
                                const run = source => {
                                    try { return new Function("o", "key", "source", code)({}, key, source) } catch (e) { return e.name }
                                };
                                count += 1;
                                if (run({ [property]: value }) !== 7) wrong.push(`${code}: ${run({ [property]: value })}`);
                                // A default fills in for a property that isn't there.
                                if (target.includes("= [9]") && !target.startsWith("{") || target === "b = 9" || target === "o.b = 9") {
                                    if (run({}) !== 9) wrong.push(`${code} without the property: ${run({})}`);
                                }
                            }
                        }
        "#}),
        TestAction::assert_eq("wrong.join('; ')", js_str!("")),
        TestAction::assert_eq("count", 2 * 9 * (3 * 19 + 10)),
        // The rest goes into the same targets.
        TestAction::assert_eq(
            "(() => { let a, b, o = {}; ({ 0: a, ...(b) } = [1, 2]); [...(a)] = 'xy'; [...((o.c))] = 'z'; return JSON.stringify([a, b, o]) })()",
            js_str!(r#"[["x","y"],{"1":2},{"c":["z"]}]"#),
        ),
        // A function without a name takes the target's.
        TestAction::assert_eq(
            "(() => { let b, c, d; ({ 0: b = () => {}, ['k']: c = function () {}, k: d = class {} } = {}); return [b.name, c.name, d.name].join() })()",
            js_str!("b,c,d"),
        ),
        // But not from one in parentheses.
        TestAction::assert_eq(
            "(() => { let b, c; ({ 0: (b) = () => {} } = {}); [(c) = () => {}] = []; return JSON.stringify([b.name, c.name]) })()",
            js_str!(r#"["",""]"#),
        ),
        // Strict code has no `eval` and no `arguments` for a target.
        TestAction::assert_eq(
            indoc! {r#"
                const patterns = [
                    "{ @ }", "{ a: @ }", "{ 0: @ }", "{ [key]: @ }", "{ a: @ = 1 }", "{ 0: @ = 1 }", "{ [key]: @ = 1 }", "{ @ = 1 }",
                    "{ ...@ }", "{ a: { ...@ } }", "{ 0: { ...@ } }", "[@]", "[@ = 1]", "[...@]", "[...[@]]", "{ a: [@] }", "{ 0: [@] }", "{ 0: [...@] }",
                ];
                ["eval", "arguments"].flatMap(name => patterns.flatMap(element => {
                    const pattern = `(${element.replace("@", name)} = []);`;
                    const loads = strict => { try { new Function(strict + pattern); return true } catch (e) { return e.name } };
                    return loads("") === true && loads("'use strict';") === "SyntaxError" ? [] : [pattern];
                })).join("; ")
            "#},
            js_str!(""),
        ),
    ]);
}

#[test]
fn spread_with_arguments() {
    run_test_actions([
        TestAction::run(indoc! {r#"
                const a = [1, "test", 3, 4];
                function foo(...a) {
                    return arguments;
                }

                var result = foo(...a);
            "#}),
        TestAction::assert_eq("result[0]", 1),
        TestAction::assert_eq("result[1]", js_str!("test")),
        TestAction::assert_eq("result[2]", 3),
        TestAction::assert_eq("result[3]", 4),
    ]);
}

#[test]
fn array_rest_with_arguments() {
    run_test_actions([
        TestAction::run_harness(),
        TestAction::run(indoc! {r#"
                var b = [4, 5, 6]
                var a = [1, 2, 3, ...b];
            "#}),
        TestAction::assert("arrayEquals(a, [ 1, 2, 3, 4, 5, 6 ])"),
    ]);
}

#[test]
fn spread_shallow_clone() {
    run_test_actions([TestAction::assert(indoc! {r#"
            var a = { x: {} };
            var aClone = { ...a };

            a.x === aClone.x
        "#})]);
}

#[test]
fn spread_merge() {
    run_test_actions([
        TestAction::run(indoc! {r#"
                var a = { x: 1, y: 2 };
                var b = { x: -1, z: -3, ...a };
            "#}),
        TestAction::assert_eq("b.x", 1),
        TestAction::assert_eq("b.y", 2),
        TestAction::assert_eq("b.z", -3),
    ]);
}

#[test]
fn spread_overriding_properties() {
    run_test_actions([
        TestAction::run(indoc! {r#"
                var a = { x: 0, y: 0 };
                var aWithOverrides = { ...a, ...{ x: 1, y: 2 } };
            "#}),
        TestAction::assert_eq("aWithOverrides.x", 1),
        TestAction::assert_eq("aWithOverrides.y", 2),
    ]);
}

#[test]
fn spread_getters_in_initializer() {
    run_test_actions([TestAction::assert_eq(
        indoc! {r#"
                var a = { x: 42 };
                var aWithXGetter = { ...a, get x() { throw new Error('not thrown yet') } };
            "#},
        JsValue::undefined(),
    )]);
}

#[test]
fn spread_getters_in_object() {
    run_test_actions([TestAction::assert_native_error(
        indoc! {r#"
            var a = { x: 42 };
            var aWithXGetter = { ...a, ... { get x() { throw new Error('not thrown yet') } } };
        "#},
        JsNativeErrorKind::Error,
        "not thrown yet",
    )]);
}

#[test]
fn spread_setters() {
    run_test_actions([TestAction::assert_eq(
        "var z = { set x(nexX) { throw new Error() }, ... { x: 1 } }",
        JsValue::undefined(),
    )]);
}

#[test]
fn spread_null_and_undefined_ignored() {
    run_test_actions([
        TestAction::run("var a = { ...null, ...undefined };"),
        TestAction::assert("!(undefined in a)"),
        TestAction::assert("!(null in a)"),
    ]);
}

#[test]
fn spread_with_new() {
    run_test_actions([TestAction::assert_eq(
        indoc! {r#"
            function F(m) {
                this.m = m;
            }
            function f(...args) {
                return new F(...args);
            }
            f('message').m;
        "#},
        js_str!("message"),
    )]);
}

#[test]
fn spread_with_call() {
    run_test_actions([TestAction::assert_eq(
        indoc! {r#"
            function f(m) {
                return m;
            }
            function g(...args) {
                return f(...args);
            }
            g('message');
        "#},
        js_str!("message"),
    )]);
}
