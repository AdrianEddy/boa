use std::{
    cell::{Cell, RefCell},
    env, mem,
    panic::catch_unwind,
    process::{self, Command},
    rc::Rc,
};

use super::run_test;
use crate::{Ephemeron, Finalize, Gc, Trace, Tracer, force_collect};

mod miri {
    use std::{cell::Cell, mem, panic::catch_unwind, rc::Rc};

    use super::super::{Harness, run_test};
    use crate::{
        BOA_GC, Ephemeron, Finalize, Gc, GcBox, GcErasedPointer, GcRefCell, Trace, Tracer, WeakGc,
        force_collect,
    };

    /// Counts the drops of the values that share its counter.
    struct CountDrops(Rc<Cell<usize>>);

    impl Drop for CountDrops {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    thread_local!(static LATER_DROPS: Cell<usize> = const { Cell::new(0) });

    /// The payload of every panic but the first. Its destructor panics too.
    ///
    /// The collector forgets the payload of that one, so it is one without an allocation.
    struct Later;

    impl Drop for Later {
        fn drop(&mut self) {
            LATER_DROPS.set(LATER_DROPS.get() + 1);
            std::panic::panic_any(());
        }
    }

    /// Panics with `message`, or with [`Later`] if it is empty.
    fn panic_with(message: &'static str) -> ! {
        if message.is_empty() {
            std::panic::panic_any(Later);
        }
        std::panic::panic_any(message);
    }

    struct PanicOnDrop(&'static str);

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            panic_with(self.0);
        }
    }

    #[derive(Trace, Finalize)]
    struct Value {
        #[unsafe_ignore_trace]
        _drops: CountDrops,
        #[unsafe_ignore_trace]
        _panics: Option<PanicOnDrop>,
        next: Option<Gc<Value>>,
    }

