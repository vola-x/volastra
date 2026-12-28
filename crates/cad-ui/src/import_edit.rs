//! Import while it runs: the file it reads, what it makes a
//! body of, its options, the bodies the file holds as they come in and
//! which are ticked, and how far the read is. GPUI-free. Import is a
//! modelling tool (`feature_ops::Op::Import`), so its session, its
//! preview, Enter and Esc are the feature tool's; its panel is
//! `feature_overlay::import_panel`, its commands `app_import`.
//!
//! One ordinary feature in any part that makes every body the file holds.
//! Running it opens a file browser, then the panel: the file, "Make a body
//! of" Each solid / Each part, the options (hidden parts, loose faces sewn
//! into solids), and the bodies found, each ticked, an All tick, a click on
//! one in the view ticks or unticks it. While the file is read the panel
//! says how far ("Loading bodies… 12 of 40") and the bodies show as they
//! come; Esc stops it. Reopened, its bodies are ticked or unticked and its
//! options changed; the features after it wait until OK.
//!
//! Update from File: the file read anew
//! from where it was read (or where the user found it), its progress shown
//! as the first read's; the bodies found again keep their ticks, a new one
//! comes in ticked; what happened is said in plain words (`said`). From
//! the tree's menu or the palette it is kept by itself once read
//! (`keep_when_read`), as File > Open's Import is: one undo step.

use crate::tool_words::ImportMake;
use cad_core::document::BodyKind;
use cad_core::ids::ObjectName;
use cad_protocol::methods::events::{FeatureProgress, ProgressPhase};
use cad_protocol::methods::feature::{FeatureResult, FoundBody, ImportFile, ImportUpdate};
use cad_words::ui::import_edit as words;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// How far an Import's build is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// Reading the file: how much of it, when the engine says.
    Reading(Option<f64>),
    /// Making the bodies the read found: `done` of `total`.
    Bodies { done: u32, total: u32 },
    /// Read and made: `found` is everything the file holds.
    Done,
}

/// The All tick: every body ticked, none, or some.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ticks {
    All,
    Some,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportOp {
    /// Where it is read from (kept for Update from File).
    pub path: PathBuf,
    /// The file as the part keeps it: its name and size.
    pub file: ImportFile,
    pub make: ImportMake,
    /// Parts the file hides are read too.
    pub hidden: bool,
    /// Loose faces sewn into solids where they close.
    pub sew: bool,
    /// Every body the file holds, in its order, as they come.
    pub found: Vec<FoundBody>,
    /// The bodies unticked, by the file's names for them.
    pub skip: BTreeSet<String>,
    /// What its box on its contract last held: the bodies it keeps, by
    /// their objects (`keep_only` applies only what the box changed).
    pub boxed: BTreeSet<ObjectName>,
    pub progress: Progress,
    /// Started by File > Open: it finishes by itself once it has read
    /// the file, as opening one does.
    pub opening: bool,
    /// Reopened with features after it: they wait until OK.
    pub downstream: bool,
    /// The part had no bodies when it started: the view fits the bodies
    /// as they come.
    pub fit: bool,
    /// Update from File asked: the next build reads the file at `path`
    /// anew (its call's `update_from_file`); cleared once sent.
    pub update_from_file: bool,
    /// Update from File from the tree's menu or the palette: kept by
    /// itself once read, as File > Open's is.
    pub keep_when_read: bool,
    /// What the last Update from File did, said in the panel and, once
    /// kept, in the status bar.
    pub updated: Option<ImportUpdate>,
    /// The name its file goes by where its own says nothing: a PDM
    /// part's title and version, its file being the cache's
    /// (`AppState::name_import`).
    pub shown: Option<String>,
    /// An algorithmic part's set of arguments as asked: sent
    /// in its call; what the set is and comes to is `file.algo`, the engine's.
    pub arguments: BTreeMap<String, serde_json::Value>,
}

impl ImportOp {
    /// It imports a CAD part (a part's file, or the PDM's cache's
    /// `item.vola`), whose bodies come as the part saved them: STEP's
    /// choices (what a body is made of, hidden parts, sewing) are not its.
    /// By its name, for the panel's choices: the engine reads the file by
    /// what it holds (`cad_features::import::is_cad`).
    pub fn of_part(&self) -> bool {
        crate::files::is_document(&self.path) || self.of_script()
    }

