mod miri {
    use std::{
        cell::{Cell, RefCell},
        panic::catch_unwind,
        rc::Rc,
    };

    use super::super::{Harness, run_test};
    use crate::{
        BOA_GC, Ephemeron, Finalize, Gc, GcRefCell, MarkHook, Trace, Tracer, WeakGc, add_mark_hook,
        force_collect,
    };

    /// Counts its drops.
    #[derive(Trace, Finalize)]
    struct Value {
        #[unsafe_ignore_trace]
        _drops: CountDrops,
        next: GcRefCell<Option<Gc<Value>>>,
    }

    struct CountDrops(Rc<Cell<usize>>);

    impl Drop for CountDrops {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    fn value(drops: &Rc<Cell<usize>>, next: Option<Gc<Value>>) -> Gc<Value> {
        Gc::new(Value {
            _drops: CountDrops(drops.clone()),
            next: GcRefCell::new(next),
        })
    }

    struct Host<K, R> {
        keep: K,
        release: R,
    }

    // SAFETY: The closures of the tests uphold the contract.
    unsafe impl<K: Fn(&mut Tracer), R: Fn(&mut Tracer)> MarkHook for Host<K, R> {
        unsafe fn keep(&self, tracer: &mut Tracer) {
            (self.keep)(tracer);
        }

        unsafe fn release(&self, tracer: &mut Tracer) {
            (self.release)(tracer);
        }
    }

    /// Adds a host to the heap, which lives as long as the returned value.
    fn host(
        keep: impl Fn(&mut Tracer) + 'static,
        release: impl Fn(&mut Tracer) + 'static,
    ) -> Rc<dyn MarkHook> {
        let host = Rc::new(Host { keep, release });
        add_mark_hook(&host);
        host
    }

    /// Adds a host that counts the calls of its two methods.
    fn counting_host(calls: &Rc<Cell<(usize, usize)>>) -> Rc<dyn MarkHook> {
        let (kept, released) = (calls.clone(), calls.clone());
        host(
            move |_| kept.set((kept.get().0 + 1, kept.get().1)),
            move |_| released.set((released.get().0, released.get().1 + 1)),
        )
    }

    /// Keeps a node if it wasn't freed yet.
    fn keep<T: Trace>(node: &WeakGc<T>, tracer: &mut Tracer) {
        if let Some(node) = node.upgrade() {
            // SAFETY: This is only called by a hook.
            unsafe { node.trace(tracer) };
        }
    }

    fn is_marked<T: Trace>(node: &WeakGc<T>, tracer: &mut Tracer) -> Option<bool> {
        node.upgrade().map(|node| tracer.is_marked(&node))
    }

    #[test]
    fn unreachable_nodes_are_kept_for_one_collection() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let reachable = value(&drops, None);
            let last = value(&drops, None);
            let first = value(&drops, Some(last.clone()));
            let nodes = Rc::new([&reachable, &first, &last].map(WeakGc::new));
            drop((first, last));

            let keeps = Rc::new(Cell::new(true));
            let seen = Rc::new(RefCell::new(Vec::new()));
            let look = {
                let (nodes, seen) = (nodes.clone(), seen.clone());
                move |tracer: &mut Tracer| {
                    let marked = nodes.each_ref().map(|node| is_marked(node, tracer));
                    seen.borrow_mut().push(marked);
                }
            };
            let _host = host(
                {
                    let (look, keeps, nodes) = (look.clone(), keeps.clone(), nodes.clone());
                    move |tracer| {
                        look(tracer);
                        if keeps.get() {
                            keep(&nodes[1], tracer);
                        }
                        look(tracer);
                    }
                },
                look,
            );

            // Keeping a node marks it and what it reaches only after the hook has returned.
            let unreachable = [Some(true), Some(false), Some(false)];
            force_collect();
            assert_eq!(
                seen.take(),
                [unreachable, unreachable, [Some(true); 3]],
                "first collection"
            );
            assert_eq!(drops.get(), 0);

            keeps.set(false);
            force_collect();
            assert_eq!(seen.take(), [unreachable; 3], "second collection");
            assert_eq!(drops.get(), 2);