    impl Value {
        fn new(
            drops: &Rc<Cell<usize>>,
            panics: Option<&'static str>,
            next: Option<Gc<Value>>,
        ) -> Self {
            Self {
                _drops: CountDrops(drops.clone()),
                _panics: panics.map(PanicOnDrop),
                next,
            }
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Phase {
        CountNonRoots,
        Mark,
    }

    struct Node {
        /// The phase of the next collection that this node interrupts.
        interrupts: Cell<Option<Phase>>,
        next: GcRefCell<Option<Gc<Node>>>,
        _drops: CountDrops,
    }

    impl Node {
        fn enter(&self, phase: Phase) {
            if self.interrupts.get() == Some(phase) {
                self.interrupts.set(None);
                panic!("interrupted");
            }
        }
    }

    impl Finalize for Node {}

    // SAFETY: `next` holds the only `Gc` of a node, and every method that returns has visited it.
    unsafe impl Trace for Node {
        unsafe fn trace(&self, tracer: &mut Tracer) {
            self.enter(Phase::Mark);
            // SAFETY: The caller upholds the contract of `trace`.
            unsafe { self.next.trace(tracer) }
        }

        unsafe fn trace_non_roots(&self) {
            self.enter(Phase::CountNonRoots);
            // SAFETY: The caller upholds the contract of `trace_non_roots`.
            unsafe { self.next.trace_non_roots() }
        }

        fn run_finalizer(&self) {
            Finalize::finalize(self);
            self.next.run_finalizer();
        }
    }

    /// Interrupts a collection and checks that the next ones keep a cycle that has a handle.
    ///
    /// `held` is the phase that the node with the handle interrupts, and `last` the phase that a
    /// node after the cycle interrupts.
    fn interrupt(held: Option<Phase>, last: Option<Phase>) {
        let drops = Rc::new(Cell::new(0));
        let node = |interrupts| {
            Gc::new(Node {
                interrupts: Cell::new(interrupts),
                next: GcRefCell::new(None),
                _drops: CountDrops(drops.clone()),
            })
        };

        let held = node(held);
        let reachable = node(None);
        *held.next.borrow_mut() = Some(reachable.clone());
        *reachable.next.borrow_mut() = Some(held.clone());
        drop(reachable);
        let last = node(last);

        assert!(catch_unwind(force_collect).is_err());

        for _ in 0..3 {
            force_collect();
            assert_eq!(drops.get(), 0, "a reachable node was dropped");
        }

        drop(held);
        drop(last);
        force_collect();
        assert_eq!(drops.get(), 3);
        Harness::assert_empty_gc();
    }

    #[test]
    fn panic_while_counting_non_roots_abandons_the_collection() {
        run_test(|| interrupt(None, Some(Phase::CountNonRoots)));
    }

    #[test]
    fn panic_while_marking_abandons_the_collection() {
        run_test(|| interrupt(Some(Phase::Mark), None));
    }

    type Holder = Gc<GcRefCell<Option<Ephemeron<u8, Value>>>>;

    /// Interrupts a collection after it has counted and marked an ephemeron, and returns the two
    /// handles of that ephemeron, the second one inside of the heap, and its key.
    fn interrupt_with_ephemeron(drops: &Rc<Cell<usize>>) -> (Ephemeron<u8, Value>, Holder, Gc<u8>) {
        let key = Gc::new(1_u8);
        let ephemeron = Ephemeron::new(&key, Value::new(drops, None, None));
        let holder = Gc::new(GcRefCell::new(Some(ephemeron.clone())));
        let _last = Gc::new(Node {
            interrupts: Cell::new(Some(Phase::Mark)),
            next: GcRefCell::new(None),
            _drops: CountDrops(Rc::default()),
        });

        assert!(catch_unwind(force_collect).is_err());
        (ephemeron, holder, key)
    }

    #[test]
    fn abandoned_collection_leaves_no_count_in_an_ephemeron() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let (ephemeron, holder, _key) = interrupt_with_ephemeron(&drops);

            // The handle that is left isn't inside of the heap.
            *holder.borrow_mut() = None;
            force_collect();
            assert!(ephemeron.value().is_some());
            assert_eq!(drops.get(), 0);
        });
    }

    #[test]
    fn abandoned_collection_leaves_no_mark_in_an_ephemeron() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let (ephemeron, holder, _key) = interrupt_with_ephemeron(&drops);

            *holder.borrow_mut() = None;
            drop(ephemeron);
            force_collect();
            assert_eq!(drops.get(), 1);
        });
    }

    #[test]
    fn panic_while_tracing_keeps_the_value_of_a_cell() {
        #[derive(Default)]
        struct Value {
            interrupts: Cell<Option<Phase>>,
            shared: Option<Gc<u8>>,
        }

        impl Value {
            fn enter(&self, phase: Phase) {
                if self.interrupts.get() == Some(phase) {
                    self.interrupts.set(None);
                    panic!("interrupted");
                }
            }
        }

        impl Finalize for Value {}

        // SAFETY: `shared` holds the only `Gc`, and every method that returns has visited it.
        unsafe impl Trace for Value {
            unsafe fn trace(&self, tracer: &mut Tracer) {
                self.enter(Phase::Mark);
                // SAFETY: The caller upholds the contract of `trace`.
                unsafe { self.shared.trace(tracer) }
            }

            unsafe fn trace_non_roots(&self) {
                self.enter(Phase::CountNonRoots);
                // SAFETY: The caller upholds the contract of `trace_non_roots`.
                unsafe { self.shared.trace_non_roots() }
            }

            fn run_finalizer(&self) {
                Finalize::finalize(self);
                self.shared.run_finalizer();
            }
        }

        run_test(|| {
            for phase in [Phase::CountNonRoots, Phase::Mark] {
                let cell = Gc::new(Cell::new(Value {
                    interrupts: Cell::new(Some(phase)),
                    shared: Some(Gc::new(1_u8)),
                }));

                assert!(catch_unwind(force_collect).is_err());
                force_collect();
                assert_eq!(cell.take().shared.as_deref(), Some(&1));
            }

            force_collect();
            Harness::assert_empty_gc();
        });
    }

    #[test]
    fn the_first_panic_while_tracing_a_cell_continues() {
        thread_local!(static ARMED: Cell<bool> = const { Cell::new(false) });

        /// Panics with its message, unless that is empty, while the non-roots are counted. The default
        /// value that is in its place then panics when it is dropped.
        #[derive(Default)]
        struct Value(Cell<Option<&'static str>>);

        impl Drop for Value {
            fn drop(&mut self) {
                if ARMED.take() {
                    panic_with("");
                }
            }
        }

        impl Finalize for Value {}

        // SAFETY: There is nothing to trace.
        unsafe impl Trace for Value {
            unsafe fn trace(&self, _tracer: &mut Tracer) {}

            unsafe fn trace_non_roots(&self) {
                if let Some(message) = self.0.take() {
                    ARMED.set(true);
                    if !message.is_empty() {
                        panic_with(message);
                    }
                }
            }

            fn run_finalizer(&self) {}
        }

        run_test(|| {
            // Restoring the value drops the default one in the cell, which panics too.
            let cell = Gc::new(Cell::new(Value(Cell::new(Some("first")))));
            let payload = catch_unwind(force_collect).unwrap_err();
            assert_eq!(payload.downcast_ref(), Some(&"first"));
            assert_eq!(LATER_DROPS.get(), 1, "a later payload is dropped");
            force_collect();
            drop(cell);

            // A panic of the default value alone continues as well.
            let cell = Gc::new(Cell::new(Value(Cell::new(Some("")))));
            let payload = catch_unwind(force_collect).unwrap_err();
            assert!(payload.is::<Later>());
            mem::forget(payload);
            force_collect();
            drop(cell);
            force_collect();
            Harness::assert_empty_gc();
        });
    }

    #[test]
    fn panic_in_a_finalizer_keeps_the_value_of_a_cell() {
        #[derive(Default, Trace, Finalize)]
        struct Pair {
            shared: Option<Gc<Value>>,
            panics: PanicOnce,
        }

        #[derive(Default, Trace)]
        struct PanicOnce(#[unsafe_ignore_trace] Cell<bool>);

        impl Finalize for PanicOnce {
            fn finalize(&self) {
                if self.0.take() {
                    panic_with("in a finalizer");
                }
            }
        }

        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let shared = Gc::new(Value::new(&drops, None, None));
            drop(Gc::new(Cell::new(Pair {
                shared: Some(shared.clone()),
                panics: PanicOnce(Cell::new(true)),
            })));

            // The handle inside of the cell is given up once, by the finalizer, and not again while
            // the panic unwinds.
            assert!(catch_unwind(force_collect).is_err());
            for _ in 0..3 {
                force_collect();
                assert_eq!(drops.get(), 0);
            }

            drop(shared);
            force_collect();
            assert_eq!(drops.get(), 1);
        });
    }

    #[test]
    fn panics_in_finalizers_do_not_stop_the_collection() {
        #[derive(Trace)]
        struct Value {
            #[unsafe_ignore_trace]
            panics: Option<&'static str>,
            #[unsafe_ignore_trace]
            _drops: CountDrops,
            _shared: Gc<u8>,
        }

        impl Finalize for Value {
            fn finalize(&self) {
                if let Some(message) = self.panics {
                    panic_with(message);
                }
            }
        }

        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let shared = Gc::new(1_u8);
            let values = [Some("first"), None, Some("")].map(|panics| {
                Gc::new(Value {
                    panics,
                    _drops: CountDrops(drops.clone()),
                    _shared: shared.clone(),
                })
            });
            drop(values);

            let payload = catch_unwind(force_collect).unwrap_err();
            assert_eq!(payload.downcast_ref(), Some(&"first"));
            assert_eq!(drops.get(), 3);
            assert_eq!(LATER_DROPS.get(), 1, "a later payload is dropped");

            for _ in 0..3 {
                force_collect();
                assert_eq!(*shared, 1);
            }

            // The finalizers that panicked didn't get to their handles, which are still counted. So
            // this node stays until the thread ends.
            drop(shared);
            force_collect();
            Harness::assert_exact_bytes_allocated(size_of::<GcBox<u8>>());
            let ref_counts = BOA_GC.with(|current| {
                let gc = current.borrow();
                // SAFETY: The nodes in the list of the collector are valid.
                let ref_count =
                    |node: &GcErasedPointer| unsafe { node.as_ref() }.header.ref_count();
                gc.strongs.iter().map(ref_count).collect::<Vec<_>>()
            });
            assert_eq!(ref_counts, [2]);
        });
    }

    #[test]
    fn panic_in_the_finalizer_of_an_ephemeron_value_keeps_no_handle() {
        #[derive(Trace)]
        struct Value {
            _shared: Gc<u8>,
        }

        impl Finalize for Value {
            fn finalize(&self) {
                panic_with("in a finalizer");
            }
        }

        run_test(|| {
            let shared = Gc::new(1_u8);
            let key = Gc::new(2_u8);
            let ephemeron = Ephemeron::new(
                &key,
                Value {
                    _shared: shared.clone(),
                },
            );
            drop(key);
            assert!(catch_unwind(force_collect).is_err());
            assert!(ephemeron.value().is_none());

            drop((shared, ephemeron));
            force_collect();
            Harness::assert_empty_gc();
        });
    }

    #[test]
    fn panic_in_the_value_of_a_dead_ephemeron_does_not_stop_the_collection() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let key = Gc::new(1_u8);
            let first = Ephemeron::new(&key, Value::new(&drops, Some("first"), None));
            let second = Ephemeron::new(&key, Value::new(&drops, None, None));
            drop(key);

            let payload = catch_unwind(force_collect).unwrap_err();
            assert_eq!(payload.downcast_ref(), Some(&"first"));
            assert_eq!(drops.get(), 2);
            assert!(first.value().is_none() && second.value().is_none());

            drop((first, second));
            force_collect();
            Harness::assert_empty_gc();
        });
    }

    #[test]
    fn panics_in_destructors_do_not_stop_the_collection() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let value = |panics, next| Gc::new(Value::new(&drops, panics, next));

            // The nodes are dropped in this order, so every one points to a freed node. The ones
            // that stay alive lie before, between and after them.
            let before = Gc::new(1_u8);
            let first = value(None, None);
            let weak = WeakGc::new(&first);
            let second = value(Some("first"), Some(first));
            let between = Gc::new(1_u8);
            let third = value(Some(""), Some(second));
            let last = value(None, Some(third));
            let after = Gc::new(1_u8);
            assert!(last.next.as_ref().is_some_and(|third| third.next.is_some()));
            drop(last);
            drop(weak);

            let payload = catch_unwind(force_collect).unwrap_err();
            assert_eq!(payload.downcast_ref(), Some(&"first"));
            assert_eq!(drops.get(), 4);

            let alive = [before, between, after];
            let nodes = BOA_GC.with(|current| current.borrow().strongs.clone());
            assert_eq!(nodes, alive.each_ref().map(Gc::as_erased_pointer));
            Harness::assert_exact_bytes_allocated(3 * size_of::<GcBox<u8>>());

            drop(alive);
            force_collect();
            Harness::assert_empty_gc();
        });
    }
}

