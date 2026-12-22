//! `return()` of a generator closes the iterators of the loops, array patterns and `yield*` that it waits in, each once and
//! from the inside out, with the `finally` blocks between them.

use boa_engine::{Context, Source};

/// `it(name)` gives an iterator of 1, 2 and 3 that adds its name to `s` when it is closed, and throws `E` then where its name
/// ends in `!`. `left(g, n)` takes `n` values of the generator, calls `return(5)` and adds what that gives or throws.
const HELPERS: &str = "var s = ''; function add(t) { s += t; if (s.length > 40) throw new Error('no end: ' + s) } \
    function it(name) { return { [Symbol.iterator]() { return this }, n: 0, \
    next() { return { done: ++this.n > 3, value: this.n } }, \
    return() { add(name); if (name.endsWith('!')) throw 'E'; return {} } } } \
    function left(g, n) { for (let i = g(); ; ) { if (n--) { i.next(); continue } \
    try { const r = i.return(5); add(r.value + (r.done ? '.' : ',')) } catch (e) { add('throws ' + e) } return } }";

fn check(programs: &[(&str, &str)]) {
    for (program, value) in programs {
        let mut context = Context::default();
        let source = format!("{HELPERS} {program}; s");
        let got = context.eval(Source::from_bytes(&source)).expect(program);
        let got = got.to_string(&mut context).unwrap();
        assert_eq!(got.to_std_string_escaped(), *value, "{program}");
    }
}

#[test]
fn a_loop_is_closed() {
    check(&[
        (
            "left(function* () { for (const x of it('a')) yield x }, 1)",
            "a5.",
        ),
        (
            "left(function* () { for (const x of it('a')) for (const y of it('b')) yield y }, 2)",
            "ba5.",
        ),
        (
            "left(function* () { for (const x of it('a')) for (const k in { p: 1 }) yield k }, 1)",
            "a5.",
        ),
        (
            "left(function* () { for (const x of it('a!')) yield x }, 1)",
            "a!throws E",
        ),
        (
            "left(function* () { for (const x of it('a')) for (const y of it('b!')) yield y }, 1)",
            "b!athrows E",
        ),
        (
            "left(function* () { for (const x of it('a')) { try { for (const y of it('b!')) yield y } catch (e) { add(e) } yield 7 } }, 1)",
            "b!E7,",
        ),
        (
            "left(function* () { for (const x of it('a')) { try { yield x } finally { add('f') } } }, 1)",
            "fa5.",
        ),
        (
            "left(function* () { try { for (const x of it('a')) yield x } finally { add('f') } }, 1)",
            "af5.",
        ),
        (
            "left(function* () { for (const x of it('a')) { try { for (const y of it('b')) yield y } finally { add('f'); continue } } }, 1)",
            "bf1,",
        ),
        (
            "left(function* () { for (const x of it('a')) { try { yield x } finally { yield 8 } } }, 1)",
            "8,",
        ),
        (
            "left(function* () { yield 0; for (const x of it('a')) yield x }, 1)",
            "5.",
        ),
        (
            "left(function* () { for (const x of it('a')) { } yield 1 }, 1)",
            "5.",
        ),
    ]);
}

/// An iterator that can't be closed throws, and the value that `return()` was given is gone: a `catch` that takes the error
/// ends the function with nothing.
#[test]
fn an_error_of_the_iterator_takes_the_returned_value() {
    const BAD: &str = "const bad = ret => ({ [Symbol.iterator]() { return this }, next: () => ({ value: 1 }), return: ret }); ";
    for (program, value) in [
        (
            "left(function* () { try { for (const x of bad(() => 1)) yield x } catch (e) { s += 'c' } }, 1)",
            "cundefined.",
        ),
        (
            "left(function* () { try { for (const x of bad(1)) yield x } catch (e) { s += 'c' } }, 1)",
            "cundefined.",
        ),
        (
            "left(function* () { try { for (const x of it('a!')) yield x } catch (e) { s += 'c' } }, 1)",
            "a!cundefined.",
        ),
        (
            "left(function* () { try { const [x = yield 1] = { [Symbol.iterator]: () => ({ next: () => ({}), return: 1 }) } } catch (e) { s += 'c' } }, 1)",
            "cundefined.",
        ),
        (
            "function* g() { for (const x of bad(1)) yield x } function f(i) { i.next(); try { i.return(5) } catch (e) { } } s += f(g())",
            "undefined",
        ),
    ] {
        check(&[(&format!("{BAD}{program}"), value)]);
    }
}

