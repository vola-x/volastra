//! How long each script takes, kept over runs. A run
//! records every script's wall time (the app started, the script played,
//! the app gone) in a history shared by every checkout of the repository
//! and kept across `cargo clean`, and reports a script that got slower:
//!
//! - a **jump**: this run against the median of the script's last runs,
//!   for the change just made;
//! - a **creep**: the median of its last runs against the median of the
//!   first runs of its history, for the slowing no single change shows (1%
//!   a change passes every time; over twenty changes it is reported).
//!
//! A script's history starts again when its steps change (its fingerprint),
//! and runs are compared only with runs that played as many scripts at once
//! (`--jobs`). Times depend on what else the machine is doing; medians take
//! out a run or two that something else slowed. Reported, never failed: the
//! run's verdict is the pictures'.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A jump: this run more than this many times the recent median...
pub const JUMP_RATIO: f64 = 1.25;
/// ...and slower by more than this (a short script's milliseconds vary).
pub const JUMP_MS: u64 = 1000;
/// A creep: the recent median more than this many times the median when
/// the script's history began...
pub const CREEP_RATIO: f64 = 1.2;
/// ...and slower by more than this...
pub const CREEP_MS: u64 = 1000;
/// ...once the history holds at least this many runs.
pub const CREEP_RUNS: usize = 10;
/// How many runs a median takes: the last ones, or the first ones.
pub const WINDOW: usize = 5;

/// How many of a script's slowest steps the summary names.
pub const STEPS_SHOWN: usize = 3;

/// One script's time in one run, and which version of the script it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub ms: u64,
    pub script: String,
}

/// One run: when, at which commit, how many scripts at once, and the time
/// of each script that played to the end.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub at: u64,
    pub commit: String,
    pub jobs: usize,
    pub times: BTreeMap<String, Sample>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Jump,
    Creep,
}

/// A script that got slower.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub test: String,
    pub kind: Kind,
    /// This run (a jump) or the recent median (a creep).
    pub now_ms: u64,
    /// The recent median (a jump) or the median when its history began.
    pub was_ms: u64,
    /// How many runs of this version of the script there are, this one
    /// among them.
    pub runs: usize,
}

impl Finding {
    /// One line for the terminal.
    pub fn say(&self) -> String {
        let pct = (self.now_ms as f64 / self.was_ms.max(1) as f64 - 1.0) * 100.0;
        match self.kind {
            Kind::Jump => format!(
                "{} now, {} the median of its last {} runs (+{pct:.0}%)",
                secs(self.now_ms),
                secs(self.was_ms),
                WINDOW.min(self.runs - 1)
            ),
            Kind::Creep => format!(
                "{} lately, {} when its history began (+{pct:.0}% over {} runs)",
                secs(self.now_ms),
                secs(self.was_ms),
                self.runs
            ),
        }
    }
}

pub fn secs(ms: u64) -> String {
    format!("{:.1} s", ms as f64 / 1000.0)
}

