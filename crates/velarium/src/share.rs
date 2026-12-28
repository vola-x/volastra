//! Work shared among threads so that every number comes out as one thread
//! would make it: each thread is given whole rows, and no
//! sum is ever split between two of them. A sum split in parts and put
//! together differs in its last digits, and a surface must not depend on how
//! many threads made it.

use std::ops::Range;

/// At most this many threads share one piece of work.
const THREADS: usize = 8;

/// How many threads to share work among.
pub(crate) fn threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |t| t.get())
        .clamp(1, THREADS)
}

/// `0..n` in runs as long as each other, at least `least` long each, one a
/// thread.
pub(crate) fn runs(n: usize, least: usize) -> Vec<Range<usize>> {
    let parts = (n / least.max(1)).clamp(1, threads());
    (0..parts)
        .map(|t| n * t / parts..n * (t + 1) / parts)
        .collect()
}

/// What `work` makes of each of `runs`, in their order: the first on this
/// thread, each other on one of its own. A panic carries on in the caller's.
pub(crate) fn side_by_side<R: Send, T: Send>(
    runs: impl IntoIterator<Item = R>,
    work: impl Fn(R) -> T + Sync,
) -> Vec<T> {
    let mut runs = runs.into_iter();
    let Some(first) = runs.next() else {
        return Vec::new();
    };
    let work = &work;
    std::thread::scope(|scope| {
        let others: Vec<_> = runs.map(|r| scope.spawn(move || work(r))).collect();
        let mut made = vec![work(first)];
        for other in others {
            made.push(
                other
                    .join()
                    .unwrap_or_else(|e| std::panic::resume_unwind(e)),
            );
        }
        made
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_cover_everything_once_in_order() {
        for (n, least) in [(0, 4), (1, 4), (7, 4), (100, 3), (4096, 1)] {
            let runs = runs(n, least);
            assert_eq!(runs.iter().cloned().flatten().count(), n);
            assert!(runs.windows(2).all(|w| w[0].end == w[1].start));
            assert_eq!((runs[0].start, runs[runs.len() - 1].end), (0, n));
        }
        let squares = side_by_side(runs(1000, 1), |r| r.map(|k| k * k).collect::<Vec<_>>());
        assert_eq!(
            squares.concat(),
            (0..1000).map(|k| k * k).collect::<Vec<_>>()
        );
    }
}
