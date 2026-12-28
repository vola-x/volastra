//! How long the engine takes, held to how long it took when the times were kept
//! (`baselines/speed.json`). The times are one Mac's: on another computer keep
//! your own first.

use crate::{Time, here, read_json};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What is slower only by less than this nobody notices.
const NOTICED_NS: u64 = 10_000_000;

/// How much longer than it was an operation may take: a run varies.
const SLACK: f64 = 1.3;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Speeds {
    /// Each operation's median, in nanoseconds.
    pub median_ns: BTreeMap<String, u64>,
}

impl Speeds {
    fn path() -> std::path::PathBuf {
        here().join("baselines/speed.json")
    }

    pub fn kept() -> Result<Speeds, String> {
        read_json(&Self::path())
    }

    pub fn keep(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(Self::path(), text + "\n").map_err(|e| e.to_string())
    }
}

/// Whether `now` is slower than `was` by as much as anybody would notice.
pub fn slower(was: u64, now: u64) -> bool {
    now >= was.saturating_add(NOTICED_NS) && now as f64 > was as f64 * SLACK
}

/// Every operation timed, one at a time.
pub fn all(mut each: impl FnMut(&str, Time)) {
    let mut say = |v: Vec<(String, Time)>| v.iter().for_each(|(n, t)| each(n, *t));
    let scratch = crate::Scratch::new("speed");
    say(crate::slice::speeds(&mut crate::slice::run(scratch.path())));
    for kind in crate::model::Kind::ALL {
        say(crate::model::speeds(kind));
    }
    say(crate::features::speeds());
    say(crate::mesh::speeds());
    say(crate::sketches::speeds());
    say(crate::sketch_support::speeds());
    say(crate::refgeom::speeds());
    say(crate::joints::speeds());
    say(crate::step::speeds());
    say(vec![("rematch".into(), crate::rematch::run(35).time)]);
}

#[cfg(test)]
mod tests {
    use super::slower;

    #[test]
    fn slower_is_what_somebody_would_notice() {
        let ms = 1_000_000;
        assert!(
            !slower(ms, 9 * ms),
            "nine times as long, and nobody sees it"
        );
        assert!(!slower(500 * ms, 600 * ms), "a run varies");
        assert!(slower(20 * ms, 40 * ms));
        assert!(slower(500 * ms, 700 * ms));
    }
}