/// Panics when it is marked.
struct PanicInTrace;

impl Finalize for PanicInTrace {}

// SAFETY: There is nothing to trace.
unsafe impl Trace for PanicInTrace {
    unsafe fn trace(&self, _tracer: &mut Tracer) {
        panic!("in the second mark");
    }

    unsafe fn trace_non_roots(&self) {}

    fn run_finalizer(&self) {}
}

/// Makes its field reachable again when it is finalized.
#[derive(Trace)]
struct Resurrect {
    unreachable: Gc<PanicInTrace>,
    #[unsafe_ignore_trace]
    saved: Rc<RefCell<Vec<Gc<PanicInTrace>>>>,
}

impl Finalize for Resurrect {
    fn finalize(&self) {
        // The handle of this node is still counted as a non-root, so a second new one is needed.
        for _ in 0..2 {
            self.saved.borrow_mut().push(self.unreachable.clone());
        }
    }
}

/// Panics when it is marked for the second time.
struct PanicInSecondTrace(Cell<bool>);

impl Finalize for PanicInSecondTrace {}

// SAFETY: There is nothing to trace.
unsafe impl Trace for PanicInSecondTrace {
    unsafe fn trace(&self, _tracer: &mut Tracer) {
        assert!(!self.0.replace(true), "in the second mark");
    }

