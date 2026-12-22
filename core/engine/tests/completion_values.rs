//! What a program's statements are worth: the completion value ECMAScript gives them, whatever is called, jumped over or
//! finalized on the way.

use boa_engine::{Context, Source};

/// A program and its completion value, as JSON (`undefined` for none).
const PROGRAMS: &[(&str, &str)] = &[
    ("5; var y", "5"),
    ("var no = false; 5; if (no) 1", "undefined"),
    ("var i = 0; while (i < 3) i++", "2"),
    // A call after the value, or in a loop's head, returns a value of its own.
    ("5; var z = (function () { return 9 })()", "5"),
    ("5; var z = `${(function () { return 9 })()}`", "5"),
    (
        "var i = 0; var below = function () { return i < 2 }; while (below()) i += 1",
        "2",
    ),
    (
        "for (var i = 0; i < 2; i = (function () { return i + 1 })()) i",
        "1",
    ),
    // Jumps.
    ("1; do { 2; { continue; } 3 } while (false)", "2"),
    (
        "for (var i = 0; i < 9; ++i) { if (i === 2) { 6; break } }",
        "6",
    ),
    (
        "for (var i = 0; i < 9; ++i) { i; if (i === 2) break; }",
        "undefined",
    ),
    (
        "do { 5; switch (1) { case 1: continue } } while (false)",
        "undefined",
    ),
    ("do { 5; with ({}) { break } } while (false)", "undefined"),
    ("5; do { break } while (false)", "undefined"),
    // Labels.
    ("5; a: { break a; 9 }", "5"),
    ("5; a: b: { break a; 9 }", "5"),
    ("5; a: { 6; break a; 9 }", "6"),
    ("2; l: ;", "2"),
    ("2; l: { }", "2"),
    ("5; a: b: for (;;) { break a }", "undefined"),
    (
        "outer: do { do { 1; continue outer } while (false); 3 } while (false)",
        "1",
    ),
    // A `finally` that ends normally has no say; one that is left by a jump has the last word.
    ("try { 1 } finally { 2 }", "1"),
    ("do { try { 1 } finally { 2; break } } while (false)", "2"),
    (
        "do { try { 1 } finally { break } } while (false)",
        "undefined",
    ),
    (
        "do { 5; try { 6; continue } finally { 7 } } while (false)",
        "6",
    ),
    ("l: { try { } finally { 7; break l } }", "7"),
    ("5; try { 1; throw 9 } catch (e) { }", "undefined"),
    ("5; try { throw 9 } catch (e) { e }", "9"),
    (
        "do { try { try { 1 } finally { 2; break } } finally { 3 } } while (false)",
        "2",
    ),
    (
        "do { try { 1 } finally { try { 2; break } finally { 3 } } } while (false)",
        "2",
    ),
    // Iterators, `switch`, declarations.
    (
        "for (var x of [1, 2, 3]) { x; if (x === 2) { 7; break } }",
        "7",
    ),
    ("for (var k in { a: 1, b: 2 }) k", "\"b\""),
    ("5; for (var x of []) x", "undefined"),
    (
        "switch (1) { case 0: 3; case 1: 4; case 2: ; case 3: 5; break; default: 6 }",
        "5",
    ),
    ("5; switch (9) { case 1: 4 }", "undefined"),
    ("5; class A { }", "5"),
    ("5; function f() { }", "5"),
    ("5; { let y = 1 }", "5"),
    ("with ({ a: 4 }) a", "4"),
    ("", "undefined"),
];

#[test]
fn a_program_is_worth_its_completion_value() {
    for (program, value) in PROGRAMS {
        let mut context = Context::default();
        let source = format!("String(JSON.stringify(eval({program:?})))");
        let got = context.eval(Source::from_bytes(&source)).expect(program);
        assert_eq!(
            got.to_string(&mut context).unwrap().to_std_string_escaped(),
            *value,
            "eval: {program}"
        );
        let mut context = Context::default();
        let got = context.eval(Source::from_bytes(program)).expect(program);
        let got = got
            .to_json(&mut context)
            .unwrap()
            .map_or("undefined".to_owned(), |json| json.to_string());
        assert_eq!(got, *value, "script: {program}");
    }
}

/// What `return(7)` of a generator that stands at its first `yield` answers, and the `next()` after it.
#[test]
fn a_generators_returned_value_survives_its_finally() {
    let f = "var f = function () { return 1 };";
    for (body, answers) in [
        ("try { yield 1 } finally { f() }", "7,true,,true"),
        (
            "try { yield 1 } catch (e) { } finally { f() }",
            "7,true,,true",
        ),
        ("try { yield 1 } finally { yield 2 }", "2,false,7,true"),
        (
            "try { try { yield 1 } finally { f() } } finally { f() }",
            "7,true,,true",
        ),
        (
            "while (true) { try { yield 1 } finally { break } }",
            ",true,,true",
        ),
        (
            "while (true) { try { yield 1 } finally { if (f()) break } }",
            ",true,,true",
        ),
        (
            "while (true) { try { yield 1 } finally { break } } return 8",
            "8,true,,true",
        ),
        ("try { yield 1 } finally { return 9 }", "9,true,,true"),
    ] {
        let mut context = Context::default();
        let source = format!(
            "{f} var g = (function* () {{ {body} }})(); g.next(); var a = g.return(7), b = g.next(); \
             [a.value, a.done, b.value, b.done].join()"
        );
        let got = context.eval(Source::from_bytes(&source)).expect(body);
        assert_eq!(
            got.to_string(&mut context).unwrap().to_std_string_escaped(),
            answers,
            "{body}"
        );
    }
}
