//! How long the window is held: every command and tick timed.
//!
//! Any click is answered at once, if only with "Loading…". Work on the UI
//! thread draws nothing until it ends, so the busy hold (`busy`) cannot
//! show it: whatever a click starts must answer within [`BUDGET`] and do
//! the rest off the thread, where the hold and a tab's "Starting…" show it.
//!
//! [`PerfLog`] times every command (`AppState::execute_at`, the one path
//! every action takes) and every tick, logs any over the budget with what
//! it was, and keeps them for tests and the harness to read. The views
//! time their renders and pointer moves into it too ("render", "viewport
//! render", "pointer move", …): work done on every frame or move that
//! grows with a sketch or a drawing held the window unseen. No GPUI here.

use std::time::Duration;

/// How long one command or tick may hold the window: a frame's worth of
/// a click's answer, about a tenth of a second (the limit within which a
/// response feels immediate). Debug builds are slower; tests that hold to
/// it measure what a release build would do many times over.
pub const BUDGET: Duration = Duration::from_millis(100);

/// How many times a limit the tests allow. A debug build on Windows, with the other
/// tests running beside it, takes up to three times as long as elsewhere; a release
/// build is held to the limit itself everywhere.
#[cfg(test)]
pub const TEST_ROOM: u64 = if cfg!(all(windows, debug_assertions)) {
    4
} else {
    1
};

/// [`BUDGET`] as the tests hold it.
#[cfg(test)]
pub const TEST_BUDGET: Duration = Duration::from_millis(100 * TEST_ROOM);

/// How many over-budget holds are kept.
const KEEP: usize = 64;

/// One time the window was held past [`BUDGET`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// The command's id, or "tick".
    pub what: String,
    pub took: Duration,
}

/// The holds past the budget, the latest last.
#[derive(Clone, Debug, Default)]
pub struct PerfLog {
    pub slow: Vec<Held>,
}

impl PerfLog {
    /// Notes that `what` held the window `took`: logged and kept when over
    /// the budget.
    pub fn record(&mut self, what: &str, took: Duration) {
        if took <= BUDGET {
            return;
        }
        log::warn!(
            "{what} held the window {} ms (the budget is {} ms)",
            took.as_millis(),
            BUDGET.as_millis()
        );
        if self.slow.len() == KEEP {
            self.slow.remove(0);
        }
        self.slow.push(Held {
            what: what.to_owned(),
            took,
        });
    }

    /// The slowest hold of `what`, if it went over.
    pub fn worst(&self, what: &str) -> Option<Duration> {
        self.slow
            .iter()
            .filter(|h| h.what == what)
            .map(|h| h.took)
            .max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_holds_past_the_budget_are_kept_the_latest_last() {
        let mut log = PerfLog::default();
        log.record("view.fit", BUDGET);
        assert!(log.slow.is_empty(), "the budget itself is in time");
        for i in 0..(KEEP as u64 + 2) {
            log.record("flow.open", BUDGET + Duration::from_millis(i + 1));
        }
        assert_eq!(log.slow.len(), KEEP);
        assert_eq!(
            log.slow.last().unwrap().took,
            BUDGET + Duration::from_millis(KEEP as u64 + 2)
        );
        assert_eq!(
            log.worst("flow.open"),
            Some(BUDGET + Duration::from_millis(KEEP as u64 + 2))
        );
        assert_eq!(log.worst("view.fit"), None);
    }
}
