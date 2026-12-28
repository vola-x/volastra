//! Work done side by side on threads of its own, for what an assembly reads
//! as it opens: each part's file, each script run, each sub-assembly with
//! all of its own.
//!
//! Not rayon's pool: reading a part waits on the pool inside (its bodies are
//! read there, a script's features built there), and a thread of the pool
//! that waits takes up other work meanwhile, another whole part among it, one
//! on the stack of the other. These threads only wait. They are counted for
//! the whole process, so assemblies inside assemblies never start more than
//! the machine has cores.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// Threads working for every caller at once.
static HELPING: AtomicUsize = AtomicUsize::new(0);

/// A thread's stack: a main thread's, as building a part ran on one.
const STACK: usize = 8 << 20;

/// `work(k)` for every `k` below `count`, in that order in the answer: done
/// on this thread, and on as many more as there are cores free of this.
pub(crate) fn side_by_side<T: Send>(count: usize, work: &(dyn Fn(usize) -> T + Sync)) -> Vec<T> {
    // (one thread asked for is one thread, `CAD_THREADS`)
    let most = rayon::current_num_threads().saturating_sub(1);
    let want = count.saturating_sub(1).min(most);
    let had = HELPING.fetch_add(want, Ordering::SeqCst);
    let helpers = want.min(most.saturating_sub(had));
    HELPING.fetch_sub(want - helpers, Ordering::SeqCst);
    let _done = Helping(helpers);
    let next = AtomicUsize::new(0);
    let made: Mutex<Vec<Option<T>>> = Mutex::new((0..count).map(|_| None).collect());
    let take = || {
        loop {
            let k = next.fetch_add(1, Ordering::SeqCst);
            if k >= count {
                return;
            }
            let one = work(k);
            made.lock().unwrap_or_else(PoisonError::into_inner)[k] = Some(one);
        }
    };
    std::thread::scope(|threads| {
        let started: Vec<_> = (0..helpers)
            .filter_map(|_| {
                // (one that cannot start is one fewer: this thread does it all)
                std::thread::Builder::new()
                    .name("cad-reading".into())
                    .stack_size(STACK)
                    .spawn_scoped(threads, take)
                    .ok()
            })
            .collect();
        take();
        for thread in started {
            if let Err(panic) = thread.join() {
                std::panic::resume_unwind(panic);
            }
        }
    });
    made.into_inner()
        .unwrap_or_else(PoisonError::into_inner)
        .into_iter()
        .map(|one| one.expect("every one was taken, and a panic went on above"))
        .collect()
}

/// Threads counted among [`HELPING`] until this goes, a panic's way too.
struct Helping(usize);

impl Drop for Helping {
    fn drop(&mut self) {
        HELPING.fetch_sub(self.0, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_come_in_order_however_deep() {
        let made = side_by_side(20, &|k| {
            side_by_side(5, &|j| k * 10 + j).into_iter().sum::<usize>()
        });
        let want: Vec<usize> = (0..20).map(|k| 5 * k * 10 + 10).collect();
        assert_eq!(made, want);
        assert_eq!(side_by_side(0, &|k| k), Vec::<usize>::new());
    }
}