/// A script's fingerprint: its steps, theme and kernel (FNV-1a, stable
/// across builds, unlike the standard library's hasher).
pub fn fingerprint(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The earlier times of `test`'s current version, oldest first, from runs
/// that played as many scripts at once.
pub fn times_of(history: &[Run], test: &str, script: &str, jobs: usize) -> Vec<u64> {
    history
        .iter()
        .filter(|r| r.jobs == jobs)
        .filter_map(|r| r.times.get(test))
        .filter(|s| s.script == script)
        .map(|s| s.ms)
        .collect()
}

fn median(xs: &[u64]) -> u64 {
    let mut v = xs.to_vec();
    v.sort_unstable();
    match v.len() {
        0 => 0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2,
    }
}

fn slower(now: u64, was: u64, ratio: f64, ms: u64) -> bool {
    now as f64 > was as f64 * ratio && now.saturating_sub(was) > ms
}

/// The scripts of `now` that got slower against `history` (earlier runs,
/// oldest first): jumps first, then creeps, each slowest first.
pub fn judge(history: &[Run], now: &Run) -> Vec<Finding> {
    let mut out = vec![];
    for (test, sample) in &now.times {
        let before = times_of(history, test, &sample.script, now.jobs);
        if before.is_empty() {
            continue;
        }
        let runs = before.len() + 1;
        let recent = median(&before[before.len().saturating_sub(WINDOW)..]);
        if slower(sample.ms, recent, JUMP_RATIO, JUMP_MS) {
            out.push(Finding {
                test: test.clone(),
                kind: Kind::Jump,
                now_ms: sample.ms,
                was_ms: recent,
                runs,
            });
        }
        if runs >= CREEP_RUNS {
            let mut all = before.clone();
            all.push(sample.ms);
            let lately = median(&all[all.len() - WINDOW..]);
            let began = median(&all[..WINDOW]);
            if slower(lately, began, CREEP_RATIO, CREEP_MS) {
                out.push(Finding {
                    test: test.clone(),
                    kind: Kind::Creep,
                    now_ms: lately,
                    was_ms: began,
                    runs,
                });
            }
        }
    }
    out.sort_by(|a, b| {
        (a.kind == Kind::Creep).cmp(&(b.kind == Kind::Creep)).then(
            b.now_ms
                .saturating_sub(b.was_ms)
                .cmp(&a.now_ms.saturating_sub(a.was_ms)),
        )
    });
    out
}

// ------------------------------------------------------------------ the file

/// Where a script spent its time, from its log (the harness writes
/// `harness: step <n> took <ms> ms` after each step): the time outside its
/// steps (the app and its kernel starting, waiting to be idle and drawn,
/// quitting), then its slowest steps, slowest first, each named by `label`
/// from its number.
pub fn slowest(log: &str, total_ms: u64, label: impl Fn(usize) -> String) -> Vec<(String, u64)> {
    let mut steps: Vec<(usize, u64)> = log
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("harness: step ")?;
            let (n, rest) = rest.split_once(" took ")?;
            let ms = rest.strip_suffix(" ms")?;
            Some((n.parse().ok()?, ms.parse().ok()?))
        })
        .collect();
    let stepped: u64 = steps.iter().map(|(_, ms)| ms).sum();
    let mut rows = vec![(
        "start and quit".to_owned(),
        total_ms.saturating_sub(stepped),
    )];
    steps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    rows.extend(
        steps
            .into_iter()
            .take(STEPS_SHOWN)
            .map(|(n, ms)| (format!("step {n} {}", label(n)), ms)),
    );
    rows
}

/// Where the history is kept: `CAD_VISUAL_HISTORY`, else beside the
/// repository's git data, which every worktree shares and `cargo clean`
/// leaves (never committed: times are the machine's), else in `target`.
/// An extension's suite keeps its own (`history-flow.jsonl`).
pub fn history_path() -> PathBuf {
    if let Some(p) = std::env::var_os("CAD_VISUAL_HISTORY") {
        return PathBuf::from(p);
    }
    let suite = crate::suite();
    let file = if suite.name == "app" {
        "history.jsonl".to_owned()
    } else {
        format!("history-{}.jsonl", suite.name)
    };
    let common = Command::new("git")
        .args(["rev-parse", "--git-common-dir"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty());
    match common {
        Some(dir) => Path::new(&dir).join("cad-visual").join(file),
        None => suite.out.join(file),
    }
}

/// The commit the run played, or "" outside git.
pub fn commit() -> String {
    Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// The runs kept, oldest first; a line that does not read is skipped.
pub fn load(path: &Path) -> Vec<Run> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return vec![];
    };
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| from_json(&v))
        .collect()
}

/// Adds a run to the history, one line, appended (runs in several
/// worktrees may finish at once).
pub fn append(path: &Path, run: &Run) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut line = serde_json::to_string(&to_json(run))?;
    line.push('\n');
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| f.write_all(line.as_bytes()))
        .with_context(|| format!("keep the run's times in {}", path.display()))
}

fn to_json(run: &Run) -> Value {
    let times: serde_json::Map<String, Value> = run
        .times
        .iter()
        .map(|(k, s)| (k.clone(), json!({ "ms": s.ms, "script": s.script })))
        .collect();
    json!({ "at": run.at, "commit": run.commit, "jobs": run.jobs, "times": times })
}