#[test]
fn an_array_pattern_is_closed() {
    check(&[
        (
            "left(function* () { const [x = yield 1] = { [Symbol.iterator]: () => ({ next: () => ({}), return() { add('p'); return {} } }) } }, 1)",
            "p5.",
        ),
        (
            "left(function* () { for (const x of it('a')) { const [y = yield 1] = { [Symbol.iterator]: () => ({ next: () => ({}), return() { add('p'); throw 'E' } }) } } }, 1)",
            "pathrows E",
        ),
    ]);
}

#[test]
fn a_delegated_generator_is_closed_first() {
    check(&[
        ("left(function* () { yield* it('a') }, 1)", "aundefined,"),
        (
            "left(function* () { for (const x of it('a')) yield* [x] }, 1)",
            "a5.",
        ),
        (
            "left(function* () { for (const x of it('a')) { try { yield* [x] } finally { add('f') } } }, 1)",
            "fa5.",
        ),
        (
            "left(function* () { for (const x of it('a')) { try { yield* [x * 10] } finally { continue } } }, 1)",
            "20,",
        ),
        (
            "left(function* () { for (const x of it('a')) { try { for (const y of it('b!')) yield* [7] } catch (e) { add(e) } add(x + ' ') } }, 1)",
            "b!E1 7,",
        ),
        (
            "function* inner() { try { yield 1 } finally { add('i') } } left(function* () { for (const x of it('a')) yield* inner() }, 1)",
            "ia5.",
        ),
        (
            "function* inner() { try { yield 1 } finally { return 6 } } left(function* () { try { yield* inner() } finally { add('f') } }, 1)",
            "f6.",
        ),
    ]);
}

/// The same of an async generator, whose loops await the iterator as they close it. `later(name)` is `it(name)`, asynchronous.
#[test]
fn an_async_generator_closes_its_loops() {
    for (body, value) in [
        ("for await (const x of later('a')) yield x", "a5."),
        (
            "for await (const x of later('a')) for (const y of it('b')) yield y",
            "ba5.",
        ),
        ("for await (const x of later('a!')) yield x", "a!throws E"),
        (
            "for await (const x of later('a')) { try { yield x } finally { await null; add('f') } }",
            "fa5.",
        ),
        (
            "for (const x of it('a')) { try { yield* later('b') } finally { add('f') } }",
            "bfa5.",
        ),
        (
            "for (const x of it('a')) { try { yield* [x] } finally { add('f'); continue } }",
            "f2,",
        ),
        (
            "yield* { [Symbol.asyncIterator]: () => ({ next: async () => ({ value: 1 }), return: async () => \
             ({ done: true, value: { then(f) { add('awaited '); f(5) } } }) }) }",
            "[object Object].",
        ),
        (
            "for (const x of it('a')) yield* { [Symbol.asyncIterator]: () => ({ next: async () => ({ value: 1 }) }) }",
            "a5.",
        ),
    ] {
        let mut context = Context::default();
        let source = format!(
            "{HELPERS} function later(name) {{ const i = it(name); return {{ [Symbol.asyncIterator]() {{ return this }}, \
             next: async () => i.next(), return: async () => ({{ ...i.return(), done: true, value: 5 }}) }} }} \
             (async function () {{ const i = (async function* () {{ {body} }})(); await i.next(); \
             try {{ const r = await i.return(5); add(r.value + (r.done ? '.' : ',')) }} catch (e) {{ add('throws ' + e) }} }})()"
        );
        context.eval(Source::from_bytes(&source)).expect(body);
        context.run_jobs().expect(body);
        let got = context.eval(Source::from_bytes("s")).expect(body);
        let got = got.to_string(&mut context).unwrap();
        assert_eq!(got.to_std_string_escaped(), value, "{body}");
    }
}
