//! Autosave and recovery. No GPUI.
//!
//! While Settings' Autosave is on, each part and drawing with unsaved
//! changes is written as a copy into this session's folder under the
//! recovery location (`<support>/Recovery/<session>`, never beside or over
//! the user's file): a part with `doc.save`'s `copy`, a drawing as its own
//! file. A document's first change is copied soon after it is made
//! ([`AUTOSAVE_FIRST`]), later ones every [`AUTOSAVE_EVERY`]; a part with a
//! sketch open is copied as drawn so far, one with a feature tool or the
//! Mate tool open as soon as the tool closes. A manifest
//! there (`session.json`) says which copy is which document and where its
//! file is. A document saved or closed loses its copy; a clean quit
//! removes the folder.
//!
//! When an engine stops, another starts in its place and the parts it held
//! are opened again, each with the number it had: from its autosave (as the
//! document it copies, `doc.open`'s `recovered`) when it has unsaved
//! changes, else from its file; what had neither is said to be lost. Every
//! other part's engine runs on.
//! Drawings are the app's and stay; their models follow the parts' new
//! ids. What the engine was working on when it stopped (an open, a save, a
//! build) is named where that is said. One that keeps stopping
//! ([`RESTARTS`] in [`RESTART_WINDOW`]) is not started again by itself:
//! a toast says so with Restart (`engine.restart`), and while it is down
//! nothing is autosaved and what was is kept past Quit, for the next
//! launch to offer.
//!
//! When the app itself stopped, its session folder is still there at the
//! next launch: the app offers to open those autosaves (Recover), throw
//! them away (Discard) or ask again next time (Not Now). A running
//! app holds its folder's lock ([`LOCK`]), so a folder whose lock is
//! free is a session that stopped, whatever process has its pid now (a
//! reboot gives pids out again). A copy Recover could not open stays in
//! its folder, offered again, and a toast says where.
//!
//! The hold's Stop restarts the engine: where that loses work it asks
//! first, saying what is lost ([`StopQuestion`]); an autosave that fails
//! says so once, in a toast naming the folder.

use crate::app_state::{AppState, KernelReply, Mode, block, human_text};
use crate::busy::Task;
use crate::drawing_files::DrawingFile;
use crate::files::{FileReply, KIND_DRAWING, Target, file_name, section};
use cad_core::ids::DocId;
use cad_protocol::methods::doc::{Recovered, SaveParams};
use cad_words::ui::recovery as words;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often unsaved work is copied away.
pub const AUTOSAVE_EVERY: Duration = Duration::from_secs(120);

/// How soon a document's first change is copied away, a new part's or one
/// saved and changed again: a crash a minute after the first extrude lost
/// it while the first copy waited the whole interval.
pub const AUTOSAVE_FIRST: Duration = Duration::from_secs(15);

/// How often what is due is looked at: each document's state is compared
/// with its copy's, not on every frame.
const AUTOSAVE_LOOK: Duration = Duration::from_millis(500);

/// How long nobody has clicked or run a command before a copy due is
/// made: a save holds the engine's one queue (0.3 to 0.5 s on a big part),
/// and a click then would wait behind it. Overdue by
/// another [`AUTOSAVE_EVERY`], it is made at the first moment the queue is
/// empty, whoever is busy.
pub const AUTOSAVE_IDLE: Duration = Duration::from_secs(2);

/// The manifest in a session's folder.
pub const MANIFEST: &str = "session.json";

/// The file a running app holds locked in its session's folder for
/// as long as it runs: a crash or a reboot frees it, so a
/// folder whose lock nobody holds is a session that stopped, even where
/// its pid is some other process's now.
pub const LOCK: &str = "session.lock";

/// Restarts of an engine that keeps stopping, at most, in [`RESTART_WINDOW`]:
/// each engine's are its own.
pub const RESTARTS: usize = 3;
pub const RESTART_WINDOW: Duration = Duration::from_secs(300);

/// How long a kernel that stopped has for the jobs it had to answer
/// (each fails at once without it) before another starts: the one it was
/// working on is named, and the rest were never sent.
const LAST_ANSWERS: Duration = Duration::from_secs(2);

/// What the engine was working on when it stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LastJob {
    /// A save of this document (or "The copy").
    Saving(String),
    /// Anything else the app waited on, by its task's name ("Opening
    /// Bracket.vola", "Building Mirror").
    Task(String),
}

impl LastJob {
    /// What the engine was doing, as a toast's title says it.
    pub(crate) fn title(&self) -> cad_words::Text {
        match self {
            LastJob::Saving(what) => words::what_was_not_saved_the_engine(what),
            LastJob::Task(task) => words::task_stopped_the_engine(task),
        }
    }
}

/// Ids from here up are parts opening again after the kernel stopped
/// (`reopen_documents`), or tabs of files still being read
/// (`files::open_tab`): ids no kernel gives.
const REOPENING: u32 = u32::MAX - u16::MAX as u32;

/// Whether `doc` is a part still opening again after the kernel stopped,
/// or the tab of a file still being read: the kernel does not know it
/// yet, so a question about it waits for nothing but an error.
pub(crate) fn reopening(doc: DocId) -> bool {
    doc.0 >= REOPENING
}

/// The lane the file of a tab with a temporary id is read in: one of its own, dropped once idle, so files read side
/// by side and none waits behind another's meshing; never an engine's
/// number nor the page's (`app_state::PAGE_LANE`, the highest).
pub(crate) fn reading_lane(doc: DocId) -> u32 {
    debug_assert!(reopening(doc));
    doc.0 - 1
}

/// What a session's folder holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub pid: u32,
    #[serde(default)]
    pub documents: Vec<Autosave>,
}

/// One document's autosave.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Autosave {
    /// `part` or `drawing`.
    pub kind: String,
    pub label: String,
    /// The user's file, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// An assembly's: where its virtual parts lay (`Assembly::inside`), those
    /// open in tabs copied by themselves naming their files there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<PathBuf>,
    /// The copy's name in the session's folder.
    pub autosave: String,
    /// When it was written, seconds since 1970.
    pub at: u64,
}

/// The app's autosaves and what recovery has found.
#[derive(Debug, Default)]
pub struct Recovery {
    /// Where sessions' folders go; `None`: autosave is off for this run
    /// (the harness and tests, unless a script names one).
    pub root: Option<PathBuf>,
    /// This session's folder, once something was written there.
    pub session: Option<PathBuf>,
    /// When what is due was last looked at ([`AUTOSAVE_LOOK`]).
    looked: Option<Instant>,
    /// Each document with changes its copy lacks, and when that was first
    /// seen.
    changed: Vec<(Target, Instant)>,
    /// When each document's copy was last asked for, while it has unsaved
    /// changes.
    copied: Vec<(Target, Instant)>,
    /// When the user last clicked or ran a command (`note_input`).
    input: Option<Instant>,
    /// What is autosaved now: the document, its entry, and what it was
    /// when written (to skip copies of what did not change).
    pub saved: Vec<(Target, Autosave, String)>,
    next: u32,
    /// Sessions that stopped without quitting, found at launch.
    pub offer: Vec<(PathBuf, Manifest)>,
    /// When an engine was started again, and which: the first where they
    /// all were.
    restarts: Vec<(Instant, u32)>,
    /// Since when the kernel has been found stopped, its last jobs
    /// answering ([`LAST_ANSWERS`]).
    lost_since: Option<Instant>,
    /// What it was working on then.
    last_job: Option<LastJob>,
    /// The toasts that said it was started again: one saying it keeps
    /// stopping takes their place.
    restart_toasts: Vec<u64>,
    /// This session's folder's [`LOCK`], held while the app runs (kept
    /// past `clean_exit`, which keeps the folder while the engine is down:
    /// the process's end frees it).
    lock: Option<std::fs::File>,
    /// Sessions being recovered at launch, each with what is left of its
    /// manifest: a copy goes from it once open, so what stays is what did
    /// not open.
    recovering: Vec<(PathBuf, Manifest)>,
    /// How many copies Recover opened this time.
    opened: usize,
    /// A failed autosave was said (a toast once, until one succeeds).
    failure_said: bool,
    /// Said in the next toast of the engine's restart: where the copies
    /// Recover did not open are kept.
    kept_note: Option<cad_words::Text>,
    /// How many ids [`REOPENING`] on have been given.
    next_reopening: u32,
    /// The app stopped the running engine itself (Stop,
    /// `debug.kill_kernel`): its end is not an error in the log.
    pub(crate) stopped_here: bool,
}

/// What a part loses when the engine is stopped and started again: its
/// changes since its autosave, or since it was saved, or all of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Since {
    /// Its autosave (seconds since 1970) is behind it.
    Autosave(u64),
    /// No autosave: it opens again from its file, saved then if known.
    Saved(Option<u64>),
    /// No autosave nor file: made again from the STEP file it came from.
    Imported,
    /// Never saved or autosaved: it starts again empty.
    Never,
}

/// The hold's Stop, asked first where restarting the engine loses work: which parts lose what. Stop ends the task with the
/// engine, every part opening again as last saved or autosaved; Keep
/// Waiting lets it run on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopQuestion {
    /// The task Stop ends ("Building Mirror").
    pub task: String,
    pub lost: Vec<(String, Since)>,
}

impl StopQuestion {
    pub const TITLE: cad_words::Msg = words::STOP_RESTARTS_THE_ENGINE;

    /// What is lost, in a sentence; `when` says a time ("at 12:04",
    /// "yesterday").
    pub fn sentence(&self, when: impl Fn(u64) -> String) -> String {
        match self.lost.as_slice() {
            [] => words::THE_PART_OPENS_AGAIN_AS_IT.text().into(),
            [(label, since)] => match since {
                Since::Autosave(at) => {
                    words::changes_to_label_since_its_autosave(&when(*at), &label).to_string()
                }
                Since::Saved(Some(at)) => {
                    words::changes_to_label_since_it_was(&when(*at), &label).to_string()
                }
                Since::Saved(None) => words::changes_to_label_since_it_was_2(&label).to_string(),
                Since::Imported => words::changes_to_label_since_it_was_3(&label).to_string(),
                Since::Never => words::label_has_never_been_saved_or(&label).to_string(),
            },
            many => {
                let names: Vec<&str> = many.iter().map(|(l, _)| l.as_str()).collect();
                words::changes_since_the_last_save_or(&listed(&names)).to_string()
            }
        }
    }
}

/// "A", "A and B", "A, B and C".
fn listed(names: &[&str]) -> String {
    cad_words::and_list(names)
}

/// A time as the stop question says it: "at 12:04" today, else
/// "yesterday" or "on 12 Oct".
pub fn said_when(at: u64, now: u64) -> String {
    let w = crate::pdm_time::when(at as i64 * 1000, now as i64 * 1000);
    if w.contains(':') {
        words::at_w(&w).to_string()
    } else if w == cad_words::ui::pdm_time::YESTERDAY.text() {
        words::YESTERDAY.text().into()
    } else {
        words::on_w(&w).to_string()
    }
}

/// A message as a sentence: its full stop added where it has none.
/// Sentences said one after another, each but the last ending in its full
/// stop, as a toast's detail reads: the stop and the space between are the
/// catalogue's (`app::sentence`, `app::sentences`).
fn one_after_another(parts: Vec<cad_words::Text>) -> Option<cad_words::Text> {
    let mut back = parts.into_iter().rev();
    let last = back.next()?;
    Some(back.fold(last, |after, before| {
        cad_words::app::sentences(cad_words::app::sentence(before), after)
    }))
}

fn sentence(message: &str) -> String {
    let m = message.trim();
    if m.ends_with(['.', '!', '?']) {
        m.to_owned()
    } else {
        format!("{m}.")
    }
}

impl Recovery {
    /// The user clicked or ran a command: a copy due waits for a quiet
    /// moment.
    pub(crate) fn note_input(&mut self, now: Instant) {
        self.input = Some(now);
    }

    /// Whether a copy due at `due` may be made now: the engine's queue
    /// empty and nobody acting for [`AUTOSAVE_IDLE`], or overdue by another
    /// [`AUTOSAVE_EVERY`] with the queue empty.
    fn quiet(&self, now: Instant, due: Instant, queue_empty: bool) -> bool {
        let overdue = now.saturating_duration_since(due) >= AUTOSAVE_EVERY;
        let idle = self
            .input
            .is_none_or(|t| now.saturating_duration_since(t) >= AUTOSAVE_IDLE);
        queue_empty && (idle || overdue)
    }

    /// Notes, as of `now`, the documents with unsaved changes and those
    /// of them whose copy lacks some (`stale`). One saved or closed is
    /// forgotten: its next change is a first change again.
    pub(crate) fn note(&mut self, now: Instant, unsaved: &[Target], stale: &[Target]) {
        self.copied.retain(|(t, _)| unsaved.contains(t));
        self.changed.retain(|(t, _)| stale.contains(t));
        for t in stale {
            if !self.changed.iter().any(|(c, _)| c == t) {
                self.changed.push((*t, now));
            }
        }
    }

    /// When a document whose copy lacks changes made since `since` is due
    /// to be copied: [`AUTOSAVE_FIRST`] after them when it has no copy
    /// yet, else [`AUTOSAVE_EVERY`] after its last, never sooner than
    /// [`AUTOSAVE_FIRST`] after the change.
    fn due_at(&self, target: Target, since: Instant) -> Instant {
        let first = since + AUTOSAVE_FIRST;
        match self.copied.iter().find(|(t, _)| *t == target) {
            Some((_, at)) => (*at + AUTOSAVE_EVERY).max(first),
            None => first,
        }
    }

    /// The documents due to be copied at `now`, but those that `wait` (a
    /// tool open: copied the moment it closes), and when the first of
    /// them fell due.
    pub(crate) fn due(
        &self,
        now: Instant,
        wait: impl Fn(Target) -> bool,
    ) -> (Vec<Target>, Option<Instant>) {
        let mut out = Vec::new();
        let mut first: Option<Instant> = None;
        for (t, since) in &self.changed {
            let at = self.due_at(*t, *since);
            if at <= now && !wait(*t) {
                out.push(*t);
                first = Some(first.map_or(at, |f| f.min(at)));
            }
        }
        (out, first)
    }

    /// A copy of `target` was asked for at `now`: its next is an interval
    /// away.
    pub(crate) fn asked(&mut self, target: Target, now: Instant) {
        self.changed.retain(|(t, _)| *t != target);
        match self.copied.iter_mut().find(|(t, _)| *t == target) {
            Some(slot) => slot.1 = now,
            None => self.copied.push((target, now)),
        }
    }

    /// How often the kernel was started again lately (tests).
    #[cfg(test)]
    pub(crate) fn restarts(&self) -> usize {
        self.restarts.len()
    }
}