    /// It imports an algorithmic part: the bodies a set of
    /// its script's arguments makes, the set its panel's Arguments.
    pub fn of_script(&self) -> bool {
        self.file.algo.is_some()
            || self
                .path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case(cad_brand::algo_ext!()))
    }

    /// Another set of its script's arguments: read again.
    pub fn set_arguments(&mut self, values: BTreeMap<String, serde_json::Value>) -> bool {
        let changed = values != self.arguments;
        self.reread(changed, |s| s.arguments = values)
    }

    /// What its file is called here: [`Self::shown`], else the file's name; of
    /// one that stands for a step of another program's file, the step's, as it
    /// has no file of its own.
    pub fn name(&self) -> &str {
        let name = self.shown.as_deref().unwrap_or(&self.file.name);
        match name.rsplit_once('.') {
            Some((step, _)) if self.file.fixed.is_some() => step,
            _ => name,
        }
    }

    /// A new Import of the file at `path` (`size` bytes).
    pub fn new(path: PathBuf, size: u64, opening: bool) -> Self {
        let name = file_name(&path);
        Self {
            path,
            file: ImportFile {
                name,
                size,
                skipped: vec![],
                algo: None,
                fixed: None,
            },
            make: ImportMake::Solid,
            hidden: true,
            sew: false,
            found: vec![],
            skip: BTreeSet::new(),
            boxed: BTreeSet::new(),
            progress: Progress::Reading(None),
            opening,
            downstream: false,
            fit: false,
            update_from_file: false,
            keep_when_read: false,
            updated: None,
            shown: None,
            arguments: BTreeMap::new(),
        }
    }

    /// An existing Import reopened from its call (`feature.get`'s): its file and how it read it, the bodies its
    /// call does not keep unticked, by the file's names for them.
    pub fn editing_call(
        call: &cad_protocol::methods::feature::ToolCall,
        found: &[FoundBody],
        file: Option<&ImportFile>,
    ) -> Option<Self> {
        let tool = &cad_tools::IMPORT;
        let path = PathBuf::from(call.text("file")?);
        let kept: BTreeSet<&str> = call
            .input("bodies")
            .iter()
            .map(|p| p.object.as_str())
            .collect();
        let file = file.cloned().unwrap_or_else(|| ImportFile {
            name: file_name(&path),
            size: 0,
            skipped: vec![],
            algo: None,
            fixed: None,
        });
        let arguments = call
            .text("arguments")
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default();
        Some(Self {
            path,
            file,
            make: if call.chosen(tool, "make") == Some("part") {
                ImportMake::Part
            } else {
                ImportMake::Solid
            },
            hidden: call.is_on(tool, "hidden"),
            sew: call.is_on(tool, "sew"),
            found: found.to_vec(),
            skip: found
                .iter()
                .filter(|b| !kept.contains(b.object.as_str()))
                .map(|b| b.name.clone())
                .collect(),
            boxed: BTreeSet::new(),
            progress: Progress::Done,
            opening: false,
            downstream: false,
            fit: false,
            update_from_file: false,
            keep_when_read: false,
            updated: None,
            shown: None,
            arguments,
        })
    }

    /// What it builds, as its call: its file and how
    /// it reads it, the bodies it keeps by their lasting names (none yet
    /// on its first read: every body it finds), Update from File.
    pub fn call(&self) -> cad_protocol::methods::feature::ToolCall {
        use cad_protocol::methods::feature::{PickRef, ToolCall};
        ToolCall::of(&cad_tools::IMPORT)
            .with_text("file", &self.path.to_string_lossy())
            .with_choice(
                "make",
                if self.make == ImportMake::Part {
                    "part"
                } else {
                    "solid"
                },
            )
            .with_switch("hidden", self.hidden)
            .with_switch("sew", self.sew)
            .with_switch("update_from_file", self.update_from_file)
            .with_text(
                "arguments",
                &if self.of_script() {
                    serde_json::to_string(&self.arguments).unwrap_or_default()
                } else {
                    String::new()
                },
            )
            .with_picks(
                "bodies",
                self.found
                    .iter()
                    .filter(|b| !self.skip.contains(&b.name))
                    .map(|b| PickRef::whole(b.object.clone())),
            )
    }

    /// Update from File: the next build reads the file anew, from `path`
    /// when the user found it elsewhere (it is remembered there), else
    /// from where it was read. Its bodies come in again as they did.
    pub fn ask_update(&mut self, path: Option<PathBuf>) {
        if let Some(path) = path {
            self.file.name = file_name(&path);
            self.file.size = std::fs::metadata(&path).map_or(0, |m| m.len());
            self.path = path;
        }
        self.update_from_file = true;
        self.updated = None;
        self.progress = Progress::Reading(None);
    }

    /// What Update from File did, as the panel and the status bar say it.
    pub fn update_line(&self) -> Option<cad_words::Text> {
        self.updated.as_ref().map(said)
    }

    /// Reading the file or making its bodies: nothing to finish yet.
    pub fn loading(&self) -> bool {
        self.progress != Progress::Done
    }

    /// What the engine reported (`feature.progress`): how far the read
    /// is, then each body as it is made.
    pub fn heard(&mut self, p: &FeatureProgress) {
        match p.phase {
            ProgressPhase::Reading => {
                if !matches!(self.progress, Progress::Reading(_)) {
                    // read again (an option changed): its bodies come anew
                    self.found.clear();
                }
                let before = match self.progress {
                    Progress::Reading(f) => f,
                    _ => None,
                };
                self.progress = Progress::Reading(p.fraction.or(before));
            }
            ProgressPhase::Bodies => {
                let total = p.total.unwrap_or(0);
                let done = p.done.unwrap_or(0);
                if done == 0 {
                    self.found.clear();
                }
                if let Some(body) = &p.body {
                    let mut body = body.clone();
                    body.ticked = !self.skip.contains(&body.name);
                    match self.found.iter_mut().find(|b| b.name == body.name) {
                        Some(b) => *b = body,
                        None => self.found.push(body),
                    }
                }
                self.progress = Progress::Bodies { done, total };
            }
        }
    }

    /// A build came back: the bodies as the file holds them, the file.
    pub fn built(&mut self, result: &FeatureResult) {
        self.update_from_file = false;
        if let Some(u) = &result.updated {
            // read anew: the engine's ticks are the truth (a body renamed
            // keeps its tick under its new name; a new one comes ticked)
            self.updated = Some(u.clone());
            self.skip = result
                .found
                .iter()
                .filter(|b| !b.ticked)
                .map(|b| b.name.clone())
                .collect();
        }
        if !result.found.is_empty() {
            self.found = result.found.clone();
            // what the engine made is what is ticked, but for what was
            // unticked since the build went out
            for b in &mut self.found {
                b.ticked = !self.skip.contains(&b.name);
            }
        }
        if let Some(file) = &result.file {
            self.file = file.clone();
        }
        self.progress = Progress::Done;
    }

    /// Ticks or unticks a body; whether anything changed.
    pub fn toggle(&mut self, name: &str) -> bool {
        let Some(b) = self.found.iter_mut().find(|b| b.name == name) else {
            return false;
        };
        b.ticked = !b.ticked;
        if b.ticked {
            self.skip.remove(name);
        } else {
            self.skip.insert(name.to_owned());
        }
        true
    }

    /// A pick in the view: the body whose object (a body's id, or one it
    /// leaves out) was picked, ticked or unticked.
    pub fn toggle_object(&mut self, object: &ObjectName) -> bool {
        match self.found.iter().find(|b| &b.object == object) {
            Some(b) => {
                let name = b.name.clone();
                self.toggle(&name)
            }
            None => false,
        }
    }

    /// What its box on its contract holds: the bodies it keeps,
    /// by their objects, as last put there (`tool_bind::import_ticked`).
    pub fn set_boxed(&mut self, kept: std::collections::BTreeSet<ObjectName>) {
        self.boxed = kept;
    }

    /// Its box changed to `kept` (a click in the view kept a body or left
    /// one out): what it took out unticked, what it put in ticked, and only
    /// those, so a body still coming in as the file is read keeps its tick.
    /// Whether anything changed.
    pub fn keep_only(&mut self, kept: &std::collections::BTreeSet<ObjectName>) -> bool {
        let before = self.skip.clone();
        for b in &mut self.found {
            let was = self.boxed.contains(&b.object);
            let is = kept.contains(&b.object);
            if was == is {
                continue;
            }
            b.ticked = is;
            if is {
                self.skip.remove(&b.name);
            } else {
                self.skip.insert(b.name.clone());
            }
        }
        self.boxed = kept.clone();
        before != self.skip
    }

    /// The All tick: every body ticked, or none.
    pub fn set_all(&mut self, on: bool) -> bool {
        let before = self.skip.clone();
        if on {
            self.skip.clear();
        } else {
            self.skip = self.found.iter().map(|b| b.name.clone()).collect();
        }
        for b in &mut self.found {
            b.ticked = on;
        }
        before != self.skip
    }

    pub fn ticks(&self) -> Ticks {
        let on = self.ticked();
        if on == self.found.len() {
            Ticks::All
        } else if on == 0 {
            Ticks::None
        } else {
            Ticks::Some
        }
    }

    /// How many bodies are ticked.
    pub fn ticked(&self) -> usize {
        self.found.iter().filter(|b| b.ticked).count()
    }

    /// What it makes a body of. A change reads the file again; whether
    /// anything changed.
    pub fn set_make(&mut self, make: ImportMake) -> bool {
        self.reread(self.make != make, |s| s.make = make)
    }

    pub fn set_hidden(&mut self, on: bool) -> bool {
        self.reread(self.hidden != on, |s| s.hidden = on)
    }

    pub fn set_sew(&mut self, on: bool) -> bool {
        self.reread(self.sew != on, |s| s.sew = on)
    }

    fn reread(&mut self, changed: bool, set: impl FnOnce(&mut Self)) -> bool {
        if changed {
            set(self);
            self.progress = Progress::Reading(None);
        }
        changed
    }

    /// The body an object of the engine holds, by the file's name.
    pub fn name_of(&self, object: &ObjectName) -> Option<&str> {
        self.found
            .iter()
            .find(|b| &b.object == object)
            .map(|b| b.name.as_str())
    }

    /// How many bodies the read found, when it has said (`total`), else
    /// those seen so far.
    pub fn total(&self) -> usize {
        match self.progress {
            Progress::Bodies { total, .. } => (total as usize).max(self.found.len()),
            _ => self.found.len(),
        }
    }

    /// "Loading bodies… 12 of 40" and how much of the bar it fills;
    /// "Reading sailplane.step…" while the engine reads.
    pub fn progress_line(&self) -> Option<(String, Option<f64>)> {
        match self.progress {
            Progress::Reading(f) => Some((words::reading_name(&self.name()).to_string(), f)),
            Progress::Bodies { done, total } => Some((
                words::loading_bodies_done_of_total(&done, &total).to_string(),
                (total > 0).then(|| f64::from(done) / f64::from(total)),
            )),
            Progress::Done => None,
        }
    }

    /// The Bodies section's count: "12 of 40" while loading, "38 of 40"
    /// ticked once read.
    pub fn count_line(&self) -> String {
        match self.progress {
            Progress::Bodies { done, total } => words::done_of_total(&done, &total).to_string(),
            Progress::Reading(_) => String::new(),
            Progress::Done => words::ticked_of_count(&self.found.len(), &self.ticked()).to_string(),
        }
    }

    /// How many bodies are still to come while it loads: "28 more to read".
    pub fn more_line(&self) -> Option<String> {
        match self.progress {
            Progress::Bodies { done, total } if done < total => {
                Some(words::done_more_to_read(&(total - done)).to_string())
            }
            _ => None,
        }
    }

    /// The status bar while it runs: `editing` its label when reopened,
    /// `downstream` when features come after it; OK's and Cancel's keys
    /// the keymap's.
    pub fn hint(
        &self,
        editing: Option<&str>,
        downstream: bool,
        key: crate::feature_edit::KeyOf,
    ) -> String {
        use crate::feature_edit::{CANCEL_COMMAND, OK_COMMAND};
        let who = match editing {
            Some(label) => words::editing_label(&label).to_string(),
            None => words::IMPORT.text().into(),
        };
        if self.loading() {
            let reading = words::who_reading_name_each_body_shows(&self.name(), &who).to_string();
            return match key(CANCEL_COMMAND) {
                Some(k) => words::reading_k_stops(&k, &reading).to_string(),
                None => reading,
            };
        }
        let ok = key(OK_COMMAND).unwrap_or_else(|| cad_words::app::OK.text().into());
        if let Some(line) = self.update_line() {
            let then = if downstream {
                words::THE_FEATURES_AFTER_IT_REBUILD_ON.text().to_owned()
            } else {
                words::ok_keeps_it(&ok).to_string()
            };
            return words::who_what_then(&then, line, &who).to_string();
        }
        let off: Vec<&str> = self
            .found
            .iter()
            .filter(|b| !b.ticked)
            .map(|b| b.name.as_str())
            .collect();
        let what = match off.len() {
            0 => words::count_in_name_untick_one_here(&(bodies(self.found.len())), &self.name())
                .to_string(),
            1..=3 => words::off_unticked_drawn_faint(&cad_words::and_list(&off)).to_string(),
            n => words::n_bodies_unticked_drawn_faint(&n).to_string(),
        };
        let then = if editing.is_some() && downstream {
            words::THE_FEATURES_AFTER_IT_WAIT_UNTIL.text().to_owned()
        } else if editing.is_some() {
            words::ok_keeps_it(&ok).to_string()
        } else {
            words::ok_imports_them(&ok).to_string()
        };
        words::who_what_then(&then, &what, &who).to_string()
    }

    /// The file's size as the panel says it: "542 KB", "2.4 MB".
    pub fn size_text(&self) -> String {
        size_text(self.file.size)
    }

    /// Each body's kind, for its icon.
    pub fn kind_of(&self, name: &str) -> Option<BodyKind> {
        self.found.iter().find(|b| b.name == name).map(|b| b.kind)
    }
}

