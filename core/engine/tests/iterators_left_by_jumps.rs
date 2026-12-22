//! `break`, `continue` and `return` out of `for`-`of` loops close the iterator of every loop they leave, each once.

use boa_engine::{Context, Source};

/// `it(name)` gives an iterator of 1 and 2 that adds its name to `s` when it is closed, and throws `E` then where its name
/// ends in `!`.
const ITERATORS: &str = "var s = ''; function it(name) { return { [Symbol.iterator]() { return this }, n: 0, \
    next() { return { done: ++this.n > 2, value: this.n } }, \
    return() { s += name; if (name.endsWith('!')) throw 'E'; return {} } } }";

#[test]
fn a_jump_closes_the_iterators_it_leaves() {
    for (program, value) in [
        ("L: { for (const x of it('a')) break L } s", "a"),
        ("L: for (;;) { for (const x of it('a')) break L } s", "a"),
        (
            "L: { for (const x of it('a')) for (const y of it('b')) break L } s",
            "ba",
        ),
        (
            "L: for (const x of it('a')) for (const y of it('b')) { s += x; break L } s",
            "1ba",
        ),
        (
            "L: for (const x of it('a')) for (const y of it('b')) { s += x; continue L } s",
            "1b2b",
        ),
        (
            "L: { for (const x of it('a')) for (const y in { k: 1 }) break L } s",
            "a",
        ),
        (
            "L: { for (const x of it('a')) { try { break L } finally { s += 'f' } } } s",
            "fa",
        ),
        (
            "L: { try { for (const x of it('a')) break L } finally { s += 'f' } } s",
            "af",
        ),
        (
            "L: { for (const x of it('a')) { switch (x) { case 1: break; default: break L } } } s",
            "a",
        ),
        (
            "for (const x of it('a')) { switch (x) { case 1: break } } s",
            "",
        ),
        ("for (const x of it('a')) break; s", "a"),
        (
            "(function () { for (const x of it('a')) for (const y of it('b')) return })(); s",
            "ba",
        ),
        (
            "(function () { for (const x of it('a')) return x + 4 })() + s",
            "5a",
        ),
        (
            "(function () { for (const x of it('a')) { try { return x } finally { s += 'f' } } })() + s",
            "1fa",
        ),
    ] {
        assert_eq!(value_of(program), value, "{program}");
    }
}

/// An error thrown by the iterator's `return` is thrown where the loop stands, and closes no other iterator.
#[test]
fn an_error_of_a_closed_iterator_leaves_the_loops_around_it_alone() {
    for (program, value) in [
        (
            "for (const x of it('a')) { try { L: for (let i = 0; i < 1; ++i) for (const y of it('b!')) continue L } \
             catch (e) { s += e } s += x + ' ' } s",
            "b!E1 b!E2 ",
        ),
        (
            "for (const x of it('a')) { try { L: { for (const y of it('b!')) break L } } catch (e) { s += e } s += x + ' ' } s",
            "b!E1 b!E2 ",
        ),
        (
            "(function () { for (const x of it('a')) { try { for (const y of it('b!')) return 1 } catch (e) { s += e } \
             s += x + ' ' } })(); s",
            "b!E1 b!E2 ",
        ),
        (
            "try { L: { for (const x of it('a')) for (const y of it('b!')) break L } } catch (e) { s += e } s",
            "b!aE",
        ),
        (
            "try { L: { for (const x of it('a!')) for (const y of it('b!')) break L } } catch (e) { s += e } s",
            "b!a!E",
        ),
        (
            "(function () { for (const x of it('a')) { try { for (const k in { p: 1, q: 2 }) for (const y of it('b!')) \
             return 1 } catch (e) { s += e } s += x + ' ' } })(); s",
            "b!E1 b!E2 ",
        ),
        (
            "for (const x of it('a')) { try { L: for (const k in { p: 1 }) for (const y of it('b!')) continue L } \
             catch (e) { s += e } s += x + ' ' } s",
            "b!E1 b!E2 ",
        ),
        (
            "try { (function () { for (const x of it('a')) for (const k in { p: 1 }) for (const y of it('b!')) return 1 })() } \
             catch (e) { s += e } s",
            "b!aE",
        ),
    ] {
        assert_eq!(value_of(program), value, "{program}");
    }
}

/// A generator's `finally` runs, and a value that a `return` carries is not lost on the way.
#[test]
fn a_generator_that_is_left_runs_its_finally() {
    for (program, value) in [
        (
            "function* g() { try { yield 1; yield 2 } finally { s += 'f' } } L: { for (const x of g()) break L } s",
            "f",
        ),
        (
            "function* g() { try { yield 1; yield 2 } finally { s += 'f'; [1].map(x => x) } } \
             (function () { for (const x of g()) for (const y of g()) return x + y })() + s",
            "2ff",
        ),
    ] {
        assert_eq!(value_of(program), value, "{program}");
    }
}

fn value_of(program: &str) -> String {
    let mut context = Context::default();
    let source = format!("{ITERATORS} {program}");
    let got = context.eval(Source::from_bytes(&source)).expect(program);
    got.to_string(&mut context).unwrap().to_std_string_escaped()
}

/// The same of a `for await` loop, whose iterator is awaited as it closes. `later(name)` is `it(name)`, asynchronous.
#[test]
fn a_jump_closes_the_async_iterators_it_leaves() {
    for (body, value) in [
        (
            "L: { for await (const x of later('a')) for await (const y of later('b')) break L } return s",
            "ba",
        ),
        (
            "L: for await (const x of later('a')) for await (const y of later('b')) { s += x; continue L } return s",
            "1b2b",
        ),
        (
            "for await (const x of later('a')) for (const y of it('b')) return s + x",
            "1",
        ),
        (
            "for await (const x of it('a')) for await (const y of later('b')) break; return s",
            "bb",
        ),
    ] {
        let mut context = Context::default();
        let source = format!(
            "{ITERATORS} function later(name) {{ let i = it(name); return {{ [Symbol.asyncIterator]() {{ return this }}, \
             next: async () => i.next(), return: async () => i.return() }} }} \
             var got; (async function () {{ {body} }})().then(v => got = v, e => got = 'rejected ' + e)"
        );
        context.eval(Source::from_bytes(&source)).expect(body);
        context.run_jobs().expect(body);
        let got = context.eval(Source::from_bytes("got")).expect(body);
        let got = got.to_string(&mut context).unwrap();
        assert_eq!(got.to_std_string_escaped(), value, "{body}");
    }
}