/// Seconds since 1970.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// How long ago, as a person says it.
pub fn ago(at: u64, now: u64) -> String {
    let s = now.saturating_sub(at);
    match s {
        0..60 => words::JUST_NOW.text().into(),
        60..3600 => words::s_min_ago(&(s / 60)).to_string(),
        3600..86_400 => words::s_h_ago(&(s / 3600)).to_string(),
        _ => words::value_days_ago(&(s / 86_400)).to_string(),
    }
}

/// A name safe as a file name.
fn safe(label: &str) -> String {
    let s: String = label
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.trim().is_empty() {
        words::UNTITLED.text().into()
    } else {
        s
    }
}

/// Whether a process with that id is running (a session folder of
/// another copy of the app still open is not a crashed one).
fn alive(pid: u32) -> bool {
    pid == std::process::id() || crate::process::alive(pid)
}

/// What the running app `pid` had unsaved at its last autosave: its
/// documents' names from its session's manifest under `root` (Quit Other
/// Cads says them before asking it to quit).
pub fn autosaved_by(root: &Path, pid: u32) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.split('-').next() == Some(&pid.to_string()))
        })
        .filter_map(|p| {
            let text = std::fs::read_to_string(p.join(MANIFEST)).ok()?;
            serde_json::from_str::<Manifest>(&text).ok()
        })
        .filter(|m| m.pid == pid)
        .flat_map(|m| m.documents.into_iter().map(|d| d.label))
        .collect()
}

/// Copies the folder `from` with all in it to `to` (a script's fixture).
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Whether the app that wrote the session folder `dir` has stopped:
/// its [`LOCK`] free (a pid is given out again after a
/// reboot, so a crash's autosaves were taken for a running app's and
/// never offered), else, for a folder from before locks, its `pid` not
/// running.
fn session_stopped(dir: &Path, pid: u32) -> bool {
    match std::fs::File::open(dir.join(LOCK)) {
        // taken here, it is let go as `f` drops
        Ok(f) => f.try_lock().is_ok(),
        Err(_) => !alive(pid),
    }
}

/// The sessions under `root` that stopped without quitting.
pub fn crashed_sessions(root: &Path, mine: Option<&Path>) -> Vec<(PathBuf, Manifest)> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<(PathBuf, Manifest)> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir() && Some(p.as_path()) != mine)
        .filter_map(|p| {
            let text = std::fs::read_to_string(p.join(MANIFEST)).ok()?;
            let m: Manifest = serde_json::from_str(&text).ok()?;
            (!m.documents.is_empty() && session_stopped(&p, m.pid)).then_some((p, m))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The folders of virtual parts that sessions under `root` name, each still to
/// be recovered.
pub(crate) fn virtual_folders_kept(root: &Path) -> BTreeSet<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return BTreeSet::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|e| std::fs::read_to_string(e.path().join(MANIFEST)).ok())
        .filter_map(|text| serde_json::from_str::<Manifest>(&text).ok())
        .flat_map(|m| m.documents)
        .filter_map(|a| a.inside)
        .collect()
}

impl AppState {
    /// What a part or drawing is now, to tell whether its autosave is
    /// still what it is.
    fn marker(&self, target: Target) -> Option<String> {
        match target {
            Target::Part(id) => {
                let d = self.documents.iter().find(|d| d.id == id)?;
                // a sketch open is copied as drawn so far
                Some(format!(
                    "{:?}{:?}{:?}{:?}{}:{}:{}",
                    d.state.undo,
                    d.state.redo,
                    d.hidden,
                    d.shown,
                    d.planes,
                    d.sketch_edits,
                    self.files.virtuals.marked(id)
                ))
            }
            Target::Drawing(id) => {
                let e = self.drawings.iter().find(|d| d.id == id)?;
                Some(format!("{}:{}", e.version, e.undo.len()))
            }
        }
    }

    /// This session's folder, made when first needed, its [`LOCK`] held
    /// from then on; or where it was to go and why it could not.
    fn session_dir(&mut self) -> Result<PathBuf, (PathBuf, String)> {
        if let Some(s) = &self.files.recovery.session {
            return Ok(s.clone());
        }
        let Some(root) = self.files.recovery.root.clone() else {
            return Err((PathBuf::new(), words::AUTOSAVE_HAS_NO_FOLDER.text().into()));
        };
        let dir = root.join(format!("{}-{}", std::process::id(), unix_now()));
        std::fs::create_dir_all(&dir).map_err(|e| (dir.clone(), e.to_string()))?;
        // the lock first: a launch meanwhile finds no manifest yet, and
        // passes the folder by
        match std::fs::File::create(dir.join(LOCK)) {
            Ok(f) => match f.try_lock() {
                Ok(()) => self.files.recovery.lock = Some(f),
                Err(e) => log::warn!("autosave: {} not locked: {e}", dir.display()),
            },
            Err(e) => log::warn!("autosave: no lock in {}: {e}", dir.display()),
        }
        self.files.recovery.session = Some(dir.clone());
        Ok(dir)
    }

    /// An autosave failed (`message` why, the system's words `raw` for
    /// Details): said once, in a toast naming the folder it was writing
    /// to, until one succeeds again; the status bar's line was replaced
    /// by the next message, unseen.
    pub(crate) fn autosave_failed(
        &mut self,
        dir: Option<PathBuf>,
        message: cad_words::Text,
        raw: Option<String>,
    ) {
        log::warn!(
            "autosave failed: {message}{}",
            raw.as_deref()
                .map(|r| format!(" ({r})"))
                .unwrap_or_default()
        );
        if self.files.recovery.failure_said {
            return;
        }
        self.files.recovery.failure_said = true;
        let dir = dir
            .filter(|d| !d.as_os_str().is_empty())
            .or_else(|| self.files.recovery.session.clone())
            .or_else(|| self.files.recovery.root.clone());
        let place = dir
            .as_ref()
            .map(|d| words::it_was_writing_to_d(&d.display()).to_string())
            .unwrap_or_default();
        self.toast(
            false,
            words::AUTOSAVE_FAILED,
            Some(words::message_place_volastra_tries_again_in(
                &(AUTOSAVE_EVERY.as_secs() / 60),
                &sentence(&message.render()),
                &place,
            )),
            dir,
        );
        if let Some(raw) = raw {
            self.toast_raw(raw);
        }
    }

    fn write_manifest(&mut self) {
        let Some(dir) = self.files.recovery.session.clone() else {
            return;
        };
        let m = Manifest {
            pid: std::process::id(),
            documents: self
                .files
                .recovery
                .saved
                .iter()
                .map(|(_, a, _)| a.clone())
                .collect(),
        };
        if let Ok(text) = serde_json::to_string_pretty(&m) {
            let _ = std::fs::write(dir.join(MANIFEST), text);
        }
    }

    /// Autosaves of documents saved or closed since go; the documents
    /// whose copy is due are copied away (`Recovery::due`). Called on
    /// every tick.
    pub(crate) fn autosave_tick(&mut self, now: Instant) -> bool {
        // what no longer needs its copy: saved, or closed
        if !self.files.recovery.saved.is_empty() {
            let unsaved = self.targets_to_copy();
            let before = self.files.recovery.saved.len();
            let dir = self.files.recovery.session.clone();
            self.files.recovery.saved.retain(|(t, a, _)| {
                // one opening again after the kernel stopped is opened from
                // its copy: it reads saved until then, its sketch gone with
                // the editor
                let keep = unsaved.contains(t) || matches!(t, Target::Part(id) if reopening(*id));
                if !keep && let Some(dir) = &dir {
                    let _ = std::fs::remove_file(dir.join(&a.autosave));
                }
                keep
            });
            if self.files.recovery.saved.len() != before {
                self.write_manifest();
            }
        }
        // a copy is the engine's to write: none while it is not running, the last ones kept
        if !self.settings.autosave
            || self.files.recovery.root.is_none()
            || !self.kernel_status.running()
        {
            return false;
        }
        if self
            .files
            .recovery
            .looked
            .is_some_and(|t| now.saturating_duration_since(t) < AUTOSAVE_LOOK)
        {
            return false;
        }
        self.files.recovery.looked = Some(now);
        // a sheet template's own tab is no engine document: its file is
        // JSON the app writes whole on Save, no copy
        let unsaved: Vec<Target> = self
            .targets_to_copy()
            .into_iter()
            .filter(|t| match t {
                Target::Drawing(id) => !self
                    .drawings
                    .iter()
                    .any(|d| d.id == *id && d.template.is_some()),
                Target::Part(_) => true,
            })
            .collect();
        let stale: Vec<Target> = unsaved
            .iter()
            .copied()
            .filter(|t| !self.copy_current(*t))
            .collect();
        self.files.recovery.note(now, &unsaved, &stale);
        // a copy waits for its own engine alone: one part's long rebuild
        // held every other document's copy
        let (due, first) = self.files.recovery.due(now, |t| {
            self.copy_waits(t) || self.worker.busy(Self::copy_lane(t)).pending()
        });
        // due: made at a quiet moment, so no click waits behind it
        let Some(first) = first else { return false };
        if !self.files.recovery.quiet(now, first, true) {
            return false;
        }
        self.autosave(due, now);
        false
    }

    /// The lane a document's copy is asked in: a part's engine's; a
    /// drawing's, which borrows an engine for it, the pages' lane.
    fn copy_lane(target: Target) -> u32 {
        match target {
            Target::Part(id) => crate::engines::engine_of(id),
            Target::Drawing(_) => crate::app_state::PAGE_LANE,
        }
    }

