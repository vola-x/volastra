//! Work spread over rayon's pool without the caller taking up other work
//! while it waits ([`spread`]).
//!
//! Meshing nests: a part's bodies in parallel, each body's faces in
//! parallel inside BRepMesh's pipeline (a C++ call that must finish its
//! faces before its next stage). With rayon's `join` or `scope`, a thread
//! waiting for its faces steals whatever the pool holds, another whole
//! body among it, and the body it is in finishes only when that one does:
//! a part's biggest bodies end up one after another on one thread's stack
//! (the generated aircraft took 3.2 s where its biggest body alone takes
//! 1.1). Here the caller takes items
//! from a shared counter until none is left, helpers spawned on the pool
//! take them too when a thread is free, and the caller then waits only for
//! the helpers still inside an item: never for a helper that has not
//! started, never doing anything else.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// What the caller and its helpers share. Helpers that start after every
/// item was taken touch only the counters (the `Arc` keeps them alive):
/// they never call `work`, which the caller's borrow outlives only until
/// it returns.
struct Shared {
    next: AtomicUsize,
    /// Helpers between taking an item and finishing it (counted before
    /// they take one, so the caller never misses one).
    active: AtomicUsize,
    panicked: AtomicBool,
    count: usize,
    work: *const (dyn Fn(usize) + Sync),
    idle: Mutex<()>,
    wake: Condvar,
}

// SAFETY: `work` is `Sync` and is called only while the caller's `spread`
// is running (an item taken keeps `active` above zero until it is done,
// and the caller returns only when every item is taken and `active` is
// zero); the rest is atomics and a mutex.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    /// Takes items until none is left; whether one panicked.
    fn take(&self, helper: bool) {
        loop {
            if helper {
                self.active.fetch_add(1, Ordering::SeqCst);
            }
            let k = self.next.fetch_add(1, Ordering::SeqCst);
            if k >= self.count {
                if helper {
                    self.done();
                }
                return;
            }
            // SAFETY: an item was taken, so the caller is still in
            // `spread` (see `Shared`)
            let work = unsafe { &*self.work };
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(k))).is_err() {
                self.panicked.store(true, Ordering::SeqCst);
            }
            if helper {
                self.done();
            }
        }
    }

    fn done(&self) {
        if self.active.fetch_sub(1, Ordering::SeqCst) == 1 {
            let _guard = self.idle.lock().unwrap_or_else(|e| e.into_inner());
            self.wake.notify_all();
        }
    }
}

/// Runs `work(k)` for every `k` in `0..count`, on this thread and on as
/// many of rayon's threads as are free, and returns when every one has
/// run: this thread takes items from a shared counter until none is left,
/// then waits for the helpers still inside one, never stealing other work
/// meanwhile. Items run in the counter's order as threads come free (give
/// the slowest first). A panic in an item is raised again here, once all
/// have run.
pub fn spread(count: usize, work: &(dyn Fn(usize) + Sync)) {
    spread_with(count, count, work)
}

/// [`spread`] on at most `workers` threads, this one among them: as many
/// as the work keeps busy (a thread woken for nothing costs more than a
/// small item, and on a busy machine much more).
pub fn spread_with(count: usize, workers: usize, work: &(dyn Fn(usize) + Sync)) {
    spread_beside(count, workers, work, || ())
}

/// [`spread_with`], this thread running `main` first while the helpers
/// start on the items, then taking what is left of them: the items' work
/// beside other work that does not need it (a mesh's edges beside its
/// faces). `main`'s result.
pub fn spread_beside<R>(
    count: usize,
    workers: usize,
    work: &(dyn Fn(usize) + Sync),
    main: impl FnOnce() -> R,
) -> R {
    if count == 0 {
        return main();
    }
    // with `main` to run, every worker is a helper
    let helpers = workers
        .saturating_sub(1)
        .min(count - 1)
        .min(rayon::current_num_threads().saturating_sub(1));
    let helpers = if helpers == 0 && workers > 1 {
        1.min(rayon::current_num_threads().saturating_sub(1))
    } else {
        helpers
    };
    if helpers == 0 {
        let out = main();
        for k in 0..count {
            work(k);
        }
        return out;
    }
    // SAFETY: the lifetime is erased for the helpers' sake; `Shared`
    // explains why no helper calls it after this function returns
    let work: *const (dyn Fn(usize) + Sync) = unsafe {
        std::mem::transmute::<*const (dyn Fn(usize) + Sync + '_), *const (dyn Fn(usize) + Sync)>(
            work,
        )
    };
    let shared = Arc::new(Shared {
        next: AtomicUsize::new(0),
        active: AtomicUsize::new(0),
        panicked: AtomicBool::new(false),
        count,
        work,
        idle: Mutex::new(()),
        wake: Condvar::new(),
    });
    for _ in 0..helpers {
        let s = shared.clone();
        rayon::spawn(move || s.take(true));
    }
    // the helpers borrow `work` until every item is done: a panic in
    // `main` waits for them before it goes on
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(main));
    shared.take(false);
    // every item is taken: wait for the helpers inside one
    let mut guard = shared.idle.lock().unwrap_or_else(|e| e.into_inner());
    while shared.active.load(Ordering::SeqCst) != 0 {
        guard = shared
            .wake
            .wait_timeout(guard, std::time::Duration::from_millis(1))
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
    drop(guard);
    let out = out.unwrap_or_else(|p| std::panic::resume_unwind(p));
    if shared.panicked.load(Ordering::SeqCst) {
        panic!("an item spread over the pool panicked");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::spread;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn every_item_runs_once_however_nested() {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap();
        pool.install(|| {
            let seen: Vec<AtomicUsize> = (0..200).map(|_| AtomicUsize::new(0)).collect();
            spread(20, &|i| {
                spread(10, &|j| {
                    seen[10 * i + j].fetch_add(1, Ordering::SeqCst);
                });
            });
            assert!(seen.iter().all(|s| s.load(Ordering::SeqCst) == 1));
        });
        // and from outside any pool, and on one item, and none
        let n = AtomicUsize::new(0);
        spread(1, &|_| {
            n.fetch_add(1, Ordering::SeqCst);
        });
        spread(0, &|_| unreachable!());
        assert_eq!(n.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_borrow_outlives_the_call_only_as_long_as_it_must() {
        // many short calls, each borrowing what dies with it: helpers that
        // start late must never touch it
        for round in 0..2000 {
            let local = [round; 8];
            let sum = AtomicUsize::new(0);
            spread(8, &|k| {
                sum.fetch_add(local[k], Ordering::SeqCst);
            });
            assert_eq!(sum.load(Ordering::SeqCst), 8 * round);
        }
    }
}
