//! Puts a new version in the installed one's place: macOS's and Linux's way in
//! `unix`, Windows' in `windows`, over what is the same on all three.
//!
//! The app cannot do this itself while it is open: it starts its engine,
//! Imbrex Link and its helpers from its own folder for as long as it runs,
//! and they would be the new version's under the old app. So the app writes
//! a [`Plan`], starts a program with [`FLAG`] and the plan's path
//! ([`begin`]) and quits. That program waits for it to end, puts the new
//! version in, opens it and waits to hear that it opened ([`install`]); when
//! it did not, it puts the old one back and opens that. What came of it is
//! left for the app to say ([`outcome`]).
//!
//! | | the program with the flag | the new version put in | the old one put back |
//! |---|---|---|---|
//! | macOS, Linux | the new version's | two folders exchanged in one step | exchanged again |
//! | Windows | the old version's, from a copy of its folder ([`kept`]) | its own installer, silent, over the installed folder | the copy |
//!
//! Windows goes through the installer because the install is more than a
//! folder there (Settings' list of apps, the uninstaller, the files' types),
//! and a program's file cannot be replaced while it runs.
//!
//! **The flag, the plan's fields and the mark never change** once a release
//! has them: the version installed writes the plan, the one after reads it.
//! A field may be added.

use crate::{Result, Version, Why, stage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub mod kept;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as system;
#[cfg(not(unix))]
mod windows;
#[cfg(not(unix))]
use windows as system;

pub use system::{System, installed};

/// The argument that makes the program install a plan instead of opening.
pub const FLAG: &str = "--install-update";

const PLAN: &str = "plan.json";
const MARK: &str = "mark";
const OUTCOME: &str = "outcome.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    /// The process to wait for.
    pub ends: u32,
    /// The installed app: macOS's bundle, Linux's and Windows' folder.
    pub installed: PathBuf,
    /// The new one, checked: unpacked, or Windows' installer. On macOS and
    /// Linux the old one is here after the exchange, until the new one has
    /// opened.
    pub staged: PathBuf,
    pub from: Version,
    pub to: Version,
    /// Files the app was asked to open as it started and was updated instead:
    /// the version opened after it opens them.
    #[serde(default)]
    pub open: Vec<PathBuf>,
}

/// What came of an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Came {
    Installed,
    /// The new version did not open; the old one is back.
    PutBack,
    /// The old version was still open, or the new one could not be put in
    /// its place: the old one is there as it was.
    NotInstalled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub from: Version,
    pub to: Version,
    pub came: Came,
    /// For the log.
    #[serde(default)]
    pub why: String,
}

/// Why this app cannot install an update itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cannot {
    /// Not an installed app: a build run from its source, or a folder
    /// unpacked and never installed.
    NotInstalled,
    /// macOS runs it from a read-only copy, as it does an app downloaded
    /// and opened where it was unpacked: it is to be moved to Applications.
    Translocated,
    /// Its folder is another account's.
    NotWritable,
}

/// Starts the program that carries out `plan`, which waits for this process
/// to end: the app quits next. `root` is the app's data folder.
pub fn begin(root: &Path, plan: &Plan) -> Result<()> {
    let dir = stage::updates(root);
    let at = dir.join(PLAN);
    for old in [MARK, OUTCOME] {
        let _ = std::fs::remove_file(dir.join(old));
    }
    let text = serde_json::to_vec_pretty(plan).map_err(|e| Why::Unpack(e.to_string()))?;
    std::fs::write(&at, text).map_err(Why::io(at.display()))?;
    system::spawn(plan, &at).inspect_err(|_| {
        // no installer reads it: a start is not a new version's
        let _ = std::fs::remove_file(&at);
    })
}

/// Whether an update is being installed: the old version is kept until the
/// new one has opened, so nothing in the updates' folder is removed. A plan
/// older than an install ever takes ([`Waits`]) was cut off, by a computer that
/// stopped: nobody carries it out any more.
pub fn under_way(root: &Path) -> bool {
    const LONGEST: Duration = Duration::from_secs(20 * 60);
    std::fs::metadata(stage::updates(root).join(PLAN))
        .and_then(|m| m.modified())
        // one from a clock since set back counts as new
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < LONGEST) || at.elapsed().is_err())
}

/// The plan at `at`, as [`FLAG`] names it, and the folder it is in.
pub fn plan(at: &Path) -> Result<(Plan, PathBuf)> {
    let text = std::fs::read(at).map_err(Why::io(at.display()))?;
    let plan = serde_json::from_slice(&text).map_err(|e| Why::Unpack(e.to_string()))?;
    let dir = at.parent().unwrap_or(Path::new("")).to_owned();
    Ok((plan, dir))
}

/// The app says it has started, first thing: heard only while an update is
/// being installed.
pub fn started(root: &Path) {
    mark(root, "started");
}

/// The app says it has opened: its window drawn and its engine answering,
/// or quit by the person before that, which is no failure of its.
pub fn opened(root: &Path) {
    mark(root, "opened");
}