fn from_json(v: &Value) -> Option<Run> {
    let times = v["times"]
        .as_object()?
        .iter()
        .filter_map(|(k, s)| {
            Some((
                k.clone(),
                Sample {
                    ms: s["ms"].as_u64()?,
                    script: s["script"].as_str()?.to_owned(),
                },
            ))
        })
        .collect();
    Some(Run {
        at: v["at"].as_u64().unwrap_or(0),
        commit: v["commit"].as_str().unwrap_or("").to_owned(),
        jobs: v["jobs"].as_u64()? as usize,
        times,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(jobs: usize, times: &[(&str, u64, &str)]) -> Run {
        Run {
            at: 0,
            commit: String::new(),
            jobs,
            times: times
                .iter()
                .map(|(t, ms, s)| {
                    (
                        t.to_string(),
                        Sample {
                            ms: *ms,
                            script: s.to_string(),
                        },
                    )
                })
                .collect(),
        }
    }

    #[test]
    fn a_jump_is_reported_against_the_recent_median() {
        let history: Vec<Run> = [8000, 8200, 7900, 8100, 8000]
            .iter()
            .map(|&ms| run(3, &[("showcase", ms, "a")]))
            .collect();
        let found = judge(&history, &run(3, &[("showcase", 12_000, "a")]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::Jump);
        assert_eq!((found[0].now_ms, found[0].was_ms), (12_000, 8000));
        assert!(found[0].say().contains("+50%"), "{}", found[0].say());
    }

    #[test]
    fn noise_and_short_scripts_pass() {
        let history: Vec<Run> = [8000, 8400, 7700, 8100, 8000]
            .iter()
            .map(|&ms| run(3, &[("showcase", ms, "a"), ("tiny", 400, "b")]))
            .collect();
        // 9% over, and a short script doubled but by under a second
        let found = judge(
            &history,
            &run(3, &[("showcase", 8800, "a"), ("tiny", 900, "b")]),
        );
        assert_eq!(found, vec![]);
    }

    #[test]
    fn a_creep_of_one_percent_a_change_is_reported_once_it_adds_up() {
        // each run 1% slower than the one before: never a jump
        let mut history = vec![];
        let mut ms = 10_000.0_f64;
        let mut first_creep = None;
        for i in 0..60 {
            let now = run(3, &[("drawing", ms as u64, "a")]);
            let found = judge(&history, &now);
            assert!(found.iter().all(|f| f.kind == Kind::Creep), "{found:?}");
            if first_creep.is_none() && !found.is_empty() {
                first_creep = Some(i);
            }
            history.push(now);
            ms *= 1.01;
        }
        let at = first_creep.expect("reported");
        assert!((15..=30).contains(&at), "reported after {at} runs");
    }

    #[test]
    fn a_changed_script_or_another_jobs_starts_afresh() {
        let history: Vec<Run> = (0..12)
            .map(|_| run(3, &[("showcase", 8000, "a")]))
            .collect();
        // the script changed: nothing to compare with yet
        assert_eq!(
            judge(&history, &run(3, &[("showcase", 20_000, "b")])),
            vec![]
        );
        // played one at a time: not compared with three at once
        assert_eq!(
            judge(&history, &run(1, &[("showcase", 20_000, "a")])),
            vec![]
        );
    }

    #[test]
    fn the_history_reads_back_what_was_kept() {
        let dir = std::env::temp_dir().join(format!("cad-visual-timing-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let _ = std::fs::remove_file(&path);
        let a = run(3, &[("showcase", 8000, "a"), ("tiny", 400, "b")]);
        let b = run(1, &[("showcase", 9000, "a")]);
        append(&path, &a).unwrap();
        append(&path, &b).unwrap();
        std::fs::write(
            &path,
            std::fs::read_to_string(&path).unwrap() + "not json\n",
        )
        .unwrap();
        assert_eq!(load(&path), vec![a, b]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_says_where_the_time_went() {
        let log = "harness: ready after 900 ms\n\
                   harness: step 1 file.showcase: ok\n\
                   harness: step 1 took 3400 ms\n\
                   harness: step 2 took 90 ms\n\
                   harness: step 3 took 700 ms\n\
                   harness: step 4 took 120 ms\n\
                   harness: step 5 took 700 ms\n";
        let rows = slowest(log, 6000, |n| format!("#{n}"));
        assert_eq!(
            rows,
            vec![
                ("start and quit".to_owned(), 990),
                ("step 1 #1".to_owned(), 3400),
                ("step 3 #3".to_owned(), 700),
                ("step 5 #5".to_owned(), 700),
            ]
        );
        assert_eq!(
            slowest("", 1500, |_| String::new()),
            vec![("start and quit".to_owned(), 1500)]
        );
    }

    #[test]
    fn a_fingerprint_is_stable() {
        assert_eq!(fingerprint(""), "cbf29ce484222325");
        assert_ne!(fingerprint("[1]"), fingerprint("[2]"));
    }
}
