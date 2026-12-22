//! Where an error is caught, the loops around the `try` statement go on with their own iterators.

use boa_engine::{Context, Source};

/// `it(name)` gives an iterator of 1 and 2 that adds its name to `s` when it is closed, `bad(step)` one that throws `E` in
/// its `next` method or as the value that it gives. `s` takes at most 40 characters, so that a loop without an end is seen.
const ITERATORS: &str = "var s = ''; function add(t) { s += t; if (s.length > 40) throw new Error('no end: ' + s) } \
    function it(name) { return { [Symbol.iterator]() { return this }, n: 0, \
    next() { return { done: ++this.n > 2, value: this.n } }, return() { add(name); return {} } } } \
    function bad(step) { return { [Symbol.iterator]() { return this }, \
    next() { if (step === 'next') throw 'E'; return { done: false, get value() { throw 'E' } } }, \
    return() { add('closed'); return {} } } }";

fn check(programs: &[(&str, &str)]) {
    for (program, value) in programs {
        let mut context = Context::default();
        let source = format!("{ITERATORS} {program}; s");
        let got = context.eval(Source::from_bytes(&source)).expect(program);
        let got = got.to_string(&mut context).unwrap();
        assert_eq!(got.to_std_string_escaped(), *value, "{program}");
    }
}

#[test]
fn an_error_leaves_a_for_in_loop() {
    check(&[
        (
            "for (const x of [1, 2]) { try { for (const k in { p: 1, q: 2 }) throw 1 } catch (e) { } add(x + ' ') }",
            "1 2 ",
        ),
        (
            "for (const x of [1, 2]) { try { for (const k in { p: 1 }) null.x } catch { } add(x + ' ') }",
            "1 2 ",
        ),
        (
            "for (const x in { p: 1, q: 2 }) { try { for (const k in { r: 1, t: 2 }) throw 1 } catch { } add(x + ' ') }",
            "p q ",
        ),
        (
            "for (const x of [1, 2]) { try { for (const k in { p: 1 }) for (const l in { q: 1 }) throw 1 } catch { } add(x + ' ') }",
            "1 2 ",
        ),
        (
            "for (const x of it('a')) { try { for (const k in { p: 1, q: 2 }) throw 1 } finally { continue } } add('end')",
            "end",
        ),
        (
            "try { for (const x of it('a')) for (const k in { p: 1 }) throw 1 } catch { }",
            "a",
        ),
        (
            "try { for (const k in { p: 1 }) for (const x of it('a')) for (const l in { q: 1 }) throw 1 } catch { }",
            "a",
        ),
    ]);
}

#[test]
fn an_error_leaves_an_array_pattern() {
    check(&[
        (
            "for (const x of it('a')) { try { const [y] = bad('next') } catch (e) { add(e) } add(x + ' ') }",
            "E1 E2 ",
        ),
        (
            "for (const x of it('a')) { try { const [y] = bad('value') } catch (e) { add(e) } add(x + ' ') }",
            "E1 E2 ",
        ),
        (
            "for (const x of it('a')) { try { const [y] = it('b!'), [z = null.q] = [] } catch { add('c') } add(x + ' ') }",
            "b!c1 b!c2 ",
        ),
        (
            "for (const x of it('a')) { try { const [[y]] = [bad('next')] } catch (e) { add(e) } add(x + ' ') }",
            "E1 E2 ",
        ),
        (
            "for (const x of it('a')) { try { const [, [y]] = [0, bad('value')] } catch (e) { add(e) } add(x + ' ') }",
            "E1 E2 ",
        ),
        (
            "try { for (const x of it('a')) { const [y] = bad('next') } } catch (e) { add(e) }",
            "aE",
        ),
        (
            "try { for (const [x] of { [Symbol.iterator]: () => bad('value') }) { } } catch (e) { add(e) }",
            "E",
        ),
    ]);
}

#[test]
fn an_error_leaves_a_for_of_loop() {
    check(&[
        (
            "for (const x of it('a')) { try { for (const y of it('b')) throw 1 } catch { } add(x + ' ') }",
            "b1 b2 ",
        ),
        (
            "for (const x of it('a')) { try { for (const y of bad('next')) { } } catch (e) { add(e) } add(x + ' ') }",
            "E1 E2 ",
        ),
        (
            "for (const x of it('a')) { try { for (const y of bad('value')) { } } catch (e) { add(e) } add(x + ' ') }",
            "E1 E2 ",
        ),
        (
            "for (const x of it('a')) { try { [...bad('value')] } catch (e) { add(e) } add(x + ' ') }",
            "E1 E2 ",
        ),
    ]);
}

#[test]
fn a_function_with_a_caught_error_leaves_the_loops_of_its_caller_alone() {
    check(&[(
        "function f() { for (const k in { p: 1, q: 2 }) for (const l in { r: 1 }) throw 1 } \
         for (const x of it('a')) { try { f() } catch { } add(x + ' ') }",
        "1 2 ",
    )]);
}