fn mark(root: &Path, word: &str) {
    let dir = stage::updates(root);
    let Ok((plan, _)) = plan(&dir.join(PLAN)) else {
        return;
    };
    // the app installed, never a build run from its source or a copy
    // elsewhere that is opened meanwhile
    let real = |p: &Path| p.canonicalize().ok();
    let exe = std::env::current_exe().ok().and_then(|e| real(&e));
    if !exe
        .zip(real(&plan.installed))
        .is_some_and(|(exe, app)| exe.starts_with(app))
    {
        return;
    }
    let text = format!("{word} {}\n", std::process::id());
    let _ = stage::whole(&dir.join(MARK), text.as_bytes());
}

/// What came of the last update, told once. One that went well is written
/// only when the new version has said that it opened, so that version asks
/// again after it.
pub fn outcome(root: &Path) -> Option<Outcome> {
    let at = stage::updates(root).join(OUTCOME);
    let text = std::fs::read(&at).ok()?;
    let _ = std::fs::remove_file(&at);
    serde_json::from_slice(&text).ok()
}

/// How the new version is put in on one system. `dir` is the updates' folder.
pub trait Place {
    /// Puts the new version in the installed one's place. When it says it
    /// could not, the old one is there as it was.
    fn put(&self, plan: &Plan, dir: &Path) -> std::io::Result<()>;
    /// Puts the old one back.
    fn back(&self, plan: &Plan, dir: &Path) -> std::io::Result<()>;
    /// Opens the app at `app`, as a person would, with `files`.
    fn open(&self, app: &Path, files: &[PathBuf]) -> std::io::Result<()>;
    /// The new one has opened: what was kept of the old one may go.
    fn opened(&self, _: &Plan) {}
}

/// How long [`install_with`] waits for each thing.
#[derive(Clone, Copy, Debug)]
pub struct Waits {
    /// For the app that asked to end.
    pub end: Duration,
    /// For the new version to say it has started at all.
    pub start: Duration,
    /// For it to open after that, while it runs.
    pub open: Duration,
}

/// Carries out the plan at `at` and opens the app that is then installed.
pub fn install(at: &Path) -> Result<Outcome> {
    let waits = Waits {
        end: Duration::from_secs(30),
        start: Duration::from_secs(60),
        open: Duration::from_secs(600),
    };
    install_with(at, &waits, &System)
}

/// [`install`], its waits and what reaches outside this module given by the
/// caller, so that it can be tried on folders of nothing.
pub fn install_with(at: &Path, waits: &Waits, place: &dyn Place) -> Result<Outcome> {
    let (plan, dir) = plan(at)?;
    let done = |came: Came, why: String| {
        let o = Outcome {
            from: plan.from.clone(),
            to: plan.to.clone(),
            came,
            why,
        };
        // the plan gone first: while it is there a start is the new
        // version's, and marks itself
        let _ = std::fs::remove_file(at);
        let _ = std::fs::remove_file(dir.join(MARK));
        if let Ok(text) = serde_json::to_vec_pretty(&o) {
            let _ = stage::whole(&dir.join(OUTCOME), &text);
        }
        o
    };
    let open = || {
        place
            .open(&plan.installed, &plan.open)
            .map_err(Why::io(plan.installed.display()))
    };
    if !until(waits.end, || !system::runs(plan.ends)) {
        // still open, on the version it has: nothing to open again
        return Ok(done(Came::NotInstalled, "the app did not quit".into()));
    }
    if let Err(e) = place.put(&plan, &dir) {
        let o = done(Came::NotInstalled, e.to_string());
        open()?;
        return Ok(o);
    }
    let why = match place.open(&plan.installed, &plan.open) {
        Err(e) => Some(format!("it could not be started: {e}")),
        Ok(()) => did_not_open(&dir.join(MARK), waits),
    };
    let Some(why) = why else {
        let o = done(Came::Installed, String::new());
        place.opened(&plan);
        return Ok(o);
    };
    place
        .back(&plan, &dir)
        .map_err(Why::io(plan.installed.display()))?;
    let o = done(Came::PutBack, why);
    open()?;
    Ok(o)
}

/// Waits for the new version to have opened: why it did not, else none. One
/// that runs and has not opened yet is never replaced under itself: watched
/// for as long as `waits.open`, then left as it is.
fn did_not_open(mark: &Path, waits: &Waits) -> Option<String> {
    let read = || -> Option<(bool, u32)> {
        let text = std::fs::read_to_string(mark).ok()?;
        let (word, pid) = text.trim().split_once(' ')?;
        Some((word == "opened", pid.parse().ok()?))
    };
    if !until(waits.start, || read().is_some()) {
        return Some("it did not start".into());
    }
    let mut ended = false;
    until(waits.open, || match read() {
        Some((true, _)) => true,
        Some((false, pid)) if !system::runs(pid) => {
            // it may have opened and ended between the two looks
            ended = !read().is_some_and(|(opened, _)| opened);
            true
        }
        _ => false,
    });
    ended.then(|| "it ended before it opened".into())
}

/// Asks `done` ten times a second until it says so, for `most` at most.
fn until(most: Duration, mut done: impl FnMut() -> bool) -> bool {
    let from = Instant::now();
    loop {
        if done() {
            return true;
        }
        if from.elapsed() >= most {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