/// What Update from File did, in plain words: "Updated from file: 38
/// bodies, 2 new, 1 gone; 41 references found, 3 to select again".
pub fn said(u: &ImportUpdate) -> cad_words::Text {
    let mut bodies_part = vec![cad_words::app::n_bodies(u.bodies as usize)];
    if !u.new.is_empty() {
        bodies_part.push(words::count_new(u.new.len()));
    }
    if !u.renamed.is_empty() {
        bodies_part.push(words::count_renamed(u.renamed.len()));
    }
    if !u.gone.is_empty() {
        bodies_part.push(words::count_gone(u.gone.len()));
    }
    let mut line = words::updated_from_file_join(cad_words::listed_of(&bodies_part));
    let total = u.found as usize + u.lost.len();
    if total > 0 {
        let found = cad_words::app::n_references(u.found as usize);
        line = words::said_references_found(found, line);
        if !u.lost.is_empty() {
            line = words::said_count_to_pick_again(u.lost.len(), line);
        }
    }
    line
}

/// Whether Update from File left anything to see to: references to pick
/// again, or bodies gone that later features may have used.
pub fn needs_care(u: &ImportUpdate) -> bool {
    !u.lost.is_empty() || !u.gone.is_empty()
}

/// A file's name as the user sees it.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Bytes as the panel says them (decimal, as Finder does).
pub fn size_text(size: u64) -> String {
    let s = size as f64;
    if size == 0 {
        String::new()
    } else if s < 1000.0 {
        format!("{size} B")
    } else if s < 1_000_000.0 {
        format!("{:.0} KB", s / 1000.0)
    } else if s < 1_000_000_000.0 {
        cad_words::Shown::new(format!("{:.1} MB", s / 1_000_000.0)).to_string()
    } else {
        cad_words::Shown::new(format!("{:.1} GB", s / 1_000_000_000.0)).to_string()
    }
}