    unsafe fn trace_non_roots(&self) {}

    fn run_finalizer(&self) {}
}

/// Runs the test `name` in a child process, where it calls `run`, and returns the standard error of
/// the child, which has to abort.
fn abort_in_child(name: &str, run: impl FnOnce() + Send + 'static) -> String {
    const CHILD: &str = "BOA_GC_ABORTS_IN_THIS_PROCESS";

    if env::var_os(CHILD).is_some() {
        run_test(run);
        // The child must not get here.
        process::exit(0);
    }

    let child = Command::new(env::current_exe().unwrap())
        .args(["--exact", &format!("test::unwind::{name}"), "--nocapture"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&child.stderr).into_owned();
    assert!(!child.status.success(), "{stderr}");
    stderr
}

/// Checks that a collection after `setup` aborts because of a panic in the second mark.
fn assert_collection_aborts<T: 'static>(name: &str, setup: fn() -> T) {
    let stderr = abort_in_child(name, move || {
        let _alive = setup();
        let _result = catch_unwind(force_collect);
        // The collection must not get here.
        process::exit(0);
    });
    assert!(
        stderr.contains("in the second mark")
            && stderr.contains("interrupted after its first mark"),
        "{stderr}"
    );
}

#[test]
// Miri can't run a child process
#[cfg_attr(miri, ignore)]
fn panic_in_a_resurrected_node_aborts() {
    assert_collection_aborts("panic_in_a_resurrected_node_aborts", || {
        drop(Gc::new(Resurrect {
            unreachable: Gc::new(PanicInTrace),
            saved: Rc::default(),
        }));
    });
}