            force_collect();
            assert_eq!(seen.take(), [[Some(true), None, None]; 3]);
            drop(reachable);
        });
    }

    #[test]
    fn a_kept_key_keeps_the_value_of_its_ephemeron() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let (live, dead) = (Gc::new(1_u8), Gc::new(2_u8));
            let value_of_live = value(&drops, None);
            let value_of_dead = value(&drops, None);
            let weak = Rc::new([&value_of_live, &value_of_dead].map(WeakGc::new));
            let _ephemerons = (
                Ephemeron::new(&live, value_of_live),
                Ephemeron::new(&dead, value_of_dead),
            );
            let key = WeakGc::new(&dead);
            drop(dead);

            let keeps = Rc::new(Cell::new(true));
            let seen = Rc::new(RefCell::new(Vec::new()));
            let _host = host(
                {
                    let (weak, seen, keeps) = (weak.clone(), seen.clone(), keeps.clone());
                    move |tracer| {
                        let marked = weak.each_ref().map(|value| is_marked(value, tracer));
                        seen.borrow_mut().push(marked);
                        if keeps.get() {
                            keep(&key, tracer);
                        }
                    }
                },
                |_| {},
            );

            // The value of a live key is marked before the hook is called.
            force_collect();
            assert_eq!(seen.take(), [[Some(true), Some(false)]]);
            assert_eq!(drops.get(), 0);

            keeps.set(false);
            force_collect();
            assert_eq!(seen.take(), [[Some(true), Some(false)]]);
            assert_eq!(drops.get(), 1);
            drop(live);
        });
    }

    #[test]
    fn a_kept_key_keeps_a_chain_of_ephemerons() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let nodes = [(); 5].map(|()| value(&drops, None));
            let weak = WeakGc::new(&nodes[0]);

            // Every value is the key of an older ephemeron. The ephemerons are visited in the order
            // of their allocation, so each pass over them only reaches the next value.
            let _ephemerons = [3, 2, 1, 0].map(|i| Ephemeron::new(&nodes[i], nodes[i + 1].clone()));
            drop(nodes);

            let keeps = Rc::new(Cell::new(true));
            let _host = host(
                {
                    let keeps = keeps.clone();
                    move |tracer| {
                        if keeps.get() {
                            keep(&weak, tracer);
                        }
                    }
                },
                |_| {},
            );

            force_collect();
            assert_eq!(drops.get(), 0);

            keeps.set(false);
            force_collect();
            assert_eq!(drops.get(), 5);
        });
    }

    #[test]
    fn a_kept_ephemeron_keeps_its_value() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let key = Gc::new(1_u8);
            let holder = Gc::new(Ephemeron::new(&key, value(&drops, None)));
            let weak = WeakGc::new(&holder);
            drop(holder);

            // Only the ephemeron itself is traced, which enqueues no node.
            let _host = host(
                move |tracer| {
                    if let Some(holder) = weak.upgrade() {
                        // SAFETY: This is only called by a hook.
                        unsafe { Trace::trace(&*holder, tracer) };
                    }
                },
                |_| {},
            );

            force_collect();
            assert_eq!(drops.get(), 0);

            // The node that held the ephemeron is gone.
            force_collect();
            assert_eq!(drops.get(), 1);
            drop(key);
        });
    }

    #[test]
    fn hooks_see_the_same_heap_and_end_with_their_hosts() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let node = value(&drops, None);
            let weak = Rc::new(WeakGc::new(&node));
            drop(node);

            let seen = Rc::new(RefCell::new(Vec::new()));
            let hosts = [0, 1].map(|index| {
                let (weak, seen) = (weak.clone(), seen.clone());
                host(
                    move |tracer| {
                        seen.borrow_mut().push((index, is_marked(&weak, tracer)));
                        keep(&weak, tracer);
                    },
                    |_| {},
                )
            });

            force_collect();
            assert_eq!(seen.take(), [(0, Some(false)), (1, Some(false))]);

            let [first, second] = hosts;
            drop(first);
            force_collect();
            assert_eq!(seen.take(), [(1, Some(false))]);
            assert_eq!(drops.get(), 0);

            drop(second);
            force_collect();
            assert_eq!(seen.take(), []);
            assert_eq!(drops.get(), 1);
            assert_eq!(BOA_GC.with(|gc| gc.borrow().mark_hooks.len()), 0);
        });
    }

    #[test]
    fn a_host_that_ends_in_keep_still_releases() {
        run_test(|| {
            let calls = Rc::new(Cell::new((0, 0)));
            let first = Rc::new(Cell::new(Some(counting_host(&calls))));
            let _second = host(move |_| drop(first.take()), |_| {});

            force_collect();
            assert_eq!(calls.get(), (0, 0), "there is nothing to collect yet");

            let _alive = Gc::new(1_u8);
            force_collect();
            assert_eq!(calls.get(), (1, 1));

            // The hook ended with its host.
            force_collect();
            assert_eq!(calls.get(), (1, 1));
        });
    }

    #[test]
    fn a_host_is_added_once() {
        run_test(|| {
            let calls = Rc::new(Cell::new((0, 0)));
            let counting = |calls: &Rc<Cell<(usize, usize)>>| {
                let calls = calls.clone();
                Rc::new(Host {
                    keep: move |_: &mut Tracer| calls.set((calls.get().0 + 1, calls.get().1)),
                    release: |_: &mut Tracer| {},
                })
            };
            let (first, second) = (counting(&calls), counting(&calls));
            for host in [&first, &second, &first, &second] {
                add_mark_hook(host);
            }

            let _alive = Gc::new(1_u8);
            force_collect();
            assert_eq!(calls.get(), (2, 0));
        });
    }

    /// Panics with `"in a hook"` after it has dropped the last owner of a host, whose destructor
    /// panics too.
    pub(super) fn end_a_host_in_a_panic(in_release: bool) {
        /// Adding a hook panics during a collection.
        struct AddsAnother;

        impl Drop for AddsAnother {
            fn drop(&mut self) {
                let _host = host(|_| {}, |_| {});
            }
        }

        // SAFETY: It doesn't do anything.
        unsafe impl MarkHook for AddsAnother {
            unsafe fn keep(&self, _tracer: &mut Tracer) {}
        }

        run_test(move || {
            let first = Rc::new(AddsAnother);
            add_mark_hook(&first);
            let first = Rc::new(Cell::new(Some(first)));

            let hook = move |now: bool| {
                if now && let Some(first) = first.take() {
                    drop(first);
                    std::panic::panic_any("in a hook");
                }
            };
            let _second = host(
                {
                    let hook = hook.clone();
                    move |_| hook(!in_release)
                },
                move |_| hook(in_release),
            );

            let _alive = Gc::new(1_u8);
            let payload = catch_unwind(force_collect).unwrap_err();
            assert_eq!(payload.downcast_ref(), Some(&"in a hook"));
            force_collect();
        });
    }

    #[test]
    fn hosts_end_independently_after_the_sweep() {
        /// Panics when it is dropped, by adding a hook during the collection or on its own.
        struct Ends {
            adds: bool,
            drops: Rc<Cell<usize>>,
            ended: Rc<RefCell<Vec<(bool, usize)>>>,
        }

        impl Drop for Ends {
            fn drop(&mut self) {
                self.ended.borrow_mut().push((self.adds, self.drops.get()));
                if self.adds {
                    let _host = host(|_| {}, |_| {});
                }
                std::panic::panic_any("in a destructor");
            }
        }

        // SAFETY: It doesn't do anything.
        unsafe impl MarkHook for Ends {
            unsafe fn keep(&self, _tracer: &mut Tracer) {}
        }

        for order in [[true, false], [false, true]] {
            run_test(move || {
                let drops = Rc::new(Cell::new(0));
                let ended = Rc::new(RefCell::new(Vec::new()));
                let hosts = order.map(|adds| {
                    let host = Rc::new(Ends {
                        adds,
                        drops: drops.clone(),
                        ended: ended.clone(),
                    });
                    add_mark_hook(&host);
                    host
                });
                // The last owners of both go away while the hooks are called.
                let hosts = Rc::new(Cell::new(Some(hosts)));
                let _host = host(move |_| drop(hosts.take()), |_| {});
                drop(value(&drops, None));

                let payload = catch_unwind(force_collect).unwrap_err();
                assert_eq!(ended.take(), order.map(|adds| (adds, 1)), "after the sweep");
                // The panic of the first one continues.
                let own = payload.downcast_ref() == Some(&"in a destructor");
                assert_eq!(own, !order[0]);

                let _alive = Gc::new(1_u8);
                force_collect();
                assert_eq!(BOA_GC.with(|gc| gc.borrow().mark_hooks.len()), 1);
            });
        }
    }

    // The ones outside of Miri are below, each in a process of its own.
    #[cfg(miri)]
    #[test]
    fn a_host_ends_while_a_hook_panics() {
        end_a_host_in_a_panic(false);
        end_a_host_in_a_panic(true);
    }

    #[test]
    fn hooks_are_called_without_ephemerons() {
        run_test(|| {
            let calls = Rc::new(Cell::new((0, 0)));
            let _host = counting_host(&calls);

            let _alive = Gc::new(1_u8);
            force_collect();
            assert_eq!(calls.get(), (1, 1));
        });
    }

    /// Makes a collection with `keep` and `release` panic and checks that the next ones, without
    /// them, keep a cycle that has a handle.
    fn interrupt(keep: fn(&WeakGc<Value>, &mut Tracer), release: fn(&WeakGc<Value>, &mut Tracer)) {
        run_test(move || {
            let drops = Rc::new(Cell::new(0));
            let held = value(&drops, None);
            *held.next.borrow_mut() = Some(value(&drops, Some(held.clone())));
            let garbage = value(&drops, None);
            let weak = Rc::new(WeakGc::new(&garbage));
            drop(garbage);

            let host = host(
                {
                    let weak = weak.clone();
                    move |tracer| keep(&weak, tracer)
                },
                {
                    let weak = weak.clone();
                    move |tracer| release(&weak, tracer)
                },
            );
            assert!(catch_unwind(force_collect).is_err());
            assert_eq!(drops.get(), 0, "an abandoned collection frees nothing");
            drop(host);

            for _ in 0..3 {
                force_collect();
                assert_eq!(drops.get(), 1, "only the garbage is dropped");
            }

            drop(held);
            force_collect();
            assert_eq!(drops.get(), 3);
            drop(weak);
            force_collect();
            Harness::assert_empty_gc();
        });
    }

    #[test]
    fn panic_in_keep_abandons_the_collection() {
        interrupt(
            |garbage, tracer| {
                keep(garbage, tracer);
                panic!("in keep");
            },
            |_, _| {},
        );
    }

    #[test]
    fn panic_in_release_abandons_the_collection() {
        interrupt(|_, _| {}, |_, _| panic!("in release"));
    }

    #[test]
    fn tracing_in_release_abandons_the_collection() {
        interrupt(|_, _| {}, keep);
    }

    #[test]
    fn allocating_in_a_hook_abandons_the_collection() {
        interrupt(|_, _| drop(Gc::new(1_u8)), |_, _| {});
    }

    /// Handles outside of the heap that don't make their nodes roots.
    #[derive(Default)]
    struct Table {
        slots: RefCell<Vec<Option<Gc<Value>>>>,
        /// Whether the values have to stay.
        keeps: Cell<bool>,
    }

    /// The node that counts the handles of a [`Table`].
    struct Counter(Rc<Table>);

    impl Finalize for Counter {}

    // SAFETY: The handles are not the ones of this node, so it doesn't finalize them. It counts all
    // of them, and the hook of the table gives up the ones that it didn't mark.
    unsafe impl Trace for Counter {
        unsafe fn trace(&self, tracer: &mut Tracer) {
            if self.0.keeps.get() {
                // SAFETY: The caller upholds the contract of `trace`.
                unsafe { self.0.slots.borrow().trace(tracer) };
            }
        }

        unsafe fn trace_non_roots(&self) {
            // SAFETY: The caller upholds the contract of `trace_non_roots`.
            unsafe { self.0.slots.borrow().trace_non_roots() };
        }

        fn run_finalizer(&self) {}
    }

    // SAFETY: `release` gives up every handle whose node isn't marked.
    unsafe impl MarkHook for Table {
        unsafe fn keep(&self, _tracer: &mut Tracer) {}

        unsafe fn release(&self, tracer: &mut Tracer) {
            for slot in &mut *self.slots.borrow_mut() {
                if let Some(value) = slot.take_if(|value| !tracer.is_marked(value)) {
                    tracer.release(value);
                }
            }
        }
    }

    impl Table {
        fn new(value: Gc<Value>) -> (Rc<Self>, Gc<Counter>) {
            let table = Rc::new(Self::default());
            table.slots.borrow_mut().push(Some(value));
            add_mark_hook(&table);
            let counter = Gc::new(Counter(table.clone()));
            (table, counter)
        }

        fn is_empty(&self) -> bool {
            self.slots.borrow().iter().all(Option::is_none)
        }
    }

    #[test]
    fn a_counted_handle_is_no_root() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let held = value(&drops, None);
            let (table, _counter) = Table::new(value(&drops, Some(held.clone())));

            table.keeps.set(true);
            for _ in 0..3 {
                force_collect();
                assert!(!table.is_empty());
                assert_eq!(drops.get(), 0);
            }

            table.keeps.set(false);
            force_collect();
            assert!(table.is_empty());
            assert_eq!(drops.get(), 1, "the node that has another handle stays");

            for _ in 0..3 {
                force_collect();
                assert_eq!(drops.get(), 1);
            }
            drop(held);
            force_collect();
            assert_eq!(drops.get(), 2);
        });
    }

    #[test]
    fn a_counted_handle_beside_another_one_stays() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let held = value(&drops, None);
            let (table, _counter) = Table::new(held.clone());

            for _ in 0..3 {
                force_collect();
                assert!(!table.is_empty());
                assert_eq!(drops.get(), 0);
            }

            drop(held);
            force_collect();
            assert!(table.is_empty());
            assert_eq!(drops.get(), 1);
        });
    }

    #[test]
    fn a_host_that_ends_with_its_counting_node_drops_its_handles() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let held = value(&drops, None);
            let weak = WeakGc::new(&held);

            // The node is the last owner of the table, and the value stays marked, so the table still
            // has its handle when the node is freed.
            let (table, counter) = Table::new(held.clone());
            let ended = Rc::downgrade(&table);
            drop(table);
            assert_eq!(counts(&weak), Some((2, 0)));

            drop(counter);
            force_collect();
            assert!(ended.upgrade().is_none());
            assert_eq!(counts(&weak), Some((1, 0)));

            drop(held);
            force_collect();
            assert_eq!(drops.get(), 1);
        });
    }

    /// The references to a node and the ones of them that are counted as non-roots, or `None` if it
    /// was freed.
    fn counts(node: &WeakGc<Value>) -> Option<(u32, u32)> {
        let node = node.upgrade()?;
        // SAFETY: `node` is a valid handle.
        let header = unsafe { &node.inner_ptr().as_ref().header };
        Some((header.ref_count() - 1, header.non_root_count()))
    }

    #[test]
    fn two_tables_with_one_value() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let shared = value(&drops, None);
            let weak = Rc::new(WeakGc::new(&shared));

            // The hooks are called in the order in which they were added.
            let seen = Rc::new(RefCell::new(Vec::new()));
            let look = || {
                let (weak, seen) = (weak.clone(), seen.clone());
                host(
                    |_| {},
                    move |_| seen.borrow_mut().push(counts(&weak).unwrap()),
                )
            };
            let _before = look();
            let (first, _first_counter) = Table::new(shared.clone());
            let _between = look();
            let (second, _second_counter) = Table::new(shared);
            let _after = look();

            // One of them keeps the value for both.
            first.keeps.set(true);
            for _ in 0..3 {
                force_collect();
                assert_eq!(seen.take(), [(2, 2); 3]);
                assert!(!first.is_empty() && !second.is_empty());
                assert_eq!(drops.get(), 0);
            }

            first.keeps.set(false);
            force_collect();
            assert_eq!(seen.take(), [(2, 2), (1, 1), (0, 0)]);
            assert!(first.is_empty() && second.is_empty());
            assert_eq!(drops.get(), 1);
        });
    }

    #[test]
    fn a_panic_between_two_releases_leaves_the_counts_right() {
        run_test(|| {
            let drops = Rc::new(Cell::new(0));
            let shared = value(&drops, None);
            let weak = WeakGc::new(&shared);

            let (first, _first_counter) = Table::new(shared.clone());
            let panics = Rc::new(Cell::new(true));
            let _between = host(|_| {}, {
                let panics = panics.clone();
                move |_| assert!(!panics.take(), "in release")
            });
            let (second, _second_counter) = Table::new(shared);

            assert!(catch_unwind(force_collect).is_err());
            assert!(first.is_empty() && !second.is_empty());
            assert_eq!(counts(&weak), Some((1, 0)));

            // The handle that is left is counted as before.
            second.keeps.set(true);
            for _ in 0..3 {
                force_collect();
                assert_eq!(counts(&weak), Some((1, 0)));
                assert_eq!(drops.get(), 0);
            }

            second.keeps.set(false);
            force_collect();
            assert!(second.is_empty());
            assert_eq!(counts(&weak), None);
            assert_eq!(drops.get(), 1);
        });
    }

    type Saved = Rc<RefCell<Option<Gc<Value>>>>;

    /// Makes a node reachable again when it is finalized.
    #[derive(Trace)]
    struct Resurrect {
        node: GcRefCell<Option<WeakGc<Value>>>,
        #[unsafe_ignore_trace]
        saved: Saved,
    }

    impl Finalize for Resurrect {
        fn finalize(&self) {
            if let Some(node) = self.node.borrow_mut().take() {
                *self.saved.borrow_mut() = node.upgrade();
            }
        }
    }

    /// Checks that a node whose handle was given up lives as long as the handle that a finalizer
    /// makes. `setup` returns what has to stay alive for that.
    fn resurrect<T>(setup: fn(&Gc<Value>, &Saved) -> T) {
        let drops = Rc::new(Cell::new(0));
        let saved = Saved::default();
        let node = value(&drops, None);
        let alive = setup(&node, &saved);
        let (table, _counter) = Table::new(node);

        // The hooks aren't called again for the node that is reachable again.
        let calls = Rc::new(Cell::new((0, 0)));
        let _host = counting_host(&calls);

        force_collect();
        assert!(table.is_empty());
        assert!(saved.borrow().is_some());
        assert_eq!(calls.get(), (1, 1));

        for _ in 0..3 {
            assert_eq!(drops.get(), 0, "a node that has a handle was freed");
            force_collect();
        }

        saved.take();
        force_collect();
        assert_eq!(drops.get(), 1);
        drop(alive);
    }

    #[test]
    fn a_finalizer_can_make_a_released_node_reachable_again() {
        run_test(|| {
            resurrect(|node, saved| {
                drop(Gc::new(Resurrect {
                    node: GcRefCell::new(Some(WeakGc::new(node))),
                    saved: saved.clone(),
                }));
            });
        });
    }

    #[test]
    fn the_value_of_a_dead_ephemeron_can_make_a_released_node_reachable_again() {
        run_test(|| {
            resurrect(|node, saved| {
                let key = Gc::new(1_u8);
                let ephemeron = Ephemeron::new(
                    &key,
                    Resurrect {
                        node: GcRefCell::default(),
                        saved: saved.clone(),
                    },
                );
                // The ephemerons are cleared in the order of their allocation, so the weak handle
                // has to be the younger one.
                *ephemeron.value().unwrap().node.borrow_mut() = Some(WeakGc::new(node));
                ephemeron
            });
        });
    }
}

/// Runs the test `name` in a child process, where it calls `run`, and checks that it returns. The
/// destructor of a host that panics during another panic would abort the process.
#[cfg(not(miri))]
fn returns_in_child(name: &str, run: impl FnOnce()) {
    const CHILD: &str = "BOA_GC_RETURNS_IN_THIS_PROCESS";

    if std::env::var_os(CHILD).is_some() {
        run();
        println!("returned");
        return;
    }

    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("test::mark_hook::{name}"),
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&child.stdout);
    let stderr = String::from_utf8_lossy(&child.stderr);
    assert!(
        child.status.success() && stdout.contains("returned"),
        "{stdout}\n{stderr}"
    );
}

#[cfg(not(miri))]
#[test]
fn a_host_ends_while_keep_panics() {
    returns_in_child("a_host_ends_while_keep_panics", || {
        miri::end_a_host_in_a_panic(false);
    });
}

#[cfg(not(miri))]
#[test]
fn a_host_ends_while_release_panics() {
    returns_in_child("a_host_ends_while_release_panics", || {
        miri::end_a_host_in_a_panic(true);
    });
}