    /// What each part loses if the engine of the part held is stopped and
    /// started again now (the hold's Stop), as
    /// `reopen_documents` opens what it holds again: changes its autosave
    /// lacks, else those since it was saved, else all of it. A part whose
    /// copy is current, or with nothing unsaved, loses nothing but the task
    /// Stop ends; one in another engine loses nothing.
    pub(crate) fn stop_cost(&self) -> Vec<(String, Since)> {
        let dir = self.files.recovery.session.as_ref();
        let stops = self.hold_lane();
        self.documents
            .iter()
            .filter(|d| crate::engines::engine_of(d.id) == stops)
            .filter(|d| self.has_unsaved_work(d))
            .filter_map(|d| {
                let target = Target::Part(d.id);
                let copy = self.files.recovery.saved.iter().find(|(t, a, _)| {
                    *t == target && dir.is_some_and(|d| d.join(&a.autosave).is_file())
                });
                let since = match (copy, &d.state.path) {
                    (Some(_), _) if self.copy_current(target) => return None,
                    (Some((_, a, _)), _) => Since::Autosave(a.at),
                    (None, Some(path)) => Since::Saved(
                        std::fs::metadata(path)
                            .and_then(|m| m.modified())
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|t| t.as_secs()),
                    ),
                    // a STEP file's part is made from it again
                    (None, None) if d.imported_from.as_deref().is_some_and(Path::is_file) => {
                        Since::Imported
                    }
                    (None, None) => Since::Never,
                };
                Some((d.state.label.clone(), since))
            })
            .collect()
    }

    /// The stop question's sentence, its times as the clock says them.
    pub fn stop_sentence(&self, q: &StopQuestion) -> String {
        let now = unix_now();
        q.sentence(|at| said_when(at, now))
    }

    /// Whether `target`'s copy is what it is now.
    fn copy_current(&self, target: Target) -> bool {
        let Some(marker) = self.marker(target) else {
            return true;
        };
        self.files
            .recovery
            .saved
            .iter()
            .any(|(t, _, m)| *t == target && *m == marker)
    }

    /// Whether `target`'s copy waits: a part with a feature tool or the
    /// Mate tool open, whose half-built feature or mate the copy would
    /// hold as made. A sketch open is copied as drawn.
    fn copy_waits(&self, target: Target) -> bool {
        match target {
            Target::Part(id) => self
                .documents
                .iter()
                .find(|d| d.id == id)
                .is_some_and(AppState::tool_open),
            Target::Drawing(_) => false,
        }
    }

    /// Copies every document with unsaved changes into this session's
    /// folder now (`debug.autosave`): one whose copy is current is
    /// skipped, one with a tool open waits for it to close.
    pub(crate) fn autosave_now(&mut self) {
        let targets = self.targets_to_copy();
        self.autosave(targets, Instant::now());
    }

    /// Copies `targets` into this session's folder (one whose copy is
    /// current is skipped, one with a tool open waits).
    fn autosave(&mut self, targets: Vec<Target>, now: Instant) {
        if targets.is_empty() {
            return;
        }
        let dir = match self.session_dir() {
            Ok(dir) => dir,
            Err((dir, why)) => {
                // tried again an interval on, not at every look
                for t in &targets {
                    self.files.recovery.asked(*t, now);
                }
                self.autosave_failed(
                    Some(dir),
                    words::THE_FOLDER_FOR_AUTOSAVES_COULD_NOT.into(),
                    Some(why),
                );
                return;
            }
        };
        let lane = self.worker.lane;
        for target in targets {
            let Some(marker) = self.marker(target) else {
                continue;
            };
            // in its own lane, behind nothing of another document's
            self.worker.lane = Self::copy_lane(target);
            let current = self
                .files
                .recovery
                .saved
                .iter()
                .find(|(t, _, _)| *t == target);
            if current.is_some_and(|(_, _, m)| *m == marker) {
                continue;
            }
            let name = match current {
                Some((_, a, _)) => a.autosave.clone(),
                None => {
                    self.files.recovery.next += 1;
                    // a file of the engine's, which writes no other, with
                    // its kind's extension
                    crate::files::document_name(
                        &format!(
                            "{}-{}",
                            safe(&self.target_name(target)),
                            self.files.recovery.next
                        ),
                        self.target_kind(target),
                    )
                }
            };
            let path = dir.join(&name);
            let entry = |kind: &str, label: String, file: Option<PathBuf>| Autosave {
                kind: kind.into(),
                label,
                file: file.map(|f| f.display().to_string()),
                inside: match target {
                    Target::Part(id) => self
                        .doc(id)
                        .and_then(|d| d.state.assembly.as_ref()?.inside.clone()),
                    Target::Drawing(_) => None,
                },
                autosave: name.clone(),
                at: unix_now(),
            };
            match target {
                Target::Part(id) => {
                    let Some(d) = self.documents.iter().find(|d| d.id == id) else {
                        continue;
                    };
                    // a tool open: the copy waits for it to close; a
                    // sketch open is copied as drawn so far (the engine
                    // writes the document mid-edit)
                    if AppState::tool_open(d) {
                        continue;
                    }
                    let params = SaveParams {
                        doc: id,
                        path: Some(path),
                        copy: true,
                        keep_name: false,
                        uid: None,
                        data: self.part_sections(d),
                    };
                    // an assembly says so, for the recovery offer's icon
                    let kind = crate::files::kind_of(&d.state);
                    let a = entry(kind, d.state.label.clone(), d.state.path.clone());
                    self.files.recovery.asked(target, now);
                    // nobody waits on an autosave
                    self.worker.submit_as(Task::Background, move |k| {
                        KernelReply::Files(match block(k.doc_save_with(params)) {
                            Ok(_) => FileReply::Autosaved {
                                target,
                                entry: a,
                                marker,
                            },
                            Err(e) => FileReply::AutosaveFailed {
                                message: human_text(&e),
                                raw: e.detail(),
                            },
                        })
                    });
                }
                Target::Drawing(id) => {
                    let Some(e) = self.drawings.iter().find(|d| d.id == id) else {
                        continue;
                    };
                    let mut data = BTreeMap::new();
                    data.insert(
                        section::FILE.to_owned(),
                        json!(crate::files::FileSection {
                            kind: KIND_DRAWING.into(),
                            version: crate::files::FILE_VERSION,
                        }),
                    );
                    data.insert(
                        section::DRAWING.to_owned(),
                        json!(DrawingFile {
                            drawing: e.drawing.clone(),
                        }),
                    );
                    let a = entry(KIND_DRAWING, e.label().to_owned(), e.path.clone());
                    let label = e.label().to_owned();
                    // the drawing's own uid, as its saves write it
                    let uid = e.uid.clone();
                    self.files.recovery.asked(target, now);
                    let scratch = self.worker.scratch();
                    self.worker.submit_as(Task::Background, move |k| {
                        // an engine borrowed, none started for it
                        let k = scratch.as_ref().unwrap_or(k);
                        let saved = block(async {
                            let info = k.doc_new(&label, false).await?;
                            let r = k
                                .doc_save_with(SaveParams {
                                    doc: info.id,
                                    path: Some(path),
                                    uid: Some(uid),
                                    data,
                                    ..Default::default()
                                })
                                .await;
                            let _ = k.doc_close(info.id).await;
                            r
                        });
                        KernelReply::Files(match saved {
                            Ok(_) => FileReply::Autosaved {
                                target,
                                entry: a,
                                marker,
                            },
                            Err(e) => FileReply::AutosaveFailed {
                                message: human_text(&e),
                                raw: e.detail(),
                            },
                        })
                    });
                }
            }
        }
        self.worker.lane = lane;
    }

    /// An autosave written.
    pub(crate) fn autosaved(&mut self, target: Target, entry: Autosave, marker: String) {
        // working again: a failure later is said again
        self.files.recovery.failure_said = false;
        // closed or saved meanwhile: it goes
        if !self.targets_to_copy().contains(&target) {
            if let Some(dir) = &self.files.recovery.session {
                let _ = std::fs::remove_file(dir.join(&entry.autosave));
            }
            return;
        }
        let saved = &mut self.files.recovery.saved;
        match saved.iter_mut().find(|(t, _, _)| *t == target) {
            Some(slot) => *slot = (target, entry, marker),
            None => saved.push((target, entry, marker)),
        }
        self.write_manifest();
    }

    /// The app quits with nothing left to recover: this session's folder
    /// goes. With the engine down nothing could be saved, so what was
    /// autosaved stays, for the next launch to offer.
    pub fn clean_exit(&mut self) {
        // macOS may end the app now
        crate::files::quitting();
        // quit before the engine answered: the version opened all the same
        self.update_opened();
        self.extensions.stop_all();
        // the outputs helper stops with the app unless Settings says to go
        // on with the app closed: only now it really closes
        self.pdm_queue_exiting();
        // the engines are killed as the app goes: what virtual parts' files are
        // left is in their assemblies'
        if self.kernel_status.running() {
            for own in self
                .documents
                .iter()
                .filter_map(|d| d.state.assembly.as_ref()?.inside.as_ref())
                .filter(|p| p.extension() == Some(cad_core::assembly::INSIDE_FOLDER.as_ref()))
            {
                let _ = std::fs::remove_dir_all(own);
            }
        }
        if let Some(dir) = self.files.recovery.session.take() {
            if self.kernel_status.running() || self.files.recovery.saved.is_empty() {
                let _ = std::fs::remove_dir_all(dir);
            } else {
                log::warn!(
                    "the engine is not running: its autosaves are kept in {}",
                    dir.display()
                );
            }
        }
    }

    /// Where recovery lives (Settings' support folder, or a script's),
    /// and the sessions there that stopped without quitting, offered.
    pub(crate) fn recovery_root(&mut self, root: PathBuf) {
        self.files.recovery.offer = crashed_sessions(&root, self.files.recovery.session.as_deref());
        self.files.recovery.root = Some(root);
    }

    // ------------------------------------------------------- the kernel

    /// An engine stopped: once the jobs it had have answered, another
    /// starts in its place and its parts open again, each from its autosave
    /// when it has unsaved changes, else from its file; the others' run on.
    /// Engines that keep stopping are
    /// left down, said with Restart. Returns whether anything changed.
    pub(crate) fn kernel_lost(&mut self, now: Instant) -> bool {
        use crate::app_state::KernelStatus;
        let lost = self
            .worker
            .pool
            .as_ref()
            .map(crate::engines::Pool::lost)
            .unwrap_or_default();
        // two stopped together, and the first's end started both again
        if lost.is_empty() && self.worker.pool.is_some() {
            self.files.recovery.lost_since = None;
            self.kernel_status = KernelStatus::Ready;
            return true;
        }
        // only what stopped starts again, while there is anything to open
        let apart = !self.documents.is_empty() && self.worker.pool.is_some();
        // its jobs fail at once without it; the one it was working on
        // names what stopped it (`take_last_job`)
        let since = *self.files.recovery.lost_since.get_or_insert(now);
        let waits = if apart {
            self.worker.busy_lanes().iter().any(|n| lost.contains(n))
        } else {
            self.worker.in_flight > 0
        };
        if waits && now.saturating_duration_since(since) < LAST_ANSWERS {
            return false;
        }
        self.files.recovery.lost_since = None;
        if !apart {
            // what Recover had not opened yet stays in its folder
            self.recovery_interrupted();
        }
        let last = self.files.recovery.last_job.take();
        let why = match &self.kernel_status {
            KernelStatus::Lost(why) => why.clone(),
            _ => String::new(),
        };
        let raw = self.last_words(&why, &lost);
        // in the log with its last words, an error unless it was stopped
        // here
        let level = if std::mem::take(&mut self.files.recovery.stopped_here) {
            log::Level::Info
        } else {
            log::Level::Error
        };
        log::log!(
            level,
            "the engine stopped{}",
            raw.as_deref()
                .map(|w| format!(":\n{w}"))
                .unwrap_or_default()
        );
        let r = &mut self.files.recovery;
        r.restarts
            .retain(|(t, _)| now.saturating_duration_since(*t) < RESTART_WINDOW);
        let stopped: Vec<u32> = if apart {
            lost.iter().copied().collect()
        } else {
            vec![0]
        };
        if stopped
            .iter()
            .any(|n| r.restarts.iter().filter(|(_, m)| m == n).count() >= RESTARTS)
        {
            log::error!(
                "the kernel stopped ({why}) for the {}th time in {} s; not started again",
                RESTARTS + 1,
                RESTART_WINDOW.as_secs()
            );
            self.keeps_stopping(last.as_ref(), raw);
            return true;
        }
        r.restarts.extend(stopped.iter().map(|n| (now, *n)));
        log::warn!("starting the engine again");
        if apart {
            let (title, started) = self.restart_title(last);
            self.restart_apart(&lost, title, started, raw);
            return true;
        }
        if let Err(e) = self.start_engine(self.engine_starter()) {
            // a sentence; why it stopped and what starting it again said
            // behind Details
            let start = format!("{e:#}");
            let raw = match raw {
                Some(words) => format!("{words}\n\n{start}"),
                None => start,
            };
            self.toast_failure(
                words::engine_name_stopped_and_could_not(self.engine_name()),
                None,
                Some(raw),
            );
            return true;
        }
        let (title, started) = self.restart_title(last);
        self.reopen_documents(title, true, started, raw, None);
        true
    }

    /// What a toast of the engine's restart says: what it was working on
    /// when it stopped, then that it was started again in its detail.
    fn restart_title(&self, last: Option<LastJob>) -> (cad_words::Text, Option<cad_words::Text>) {
        let engine = self.engine_name();
        let title = match &last {
            Some(job) => job.title(),
            None => words::engine_stopped_and_was_started_again(engine),
        };
        (title, last.map(|_| words::engine_was_started_again(engine)))
    }

    /// The engines `lost` start again, each under its own number and in the
    /// place of the one that stopped, their documents opened again in them;
    /// the rest run on.
    fn restart_apart(
        &mut self,
        lost: &BTreeSet<u32>,
        title: cad_words::Text,
        started: Option<cad_words::Text>,
        raw: Option<String>,
    ) {
        use crate::engines::engine_of;
        // the first's process and its last words are the app's own
        if lost.contains(&0) {
            if let Some(mut old) = self._kernel_process.take() {
                let _ = old.kill();
                let _ = old.wait();
            }
            self.engine_output = None;
        }
        // a drawing's own document there is made anew as it is next asked
        self.drawing_docs.retain(|_, own| {
            !matches!(own, crate::drawing_state::OwnDoc::Open(id) if lost.contains(&engine_of(*id)))
        });
        // one that held nothing else goes, but the first, which what names
        // no document is asked of
        if let Some(pool) = self.worker.pool.clone() {
            for n in lost {
                if self.documents.iter().any(|d| engine_of(d.id) == *n) {
                    continue;
                }
                if *n != 0 {
                    pool.forget(*n);
                    continue;
                }
                let (pool, was) = (pool.clone(), self.worker.lane);
                self.worker.lane = 0;
                self.worker.submit_as(Task::Background, move |_| {
                    KernelReply::Files(match pool.restarted(0, pool.highest(0)) {
                        Ok(_) => return KernelReply::Closed,
                        Err(failure) => FileReply::NotRestarted { failure },
                    })
                });
                self.worker.lane = was;
            }
        }
        self.kernel_status = crate::app_state::KernelStatus::Ready;
        self.reopen_documents(title, true, started, raw, Some(lost));
        self.flush_drawings();
    }

    /// What the engines `lost` said as they stopped, for a toast's Details:
    /// why the connection ended and their last lines.
    fn last_words(&self, why: &str, lost: &BTreeSet<u32>) -> Option<String> {
        let mut words = Vec::new();
        if !why.is_empty() {
            words.push(words::kernel_process_is_gone_why(&why).to_string());
        }
        if lost.is_empty() || lost.contains(&0) {
            words.extend(self.engine_output.as_ref().map(|o| o.text()));
        }
        if let Some(pool) = &self.worker.pool {
            words.extend(lost.iter().filter_map(|n| pool.last_words(*n)));
        }
        words.retain(|w| !w.trim().is_empty());
        (!words.is_empty()).then(|| words.join("\n\n"))
    }

    /// The engine stopped too often to be started again by itself: down
    /// until Restart, said in a toast with it, its autosaves kept.
    fn keeps_stopping(&mut self, last: Option<&LastJob>, raw: Option<String>) {
        let engine = self.engine_name();
        // started again after each of the first stops, not after this one
        let reason = words::it_stopped_restarts_times_in_as(
            &(RESTART_WINDOW.as_secs() / 60),
            &(RESTARTS + 1),
        );
        self.kernel_status = crate::app_state::KernelStatus::Down(crate::engine::Down {
            start_failed: false,
            reason: reason.clone(),
            details: raw.clone().unwrap_or_default(),
        });
        // what it was opening never answers: opening it again may be tried,
        // its tab gone
        self.files.opening.clear();
        self.drop_opening_tabs();
        // one toast tells the story, not one a stop
        let said = std::mem::take(&mut self.files.recovery.restart_toasts);
        self.toasts.retain(|t| !said.contains(&t.id));
        let mut detail: Vec<cad_words::Text> = Vec::new();
        if let Some(job) = last {
            detail.push(cad_words::app::sentence(job.title()));
        }
        detail.push(reason);
        detail.push(words::RESTART_STARTS_IT_AND_OPENS_YOUR.into());
        if let Some(kept) = self.files.recovery.kept_note.take() {
            detail.push(cad_words::app::sentence(kept));
        }
        self.toast(
            false,
            words::engine_keeps_stopping(engine),
            detail.into_iter().reduce(cad_words::app::sentences),
            None,
        );
        // nothing models until it starts again: said until Restart or
        // closed, not for an error's time
        if let Some(t) = self.toasts.last_mut() {
            t.actions = vec![(words::RESTART.into(), "engine.restart", Value::Null)];
            t.stays = true;
        }
        if let Some(raw) = raw {
            self.toast_raw(raw);
        }
        self.say_status(words::engine_keeps_stopping(engine), true);
    }

    /// The last toast's Details.
    fn toast_raw(&mut self, raw: String) {
        if let Some(t) = self.toasts.last_mut() {
            t.raw = Some(raw);
        }
    }

    /// `engine.restart`: an engine that could not start or kept stopping
    /// starts again (the card's Try Again, the toast's Restart, the
    /// palette), and the parts open again as when it stops.
    pub(crate) fn restart_engine(&mut self) -> Result<(), cad_words::Text> {
        use crate::app_state::KernelStatus;
        match &self.kernel_status {
            KernelStatus::Down(_) => {}
            KernelStatus::Starting | KernelStatus::Lost(_) => {
                return Err(words::THE_ENGINE_IS_STARTING.into());
            }
            KernelStatus::Ready | KernelStatus::Busy => {
                return Err(words::THE_ENGINE_IS_RUNNING.into());
            }
        }
        self.files.recovery.restarts.clear();
        self.files.recovery.lost_since = None;
        self.files.recovery.last_job = None;
        // what said it is down goes: it is being dealt with
        self.toasts
            .retain(|t| !t.actions.iter().any(|(_, id, _)| *id == "engine.restart"));
        self.start_engine(self.engine_starter())
            .map_err(|e| cad_words::Text::verbatim(format!("{e:#}")))?;
        if self.documents.is_empty() {
            self.say_status(crate::engine::STARTING_NOW, false);
        } else {
            let title = words::engine_name_was_started_again(self.engine_name());
            self.reopen_documents(title, false, None, None, None);
        }
        Ok(())
    }

    /// The engine could not start: the window's card says why
    /// (`file_views::engine_dialog`).
    pub fn engine_card(&self) -> Option<&crate::engine::Down> {
        match &self.kernel_status {
            crate::app_state::KernelStatus::Down(down) if down.start_failed => Some(down),
            _ => None,
        }
    }

    /// The `engine.*` commands: `engine.restart` (Try Again, Restart) and
    /// `engine.details` (the card's Details).
    pub(crate) fn engine_command(&mut self, id: &str) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            "engine.restart" => self.restart_engine(),
            "engine.details" => {
                self.engine_details_open =
                    !self.engine_details_open && self.engine_card().is_some();
                Ok(())
            }
            _ => return None,
        })
    }

    /// Keys while the engine's card is up: Enter is Try Again, Quit's key
    /// quits, and nothing reaches what is behind it. Whether it took the
    /// key (every one, while it shows).
    pub fn engine_card_key(&mut self, key: &str, chord: &str) -> bool {
        // the quit question shows over it and takes the keys
        if self.engine_card().is_none() || self.files.quitting.is_some() {
            return false;
        }
        if key == "enter" {
            self.run("engine.restart", Value::Null);
        } else if self.keymap.resolve(chord, Some(self.key_context())) == Some("file.quit") {
            self.run("file.quit", Value::Null);
        }
        true
    }

    /// What the engine was working on when it stopped (its job answered
    /// once it had, `Answer::stopped`): an open or a save is named where
    /// the restart is said, and not said again on its own; anything else
    /// is taken as it came, its task named.
    pub(crate) fn take_last_job(&mut self, lane: u32, reply: KernelReply) {
        let task = self.worker.busy_answered(lane);
        let job = match &task {
            Some(Task::Saving(Some(target))) => Some(LastJob::Saving(self.target_name(*target))),
            Some(Task::Saving(None)) => Some(LastJob::Saving(words::THE_COPY.text().into())),
            // a task named for nothing says nothing of what stopped it
            Some(Task::Waited(name)) if !crate::busy::WORKING.made(name) => {
                Some(LastJob::Task(name.clone()))
            }
            Some(Task::Waited(_)) => None,
            Some(Task::Background) | None => None,
        };
        let named = job.is_some();
        if named {
            self.files.recovery.last_job = job;
        }
        match reply {
            KernelReply::Files(FileReply::OpenFailed { path, .. }) => {
                self.files
                    .opening
                    .retain(|p| !crate::files::same_path(p, &path));
                self.pdm_open_failed(&path);
                // a file read in a tab of its own: its open
                // held nothing, so it is named here, and its tab goes
                if self.opening_tab(&path).is_some() || self.opening_drawing(&path).is_some() {
                    if !named {
                        self.files.recovery.last_job = Some(LastJob::Task(
                            words::opening_path(&(crate::files::file_name(&path))).to_string(),
                        ));
                    }
                    self.drop_opening(&path);
                }
                self.files
                    .closed_opening
                    .retain(|p| !crate::files::same_path(p, &path));
            }
            // a copy Recover was opening: it stays in its folder, the
            // restart's toast saying where (`recovery_interrupted`)
            KernelReply::Files(FileReply::RecoverFailed { copy, .. }) => {
                log::warn!("recovery: {} stopped the engine, kept", copy.display());
            }
            KernelReply::Files(FileReply::SaveFailed { target, then, .. }) => {
                match target {
                    Target::Part(id) => self.pdm_save_failed(id),
                    Target::Drawing(id) => self.pdm_save_failed(crate::pdm_docs::drawing_doc(id)),
                }
                if then == crate::files::Then::Quit {
                    self.files.quitting = None;
                }
            }
            other => self.take_reply_as(task, other),
        }
    }

    /// Scripted runs keep the clock still (`{{date}}`, autosaves' ages).
    pub fn fixed_clock(&self) -> bool {
        self.fixed_clock
    }

    /// The engine as Settings names it: its name and version once it has
    /// said them, else what it is doing.
    pub fn engine_label(&self) -> String {
        match &self.kernel_status {
            crate::app_state::KernelStatus::Starting => crate::engine::STARTING_NOW.text().into(),
            crate::app_state::KernelStatus::Down(_) => words::NOT_RUNNING.text().into(),
            _ => self.kernel_label.render().into_owned(),
        }
    }

    /// The engine as messages name it, at the start of a sentence: "The
    /// engine", never its own name ("FreeCAD"), which is the status bar's
    /// version string alone.
    pub(crate) fn engine_name(&self) -> cad_words::Msg {
        words::THE_ENGINE
    }

    /// The parts opened again (`kernel_lost`, `engine.restart`), said in a
    /// toast titled `title`, as a failure when it `stopped` (else asked
    /// for): `started` first in its detail when the title says something
    /// else, the engine's words behind its Details. Every one, in the new
    /// engine; or those of the engines `only`, each in the engine
    /// started in its own's place (`Pool::restarted`), which gives them the
    /// numbers they had.
    fn reopen_documents(
        &mut self,
        title: cad_words::Text,
        stopped: bool,
        started: Option<cad_words::Text>,
        raw: Option<String>,
        only: Option<&BTreeSet<u32>>,
    ) {
        use crate::engines::engine_of;
        // what opens again: its number now, the engine it goes to and what
        // that numbers its documents after
        // (a tab whose file is still being read is no engine's: it goes
        // with what its engine was reading)
        let mut theirs: Vec<DocId> = self
            .documents
            .iter()
            .filter(|d| d.opening.is_none())
            .map(|d| d.id)
            .filter(|id| only.is_none_or(|l| l.contains(&engine_of(*id))))
            .collect();
        theirs.sort();
        let mut places: BTreeMap<DocId, (u32, u32)> = BTreeMap::new();
        for n in only.into_iter().flatten() {
            let ids: Vec<u32> = theirs
                .iter()
                .filter(|id| engine_of(**id) == *n)
                .map(|id| id.0)
                .collect();
            let (Some(first), Some(last)) = (ids.first(), ids.last()) else {
                continue;
            };
            // in the order of their numbers each gets its own again; where
            // one between them was closed, none gets another's
            let in_a_row = (*last - *first) as usize + 1 == ids.len();
            let base = match &self.worker.pool {
                Some(pool) if !in_a_row => pool.highest(*n).max(*last),
                _ => *first - 1,
            };
            places.extend(ids.iter().map(|id| (DocId(*id), (*n, base))));
        }
        // ids the new kernel cannot give, so a document reopened as id 1
        // is never taken for the one that was 1
        let mut temp = BTreeMap::new();
        for id in &theirs {
            let to = self.temporary_id();
            temp.insert(*id, to);
        }
        self.remap_documents(&temp);
        let places: BTreeMap<DocId, (u32, u32)> =
            places.into_iter().map(|(id, p)| (temp[&id], p)).collect();
        let theirs: BTreeSet<DocId> = temp.values().copied().collect();
        // what the old engines were asked to wait on never comes
        self.files.after_part.retain(|d, _| !theirs.contains(d));
        self.files
            .insert_after
            .retain(|d, a| !theirs.contains(d) && !theirs.contains(a));
        if only.is_none() {
            self.files.pending_models.clear();
        }
        // what has unsaved work, a sketch open with something drawn in it
        // too, asked before the editing goes
        let unsaved_now: Vec<DocId> = self
            .documents
            .iter()
            .filter(|d| theirs.contains(&d.id) && self.has_unsaved_work(d))
            .map(|d| d.id)
            .collect();
        let mut from_autosave = Vec::new();
        let mut from_file = Vec::new();
        let mut lost = Vec::new();
        let jobs: Vec<_> = self
            .documents
            .iter_mut()
            .filter(|d| theirs.contains(&d.id))
            .map(|d| {
                // what was being edited is gone with the kernel
                d.mode = Mode::Model;
                d.editor = None;
                d.feature_tool = None;
                d.before_tool = None;
                d.rollback_drag = None;
                d.rollback_sent = None;
                d.reorder_drag = None;
                d.moving = None;
                (
                    d.id,
                    d.state.label.clone(),
                    d.state.path.clone(),
                    d.imported_from.clone(),
                    d.state.assembly.is_some(),
                    d.state.assembly.as_ref().and_then(|a| a.inside.clone()),
                )
            })
            .collect();
        // parts before assemblies: an assembly reopened finds its parts
        // open and joins their engine; in an engine started
        // in another's place, by their numbers
        let mut jobs = jobs;
        match only {
            None => jobs.sort_by_key(|j| j.4),
            // (the numbers kept run down as the numbers they had run up)
            Some(_) => jobs.sort_by_key(|j| std::cmp::Reverse(j.0)),
        }
        let dir = self.files.recovery.session.clone();
        for (id, label, path, imported_from, _, inside) in jobs {
            let unsaved = unsaved_now.contains(&id);
            let copy = self
                .files
                .recovery
                .saved
                .iter()
                .find(|(t, _, _)| *t == Target::Part(id))
                .and_then(|(_, a, _)| Some(dir.as_ref()?.join(&a.autosave)))
                .filter(|p| p.is_file());
            let how = match (&copy, &path) {
                (Some(_), _) if unsaved => {
                    from_autosave.push(label.clone());
                    Reopen::Autosave
                }
                (_, Some(_)) => {
                    if unsaved {
                        from_file.push(label.clone());
                    }
                    Reopen::File
                }
                // a STEP file's part: made from it again
                (None, None) if imported_from.as_deref().is_some_and(Path::is_file) => {
                    if unsaved {
                        from_file.push(label.clone());
                    }
                    Reopen::Import(imported_from.clone().expect("checked above"))
                }
                // a new part with work in it and no copy of it: gone
                _ => {
                    if unsaved {
                        lost.push(label.clone());
                    }
                    Reopen::New
                }
            };
            let task = Task::named(words::opening_label_again(&label).to_string());
            // the engine started in its own's place, in its own lane
            let into = places
                .get(&id)
                .and_then(|(n, base)| Some((self.worker.pool.clone()?, *n, *base)));
            let was = self.worker.lane;
            if let Some((_, n, _)) = &into {
                self.worker.lane = *n;
            }
            self.worker.submit_as(task, move |k| {
                let own = match &into {
                    None => None,
                    Some((pool, n, base)) => match pool.restarted(*n, *base) {
                        Ok(own) => Some(own),
                        Err(failure) => {
                            return KernelReply::Files(FileReply::NotRestarted { failure });
                        }
                    },
                };
                let k = own.as_ref().unwrap_or(k);
                let opened = block(async {
                    let info = match how {
                        Reopen::Autosave => {
                            k.doc_open_again(
                                copy.as_deref().expect("chosen with a copy"),
                                Some(Recovered {
                                    file: path.clone(),
                                    label: label.clone(),
                                }),
                                inside.clone(),
                            )
                            .await?
                        }
                        Reopen::File => {
                            let path = path.as_deref().expect("chosen with a file");
                            k.doc_open_again(path, None, inside.clone()).await?
                        }
                        Reopen::Import(ref file) if crate::files::is_freecad(file) => {
                            k.doc_open_again(file, None, None).await?
                        }
                        Reopen::Import(ref step) => k.import_part(step).await?,
                        Reopen::New => k.doc_new(&label, true).await?,
                    };
                    k.doc_tree(info.id).await
                });
                KernelReply::Files(match opened {
                    Ok(tree) => FileReply::Reopened {
                        old: id,
                        tree: Box::new(tree),
                        changed: how == Reopen::Autosave,
                    },
                    Err(e) => FileReply::OpenFailed {
                        path: path.unwrap_or_else(|| PathBuf::from(&label)),
                        message: human_text(&e),
                        gone: false,
                    },
                })
            });
            self.worker.lane = was;
        }
        let mut detail: Vec<cad_words::Text> = started.into_iter().collect();
        if !from_autosave.is_empty() {
            detail.push(words::join_opened_again_from_the_last(
                &from_autosave.join(cad_words::app::LIST_SEPARATOR.text()),
            ));
        }
        if !from_file.is_empty() {
            detail.push(words::join_opened_again_from_its_file(
                &from_file.join(cad_words::app::LIST_SEPARATOR.text()),
            ));
        }
        if !lost.is_empty() {
            detail.push(words::join_had_never_been_saved_or(
                &lost.join(cad_words::app::LIST_SEPARATOR.text()),
            ));
        }
        if let Some(kept) = self.files.recovery.kept_note.take() {
            detail.push(kept);
        }
        self.toast(!stopped, title.clone(), one_after_another(detail), None);
        if let Some(t) = self.toasts.last() {
            self.files.recovery.restart_toasts.push(t.id);
        }
        if let Some(raw) = raw {
            self.toast_raw(raw);
        }
        self.say_status(title, stopped);
    }

    /// An id no engine gives ([`reopening`]), for a tab whose document is
    /// not in an engine yet: a part opening again after the engine
    /// stopped, or a file still being read.
    pub(crate) fn temporary_id(&mut self) -> DocId {
        let next = self.files.recovery.next_reopening;
        self.files.recovery.next_reopening = (next + 1) % (u32::MAX - REOPENING);
        let id = DocId(u32::MAX - next);
        debug_assert!(reopening(id));
        id
    }

    /// Changes document ids everywhere they are kept.
    pub(crate) fn remap_documents(&mut self, map: &BTreeMap<DocId, DocId>) {
        let to = |id: DocId| map.get(&id).copied().unwrap_or(id);
        // what closed documents left in the PDM's state goes first, or a
        // document given one of their ids would take it
        let open: std::collections::BTreeSet<DocId> = self
            .documents
            .iter()
            .map(|d| d.id)
            .chain(
                self.drawings
                    .iter()
                    .map(|e| crate::pdm_docs::drawing_doc(e.id)),
            )
            .collect();
        self.pdm.docs.retain(&|d| open.contains(&d));
        for d in &mut self.documents {
            d.id = to(d.id);
            d.state.id = d.id;
        }
        for e in &mut self.drawings {
            for m in e.models.values_mut() {
                if !m.missing {
                    m.doc = to(m.doc);
                }
            }
        }
        // extension tabs follow their parts
        self.extensions.remap_parts(&to);
        for (t, _, _) in &mut self.files.recovery.saved {
            if let Target::Part(id) = t {
                *id = to(*id);
            }
        }
        self.files.dirty = self.files.dirty.iter().map(|d| to(*d)).collect();
        // what they are in the PDM goes with them
        self.pdm.docs.remap(&to);
        // what waits on a document waits on it where it is now (one moved
        // between engines)
        self.files.after_part = std::mem::take(&mut self.files.after_part)
            .into_iter()
            .map(|(d, w)| (to(d), w))
            .collect();
        self.files.insert_after = std::mem::take(&mut self.files.insert_after)
            .into_iter()
            .map(|(d, a)| (to(d), to(a)))
            .collect();
        self.confirm_close = self.confirm_close.map(to);
        self.remap_virtuals(&to);
        // its tab, in whichever window
        self.windows.remap(&to);
        self.terminals.remap(&to);
    }

    /// A part opened again in the new kernel.
    pub(crate) fn reopened(
        &mut self,
        old: DocId,
        tree: cad_core::document::DocumentState,
        changed: bool,
    ) {
        let new = tree.id;
        let mut map = BTreeMap::new();
        map.insert(old, new);
        self.remap_documents(&map);
        if let Some(d) = self.documents.iter_mut().find(|d| d.id == new) {
            // opened since the file was asked for: the version before's
            d.let_go_open();
            d.state = tree;
            d.saved = crate::files::SavedMark::of(d);
            d.scene = cad_render::Scene::new();
            // and its components put in the new one: marked as in it
            // already, an assembly continued from an older version showed
            // none
            if let Some(v) = d.assembly.as_mut() {
                v.built.clear();
            }
            d.element_info.clear();
        }
        if changed {
            self.files.dirty.insert(new);
        }
        self.refresh_model(new);
        for e in &mut self.drawings {
            e.model_changed(new);
        }
        self.flush_drawings();
        // assemblies whose engines ran on take it as it opened again
        if reopening(old) {
            self.assemblies_part_changed(new);
        }
        self.open_again(new);
    }

    /// The engine started in place of one that stopped could not start: the window's card says why, with Try Again, as when
    /// the app's first could not.
    pub(crate) fn not_restarted(&mut self, failure: &cad_kernel::launcher::StartFailure) {
        if matches!(
            self.kernel_status,
            crate::app_state::KernelStatus::Down(_) | crate::app_state::KernelStatus::Starting
        ) {
            return;
        }
        log::error!("{}: {failure}", crate::engine::COULD_NOT_START);
        self.files.opening.clear();
        self.drop_opening_tabs();
        self.engine_details_open = false;
        self.kernel_status =
            crate::app_state::KernelStatus::Down(crate::engine::Down::start(failure));
    }

    // -------------------------------------------- recovery at launch

    /// `file.recover`: the autosaves of a session that stopped. `{}`
    /// opens them, `{"discard": true}` throws them away, `{"later":
    /// true}` asks again next launch.
    pub(crate) fn recover_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        let sessions = std::mem::take(&mut self.files.recovery.offer);
        if flag("later") {
            return Ok(());
        }
        if flag("discard") {
            for (dir, _) in sessions {
                let _ = std::fs::remove_dir_all(dir);
            }
            self.say_status(words::THE_AUTOSAVES_WERE_THROWN_AWAY, false);
            return Ok(());
        }
        if sessions.is_empty() {
            return Err(words::NOTHING_TO_RECOVER.into());
        }
        self.files.recovery.opened = 0;
        for (dir, mut m) in sessions {
            // a copy no longer there is nothing to offer again
            m.documents.retain(|a| dir.join(&a.autosave).is_file());
            let mut docs = m.documents.clone();
            // parts before drawings: a drawing finds its part open, by its
            // file or (one never saved) its uid, rather than saying it is
            // lost while the part's copy waits behind it
            // and before assemblies, which join the engine of the parts
            // they find open
            docs.sort_by_key(|a| match a.kind.as_str() {
                KIND_DRAWING => 2,
                crate::files::KIND_ASSEMBLY => 1,
                _ => 0,
            });
            self.files.recovery.recovering.push((dir.clone(), m));
            for a in docs {
                let copy = dir.join(&a.autosave);
                // no copy of ours is named as FreeCAD's files are: kept and
                // offered again, as what it says it is opens by itself
                if let Some(why) = self.takes_not(&copy) {
                    self.recover_failed(copy, a.label.clone(), why, None);
                    continue;
                }
                let recovered = Recovered {
                    file: a.file.as_ref().map(PathBuf::from),
                    label: a.label.clone(),
                };
                let part = a.kind != KIND_DRAWING;
                let label = a.label.clone();
                let inside = a.inside.clone();
                let task = Task::named(words::recovering_label(&a.label).to_string());
                let scratch = (!part).then(|| self.worker.scratch()).flatten();
                self.worker.submit_as(task, move |k| {
                    // a drawing's copy, only read: an engine borrowed
                    let k = scratch.as_ref().unwrap_or(k);
                    let opened = block(async {
                        if part {
                            let info = k
                                .doc_open_again(&copy, Some(recovered.clone()), inside)
                                .await?;
                            let sections = k.doc_data(info.id).await?.sections;
                            let tree = k.doc_tree(info.id).await?;
                            Ok::<_, cad_kernel::KernelError>(FileReply::OpenedPart {
                                tree: Box::new(tree),
                                sections,
                                path: copy.clone(),
                                recovered: Some(recovered),
                                made_in: None,
                                partly_read: info.partly_read,
                                due: info.rebuild,
                            })
                        } else {
                            let info = k.doc_open(&copy).await?;
                            let sections = k.doc_data(info.id).await?.sections;
                            k.doc_close(info.id).await?;
                            Ok(FileReply::OpenedDrawing {
                                info,
                                sections,
                                path: copy.clone(),
                                recovered: Some(recovered),
                            })
                        }
                    });
                    KernelReply::Files(opened.unwrap_or_else(|e| FileReply::RecoverFailed {
                        copy,
                        label,
                        message: human_text(&e),
                        raw: e.detail(),
                    }))
                });
            }
        }
        // each copy goes once open (what is open autosaves anew); what
        // did not open stays
        self.worker.submit_as(Task::Background, move |_| {
            KernelReply::Files(FileReply::RecoveryDone)
        });
        Ok(())
    }

    /// A copy Recover opened (`copy`, in its session's folder): it goes,
    /// and its folder's manifest says what is left, the folder going with
    /// its last copy.
    pub(crate) fn recovery_opened(&mut self, copy: &Path) {
        let (Some(dir), Some(name)) = (copy.parent(), copy.file_name()) else {
            return;
        };
        let r = &mut self.files.recovery;
        let Some(i) = r.recovering.iter().position(|(d, _)| d == dir) else {
            return;
        };
        r.opened += 1;
        let m = &mut r.recovering[i].1;
        m.documents
            .retain(|a| std::ffi::OsStr::new(&a.autosave) != name);
        let _ = std::fs::remove_file(copy);
        if m.documents.is_empty() {
            let _ = std::fs::remove_dir_all(dir);
            r.recovering.remove(i);
        } else if let Ok(text) = serde_json::to_string_pretty(m) {
            let _ = std::fs::write(dir.join(MANIFEST), text);
        }
    }

    /// A copy Recover could not open: it stays where it is, in its
    /// folder's manifest, offered again at the next launch, and a toast
    /// says so with the folder, revealed in Finder (it
    /// went with its folder, a truncated copy's work lost for good).
    pub(crate) fn recover_failed(
        &mut self,
        copy: PathBuf,
        label: String,
        message: cad_words::Text,
        raw: Option<String>,
    ) {
        let dir = copy.parent().map(Path::to_path_buf).unwrap_or_default();
        log::warn!("recovery: {} did not open, kept: {message}", copy.display());
        self.toast(
            false,
            words::label_could_not_be_recovered(&label),
            Some(words::message_its_autosave_is_kept_in(
                &dir.display(),
                &sentence(&message.render()),
            )),
            Some(copy),
        );
        if let Some(raw) = raw {
            self.toast_raw(raw);
        }
        self.say_status(words::label_could_not_be_recovered(&label), true);
    }

    /// Every copy Recover asked for has answered: what did not open is
    /// in its folder still, the rest gone with theirs.
    pub(crate) fn recovery_done(&mut self) {
        self.files.recovery.recovering.clear();
        if self.files.recovery.opened > 0 {
            self.say_status(words::RECOVERED_FROM_THE_LAST_AUTOSAVE_SAVE, false);
        }
    }

    /// The engine stopped while Recover opened copies: those that did not
    /// open stay in their folders, said in the restart's toast.
    fn recovery_interrupted(&mut self) {
        let kept = std::mem::take(&mut self.files.recovery.recovering);
        let dirs: Vec<String> = kept
            .iter()
            .filter(|(_, m)| !m.documents.is_empty())
            .map(|(d, _)| d.display().to_string())
            .collect();
        if !dirs.is_empty() {
            self.files.recovery.kept_note = Some(words::the_autosaves_not_recovered_are_kept(
                &dirs.join(cad_words::app::LIST_SEPARATOR.text()),
            ));
        }
    }

    /// The `debug.*` commands for recovery: `debug.recovery_root
    /// {"dir"}`, `debug.autosave`, `debug.kill_kernel`.
    pub(crate) fn recovery_debug(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            // {"from": fixture}: `dir` made afresh as a copy of it first,
            // for a script whose Recover changes what it finds
            "debug.recovery_root" => match args.get("dir").and_then(Value::as_str) {
                Some(dir) => {
                    let dir = crate::files::absolute(PathBuf::from(dir));
                    if let Some(from) = args.get("from").and_then(Value::as_str) {
                        let from = crate::files::absolute(PathBuf::from(from));
                        // made afresh only where scratch folders go
                        if !crate::files::is_scratch(&dir) {
                            return Some(Err(words::dir_is_not_a_scratch_folder(&dir.display())));
                        }
                        let _ = std::fs::remove_dir_all(&dir);
                        if let Err(e) = copy_tree(&from, &dir) {
                            return Some(Err(words::debug_recovery_root_from_not_copied(
                                &e,
                                &from.display(),
                            )));
                        }
                    }
                    self.recovery_root(dir);
                    Ok(())
                }
                None => Err(words::DEBUG_RECOVERY_ROOT_NEEDS.into()),
            },
            "debug.autosave" => {
                if self.files.recovery.root.is_none() {
                    return Some(Err(words::NO_RECOVERY_FOLDER_DEBUG_RECOVERY_ROOT.into()));
                }
                self.autosave_now();
                Ok(())
            }
            "debug.kill_kernel" => {
                self.kill_kernel();
                Ok(())
            }
            // {"fail": "missing"|"exits"|"hangs"|"version"}: an
            // engine that cannot start, so; {"start": "held"}: one that
            // starts once {"start": "release"}
            "debug.engine" => self.debug_engine(args),
            _ => return None,
        };
        Some(r)
    }

    /// `debug.engine`: the engine started again as a script poses it.
    fn debug_engine(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use crate::engine::Starter;
        if let Some(kind) = args.get("fail").and_then(Value::as_str) {
            let failure = crate::engine::sample_failure(kind)
                .ok_or_else(|| words::debug_engine_no_failure_kind(&format!("{kind:?}")))?;
            return self
                .start_engine(Starter::Fail(failure))
                .map_err(|e| cad_words::Text::verbatim(format!("{e:#}")));
        }
        match args.get("start").and_then(Value::as_str) {
            Some("held") => {
                let (release, held) = crossbeam_channel::bounded(1);
                let then = Box::new(self.engine_starter());
                self.start_engine(Starter::Held(held, then))
                    .map_err(|e| cad_words::Text::verbatim(format!("{e:#}")))?;
                self.engine_release = Some(release);
                Ok(())
            }
            Some("release") => {
                if let Some(release) = self.engine_release.take() {
                    let _ = release.send(());
                }
                Ok(())
            }
            _ => Err(words::DEBUG_ENGINE_TAKES_OR.into()),
        }
    }

    /// Opened from an autosave at launch: as the document it copies, with
    /// changes to save.
    pub(crate) fn recovered_part(&mut self, id: DocId) {
        self.files.dirty.insert(id);
    }

    /// A drawing opened from an autosave: its own file and name again,
    /// with changes to save.
    pub(crate) fn recovered_drawing(&mut self, recovered: &Recovered) {
        let Some(e) = self.drawings.last_mut() else {
            return;
        };
        e.path = recovered.file.clone();
        e.drawing.name = recovered.label.clone();
        e.mark_unsaved();
        if let Some(p) = &recovered.file {
            e.system.file_name = file_name(p);
        }
        e.relayout();
        // what it is in the PDM: its own file's, not the autosave's
        let id = e.id;
        if let Some(f) = &recovered.file {
            self.pdm_doc_opened(crate::pdm_docs::drawing_doc(id), f);
        }
    }
}