#[test]
// Miri can't run a child process
#[cfg_attr(miri, ignore)]
fn panic_in_the_value_of_a_live_ephemeron_aborts() {
    assert_collection_aborts("panic_in_the_value_of_a_live_ephemeron_aborts", || {
        // The second mark only runs if there was something to finalize.
        drop(Gc::new(1_u8));

        let key = Gc::new(2_u8);
        let ephemeron = Ephemeron::new(&key, PanicInSecondTrace(Cell::new(false)));
        (key, ephemeron)
    });
}

#[test]
// Miri can't run a child process
#[cfg_attr(miri, ignore)]
fn every_destructor_runs_at_the_end_of_the_thread() {
    struct Message(&'static str);

    impl Drop for Message {
        fn drop(&mut self) {
            eprintln!("dropped the {} value", self.0);
            assert!(!matches!(self.0, "second" | "fourth"), "in a destructor");
        }
    }

    #[derive(Trace, Finalize)]
    struct Value {
        #[unsafe_ignore_trace]
        _message: Message,
    }

    fn value(message: &'static str) -> Value {
        Value {
            _message: Message(message),
        }
    }

    // The standard library aborts if the destructor of a thread local panics.
    let stderr = abort_in_child("every_destructor_runs_at_the_end_of_the_thread", || {
        for message in ["first", "second", "third"] {
            mem::forget(Gc::new(value(message)));
        }
        let key = Gc::new(1_u8);
        for message in ["fourth", "fifth"] {
            mem::forget(Ephemeron::new(&key, value(message)));
        }
    });
    for message in ["first", "second", "third", "fourth", "fifth"] {
        assert!(
            stderr.contains(&format!("dropped the {message} value")),
            "{stderr}"
        );
    }
}
