//! `cad_occt::spread` (family 6): work spread over rayon's pool by a caller
//! that never takes up other work while it waits. Meshing nests (a part's
//! bodies, each body's faces, each face's edges), and with rayon's own joins
//! a thread waiting for its faces steals another whole body: these are the
//! guarantees that stop that, held to counts, orders, starved pools, panics
//! and depth, with a watchdog so that a deadlock fails the test rather than
//! the suite.

use cad_occt::spread::{spread, spread_beside, spread_with};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::time::Duration;

fn pool(threads: usize) -> rayon::ThreadPool {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
}

/// Runs `f` on another thread and fails the test if it takes longer than
/// `seconds`: a deadlock, which would otherwise hang the whole run.
fn watched<T: Send + 'static>(seconds: u64, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(seconds))
        .unwrap_or_else(|_| panic!("no answer in {seconds} s: a deadlock"))
}

fn ran(count: usize) -> Vec<AtomicUsize> {
    (0..count).map(|_| AtomicUsize::new(0)).collect()
}

fn exactly_once(seen: &[AtomicUsize], what: &str) {
    for (k, s) in seen.iter().enumerate() {
        assert_eq!(s.load(Ordering::SeqCst), 1, "{what}: item {k}");
    }
}

/// Every item runs once, whatever the count (none, one, fewer than workers,
/// thousands), the workers asked for (none, one, more than items), the pool
/// (one thread to sixteen) or the lack of one (the global pool).
#[test]
fn every_item_runs_exactly_once_for_any_count_any_workers_and_any_pool() {
    for threads in [1usize, 2, 3, 8, 16] {
        let p = pool(threads);
        for count in [0usize, 1, 2, 3, 7, 64, 1000, 20_000] {
            for workers in [0usize, 1, 2, 3, 5, 64, 100_000] {
                let seen = ran(count);
                p.install(|| {
                    spread_with(count, workers, &|k| {
                        seen[k].fetch_add(1, Ordering::SeqCst);
                    })
                });
                exactly_once(
                    &seen,
                    &format!("{threads} threads, {count} items, {workers} workers"),
                );
            }
        }
    }
    // from outside any pool of the test's: rayon's global one
    let seen = ran(500);
    spread(500, &|k| {
        seen[k].fetch_add(1, Ordering::SeqCst);
    });
    exactly_once(&seen, "the global pool");
}

/// On one thread there are no helpers: the items run in the order given
/// (the slowest first, which is how meshing orders its bodies and faces), on the
/// caller's thread.
#[test]
fn on_one_thread_the_items_run_in_the_order_given_on_the_callers_thread() {
    let p = pool(1);
    let order = std::sync::Mutex::new(vec![]);
    let me = std::thread::current().id();
    p.install(|| {
        let worker = std::thread::current().id();
        assert_ne!(worker, me, "install runs on the pool's thread");
        spread(200, &|k| {
            assert_eq!(std::thread::current().id(), worker);
            order.lock().unwrap().push(k);
        });
    });
    assert_eq!(order.into_inner().unwrap(), (0..200).collect::<Vec<_>>());
}

/// A pool whose other threads are all busy is no reason to wait: the caller
/// takes every item itself and returns; helpers that only start afterwards find
/// nothing and never call the closure the caller's frame no longer holds.
#[test]
fn a_pool_with_every_other_thread_busy_finishes_and_late_helpers_touch_nothing() {
    let threads = 4;
    let p = Arc::new(pool(threads));
    let hold = Arc::new(Barrier::new(threads)); // the three blockers and the test
    for _ in 0..threads - 1 {
        let hold = hold.clone();
        p.spawn(move || {
            hold.wait();
        });
    }
    // the three are inside the pool, blocked (the barrier waits for the test too)
    let late = Arc::new(AtomicUsize::new(0));
    let returned = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(ran(300));
    let (l, r, s) = (late.clone(), returned.clone(), seen.clone());
    let q = p.clone();
    watched(30, move || {
        q.install(|| {
            // the closure outlives this call here: a helper that called it late would only be wrong,
            // not unsound, and `late` says so
            let work = |k: usize| {
                if r.load(Ordering::SeqCst) {
                    l.fetch_add(1, Ordering::SeqCst);
                }
                s[k].fetch_add(1, Ordering::SeqCst);
            };
            // the pool's one free thread is this one: the helpers spawned queue behind the blockers
            spread(300, &work);
            r.store(true, Ordering::SeqCst);
        });
    });
    exactly_once(&seen, "starved pool");
    // let the blockers go: the queued helpers start now, after the call returned
    hold.wait();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        late.load(Ordering::SeqCst),
        0,
        "a helper that started late ran an item"
    );
    exactly_once(&seen, "after the helpers ran");
}

