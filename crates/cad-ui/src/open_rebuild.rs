//! A part that rebuilds as it opens: its tab opens on the geometry its
//! file kept, drawn see-through with a tag, while the engine builds what
//! is out of date (`doc.rebuild`). The Features panel marks each feature
//! it builds (waiting, building, built), the hold's pill says why and how
//! far, and when it finishes a card says so: for two seconds, or until
//! closed when a feature failed. Closing the tab, or Stop, drops the
//! rebuild at once (`AppState::stop_open_rebuild`).
//!
//! Every other rebuild the app holds for (Rebuild, Undo, a tool's OK, a
//! variable, a configuration shown, Suppress) shows the same once the hold
//! shows ([`Kind::Held`]): the engine says how far any rebuild of a part is
//! once it runs long, the hold's pill becomes the rebuild's, with the held
//! task's name and the hold's own Stop, the rows are marked, and a card
//! says what failed. Nothing is see-through: the part is not as saved.
//!
//! No GPUI: the state and its words, read by the views.

use cad_protocol::methods::doc::RebuildDue;
use cad_protocol::methods::events::RebuildProgress;
use cad_words::ui::open_rebuild as words;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// How long the card saying it finished stays, when nothing failed.
pub const DONE_FOR: Duration = Duration::from_secs(2);

/// The tag in the view's corner while the saved geometry shows.
pub const AS_SAVED: cad_words::Msg = words::AS_SAVED_NOT_REBUILT_YET;

/// Where a feature of the part is in the rebuild (its row's mark).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Waiting,
    Building,
    Built,
}

/// Which rebuild it is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// As the part opened (`doc.rebuild`): what its file kept shows,
    /// see-through, and nothing of the part is taken until it ends.
    Opening,
    /// One the app holds for: shown only while the hold
    /// is, which says what waits and offers its own Stop.
    Held {
        /// The features failing as it began: a card names only those it
        /// broke, as the status bar does (`take_tree`).
        failing_before: BTreeSet<String>,
    },
}

/// How the rebuild ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    pub at: Instant,
    pub took: Duration,
    /// The features of those it built that failed, by label.
    pub failed: Vec<String>,
    /// The same, by object name: what Show selects.
    pub failed_objects: Vec<String>,
}

/// A part rebuilding: as it opened, or held for ([`Kind`]).
#[derive(Clone, Debug)]
pub struct Rebuild {
    pub kind: Kind,
    /// Its marks, pill and card show: as it opens from the start, a held
    /// one once the hold shows, so an ordinary edit marks and scrolls
    /// nothing.
    pub shown: bool,
    /// What it builds, by object name, in timeline order.
    pub due: Vec<String>,
    pub total: u32,
    pub built: BTreeSet<String>,
    pub building: BTreeSet<String>,
    pub started: Instant,
    /// The pill's second line: why it rebuilds (as it opens).
    pub reason: String,
    /// The feature building last said, first in timeline order: a held
    /// rebuild's second line ("Now building Fillet3").
    pub latest: Option<String>,
    /// Its file kept geometry to show meanwhile.
    pub saved: bool,
    pub finished: Option<Finished>,
    /// Clicks on what waits for it, each pulsing its pill.
    pub pulse: u32,
    /// `doc.rebuild` has been sent (once its saved geometry is in).
    pub sent: bool,
    /// The Features panel's row last scrolled into sight for it: the one
    /// building, then one that failed; scrolled again only when it changes,
    /// so a scroll away is left alone.
    pub followed: std::cell::RefCell<Option<String>>,
}

impl Rebuild {
    /// What `due` says the part `file` (its file's name) must build.
    pub fn new(due: &RebuildDue, file: &str, now: Instant) -> Self {
        Rebuild {
            kind: Kind::Opening,
            shown: true,
            latest: None,
            total: due.objects.len() as u32,
            due: due.objects.clone(),
            built: BTreeSet::new(),
            building: BTreeSet::new(),
            started: now,
            reason: reason(due, file),
            saved: due.saved,
            finished: None,
            pulse: 0,
            sent: false,
            followed: std::cell::RefCell::default(),
        }
    }

    /// A rebuild the app holds for, asked at `asked`, as the engine first
    /// says it; `failing` the features failing before.
    pub fn held(p: &RebuildProgress, asked: Instant, failing: BTreeSet<String>) -> Self {
        let mut r = Rebuild {
            kind: Kind::Held {
                failing_before: failing,
            },
            shown: false,
            latest: None,
            due: vec![],
            total: 0,
            built: BTreeSet::new(),
            building: BTreeSet::new(),
            started: asked,
            reason: String::new(),
            saved: false,
            finished: None,
            pulse: 0,
            sent: true,
            followed: std::cell::RefCell::default(),
        };
        r.heard(p);
        r
    }

    /// As the part opened (else held for).
    pub fn opening(&self) -> bool {
        self.kind == Kind::Opening
    }

    /// Still building.
    pub fn running(&self) -> bool {
        self.finished.is_none()
    }