fn bodies(n: usize) -> String {
    cad_words::app::n_bodies(n).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::methods::doc::RecomputeResult;

    fn body(name: &str, object: &str) -> FoundBody {
        FoundBody {
            name: name.into(),
            kind: BodyKind::Solid,
            object: object.into(),
            ticked: true,
        }
    }

    fn progress(phase: ProgressPhase, done: Option<u32>, b: Option<FoundBody>) -> FeatureProgress {
        FeatureProgress {
            doc: cad_core::ids::DocId(1),
            phase,
            fraction: None,
            done,
            total: Some(3),
            body: b,
            mesh: None,
        }
    }

    fn result(found: Vec<FoundBody>) -> FeatureResult {
        FeatureResult {
            feature: "Import".into(),
            recompute: RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: Default::default(),
            },
            operation: None,
            follows: vec![],
            refs: vec![],
            anchor: None,
            axis: None,
            pivot: None,
            found,
            file: Some(ImportFile {
                name: "sailplane.step".into(),
                size: 541_793,
                skipped: vec![],
                algo: None,
                fixed: None,
            }),
            updated: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        }
    }

    fn running() -> ImportOp {
        ImportOp::new("/w/sailplane.step".into(), 541_793, false)
    }

    /// While the file is read the panel says how far; each body comes in
    /// ticked; the build's answer is what the file holds.
    #[test]
    fn bodies_come_in_as_they_are_made() {
        let mut op = running();
        assert!(op.loading());
        assert_eq!(
            op.progress_line(),
            Some(("Reading sailplane.step…".into(), None))
        );
        op.heard(&FeatureProgress {
            fraction: Some(0.4),
            ..progress(ProgressPhase::Reading, None, None)
        });
        assert_eq!(op.progress_line().unwrap().1, Some(0.4));
        op.heard(&progress(ProgressPhase::Bodies, Some(0), None));
        op.heard(&progress(
            ProgressPhase::Bodies,
            Some(1),
            Some(body("Fuselage", "Imported")),
        ));
        assert_eq!(
            op.progress_line(),
            Some(("Loading bodies… 1 of 3".into(), Some(1.0 / 3.0)))
        );
        assert_eq!(op.count_line(), "1 of 3");
        assert_eq!(op.more_line(), Some("2 more to read".into()));
        assert_eq!(
            op.hint(None, false, &crate::feature_edit::default_key),
            "Import: reading sailplane.step · Each body appears when it is ready · Esc stops"
        );
        op.built(&result(vec![
            body("Fuselage", "Imported"),
            body("Canopy", "Imported001"),
            body("Fin", "Imported002"),
        ]));
        assert!(!op.loading());
        assert_eq!(op.count_line(), "3 of 3");
        assert_eq!(op.size_text(), "542 KB");
        assert_eq!(
            op.hint(None, false, &crate::feature_edit::default_key),
            "Import: 3 bodies in sailplane.step · Untick a body here or click it in the view · \u{21b5} imports them"
        );
    }

    /// Unticked here or by a pick: its call keeps the others, in the file's
    /// order; All ticks them all or none.
    #[test]
    fn ticks_and_the_call() {
        let mut op = running();
        op.built(&result(vec![
            body("Wing L", "A"),
            body("Winglet L", "B"),
            body("Winglet R", "C"),
        ]));
        assert!(op.toggle_object(&"C".into()));
        assert!(op.toggle("Winglet L"));
        assert!(!op.toggle("Nothing"));
        let kept: Vec<String> = op
            .call()
            .input("bodies")
            .iter()
            .map(|p| p.object.to_string())
            .collect();
        assert_eq!(kept, ["A"], "Wing L alone kept");
        assert_eq!(op.ticks(), Ticks::Some);
        assert_eq!(op.count_line(), "1 of 3");
        assert_eq!(
            op.hint(Some("Import1"), true, &crate::feature_edit::default_key),
            "Editing Import1: Winglet L and Winglet R unticked, drawn faint · later features wait until you click OK"
        );
        assert!(op.set_all(true));
        assert_eq!(op.ticks(), Ticks::All);
        assert!(op.set_all(false));
        assert_eq!(op.ticks(), Ticks::None);
        assert!(!op.set_all(false));
    }

    /// An option reads the file again; its bodies come anew, keeping what
    /// was unticked.
    #[test]
    fn an_option_reads_again() {
        let mut op = running();
        op.built(&result(vec![body("Ribs 1", "A"), body("Ribs 2", "B")]));
        op.toggle("Ribs 2");
        assert!(op.set_make(ImportMake::Part));
        assert!(!op.set_make(ImportMake::Part));
        assert!(op.loading());
        op.heard(&progress(ProgressPhase::Reading, None, None));
        op.heard(&progress(ProgressPhase::Bodies, Some(0), None));
        assert!(op.found.is_empty());
        op.heard(&progress(
            ProgressPhase::Bodies,
            Some(1),
            Some(body("Ribs 2", "B")),
        ));
        assert!(!op.found[0].ticked, "still unticked");
        assert!(op.set_sew(true));
        assert!(op.set_hidden(false));
    }

    #[test]
    fn reopened_as_built() {
        use cad_protocol::methods::feature::{PickRef, ToolCall};
        let call = ToolCall::of(&cad_tools::IMPORT)
            .with_text("file", "/w/glider.step")
            .with_choice("make", "solid")
            .with_switch("hidden", true)
            .with_switch("sew", false)
            .with_switch("update_from_file", false)
            // no set of a script's arguments: a STEP file's, as the engine
            // writes it too
            .with_text("arguments", "")
            .with_picks("bodies", [PickRef::whole(ObjectName::from("A"))]);
        let mut found = vec![body("Wing", "A"), body("Fin", "B")];
        found[1].ticked = false;
        let op = ImportOp::editing_call(&call, &found, None).unwrap();
        assert!(!op.loading());
        assert_eq!(op.file.name, "glider.step");
        assert_eq!(op.skip, BTreeSet::from(["Fin".to_owned()]));
        assert_eq!(op.call(), call, "as it was made");
        assert_eq!(size_text(2_400_000), "2.4 MB");
        assert_eq!(cad_words::and_list(&["A", "B", "C"]), "A, B and C");
    }

    fn lost(feature: &str) -> cad_protocol::methods::feature::LostReference {
        cad_protocol::methods::feature::LostReference {
            feature: feature.into(),
            label: "Fillet1".into(),
            what: "edge".into(),
            body: "Wing L".into(),
            element: "Edge12".into(),
            reason: cad_words::Text::verbatim("no edge of Wing L is in the same place"),
        }
    }

    /// What Update from File did, in plain words.
    #[test]
    fn an_update_said_in_plain_words() {
        let mut u = ImportUpdate {
            bodies: 38,
            new: vec!["Flap L".into(), "Flap R".into()],
            gone: vec!["Pitot".into()],
            renamed: vec![],
            found: 41,
            lost: vec![lost("Fillet"), lost("Fillet"), lost("Chamfer")],
        };
        assert_eq!(
            said(&u),
            "Updated from file: 38 bodies, 2 new, 1 missing; 41 references found, 3 to select again"
        );
        assert!(needs_care(&u));
        u.new.clear();
        u.gone.clear();
        u.lost.clear();
        u.found = 1;
        u.bodies = 1;
        u.renamed = vec![["Cover".into(), "Lid".into()]];
        assert_eq!(
            said(&u),
            "Updated from file: 1 body, 1 renamed; 1 reference found"
        );
        assert!(!needs_care(&u));
        u.found = 0;
        assert_eq!(said(&u), "Updated from file: 1 body, 1 renamed");
    }

    /// Asked, the next spec reads the file anew (from where it was found
    /// when it moved); the answer is what the file holds now, with the
    /// engine's ticks: a renamed body keeps its tick under its new name.
    #[test]
    fn an_update_asked_and_answered() {
        let mut op = running();
        op.built(&result(vec![body("Cover", "A"), body("Block", "B")]));
        op.toggle("Cover");
        op.ask_update(Some("/w/moved/sailplane v2.step".into()));
        assert!(op.loading());
        assert_eq!(op.file.name, "sailplane v2.step");
        let call = op.call();
        assert_eq!(
            (call.text("file"), call.switch("update_from_file")),
            (Some("/w/moved/sailplane v2.step"), true)
        );
        let mut lid = body("Lid", "A");
        lid.ticked = false;
        let mut r = result(vec![lid, body("Block", "B"), body("Washer", "C")]);
        r.updated = Some(ImportUpdate {
            bodies: 3,
            new: vec!["Washer".into()],
            gone: vec![],
            renamed: vec![["Cover".into(), "Lid".into()]],
            found: 2,
            lost: vec![lost("Fillet")],
        });
        op.built(&r);
        assert!(!op.update_from_file, "read once");
        assert_eq!(op.skip, BTreeSet::from(["Lid".to_owned()]));
        assert_eq!(op.ticked(), 2, "Lid unticked, Washer ticked");
        assert_eq!(
            op.update_line().map(|l| l.english()).as_deref(),
            Some(
                "Updated from file: 3 bodies, 1 new, 1 renamed; 2 references found, 1 to select again"
            )
        );
        assert_eq!(
            op.hint(Some("Import1"), true, &crate::feature_edit::default_key),
            "Editing Import1: Updated from file: 3 bodies, 1 new, 1 renamed; 2 references found, 1 to select again · later features rebuild when you click OK"
        );
        assert!(
            !op.call().switch("update_from_file"),
            "a tick after it reads nothing anew"
        );
    }
}