/// A panic in an item is raised again by the caller once every other item has
/// run, and the pool is still good afterwards.
#[test]
fn a_panic_in_an_item_is_raised_after_every_other_item_ran() {
    let p = pool(4);
    let seen = ran(100);
    let hushed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        p.install(|| {
            spread(100, &|k| {
                seen[k].fetch_add(1, Ordering::SeqCst);
                if k == 17 {
                    panic!("item 17");
                }
            })
        })
    }));
    assert!(hushed.is_err(), "the panic is raised");
    exactly_once(&seen, "after a panic");
    // and the pool does its next work
    let again = ran(50);
    p.install(|| {
        spread(50, &|k| {
            again[k].fetch_add(1, Ordering::SeqCst);
        })
    });
    exactly_once(&again, "after the panic");
}

/// `spread_beside` runs its `main` once and gives back what it returns, the items
/// run around it; and a panic in `main` waits for the helpers, then every item has
/// run and the panic is the caller's.
#[test]
fn spread_beside_runs_main_once_and_a_panic_in_it_waits_for_the_items() {
    for threads in [1usize, 2, 8] {
        let p = pool(threads);
        let seen = ran(200);
        let mains = AtomicUsize::new(0);
        let got = p.install(|| {
            spread_beside(
                200,
                4,
                &|k| {
                    seen[k].fetch_add(1, Ordering::SeqCst);
                },
                || {
                    mains.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                    "main's"
                },
            )
        });
        assert_eq!(
            (got, mains.load(Ordering::SeqCst)),
            ("main's", 1),
            "{threads} threads"
        );
        exactly_once(&seen, "beside main");
        // no items: main alone
        assert_eq!(
            p.install(|| spread_beside(0, 4, &|_| unreachable!(), || 7)),
            7
        );
        // main panics: with helpers, the caller takes the items that are left
        // and waits for the helpers before the panic goes on, so every item has
        // run; with none (a pool of one) main is called first and the items
        // are never reached
        let seen = ran(200);
        let running = AtomicUsize::new(0);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            p.install(|| {
                spread_beside(
                    200,
                    4,
                    &|k| {
                        running.fetch_add(1, Ordering::SeqCst);
                        seen[k].fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_micros(100));
                        running.fetch_sub(1, Ordering::SeqCst);
                    },
                    || -> () { panic!("main") },
                )
            })
        }));
        assert!(
            result.is_err(),
            "{threads} threads: the panic is the caller's"
        );
        assert_eq!(
            running.load(Ordering::SeqCst),
            0,
            "{threads} threads: no item is still running when the panic comes"
        );
        if threads > 1 {
            exactly_once(&seen, &format!("{threads} threads, main panicked"));
        } else {
            assert!(seen.iter().all(|s| s.load(Ordering::SeqCst) <= 1));
        }
    }
}

/// Spreads inside spreads inside spreads, on a pool of two threads, where
/// rayon's joins would pile whole bodies on a thread's stack: every leaf runs
/// once and nothing waits for ever.
#[test]
fn spreads_three_deep_on_two_threads_run_every_leaf_once_and_never_deadlock() {
    for threads in [1usize, 2, 3] {
        let leaves = watched(60, move || {
            let p = pool(threads);
            let seen = Arc::new(ran(10 * 10 * 10));
            let s = seen.clone();
            p.install(|| {
                spread(10, &|i| {
                    spread(10, &|j| {
                        spread(10, &|k| {
                            s[(i * 10 + j) * 10 + k].fetch_add(1, Ordering::SeqCst);
                        })
                    })
                })
            });
            seen
        });
        exactly_once(&leaves, &format!("{threads} threads"));
    }
}

/// Many callers at once on one pool, each spreading its own items: no item of
/// one is run for another, none twice, none lost.
#[test]
fn many_callers_on_one_pool_each_get_exactly_their_own_items() {
    let p = Arc::new(pool(8));
    let totals: Vec<usize> = watched(120, {
        let p = p.clone();
        move || {
            let handles: Vec<_> = (0..12usize)
                .map(|c| {
                    let p = p.clone();
                    std::thread::spawn(move || {
                        let mut sum = 0;
                        for round in 0..40usize {
                            let n = 50 + 7 * c + round;
                            let seen = ran(n);
                            p.install(|| {
                                spread(n, &|k| {
                                    seen[k].fetch_add(1, Ordering::SeqCst);
                                })
                            });
                            assert!(
                                seen.iter().all(|s| s.load(Ordering::SeqCst) == 1),
                                "caller {c}, round {round}"
                            );
                            sum += n;
                        }
                        sum
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        }
    });
    assert_eq!(totals.len(), 12);
}