/// Where a part reopened after the kernel stopped comes from: its
/// autosave, its file, or nothing (a new part again).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Reopen {
    Autosave,
    File,
    /// A part made from a STEP file or one of FreeCAD's and never saved: made
    /// again from it.
    Import(PathBuf),
    New,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::{run, scratch, state};
    use cad_core::document::OriginPlane;

    #[test]
    fn reopening_ids_are_none_the_kernel_gives() {
        // A part's temporary id while it opens again
        assert!(reopening(DocId(u32::MAX)));
        assert!(reopening(DocId(u32::MAX - 40)));
        assert!(!reopening(DocId(1)));
        assert!(!reopening(DocId(100_000)));
    }

    #[test]
    fn a_copy_due_waits_for_a_quiet_moment() {
        // A save holds the engine's queue, so it waits
        // for the queue to empty and nobody to act, unless long overdue
        let start = Instant::now();
        let mut r = Recovery::default();
        let due = start + AUTOSAVE_EVERY;
        assert!(r.quiet(due, due, true), "nobody has acted");
        assert!(!r.quiet(due, due, false), "a job in the queue");
        r.note_input(due - Duration::from_millis(500));
        assert!(!r.quiet(due, due, true), "a click just now");
        assert!(r.quiet(due + AUTOSAVE_IDLE, due, true), "quiet since");
        r.note_input(due + AUTOSAVE_EVERY);
        assert!(
            r.quiet(due + AUTOSAVE_EVERY, due, true),
            "overdue: made whoever is busy"
        );
        assert!(!r.quiet(due + AUTOSAVE_EVERY, due, false));
    }

    /// A document's first change is copied soon after it,
    /// later ones an interval after the last copy, a change after a long
    /// quiet soon again; a document saved starts over; one with a tool
    /// open waits for it and is copied the moment it closes.
    #[test]
    fn a_first_change_is_copied_soon_then_every_interval() {
        let s = Duration::from_secs;
        let t0 = Instant::now();
        let mut r = Recovery::default();
        let part = Target::Part(DocId(1));
        let drawing = Target::Drawing(crate::drawing_edit::DrawingId(7));
        let none = |_: Target| false;
        // a new part changed at t0
        r.note(t0, &[part], &[part]);
        assert!(r.due(t0 + s(10), none).0.is_empty(), "not yet");
        let (due, first) = r.due(t0 + AUTOSAVE_FIRST, none);
        assert_eq!(due, [part], "soon after the first change");
        assert_eq!(first, Some(t0 + AUTOSAVE_FIRST));
        let copied = t0 + AUTOSAVE_FIRST;
        r.asked(part, copied);
        assert!(r.due(copied, none).0.is_empty());
        // changed on: an interval after the copy, not sooner
        r.note(copied + s(5), &[part], &[part]);
        assert!(r.due(copied + s(60), none).0.is_empty());
        assert_eq!(r.due(copied + AUTOSAVE_EVERY, none).0, [part]);
        let copied = copied + AUTOSAVE_EVERY;
        r.asked(part, copied);
        // the copy current a long while, then a change: soon again
        r.note(copied + s(1), &[part], &[]);
        let later = copied + s(600);
        r.note(later, &[part], &[part]);
        assert!(r.due(later + s(10), none).0.is_empty());
        assert_eq!(r.due(later + AUTOSAVE_FIRST, none).0, [part]);
        r.asked(part, later + AUTOSAVE_FIRST);
        // saved: forgotten, so its next change is a first one again
        let saved = later + s(30);
        r.note(saved, &[], &[]);
        r.note(saved + s(1), &[part], &[part]);
        assert_eq!(r.due(saved + s(1) + AUTOSAVE_FIRST, none).0, [part]);
        // a tool open: it waits, the drawing beside it does not
        let t1 = saved + s(100);
        r.asked(part, t1);
        r.note(t1 + s(1), &[part, drawing], &[part, drawing]);
        let at = t1 + AUTOSAVE_EVERY;
        let (due, _) = r.due(at, |t| t == part);
        assert_eq!(due, [drawing], "the part waits for its tool");
        // the tool closed: due at once, and long due it is made even
        // while the user acts
        let (due, first) = r.due(at + s(1), none);
        assert_eq!(due, [part, drawing]);
        r.note_input(at + AUTOSAVE_EVERY);
        assert!(r.quiet(at + AUTOSAVE_EVERY, first.unwrap(), true));
    }

    /// The scheduling as the app runs it: with autosave
    /// on, a new part's first sketch is copied soon after it is made, and
    /// a sketch open is copied as drawn so far.
    #[test]
    fn the_first_change_and_an_open_sketch_are_copied() {
        let mut s = state();
        let root = scratch("autosave-soon");
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        s.settings.autosave = true;
        // the clock ahead of `settle`'s own ticks, ten seconds on
        let t0 = Instant::now() + Duration::from_secs(60);
        s.autosave_tick(t0);
        new_sketch(&mut s);
        let t1 = t0 + Duration::from_secs(1);
        s.autosave_tick(t1);
        s.settle();
        assert!(s.files.recovery.saved.is_empty(), "not at once");
        s.autosave_tick(t1 + AUTOSAVE_FIRST);
        s.settle();
        assert_eq!(s.files.recovery.saved.len(), 1, "soon after the change");
        let marker = s.files.recovery.saved[0].2.clone();
        // a sketch open, drawn in: copied as drawn, the sketch still open
        crate::files::tests::open_sketch(&mut s);
        crate::files::tests::draw_line(&mut s, [0.0, 0.0], [20.0, 10.0]);
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        assert!(s.active().unwrap().session().is_some());
        assert_eq!(s.files.recovery.saved.len(), 1);
        assert_ne!(
            s.files.recovery.saved[0].2, marker,
            "copied anew mid-sketch"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// A copy waits for its own engine alone: with one
    /// part's engine busy, another part's copy is made, the busy one's waits
    /// until its engine is quiet. Every copy waited for every engine.
    #[test]
    fn a_copy_waits_for_its_own_engine_alone() {
        let mut s = state();
        let root = scratch("autosave-lanes");
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        s.settings.autosave = true;
        let t0 = Instant::now() + Duration::from_secs(60);
        s.autosave_tick(t0);
        new_sketch(&mut s);
        let busy = s.active().unwrap().id;
        run(&mut s, "file.new", Value::Null).unwrap();
        s.settle();
        new_sketch(&mut s);
        let quiet = s.active().unwrap().id;
        let (a, b) = (
            crate::engines::engine_of(busy),
            crate::engines::engine_of(quiet),
        );
        assert_ne!(a, b, "a part an engine");
        // the first part's engine has a job out
        s.worker
            .busy_mut(a)
            .expect("its lane")
            .queued(crate::busy::Task::named("Rebuilding"), t0);
        let t1 = t0 + Duration::from_secs(1);
        s.autosave_tick(t1);
        s.autosave_tick(t1 + AUTOSAVE_FIRST);
        s.settle();
        let copied = |s: &AppState| -> Vec<Target> {
            s.files.recovery.saved.iter().map(|(t, _, _)| *t).collect()
        };
        assert_eq!(copied(&s), [Target::Part(quiet)], "the quiet one's alone");
        // its engine quiet again: its copy is made
        let _ = s.worker.busy_mut(a).expect("its lane").answered();
        s.autosave_tick(t1 + AUTOSAVE_FIRST + Duration::from_secs(1));
        s.settle();
        let mut both = copied(&s);
        both.sort_by_key(|t| match t {
            Target::Part(d) => d.0,
            Target::Drawing(_) => u32::MAX,
        });
        assert_eq!(both, [Target::Part(busy), Target::Part(quiet)]);
        // a drawing's copy, which a borrowed engine writes, waits for no
        // part's engine (the pages' lane's alone, which the mock's worker,
        // with no client, never makes)
        run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
        run(&mut s, "drawing.new_dialog", json!({ "views": "empty" })).unwrap();
        run(&mut s, "drawing.create", Value::Null).unwrap();
        s.settle();
        run(
            &mut s,
            "drawing.set",
            json!({ "target": "settings", "prop": "precision", "value": "2" }),
        )
        .unwrap();
        let drawing = Target::Drawing(s.drawing().unwrap().id);
        s.worker
            .busy_mut(a)
            .unwrap()
            .queued(crate::busy::Task::named("Rebuilding"), t0);
        let t2 = t1 + AUTOSAVE_FIRST + Duration::from_secs(2);
        s.autosave_tick(t2);
        s.autosave_tick(t2 + AUTOSAVE_FIRST);
        s.settle();
        assert!(
            copied(&s).contains(&drawing),
            "the drawing's copy waits for no part's engine"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    fn new_sketch(s: &mut AppState) {
        let top = s
            .active()
            .unwrap()
            .plane_object(OriginPlane::Top)
            .unwrap()
            .to_string();
        run(s, "selection.set", json!({ "object": top })).unwrap();
        run(s, "sketch.new", Value::Null).unwrap();
        run(s, "sketch.exit", Value::Null).unwrap();
    }

    fn features(s: &AppState) -> usize {
        s.active()
            .unwrap()
            .state
            .part
            .as_ref()
            .unwrap()
            .features
            .len()
    }

    #[test]
    fn unsaved_work_is_copied_away_and_its_copy_goes_when_saved() {
        let mut s = state();
        let root = scratch("autosave");
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        new_sketch(&mut s);
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        let dir = s.files.recovery.session.clone().expect("a session folder");
        assert!(dir.starts_with(&root));
        let m: Manifest =
            serde_json::from_str(&std::fs::read_to_string(dir.join(MANIFEST)).unwrap()).unwrap();
        assert_eq!(m.pid, std::process::id());
        assert_eq!(m.documents.len(), 1);
        assert_eq!(m.documents[0].label, "Part1");
        assert_eq!(m.documents[0].file, None);
        let copy = dir.join(&m.documents[0].autosave);
        assert!(copy.is_file(), "never over the user's file");
        // saved, the copy goes
        run(&mut s, "file.save", json!({ "path": root.join("P.vola") })).unwrap();
        s.tick(Instant::now());
        assert!(!copy.is_file());
        assert!(s.files.recovery.saved.is_empty());
        // a clean quit leaves nothing behind
        new_sketch(&mut s);
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        s.clean_exit();
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    /// A saved part with changes since and a new part never saved, each
    /// autosaved as a file of the engine's (`.volapart`, a part's), the
    /// engine stopped: both come back with their work, still to
    /// be saved, and Save writes the user's file.
    #[test]
    fn when_the_kernel_stops_parts_come_back_from_their_autosaves() {
        let mut s = crate::files::tests::state();
        let root = scratch("kernel-lost");
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        // a saved part with changes since, autosaved
        let path = root.join(crate::files::document_name(
            "Saved",
            crate::files::KIND_PART,
        ));
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        new_sketch(&mut s);
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        // and a new part never saved, autosaved too
        run(&mut s, "file.new", Value::Null).unwrap();
        new_sketch(&mut s);
        new_sketch(&mut s);
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        // each a file of its engine's, in the session's folder, none failed
        assert!(
            !s.toasts.iter().any(|t| t.title.contains("Autosave")),
            "{:?}",
            s.toasts.iter().map(|t| &t.title).collect::<Vec<_>>()
        );
        let copies: Vec<String> = s
            .files
            .recovery
            .saved
            .iter()
            .map(|(_, a, _)| a.autosave.clone())
            .collect();
        assert_eq!(
            copies,
            [
                crate::files::document_name("Saved-1", crate::files::KIND_PART),
                crate::files::document_name("Part2-2", crate::files::KIND_PART)
            ]
        );
        let dir = s.files.recovery.session.clone().unwrap();
        assert!(copies.iter().all(|c| dir.join(c).is_file()));
        run(&mut s, "debug.kill_kernel", Value::Null).unwrap();
        // the kernel's end reaches the app, which starts another
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches!(s.kernel_status, crate::app_state::KernelStatus::Lost(_))
            && s.files.recovery.restarts.is_empty()
            && Instant::now() < deadline
        {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        s.settle();
        assert_eq!(s.files.recovery.restarts.len(), 1, "started again once");
        assert!(matches!(
            s.kernel_status,
            crate::app_state::KernelStatus::Ready | crate::app_state::KernelStatus::Busy
        ));
        assert_eq!(s.documents.len(), 2);
        let saved = &s.documents[0];
        assert_eq!(saved.state.label, "Saved");
        assert_eq!(saved.state.path.as_deref(), Some(path.as_path()));
        assert_eq!(
            saved.state.part.as_ref().unwrap().features.len(),
            1,
            "the sketch made after saving, from the autosave"
        );
        assert!(s.has_unsaved_work(saved), "still to be saved");
        let new = &s.documents[1];
        assert_eq!(new.state.label, "Part2");
        assert_eq!(new.state.path, None);
        assert_eq!(new.state.part.as_ref().unwrap().features.len(), 2);
        assert!(s.toasts.iter().any(|t| t.title.contains("was restarted")));
        // and it works: another sketch in the reopened part
        new_sketch(&mut s);
        assert_eq!(features(&s), 3);
        // Save writes the user's file, never the autosave
        run(&mut s, "window.show_tab", json!({ "part": 0 })).unwrap();
        run(&mut s, "file.save", Value::Null).unwrap();
        assert!(!s.has_unsaved_work(&s.documents[0]));
        let _ = std::fs::remove_dir_all(root);
    }

    /// A part made from a STEP file and never saved has no file and, with
    /// nothing changed, no autosave: when the kernel stops it is made
    /// from the STEP file again, not started empty.
    #[test]
    fn when_the_kernel_stops_a_step_files_part_is_imported_again() {
        let mut s = state();
        let root = scratch("kernel-lost-step");
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        let step = root.join("Glider.step");
        std::fs::write(
            &step,
            "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n",
        )
        .unwrap();
        run(&mut s, "file.open", json!({ "path": step })).unwrap();
        let n = s.documents.len();
        run(&mut s, "debug.kill_kernel", Value::Null).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches!(s.kernel_status, crate::app_state::KernelStatus::Lost(_))
            && s.files.recovery.restarts.is_empty()
            && Instant::now() < deadline
        {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        s.settle();
        assert_eq!(s.files.recovery.restarts.len(), 1, "started again once");
        assert_eq!(s.documents.len(), n);
        let d = s
            .documents
            .iter()
            .find(|d| d.state.label == "Glider")
            .unwrap();
        assert_eq!(d.state.path, None);
        assert_eq!(d.imported_from.as_deref(), Some(step.as_path()));
        let part = d.state.part.as_ref().unwrap();
        assert_eq!(
            part.features[0].kind,
            cad_core::document::FeatureKind::Import,
            "made from the file again, not empty"
        );
        assert!(!s.has_unsaved_work(d));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_session_that_stopped_is_offered_at_the_next_launch() {
        let root = scratch("crashed");
        // a session of an app that stopped: its autosave of a part
        let mut first = state();
        run(&mut first, "debug.recovery_root", json!({ "dir": root })).unwrap();
        let path = root.join("Bracket.vola");
        run(&mut first, "file.save", json!({ "path": path })).unwrap();
        new_sketch(&mut first);
        run(&mut first, "debug.autosave", Value::Null).unwrap();
        first.settle();
        let dir = first.files.recovery.session.clone().unwrap();
        // the manifest names a process that is gone
        let text = std::fs::read_to_string(dir.join(MANIFEST)).unwrap();
        let mut m: Manifest = serde_json::from_str(&text).unwrap();
        m.pid = 999_999_999;
        std::fs::write(dir.join(MANIFEST), serde_json::to_string(&m).unwrap()).unwrap();
        drop(first);

        let mut s = state();
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        assert_eq!(s.files.recovery.offer.len(), 1, "offered");
        // Not Now keeps them
        run(&mut s, "file.recover", json!({ "later": true })).unwrap();
        assert!(s.files.recovery.offer.is_empty());
        assert!(dir.exists());
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        run(&mut s, "file.recover", Value::Null).unwrap();
        let d = s.active().unwrap();
        assert_eq!(d.state.label, "Bracket");
        assert_eq!(d.state.path.as_deref(), Some(path.as_path()));
        assert_eq!(d.state.part.as_ref().unwrap().features.len(), 1);
        assert!(s.has_unsaved_work(d), "recovered work is unsaved");
        assert!(!dir.exists(), "the copies go once open");
        let _ = std::fs::remove_dir_all(root);
    }

    /// An autosave named as no copy of ours is (`.FCStd`)
    /// is said, kept and offered again, never sent to the engine.
    #[test]
    fn an_autosave_of_the_retired_engines_is_kept() {
        let root = scratch("crashed-retired-engine");
        let mut first = crate::files::tests::state();
        run(&mut first, "debug.recovery_root", json!({ "dir": root })).unwrap();
        new_sketch(&mut first);
        run(&mut first, "debug.autosave", Value::Null).unwrap();
        first.settle();
        let dir = first.files.recovery.session.clone().unwrap();
        let mut m: Manifest =
            serde_json::from_str(&std::fs::read_to_string(dir.join(MANIFEST)).unwrap()).unwrap();
        m.pid = 999_999_999;
        // named as no copy of ours is
        let retired = format!("Part1-1.{}", crate::files::FREECAD_EXTENSION);
        std::fs::rename(dir.join(&m.documents[0].autosave), dir.join(&retired)).unwrap();
        m.documents[0].autosave = retired.clone();
        std::fs::write(dir.join(MANIFEST), serde_json::to_string(&m).unwrap()).unwrap();
        let copy = dir.join(&retired);
        drop(first);

        let mut s = crate::files::tests::state();
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        assert_eq!(s.files.recovery.offer.len(), 1, "offered");
        let docs = s.documents.len();
        run(&mut s, "file.recover", Value::Null).unwrap();
        assert_eq!(s.documents.len(), docs, "nothing opened");
        let t = s
            .toasts
            .iter()
            .find(|t| t.title == "Part1 could not be recovered")
            .expect("said");
        let detail = t.detail.as_ref().map(ToString::to_string).unwrap();
        assert!(
            detail.starts_with(crate::files::freecad_words(&copy).english().as_str())
                && detail.contains("Its autosave is in"),
            "{detail}"
        );
        assert!(copy.is_file(), "kept");
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        assert_eq!(s.files.recovery.offer.len(), 1, "when you next open");
        drop(s);
        let _ = std::fs::remove_dir_all(root);
    }

    /// An autosave is a copy written with no view, so what the engine
    /// hides in it says nothing of what the app showed (a body's state at
    /// a rolled-back bar is one): recovered, the part shows as its view
    /// says, never as an opened file whose visibility FreeCAD's GUI
    /// changed.
    #[test]
    fn a_recovered_part_shows_as_it_was_not_as_the_engine_hid_it() {
        let root = scratch("recovered-visibility");
        let mut first = state();
        run(&mut first, "debug.recovery_root", json!({ "dir": root })).unwrap();
        new_sketch(&mut first);
        run(&mut first, "debug.autosave", Value::Null).unwrap();
        first.settle();
        let dir = first.files.recovery.session.clone().unwrap();
        let mut m: Manifest =
            serde_json::from_str(&std::fs::read_to_string(dir.join(MANIFEST)).unwrap()).unwrap();
        m.pid = 999_999_999;
        std::fs::write(dir.join(MANIFEST), serde_json::to_string(&m).unwrap()).unwrap();
        // the copy as the engine leaves it with the bar rolled back: a
        // body at the bar whose state object is hidden (the mock builds no
        // solids; its file is JSON)
        let copy = dir.join(&m.documents[0].autosave);
        let mut file: Value =
            serde_json::from_str(&std::fs::read_to_string(&copy).unwrap()).unwrap();
        file["tree"]["part"]["bodies"] = json!([{
            "name": "Cut", "id": "Extrude", "label": "Body1", "kind": "solid", "visible": true
        }]);
        file["tree"]["objects"]["Cut"] = json!({
            "name": "Cut", "label": "Cut", "kind": { "kind": "other", "detail": "Cut" },
            "visible": false, "status": { "state": "ok" }, "feature": null, "shape": true
        });
        std::fs::write(&copy, file.to_string()).unwrap();
        drop(first);

        let mut s = state();
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        run(&mut s, "file.recover", Value::Null).unwrap();
        let d = s.active().unwrap();
        assert!(s.has_unsaved_work(d), "recovered");
        assert_eq!(d.bodies().len(), 1);
        let key = crate::part_state::body_key(&cad_core::ids::ObjectName::from("Extrude"));
        assert!(!d.hidden.contains(&key), "shown, as it was when autosaved");
        let _ = std::fs::remove_dir_all(root);
    }

    /// Stops the engine as a crash would and waits for what follows: a
    /// new one opening the parts again, or none.
    fn crash(s: &mut AppState) {
        let before = s.files.recovery.restarts();
        run(s, "debug.kill_kernel", Value::Null).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.files.recovery.restarts() == before
            && !matches!(s.kernel_status, crate::app_state::KernelStatus::Down(_))
            && Instant::now() < deadline
        {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        s.settle();
    }

    /// Three times in five minutes, and a fourth stop
    /// left the engine down with nothing said but the status dot, every
    /// command failing, no way to start it, and Don't Save wiping the
    /// autosaves.
    #[test]
    fn an_engine_that_keeps_stopping_is_left_down_with_restart_and_its_autosaves_kept() {
        use crate::app_state::KernelStatus;
        let mut s = state();
        let root = scratch("keeps-stopping");
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        new_sketch(&mut s);
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        for n in 1..=RESTARTS {
            crash(&mut s);
            assert_eq!(s.files.recovery.restarts(), n);
            assert!(s.kernel_status.running(), "started again: {n}");
        }
        crash(&mut s);
        let KernelStatus::Down(down) = s.kernel_status.clone() else {
            panic!("not left down: {:?}", s.kernel_status);
        };
        assert!(!down.start_failed, "no card: a toast says it");
        let toast = s.toasts.last().unwrap().clone();
        assert_eq!(toast.title, "The engine stopped repeatedly");
        assert_eq!(s.toasts.len(), 1, "in place of the toasts of each restart");
        assert_eq!(
            toast.actions,
            vec![(
                cad_words::Text::verbatim("Restart"),
                "engine.restart",
                Value::Null
            )]
        );
        assert!(toast.raw.is_some(), "the pipe's words, behind Details");
        assert!(!toast.title.contains("buffer") && !toast.detail.unwrap().contains("buffer"));
        run(&mut s, "toast.details", json!({ "id": toast.id })).unwrap();
        assert!(s.toasts.last().unwrap().raw_open);
        // what is asked of it meanwhile says why it does nothing
        assert!(run(&mut s, "file.save", json!({ "path": root.join("P.vola") })).is_ok());
        let said = s.toasts.last().unwrap();
        assert_eq!(said.title, "Part1 was not saved");
        assert_eq!(
            said.detail.as_ref().map(ToString::to_string).as_deref(),
            Some(crate::engine::NOT_RUNNING.text())
        );
        assert_eq!(
            run(&mut s, "file.quit", json!({ "save": true })),
            Err(crate::files::NOTHING_SAVED.into())
        );
        // Restart: a real command, in the palette too
        assert_eq!(
            s.commands.get("engine.restart").unwrap().category,
            cad_commands::Category::Window
        );
        run(&mut s, "engine.restart", Value::Null).unwrap();
        assert!(s.kernel_status.running());
        assert!(
            !s.toasts
                .iter()
                .any(|t| t.title == "The engine stopped repeatedly"),
            "its toast went"
        );
        let d = s.active().unwrap();
        assert_eq!(
            d.state.part.as_ref().unwrap().features.len(),
            1,
            "the part again, from its autosave"
        );
        assert_eq!(s.files.recovery.restarts(), 0, "counted afresh");
        assert_eq!(
            run(&mut s, "engine.restart", Value::Null),
            Err(cad_words::Text::verbatim("The engine is running"))
        );
        // down again, Quit keeps what was autosaved for the next launch
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        for _ in 0..=RESTARTS {
            crash(&mut s);
        }
        assert!(matches!(s.kernel_status, KernelStatus::Down(_)));
        let dir = s.files.recovery.session.clone().unwrap();
        run(&mut s, "file.quit", json!({ "discard": true })).unwrap();
        s.clean_exit();
        assert!(dir.join(MANIFEST).is_file(), "kept for the next launch");
        assert_eq!(crashed_sessions(&root, None).len(), 0, "this process lives");
        // And once it has quit, the next launch offers them
        // (its pid still running here: the lock it held says it stopped)
        drop(s);
        let offered = crashed_sessions(&root, None);
        assert_eq!(offered.len(), 1, "offered at the next launch");
        assert_eq!(offered[0].0, dir);
        let _ = std::fs::remove_dir_all(root);
    }

    /// The session's manifest, its process said to be gone (999999999),
    /// as one that stopped leaves it.
    fn as_if_stopped(dir: &Path) -> Manifest {
        let mut m: Manifest =
            serde_json::from_str(&std::fs::read_to_string(dir.join(MANIFEST)).unwrap()).unwrap();
        m.pid = 999_999_999;
        std::fs::write(dir.join(MANIFEST), serde_json::to_string(&m).unwrap()).unwrap();
        m
    }

    /// Recover deleted a session's folder once its jobs
    /// were through, a copy that did not open with it, the work in it lost
    /// for good. Now a copy goes once open; one that did not open stays in
    /// its folder, offered again, a toast saying where.
    #[test]
    fn a_copy_that_does_not_open_is_kept_and_said_where() {
        let root = scratch("recover-kept");
        let mut first = state();
        run(&mut first, "debug.recovery_root", json!({ "dir": root })).unwrap();
        new_sketch(&mut first);
        run(&mut first, "file.new", Value::Null).unwrap();
        new_sketch(&mut first);
        run(&mut first, "debug.autosave", Value::Null).unwrap();
        first.settle();
        let dir = first.files.recovery.session.clone().unwrap();
        drop(first);
        let m = as_if_stopped(&dir);
        assert_eq!(m.documents.len(), 2);
        // Part2's copy cut short, as a disk full or a crash mid-write
        // leaves it
        let bad = m.documents.iter().find(|a| a.label == "Part2").unwrap();
        let good = m.documents.iter().find(|a| a.label == "Part1").unwrap();
        let good_copy = std::fs::read(dir.join(&good.autosave)).unwrap();
        std::fs::write(dir.join(&bad.autosave), "{\"format\":\"cad-mo").unwrap();

        let mut s = state();
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        assert_eq!(s.files.recovery.offer.len(), 1);
        run(&mut s, "file.recover", Value::Null).unwrap();
        assert!(
            s.documents.iter().any(|d| d.state.label == "Part1"),
            "the good copy opened"
        );
        assert!(!s.documents.iter().any(|d| d.state.label == "Part2"));
        // the copy that opened went; the one that did not stayed, its
        // folder's manifest naming it alone
        assert!(!dir.join(&good.autosave).exists());
        assert!(dir.join(&bad.autosave).is_file(), "kept");
        let left: Manifest =
            serde_json::from_str(&std::fs::read_to_string(dir.join(MANIFEST)).unwrap()).unwrap();
        assert_eq!(left.documents, vec![bad.clone()]);
        assert_eq!(left.pid, 999_999_999, "still the session that stopped");
        let toast = s
            .toasts
            .iter()
            .find(|t| t.title == "Part2 could not be recovered")
            .expect("said");
        let detail = toast.detail.as_ref().map(ToString::to_string).unwrap();
        assert!(
            detail.contains(&dir.display().to_string()) && detail.contains("when you next open"),
            "{detail}"
        );
        assert_eq!(
            toast.file.as_deref(),
            Some(dir.join(&bad.autosave).as_path())
        );
        assert!(s.files.recovery.recovering.is_empty());
        // offered again at the next launch, with only what is left
        let again = crashed_sessions(&root, None);
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].1.documents.len(), 1);
        // mended, it opens: the folder goes with its last copy
        std::fs::write(dir.join(&bad.autosave), &good_copy).unwrap();
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        run(&mut s, "file.recover", Value::Null).unwrap();
        assert!(s.documents.iter().any(|d| d.state.label == "Part2"));
        assert!(!dir.exists(), "every copy opened: the folder went");
        let _ = std::fs::remove_dir_all(root);
    }

    /// A drawing's link to its part had its uid only once
    /// the drawing was saved, so after a crash a drawing of a part never
    /// saved found nothing and lost its part for good. The link carries
    /// the uid from the start: recovered, the drawing finds the recovered
    /// part, whichever copy the manifest lists first.
    #[test]
    fn a_drawing_of_a_part_never_saved_finds_it_when_both_are_recovered() {
        let root = scratch("recover-drawing");
        let mut first = state();
        run(&mut first, "debug.recovery_root", json!({ "dir": root })).unwrap();
        new_sketch(&mut first);
        let uid = first.active().unwrap().state.uid.clone();
        assert!(uid.is_some());
        run(&mut first, "drawing.new_from_part", Value::Null).unwrap();
        run(
            &mut first,
            "drawing.new_dialog",
            json!({ "views": "empty" }),
        )
        .unwrap();
        run(&mut first, "drawing.create", Value::Null).unwrap();
        assert_eq!(
            first.drawing().unwrap().drawing.models[0].uid,
            uid,
            "from the start"
        );
        run(
            &mut first,
            "drawing.set",
            json!({ "target": "settings", "prop": "precision", "value": "2" }),
        )
        .unwrap();
        run(&mut first, "debug.autosave", Value::Null).unwrap();
        first.settle();
        let dir = first.files.recovery.session.clone().unwrap();
        drop(first);
        let mut m = as_if_stopped(&dir);
        assert_eq!(m.documents.len(), 2, "the part and its drawing");
        // the drawing's copy first, as a later change can list it
        m.documents.sort_by_key(|a| a.kind != KIND_DRAWING);
        std::fs::write(dir.join(MANIFEST), serde_json::to_string(&m).unwrap()).unwrap();

        let mut s = state();
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        run(&mut s, "file.recover", Value::Null).unwrap();
        s.settle();
        let part = s
            .documents
            .iter()
            .find(|d| d.state.uid == uid)
            .expect("the part recovered")
            .id;
        let e = s.drawings.first().expect("the drawing recovered");
        let linked = e.models.values().next().unwrap();
        assert!(!linked.missing, "its part found");
        assert_eq!(linked.doc, part);
        assert!(
            !s.toasts.iter().any(|t| t.title.contains("not found")),
            "nothing said lost"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// A session was taken for a running app's when
    /// any process had its pid, so after a reboot that gave the pid out
    /// again a crash's autosaves were never offered. A running app
    /// holds its folder's lock: a free lock is a session that stopped.
    #[test]
    fn a_session_that_stopped_is_told_by_its_lock_not_its_pid() {
        let root = scratch("lock");
        // a live session, its manifest naming a pid that is gone: its lock
        // is held, so it is not offered
        let mut live = state();
        run(&mut live, "debug.recovery_root", json!({ "dir": root })).unwrap();
        new_sketch(&mut live);
        run(&mut live, "debug.autosave", Value::Null).unwrap();
        let live_dir = live.files.recovery.session.clone().unwrap();
        assert!(live_dir.join(LOCK).is_file());
        as_if_stopped(&live_dir);
        assert!(crashed_sessions(&root, None).is_empty(), "it runs");
        // a session that stopped, its pid given to a running process since
        // (this one's parent): its lock is free, so it is offered
        #[cfg(unix)]
        let running = std::os::unix::process::parent_id();
        // Windows' std has no parent's id: a child waiting, ended with the test
        #[cfg(windows)]
        let waiting = {
            struct Ended(std::process::Child);
            impl Drop for Ended {
                fn drop(&mut self) {
                    let _ = self.0.kill();
                    let _ = self.0.wait();
                }
            }
            Ended(
                std::process::Command::new("cmd")
                    .args(["/C", "ping -n 120 127.0.0.1 >NUL"])
                    .spawn()
                    .unwrap(),
            )
        };
        #[cfg(windows)]
        let running = waiting.0.id();
        assert!(alive(running));
        let entry = Autosave {
            kind: "part".into(),
            label: "Part1".into(),
            file: None,
            inside: None,
            autosave: "Part1-1.vola".into(),
            at: 1,
        };
        let session = |name: &str, lock: bool| {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let m = Manifest {
                pid: running,
                documents: vec![entry.clone()],
            };
            std::fs::write(dir.join(MANIFEST), serde_json::to_string(&m).unwrap()).unwrap();
            std::fs::write(dir.join(&entry.autosave), "{}").unwrap();
            if lock {
                std::fs::write(dir.join(LOCK), "").unwrap();
            }
            dir
        };
        let rebooted = session("1-1", true);
        // one from before locks goes by its pid, running: not offered
        session("2-2", false);
        let offered: Vec<PathBuf> = crashed_sessions(&root, None)
            .into_iter()
            .map(|(d, _)| d)
            .collect();
        assert_eq!(offered, vec![rebooted]);
        // the live one quits: its lock goes with it, and it is offered
        drop(live);
        assert_eq!(crashed_sessions(&root, None).len(), 2);
        let _ = std::fs::remove_dir_all(root);
    }

    /// A failed autosave was one status-bar line, replaced
    /// by the next message: now a toast, once until one succeeds, naming
    /// the folder it was writing to.
    #[test]
    fn an_autosave_that_fails_is_said_once_with_its_folder() {
        let root = scratch("autosave-fails");
        // a file where its folder would go: the folder cannot be made
        let blocked = root.join("Recovery");
        std::fs::write(&blocked, "").unwrap();
        let mut s = state();
        run(&mut s, "debug.recovery_root", json!({ "dir": blocked })).unwrap();
        new_sketch(&mut s);
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        let said: Vec<_> = s
            .toasts
            .iter()
            .filter(|t| t.title == "Autosave failed")
            .cloned()
            .collect();
        assert_eq!(said.len(), 1);
        let detail = said[0].detail.as_ref().map(ToString::to_string).unwrap();
        assert!(detail.contains(&blocked.display().to_string()), "{detail}");
        assert!(said[0].raw.is_some(), "the system's words behind Details");
        new_sketch(&mut s);
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        // the engine's failure too: not said again
        s.apply_file(FileReply::AutosaveFailed {
            message: cad_words::Text::verbatim("The file could not be saved."),
            raw: None,
        });
        assert_eq!(
            s.toasts
                .iter()
                .filter(|t| t.title == "Autosave failed")
                .count(),
            1,
            "once"
        );
        // working again, a later failure is said again
        let good = root.join("Good");
        run(&mut s, "debug.recovery_root", json!({ "dir": good })).unwrap();
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        assert!(!s.files.recovery.failure_said);
        s.toasts.clear();
        s.apply_file(FileReply::AutosaveFailed {
            message: cad_words::Text::verbatim("The file could not be saved."),
            raw: None,
        });
        let t = s.toasts.last().unwrap();
        assert_eq!(t.title, "Autosave failed");
        let session = s.files.recovery.session.clone().unwrap();
        assert!(
            t.detail
                .as_ref()
                .map(ToString::to_string)
                .as_deref()
                .unwrap()
                .starts_with(&format!(
                    "The file could not be saved. It was saving to {}.",
                    session.display()
                )),
            "{:?}",
            t.detail
        );
        assert_eq!(
            t.file.as_deref(),
            Some(session.as_path()),
            "Reveal in Finder"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_stop_question_says_what_is_lost() {
        let q = |lost: Vec<(&str, Since)>| StopQuestion {
            task: "Building Mirror".into(),
            lost: lost.into_iter().map(|(l, s)| (l.to_owned(), s)).collect(),
        };
        let when = |at: u64| format!("at {at}");
        assert_eq!(
            q(vec![("Part1", Since::Autosave(12))]).sentence(when),
            "Changes to Part1 since its autosave at 12 have been lost."
        );
        assert_eq!(
            q(vec![("Bracket", Since::Saved(Some(9)))]).sentence(when),
            "Changes to Bracket since it was saved at 9 have been lost."
        );
        assert_eq!(
            q(vec![("Bracket", Since::Saved(None))]).sentence(when),
            "Changes to Bracket since it was last saved have been lost."
        );
        assert_eq!(
            q(vec![("Part2", Since::Never)]).sentence(when),
            "Part2 has never been saved or autosaved, so all of it has been lost."
        );
        assert_eq!(
            q(vec![
                ("Part1", Since::Never),
                ("Part2", Since::Autosave(1)),
                ("Glider", Since::Imported)
            ])
            .sentence(when),
            "Changes since the last save or autosave have been lost in Part1, Part2 and Glider."
        );
        // today a clock time, else a day
        let now = 1_792_100_000;
        assert!(said_when(now - 60, now).starts_with("at "));
        assert_eq!(
            said_when(now - 3 * 86_400, now).split(' ').next(),
            Some("on")
        );
    }

    /// The hold's Stop killed the engine at once, every
    /// change since the last autosave lost with no word before the click.
    /// Now it asks first where that loses work, saying what; Keep Waiting
    /// (Esc) lets the task run on, Stop stops it.
    #[test]
    fn stop_asks_first_when_restarting_the_engine_loses_work() {
        use crate::busy::{SHOW_AFTER, STOP_AFTER};
        let root = scratch("stop-asks");
        let mut s = state();
        // copies only when asked, so the test says when
        s.settings.autosave = false;
        run(&mut s, "debug.recovery_root", json!({ "dir": root })).unwrap();
        new_sketch(&mut s);
        run(&mut s, "debug.autosave", Value::Null).unwrap();
        // nothing lost yet: the copy is current
        assert!(s.stop_cost().is_empty());
        let at = s.files.recovery.saved[0].1.at;
        new_sketch(&mut s);
        assert_eq!(
            s.stop_cost(),
            vec![("Part1".to_owned(), Since::Autosave(at))]
        );
        // a task that never finishes holds the app, Stop offered
        let (release, wait) = crossbeam_channel::bounded::<()>(0);
        s.worker
            .submit_as(Task::named("Building Mirror"), move |_| {
                let _ = wait.recv();
                KernelReply::Closed
            });
        let t0 = Instant::now();
        s.tick(t0 + SHOW_AFTER);
        s.tick(t0 + SHOW_AFTER + STOP_AFTER);
        assert!(s.stop_offered());
        run_unsettled(&mut s, "task.stop");
        let q = s.stop_question.clone().expect("asked first");
        assert_eq!(q.task, "Building Mirror");
        assert!(
            s.stop_sentence(&q)
                .starts_with("Changes to Part1 since its autosave at "),
            "{}",
            s.stop_sentence(&q)
        );
        assert!(s.kernel_status.running(), "nothing stopped yet");
        // Esc keeps waiting, the hold's keys too
        assert!(s.held_key("escape", "escape"));
        assert_eq!(s.stop_question, None);
        assert_eq!(s.held_task(), Some("Building Mirror"));
        // asked again, Enter stops: the engine starts again
        run_unsettled(&mut s, "task.stop");
        assert!(s.stop_question.is_some());
        assert!(s.held_key("enter", "enter"));
        assert_eq!(s.stop_question, None);
        drop(release);
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.files.recovery.restarts() == 0 && Instant::now() < deadline {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        s.settle();
        assert_eq!(s.files.recovery.restarts(), 1, "stopped and started again");
        assert_eq!(features(&s), 1, "the part as autosaved");
        let _ = std::fs::remove_dir_all(root);
    }

    /// The task Stop asked about finishes by itself: the question goes.
    #[test]
    fn the_stop_question_goes_when_the_task_ends() {
        use crate::busy::{SHOW_AFTER, STOP_AFTER};
        let mut s = state();
        new_sketch(&mut s);
        assert_eq!(s.stop_cost(), vec![("Part1".to_owned(), Since::Never)]);
        let (release, wait) = crossbeam_channel::bounded::<()>(0);
        s.worker.submit_as(Task::named("Rebuilding"), move |_| {
            let _ = wait.recv();
            KernelReply::Closed
        });
        let t0 = Instant::now();
        s.tick(t0 + SHOW_AFTER);
        s.tick(t0 + SHOW_AFTER + STOP_AFTER);
        run_unsettled(&mut s, "task.stop");
        assert!(s.stop_question.is_some());
        release.send(()).unwrap();
        s.settle();
        assert_eq!(s.stop_question, None);
        assert_eq!(s.files.recovery.restarts(), 0);
        assert_eq!(features(&s), 1, "nothing lost");
    }

    /// Runs a command without waiting for the kernel (a task held).
    fn run_unsettled(s: &mut AppState, id: &str) {
        use cad_commands::CommandHandler;
        let spec = s.commands.get(id).unwrap().id;
        s.execute(spec, Value::Null).unwrap();
    }

    /// A job as the engine runs it, in flight when the engine stops:
    /// queued as `task`, it waits for the test, then asks the engine the
    /// part is in to open `path` and answers as Open's job does. (That
    /// engine: now no document is in the first, and an open
    /// asked through the pool would go to an engine not stopped. No real
    /// open goes to a part's engine since then either: an open stopping the
    /// engine new to it is not held here.)
    fn opening_when_it_stops(
        s: &mut AppState,
        task: Task,
        path: PathBuf,
        reply: impl FnOnce(PathBuf, cad_words::Text) -> KernelReply + Send + 'static,
    ) -> crossbeam_channel::Sender<()> {
        let (go, wait) = crossbeam_channel::bounded::<()>(1);
        let (running, began) = crossbeam_channel::bounded::<()>(1);
        let k = parts_engine(s);
        s.worker.submit_as(task, move |_| {
            let _ = running.send(());
            let _ = wait.recv();
            match block(k.doc_open(&path)) {
                Ok(_) => KernelReply::Closed,
                Err(e) => reply(path, human_text(&e)),
            }
        });
        // the engine is working on it before it stops
        began.recv_timeout(Duration::from_secs(5)).unwrap();
        go
    }

    /// The engine the part showing is in: its own client, not routed.
    fn parts_engine(s: &AppState) -> cad_kernel::KernelClient {
        let engine = crate::engines::engine_of(s.active().unwrap().id);
        s.worker
            .pool
            .as_ref()
            .and_then(|p| p.client(engine))
            .expect("the part's engine")
    }

    /// The engine the part is in stops under a job: the mock, told to stop
    /// by itself.
    fn stop_under(s: &mut AppState, go: crossbeam_channel::Sender<()>) {
        let client = parts_engine(s);
        block(client.shutdown()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !client.is_closed() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        let _ = go.send(());
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.files.recovery.restarts() == 0 && Instant::now() < deadline {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        s.settle();
    }

    /// A file whose open stopped the engine was never
    /// named, its reply dropped with the old engine's queue.
    #[test]
    fn the_open_that_stopped_the_engine_is_named() {
        let mut s = state();
        let path = scratch("open-stops").join("Bracket.vola");
        s.files.opening.push(path.clone());
        let go = opening_when_it_stops(
            &mut s,
            Task::named("Opening Bracket.vola"),
            path.clone(),
            |path, message| {
                KernelReply::Files(FileReply::OpenFailed {
                    path,
                    message,
                    gone: false,
                })
            },
        );
        stop_under(&mut s, go);
        assert_eq!(s.files.recovery.restarts(), 1, "was restarted");
        assert!(s.files.opening.is_empty(), "no longer opening");
        let titles: Vec<String> = s.toasts.iter().map(|t| t.title.to_string()).collect();
        assert_eq!(titles, ["Opening Bracket.vola stopped the engine"]);
        let toast = s.toasts.last().unwrap();
        assert!(
            toast
                .detail
                .as_ref()
                .map(ToString::to_string)
                .as_deref()
                .unwrap()
                .starts_with("The engine was restarted"),
            "{:?}",
            toast.detail
        );
    }

    #[test]
    fn a_save_the_engine_stopped_in_says_it_was_not_saved() {
        let mut s = state();
        let id = s.active().unwrap().id;
        let path = scratch("save-stops").join("Part1.vola");
        let go = opening_when_it_stops(
            &mut s,
            Task::Saving(Some(Target::Part(id))),
            path,
            move |_, message| {
                KernelReply::Files(FileReply::SaveFailed {
                    target: Target::Part(id),
                    message,
                    then: crate::files::Then::Nothing,
                })
            },
        );
        stop_under(&mut s, go);
        let titles: Vec<String> = s.toasts.iter().map(|t| t.title.to_string()).collect();
        assert_eq!(
            titles,
            ["Part1 was not saved, because the engine stopped while saving it"],
            "one toast, not a save's failure and a restart's"
        );
    }

    /// The app panicked at launch when its engine could
    /// not start. Now the window says why, with Quit and Try Again, and
    /// what was asked meanwhile is answered without it.
    #[test]
    fn an_engine_that_cannot_start_is_said_in_the_window_and_tried_again() {
        use crate::app_state::KernelStatus;
        let mut s = state();
        run(&mut s, "debug.engine", json!({ "fail": "missing" })).unwrap();
        let card = s.engine_card().expect("the card").clone();
        assert_eq!(
            card.reason,
            crate::engine::start_reason(&crate::engine::sample_failure("missing").unwrap())
        );
        assert!(
            card.details.contains(cad_brand::ENGINE_PROGRAM),
            "the raw text, for Details"
        );
        assert_eq!(s.kernel_status, KernelStatus::Down(card));
        assert!(!s.engine_details_open);
        run(&mut s, "engine.details", Value::Null).unwrap();
        assert!(s.engine_details_open);
        // asked of it meanwhile: answered without it, nothing held
        run(&mut s, "file.new", Value::Null).unwrap();
        assert_eq!(s.documents.len(), 1);
        assert_eq!(s.held_task(), None);
        // keys: Enter is Try Again
        assert!(s.engine_card_key("enter", "enter"));
        s.settle();
        assert!(s.kernel_status.running());
        assert!(s.engine_card().is_none() && !s.engine_details_open);
        assert_eq!(s.documents.len(), 1, "the part opened again");
        run(&mut s, "file.new", Value::Null).unwrap();
        assert_eq!(s.documents.len(), 2, "and the engine works");
    }

    /// The window opens before the engine has started;
    /// what is asked meanwhile waits for it, held by its name.
    #[test]
    fn what_is_asked_while_the_engine_starts_waits_for_it() {
        use crate::app_state::KernelStatus;
        let mut s = state();
        run(&mut s, "debug.engine", json!({ "start": "held" })).unwrap();
        assert_eq!(s.kernel_status, KernelStatus::Starting);
        assert!(!s.kernel_status.running());
        assert_eq!(
            s.engine_label(),
            crate::engine::STARTING_NOW.text(),
            "Settings says so"
        );
        let n = s.documents.len();
        // not settled: it waits for the engine
        {
            use cad_commands::CommandHandler;
            let id = s.commands.get("file.new").unwrap().id;
            s.execute(id, Value::Null).unwrap();
        }
        let t0 = Instant::now();
        s.tick(t0 + crate::busy::SHOW_AFTER);
        assert_eq!(s.held_task(), Some(crate::engine::STARTING.text()));
        assert_eq!(s.documents.len(), n, "waiting");
        run(&mut s, "debug.engine", json!({ "start": "release" })).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.documents.len() == n && Instant::now() < deadline {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(s.kernel_status.running());
        assert_eq!(s.documents.len(), n + 1, "made once it started");
        // Stop while it starts: it stops, and the card says so
        run(&mut s, "debug.engine", json!({ "start": "held" })).unwrap();
        s.kill_kernel();
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.engine_card().is_none() && Instant::now() < deadline {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            s.engine_card().map(|d| d.reason.english()),
            Some("The engine was stopped while starting.".to_owned())
        );
    }

    #[test]
    fn ago_says_how_long_in_words() {
        assert_eq!(ago(100, 110), "just now");
        assert_eq!(ago(0, 600), "10 min ago");
        assert_eq!(ago(0, 7200), "2 h ago");
        assert_eq!(ago(0, 86_400 * 3), "3 days ago");
    }
}