    /// Rebuilding as the part opened, not finished: the part takes nothing
    /// until it is.
    pub fn opening_running(&self) -> bool {
        self.opening() && self.running()
    }

    /// What the engine said of it (`doc.progress`). A held rebuild's list
    /// is the engine's: what it builds, which another rebuild under the
    /// same hold replaces.
    pub fn heard(&mut self, p: &RebuildProgress) {
        if !self.running() {
            return;
        }
        if !self.opening() && !p.planned.is_empty() {
            self.due = p.planned.clone();
        }
        self.total = p.total;
        self.built = p.built.iter().cloned().collect();
        self.building = p.building.iter().cloned().collect();
        if let Some(now) = self.due.iter().find(|d| self.building.contains(*d)) {
            self.latest = Some(now.clone());
        }
    }

    /// Objects built so far.
    pub fn done(&self) -> u32 {
        (self.built.len() as u32).min(self.total)
    }

    /// How far, 0 to 1.
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            return if self.running() { 0.0 } else { 1.0 };
        }
        self.done() as f32 / self.total as f32
    }

    /// The engine last said it had built all it set out to: else it was
    /// stopped, or its job failed or went with its engine, and a held
    /// rebuild says nothing of how it ended.
    pub fn complete(&self) -> bool {
        self.total > 0 && self.done() >= self.total
    }

    /// "18 of 45".
    pub fn count_line(&self) -> String {
        words::done_of_total(&self.done(), &self.total).to_string()
    }

    /// A held rebuild's second line, each feature by `label`: "Now
    /// building Fillet3", "… and 2 more" when others build beside it.
    pub fn now_line(&self, label: impl Fn(&str) -> String) -> Option<String> {
        let latest = self.latest.as_deref()?;
        let more = self.building.iter().filter(|b| *b != latest).count();
        Some(match more {
            0 => words::now_building_latest(&label(latest)).to_string(),
            n => words::now_building_latest_and_n_more(&label(latest), &n).to_string(),
        })
    }

    /// Object `name`'s mark while it builds; none for what it does not
    /// build, and for everything once it has finished.
    pub fn mark(&self, name: &str) -> Option<Mark> {
        if !self.running() || !self.shown {
            return None;
        }
        if self.built.contains(name) {
            Some(Mark::Built)
        } else if self.building.contains(name) {
            Some(Mark::Building)
        } else if self.due.iter().any(|d| d == name) {
            Some(Mark::Waiting)
        } else {
            None
        }
    }

    /// The first object building now, else the first still waiting: the
    /// row the Features panel keeps in view.
    pub fn current(&self) -> Option<&str> {
        self.due
            .iter()
            .find(|d| self.building.contains(*d))
            .or_else(|| self.due.iter().find(|d| !self.built.contains(*d)))
            .map(String::as_str)
    }

    /// It finished at `now`, with `failed` of what it built failing, each
    /// by object name and label.
    pub fn finish(&mut self, now: Instant, failed: Vec<(String, String)>) {
        let (failed_objects, failed) = failed.into_iter().unzip();
        self.finished = Some(Finished {
            at: now,
            took: now.saturating_duration_since(self.started),
            failed,
            failed_objects,
        });
    }

    /// Whether the Features panel should scroll row `name` into sight for
    /// it: once each time the row it follows changes.
    pub fn follow(&self, name: &str) -> bool {
        let mut followed = self.followed.borrow_mut();
        if followed.as_deref() == Some(name) {
            return false;
        }
        *followed = Some(name.to_owned());
        true
    }

    /// The finished card has said what it had to: two seconds after it
    /// finished with nothing failed.
    pub fn said(&self, now: Instant) -> bool {
        self.finished
            .as_ref()
            .is_some_and(|f| f.failed.is_empty() && now.saturating_duration_since(f.at) >= DONE_FOR)
    }

    /// The finished card's title.
    pub fn finished_title(&self) -> Option<String> {
        let f = self.finished.as_ref()?;
        Some(match f.failed.len() {
            0 => {
                let secs = cad_words::Shown::new(format!("{:.1}", f.took.as_secs_f64()));
                words::rebuilt_in_as_secs_f64_s(secs).to_string()
            }
            1 => words::failed_failed_to_rebuild(&(f.failed[0])).to_string(),
            n => words::n_features_failed_to_rebuild(&n).to_string(),
        })
    }
}

/// Why a part rebuilds as it opens: the geometry engine it upgrades from
/// and to, whatever kinds changed.
pub fn reason(due: &RebuildDue, file: &str) -> String {
    if !due.saved {
        return words::file_has_no_saved_geometry(&file).to_string();
    }
    match due.built_by {
        Some(v) if v < due.engine => {
            words::upgrading_from_geometry_engine_v_v(&due.engine, &v).to_string()
        }
        // the same engine: what the file did not keep built (a feature
        // that failed when it was saved)
        Some(_) => words::file_did_not_keep_all_of(&file).to_string(),
        None => words::upgrading_from_an_earlier_geometry_engine(&due.engine).to_string(),
    }
}
