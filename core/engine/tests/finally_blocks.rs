//! What a `finally` block leaves of the exception, the jump and the returned value that led to it.

use boa_engine::{Context, Source};

/// Each program's value, as text, is the one beside it.
fn assert_values(programs: &[(&str, &str)]) {
    for (program, value) in programs {
        let mut context = Context::default();
        let got = context.eval(Source::from_bytes(program)).expect(program);
        let got = got.to_string(&mut context).unwrap();
        assert_eq!(got.to_std_string_escaped(), *value, "{program}");
    }
}

/// An error that the block, or a function it calls, throws and catches for itself is its own affair.
#[test]
fn an_error_thrown_from_a_catch_block_outlives_the_finally_block() {
    assert_values(&[
        (
            "var r; try { try { throw 1 } catch (e) { throw 2 } finally { try { throw 3 } catch (e) { } } } \
             catch (e) { r = e } r",
            "2",
        ),
        (
            "function quiet() { try { null.x } catch (e) { return 1 } } \
             function f() { try { throw 'first' } catch (e) { throw e } finally { quiet() } } \
             var r; try { r = 'returned ' + f() } catch (e) { r = 'threw ' + e } r",
            "threw first",
        ),
        (
            "var s = ''; try { try { throw 1 } catch (e) { s += e; throw 2 } finally { s += 'f'; \
             try { try { throw 3 } catch (e) { s += e; throw 4 } finally { s += 'g'; try { throw 5 } catch (e) { s += e } } } \
             catch (e) { s += e } } } catch (e) { s += e } s",
            "1f3g542",
        ),
        (
            "function* g() { try { yield 1; throw 1 } catch (e) { throw 2 } finally { try { throw 3 } catch (e) { } } } \
             var i = g(), r; i.next(); try { i.next() } catch (e) { r = e } r",
            "2",
        ),
        // The block's own ending counts for more.
        (
            "(function () { try { throw 1 } catch (e) { throw 2 } finally { return 7 } })()",
            "7",
        ),
        (
            "var r; try { try { throw 1 } catch (e) { throw 2 } finally { throw 3 } } catch (e) { r = e } r",
            "3",
        ),
        (
            "var r = 0; do { try { throw 1 } catch (e) { throw 2 } finally { r = 8; break } } while (false); r",
            "8",
        ),
    ]);
}

/// `return()` of a generator is no exception, wherever it stands.
#[test]
fn a_generators_return_goes_through_catch_and_finally() {
    assert_values(&[
        (
            "function* g() { try { yield 1 } catch (e) { return 9 } finally { try { throw 3 } catch (e) { } } } \
             var i = g(); i.next(); var r = i.return(7); r.value + ',' + r.done",
            "7,true",
        ),
        (
            "function* g() { try { throw 1 } catch (e) { yield 1 } finally { try { throw 3 } catch (e) { } } } \
             var i = g(); i.next(); var r = i.return(7); r.value + ',' + r.done",
            "7,true",
        ),
        (
            "function* g() { try { throw 1 } catch (e) { yield 1; throw 2 } finally { try { throw 3 } catch (e) { } } } \
             var i = g(), r; i.next(); try { i.next() } catch (e) { r = e } r",
            "2",
        ),
    ]);
}

/// An `async` function that returns from its `finally` block resolves, whatever its `catch` block threw.
#[test]
fn an_async_functions_finally_has_the_last_word() {
    for (body, settled) in [
        (
            "try { throw 1 } catch (e) { throw 2 } finally { return 7 }",
            "resolved 7",
        ),
        (
            "try { throw 1 } catch (e) { throw 2 } finally { try { throw 3 } catch (e) { } }",
            "rejected 2",
        ),
        (
            "try { throw 1 } catch (e) { throw 2 } finally { await 5 }",
            "rejected 2",
        ),
    ] {
        let mut context = Context::default();
        let source = format!(
            "var got; (async function () {{ {body} }})().then(v => got = 'resolved ' + v, e => got = 'rejected ' + e)"
        );
        context.eval(Source::from_bytes(&source)).expect(body);
        context.run_jobs().expect(body);
        let got = context.eval(Source::from_bytes("got")).expect(body);
        let got = got.to_string(&mut context).unwrap();
        assert_eq!(got.to_std_string_escaped(), settled, "{body}");
    }
}

/// Each `break`, `continue` and `return` goes where it says, however many `finally` blocks stand between.
#[test]
fn jumps_go_their_own_way_through_nested_finally_blocks() {
    assert_values(&[
        (
            "var i = 0, r = ''; do { try { try { if (++i === 2) { r += 'b'; break } r += 'c'; continue } finally { } } \
             finally { } } while (i < 3); r + i",
            "cb2",
        ),
        (
            "var s = ''; o: for (var i = 0; i < 5; ++i) { for (var j = 0; j < 2; ++j) { try { try { s += i + '' + j; \
             if (i === 0) continue; if (i === 1) continue o; if (i === 2) break; if (i === 3) break o } finally { s += 'x' } } \
             finally { s += 'y ' } } s += '|' } s",
            "00xy 01xy |10xy 20xy |30xy ",
        ),
        (
            "(function () { var s = ''; for (var i = 0; i < 4; ++i) { try { try { if (i === 0) continue; \
             if (i === 2) return s + 'R' } finally { s += 'x' } } finally { s += 'y' } s += i } })()",
            "xyxy1R",
        ),
        (
            "(function () { for (;;) { try { try { try { if (true) return 1; break } finally { } } finally { } } finally { } } \
             return 2 })()",
            "1",
        ),
    ]);
}

/// A returned value waits for the `finally` block, whatever that one throws and catches, returns or jumps over.
#[test]
fn a_returned_value_outlives_the_finally_block() {
    assert_values(&[
        (
            "(function () { try { return 1 } finally { try { Math.max(9, null.x) } catch (e) { } } })()",
            "1",
        ),
        (
            "(function () { try { return 1 } finally { L: { try { return 2 } finally { break L } } } })()",
            "1",
        ),
        (
            "(function () { try { return 1 } finally { for (var i = 0; i < 2; ++i) { try { return 2 } finally { continue } } } })()",
            "1",
        ),
        (
            "(function () { try { return 1 } finally { try { return 2 } finally { } } })()",
            "2",
        ),
        (
            "(function () { try { try { return 1 } finally { try { throw 2 } catch (e) { } } } finally { [3].map(x => x) } })()",
            "1",
        ),
        (
            "(function () { for (var i = 0; ; ++i) { try { if (i === 1) return i; return 7 } finally { if (i === 0) continue } } })()",
            "1",
        ),
    ]);
}
