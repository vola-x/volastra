//! A branch merged into another of the same part: which versions, the sides
//! taken so far, and what they come to. The part itself is the engine's
//! (`merge.set`), built again at each answer inside one transaction, so the
//! middle column shows the merge as it stands and the whole of it is one undo
//! step. While it runs the part is read-only (`pdm_change_refused`). It never
//! commits: Finish Merge keeps the step and shows the part as ever, to be
//! looked over, changed with every tool and committed as any change is.
//!
//! How one starts is `pdm_merge_start`'s, what its rows say
//! `pdm_merge_rows`', a part's configurations one at a time
//! `pdm_merge_configurations`', the three models `pdm_merge_models`'.
//! No GPUI: `pdm_merge_view` draws it.

use crate::app_state::{AppState, KernelReply, block, human_text};
use crate::busy::Task;
use crate::pdm_docs::as_drawing;
use crate::pdm_merge_models::{Look, Standing};
use crate::pdm_merge_script::Code;
use cad_core::ids::{ConfigurationId, DocId};
use cad_protocol::merge::{
    Answer, Configured, Conflict, LookParams, Merged, Row, SetParams, SetResult, Side,
};
use cad_words::ui::pdm_merge as words;
use pdm_protocol::{BranchId, ItemId, VersionId};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

/// One of the two versions merged, as the view names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub version: VersionId,
    pub number: u32,
    pub branch_id: BranchId,
    pub branch: String,
    pub who: String,
    /// Its branch's lane in the versions graph: its colour.
    pub lane: usize,
}

/// Which of the three a model beside the merge is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Which {
    Side(Side),
    /// The version both come from.
    Base,
}

/// The versions' files.
#[derive(Clone, Debug)]
pub struct Files {
    pub base: PathBuf,
    pub ours: PathBuf,
    pub theirs: PathBuf,
}

/// The models beside the merge that are here, each as the configuration of the
/// merge it shows (none: the part has one, or its file as it was saved).
pub(crate) type Looks = HashMap<(Which, Option<ConfigurationId>), Look>;

/// A merge under way in a part's or an assembly's tab.
pub struct Merging {
    pub item: ItemId,
    pub assembly: bool,
    /// An algorithmic part: its rows are lines of its script, and `code` those
    /// lines as they show.
    pub script: bool,
    pub(crate) code: Option<Box<Code>>,
    /// A drawing: its rows are its sheets and views, its tabs its sheets, and
    /// no engine is asked (`pdm_merge_drawing`).
    pub drawing: Option<Box<crate::pdm_merge_drawing::Drawn>>,
    /// The branch merged into, the one open.
    pub ours: Head,
    pub theirs: Head,
    /// The version both come from.
    pub base: (VersionId, u32),
    /// The merges on the way from the base to each, the oldest first.
    pub(crate) through: [Vec<String>; 2],
    /// The versions' files, once they are here.
    pub(crate) files: Option<Files>,
    pub answers: BTreeMap<String, Answer>,
    /// The conflicts resolved with another that asks the same in another
    /// configuration, by that one ([`Merging::answer`]).
    pub(crate) with: BTreeMap<String, String>,
    pub rows: Vec<Row>,
    pub others: Vec<Row>,
    /// How many conflicts are not resolved, one asked in several
    /// configurations once.
    pub left: usize,
    /// The merge's configurations; none in a part with one.
    pub configurations: Vec<Configured>,
    /// The one the columns show, as asked for, and as the engine last had it.
    pub tab: Option<ConfigurationId>,
    pub(crate) shown_in: Option<ConfigurationId>,
    /// The one its row of tabs last scrolled to.
    pub(crate) tab_seen: std::cell::Cell<Option<ConfigurationId>>,
    /// Those that failed before the merge, those that do in it, and those
    /// asked to be built as it is answered now.
    pub(crate) failed_before: BTreeSet<ConfigurationId>,
    pub(crate) fails_in: BTreeSet<ConfigurationId>,
    pub(crate) built: BTreeSet<ConfigurationId>,
    /// The conflict the arrows are at, by its row's key.
    pub current: Option<String>,
    /// The change Next Change is at, by its row's key: a conflict too, resolved
    /// or not ([`Merging::changes`]).
    pub(crate) change: Option<String>,
    /// The list is to scroll to it, else to the conflict, as it is next drawn.
    pub(crate) reveal: std::cell::Cell<bool>,
    /// Only what either branch changed is listed; of a script, the lines the
    /// same in both are folded.
    pub folded: bool,
    /// The middle column shows the version both come from.
    pub before: bool,
    /// The branches' models and the common version's.
    pub(crate) looks: Looks,
    /// Those asked for, and those that could not be read.
    pub(crate) looking: BTreeSet<(usize, Option<ConfigurationId>)>,
    pub(crate) unseen: BTreeSet<(usize, Option<ConfigurationId>)>,
    /// When it was started.
    pub(crate) since: std::time::Instant,
    /// How many times the engine was asked, and the last it answered.
    pub(crate) asked: u64,
    pub(crate) answered: u64,
    /// The engine's transaction is open.
    pub(crate) began: bool,
    /// The part was as its version is when the merge was first started.
    pub(crate) clean: bool,
    /// Gone back to from the part: its step is in Redo.
    pub(crate) back: bool,
    /// The branch was locked for the merge: Cancel lets it go.
    pub(crate) took: bool,
    /// Where the part was seen from, put back as the merge ends.
    pub(crate) camera: cad_render::Camera,
    /// What the merged branch changed that the merge leaves out
    /// ([`cad_protocol::merge::NOT_MERGED`]).
    pub not_merged: Vec<String>,
    /// The part's own materials and finishes before the merge
    /// (`pdm_merge_looks`), once it has begun.
    pub(crate) own_was: Option<cad_core::materials::Library>,
    /// What the common version and the other branch are drawn in, once read.
    pub(crate) seen: Option<Box<[crate::pdm_merge_looks::Seen; 2]>>,
    /// The parts an assembly's models were last coloured from
    /// (`AssemblyView::linked_generation`).
    pub(crate) painted: Option<u64>,
    /// Why the last ask was refused.
    pub refused: Option<cad_words::Text>,
}

impl Merging {
    /// The engine is working on an answer, or the files are on their way.
    pub fn working(&self) -> bool {
        self.asked != self.answered || self.files.is_none()
    }

    /// The word for what is merged.
    pub(crate) fn of_kind<T>(&self, part: T, assembly: T, drawing: T) -> T {
        if self.drawing.is_some() {
            drawing
        } else if self.assembly {
            assembly
        } else {
            part
        }
    }

    /// Read and shown at least once.
    pub fn read(&self) -> bool {
        self.answered > 0
    }

    pub fn conflicts(&self) -> usize {
        self.all().filter(|r| r.conflict.is_some()).count()
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().chain(&self.others)
    }

    /// The features that do not build in it, though they did.
    pub fn failing(&self) -> Vec<&Row> {
        self.rows.iter().filter(|r| r.fails.is_some()).collect()
    }

    pub fn head(&self, side: Side) -> &Head {
        match side {
            Side::Ours => &self.ours,
            Side::Theirs => &self.theirs,
        }
    }

    /// What `which` is kept under as the columns show it: a file as it was
    /// saved stands in until it is here as the configuration it is to show.
    pub(crate) fn look_key(&self, which: Which) -> Option<(Which, Option<ConfigurationId>)> {
        if self.lacks(which) {
            return None;
        }
        [self.tab, None]
            .map(|tab| (which, tab))
            .into_iter()
            .find(|k| self.looks.contains_key(k))
    }

    pub(crate) fn look(&self, which: Which) -> Option<&Look> {
        self.looks.get(&self.look_key(which)?)
    }

    /// How the model `which` stands, as the configuration showing.
    pub(crate) fn standing_of(&self, which: Which) -> Standing {
        let key = (slot(which), self.tab);
        if self.looks.contains_key(&(which, self.tab)) || self.lacks(which) {
            Standing::Here
        } else if self.unseen.contains(&key) {
            Standing::Failed
        } else {
            Standing::Coming
        }
    }

    /// The two branches' models as the columns show them.
    pub(crate) fn beside(&self) -> impl Iterator<Item = &Look> {
        [Side::Ours, Side::Theirs]
            .into_iter()
            .filter_map(|s| self.look(Which::Side(s)))
    }

    /// The columns are to show configuration `id`: whether the part changes
    /// with it. A drawing's sheets are all in it at once.
    pub(crate) fn show_tab(&mut self, id: ConfigurationId) -> bool {
        let other = self.tab.replace(id) != Some(id);
        if let Some(d) = self.drawing.as_ref().filter(|_| other) {
            d.camera.set(None);
        }
        other && self.drawing.is_none()
    }

    /// The arrows at a conflict that is still open: the one they were at, else
    /// the next after it.
    pub(crate) fn settle_current(&mut self) {
        let open: Vec<&str> = self.open().iter().map(|r| r.key.as_str()).collect();
        if self.current.as_deref().is_some_and(|c| open.contains(&c)) {
            return;
        }
        let order: Vec<&str> = self.in_order().iter().map(|r| r.key.as_str()).collect();
        let at = |k: &str| order.iter().position(|x| *x == k);
        let was = self.current.as_deref().and_then(at);
        let next = open
            .iter()
            .find(|k| at(k) > was)
            .or(open.first())
            .map(|k| (*k).to_owned());
        self.current = next;
    }

    /// All is settled: nothing is left to resolve and everything builds.
    pub fn settled(&self) -> bool {
        self.read()
            && !self.working()
            && self.left == 0
            && self.failing().is_empty()
            && self.script_fails().is_none()
            && self.failing_elsewhere().is_empty()
    }
}

fn slot(which: Which) -> usize {
    match which {
        Which::Side(Side::Ours) => 0,
        Which::Side(Side::Theirs) => 1,
        Which::Base => 2,
    }
}

/// The branch each of a conflict's settings is taken from as it is answered
/// (`Conflict::units`' order; a conflict of one value, its one): none where
/// both changed it and neither is selected, and all of them while nothing is.
pub fn taken(c: &Conflict) -> Vec<Option<Side>> {
    let one = |s: Option<Side>| vec![s; c.units.len().max(1)];
    match &c.answer {
        None => one(None),
        Some(Answer::One(s)) => one(Some(*s)),
        Some(Answer::Both(picks)) => (c.units.iter())
            .map(|u| picks.get(&u.key).copied().or_else(|| u.changed_by()))
            .collect(),
    }
}

/// A merge finished in the part: what Back to Merge starts it again from.
pub struct Finished {
    pub version: VersionId,
    pub(crate) answers: BTreeMap<String, Answer>,
    /// The conflicts not answered as it was kept, the part as its own branch
    /// has it there.
    pub left: usize,
    /// [`Merging::clean`], [`Merging::took`].
    pub(crate) clean: bool,
    pub(crate) took: bool,
    /// The branches as they were: the part shows the merge until it is
    /// undone.
    pub(crate) looks: Looks,
    pub(crate) failed_before: BTreeSet<ConfigurationId>,
    /// The other configurations of an assembly whose mates cannot be met. Its
    /// engine solves the one showing, so it does not say this afterwards.
    pub(crate) fails_in: Vec<(ConfigurationId, String)>,
    pub(crate) tab: Option<ConfigurationId>,
    pub(crate) with: BTreeMap<String, String>,
}

impl AppState {
    /// The merge under way in what is showing.
    pub fn merging(&self) -> Option<&Merging> {
        self.merge_of(self.merge_showing()?)
    }

    /// The document showing that a merge can run in.
    pub(crate) fn merge_showing(&self) -> Option<DocId> {
        self.pdm_active_doc().filter(|_| !self.start_page)
    }

    /// The merge under way in `doc`, a drawing's too.
    pub(crate) fn merge_of(&self, doc: DocId) -> Option<&Merging> {
        match as_drawing(doc) {
            Some(_) => self.pdm_drawing(doc)?.merging.as_deref(),
            None => self.doc(doc)?.merging.as_deref(),
        }
    }

    pub(crate) fn merge_of_mut(&mut self, doc: DocId) -> Option<&mut Merging> {
        match as_drawing(doc) {
            Some(id) => self.drawing_by_id(id)?.merging.as_deref_mut(),
            None => self.doc_mut(doc)?.merging.as_deref_mut(),
        }
    }

    pub(crate) fn merge_take(&mut self, doc: DocId) -> Option<Box<Merging>> {
        match as_drawing(doc) {
            Some(id) => self.drawing_by_id(id)?.merging.take(),
            None => self.doc_mut(doc)?.merging.take(),
        }
    }

    /// The merge finished in `doc`, while it can be gone back to.
    pub(crate) fn merge_kept(&self, doc: DocId) -> Option<&Finished> {
        match as_drawing(doc) {
            Some(_) => self.pdm_drawing(doc)?.merged.as_deref(),
            None => self.doc(doc)?.merged.as_deref(),
        }
    }

    /// What `doc` is called.
    pub(crate) fn merge_doc_name(&self, doc: DocId) -> Option<String> {
        match self.pdm_drawing(doc) {
            Some(e) => Some(e.label().to_owned()),
            None => Some(self.doc(doc)?.state.label.clone()),
        }
    }

    /// Esc, with nothing open over the merge: Cancel.
    pub(crate) fn merge_escape(&mut self) -> bool {
        let v = &self.pdm.view;
        if self.merging().is_none()
            || v.popover.is_some()
            || v.dialog.is_some()
            || self.palette.is_some()
            || self.menu.is_some()
            || self.settings_view.is_some()
            || self.viewing()
        {
            return false;
        }
        self.run("pdm.merge_cancel", Value::Null);
        true
    }

    pub(crate) fn merging_in(&self, doc: DocId) -> bool {
        self.merge_of(doc).is_some()
    }

    /// The status bar's while a merge runs: what to do next.
    pub(crate) fn merge_hint(&self) -> Option<String> {
        let m = self.merging()?;
        Some(
            if !m.read() {
                words::COMPARING_THE_BRANCHES
            } else if m.left > 0 {
                words::FOR_EACH_CONFLICT_SELECT
            } else if m.script_fails().is_some() {
                words::SELECT_FINISH_TO_FIX_THE_SCRIPT
            } else if !m.failing().is_empty() || !m.failing_elsewhere().is_empty() {
                if m.assembly {
                    words::SELECT_FINISH_TO_FIX_THE_MATES
                } else {
                    words::SELECT_FINISH_MERGE_TO_FIX
                }
            } else {
                m.of_kind(
                    words::SELECT_FINISH_MERGE_TO_CHECK,
                    words::SELECT_FINISH_TO_CHECK_THE_ASSEMBLY,
                    words::SELECT_FINISH_TO_CHECK_THE_DRAWING,
                )
            }
            .text()
            .into(),
        )
    }

    /// The merge's commands; `None` when `id` is not one.
    pub(crate) fn pdm_merge_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let on = |k: &str| args.get(k).and_then(Value::as_bool);
        Some(match id {
            "pdm.merge" => self.merge_ask(args),
            "pdm.merge_answer" => self.merge_answer(args),
            "pdm.merge_step" => self.merge_step(args),
            "pdm.merge_before" => self.merge_change(|m| {
                m.before = on("on").unwrap_or(!m.before);
                false
            }),
            "pdm.merge_fold" => {
                let only = on("on").unwrap_or(!self.settings.merge_only_changes);
                let done = self.merge_change(|m| {
                    m.folded = only;
                    // where the list was, the lines round it come or gone
                    m.reveal.set(m.change.is_some());
                    false
                });
                if done.is_ok() {
                    self.settings.merge_only_changes = only;
                    self.save_settings();
                }
                done
            }
            "pdm.merge_configuration" => {
                self.merge_configuration(args.get("id").and_then(Value::as_u64))
            }
            "pdm.merge_swap" => self.merge_swap(),
            "pdm.merge_cancel" => self.merge_cancel(args),
            "pdm.merge_finish" => self.merge_end(true),
            "pdm.merge_back" => self.merge_back(),
            _ => return None,
        })
    }

    /// The versions' files are here, or why not.
    pub(crate) fn merge_files(
        &mut self,
        doc: DocId,
        from: VersionId,
        got: Result<Files, cad_words::Text>,
    ) {
        let Some(m) = (self.merge_of_mut(doc)).filter(|m| m.theirs.version == from) else {
            return;
        };
        match got {
            Ok(files) => {
                m.files = Some(files);
                self.merge_set(doc);
                // a part with configurations: once it is said which there are
                if self.doc(doc).is_some_and(|d| d.configurations().len() < 2) {
                    self.merge_looks(doc);
                }
            }
            Err(why) => self.merge_never_began(doc, why),
        }
    }

    /// Asks the engine for the part as answered so far.
    fn merge_set(&mut self, doc: DocId) {
        if as_drawing(doc).is_some() {
            return self.merge_draw(doc);
        }
        let Some(m) = self.doc_mut(doc).and_then(|d| d.merging.as_mut()) else {
            return;
        };
        let Some(Files { base, theirs, .. }) = m.files.clone() else {
            return;
        };
        let begin = !std::mem::replace(&mut m.began, true);
        m.asked += 1;
        m.built.clear();
        let asked = m.asked;
        // a step's name stays English
        let name = cad_words::StepName::plain(format!("Merge {}", m.theirs.branch));
        let params = SetParams {
            doc,
            base,
            theirs,
            version: Merged {
                version: m.theirs.version.0.to_string(),
                branch: m.theirs.branch.clone(),
            },
            through_ours: m.through[0].clone(),
            through_theirs: m.through[1].clone(),
            answers: m.answers.clone(),
            show: m.tab,
        };
        let theme = crate::script_editor::highlight_theme(&self.theme);
        self.worker.submit_as(Task::Background, move |k| {
            let result = block(async {
                if begin {
                    k.transaction_begin(doc, name).await?;
                }
                let r = k.merge_set(params).await;
                if begin && r.is_err() {
                    let _ = k.transaction_abort(doc).await;
                }
                r
            })
            .map_err(|e| human_text(&e))
            .map(|r| {
                // the scripts' colours, off the UI thread
                let code = Code::of(&r, theme.as_ref()).map(Box::new);
                (Box::new(r), code)
            });
            KernelReply::MergeSet { doc, asked, result }
        });
    }

    pub(crate) fn merge_replied(
        &mut self,
        doc: DocId,
        asked: u64,
        result: Result<(Box<SetResult>, Option<Box<Code>>), cad_words::Text>,
    ) {
        let Some(d) = self.doc_mut(doc) else { return };
        let Some(m) = d.merging.as_mut() else { return };
        m.answered = asked;
        match result {
            Ok((r, code)) => {
                m.refused = None;
                // a later answer is on its way: its part is the one to show
                if asked != m.asked {
                    return;
                }
                let SetResult {
                    rows,
                    others,
                    left: _,
                    configurations,
                    showing,
                    looks,
                    not_merged,
                    scripts: _,
                    tree,
                } = *r;
                log::info!(
                    "merge: compared after {:.1} s",
                    m.since.elapsed().as_secs_f32()
                );
                // a script shows from its first conflict, wherever that is
                if m.script && m.code.is_none() {
                    m.reveal.set(true);
                }
                m.code = code;
                (m.rows, m.others) = (rows, others);
                m.configurations = configurations;
                let other = m.shown_in != showing;
                (m.tab, m.shown_in) = (showing, showing);
                m.left = m.open().len();
                m.not_merged = not_merged;
                m.settle_current();
                if other {
                    d.fit_again = Some(None);
                }
                self.apply_reply(KernelReply::Tree { doc, tree });
                let files = (self.doc(doc).and_then(|d| d.merging.as_ref()))
                    .map(|m| m.version_files())
                    .unwrap_or_default();
                self.merge_versions_wanted(&files);
                self.merge_take_looks(doc, &looks);
                self.merge_looks(doc);
                self.merge_builds(doc);
            }
            // never begun: nothing to go back to
            Err(why) if asked == 1 => self.merge_never_began(doc, why),
            Err(why) => m.refused = Some(why),
        }
    }

    /// Not started after all: said, and the lock taken for it let go.
    pub(crate) fn merge_never_began(&mut self, doc: DocId, why: cad_words::Text) {
        let Some(m) = self.merge_take(doc) else {
            return;
        };
        self.merge_over(doc);
        if let Some(d) = self.doc_mut(doc) {
            d.camera = m.camera;
        }
        self.pdm.docs.merge_stopped = Some(why.clone());
        self.notice(words::THE_BRANCHES_WERE_NOT_MERGED, Some(why));
        if m.took {
            self.merge_unlock(doc);
        }
    }

    /// The branch locked for a merge that was not kept, let go.
    pub(crate) fn merge_unlock(&mut self, doc: DocId) {
        if let Err(why) = self.pdm_unlock(&json!({ "doc": doc.0 })) {
            log::warn!(
                "the branch locked for a merge stays locked: {}",
                why.english()
            );
        }
    }

    /// Each model beside the merge that is not here yet as the configuration
    /// showing, asked for: its file read apart, nothing of the part changed.
    fn merge_looks(&mut self, doc: DocId) {
        let mesh = self.view_mesh();
        let Some(m) = self.doc_mut(doc).and_then(|d| d.merging.as_mut()) else {
            return;
        };
        let (Some(files), version) = (m.files.clone(), m.theirs.version) else {
            return;
        };
        let tab = m.configuration().cloned();
        let id = tab.as_ref().map(|c| c.id);
        let mut wanted = vec![];
        for which in [
            Which::Side(Side::Theirs),
            Which::Side(Side::Ours),
            Which::Base,
        ] {
            if m.lacks(which) {
                continue;
            }
            let (file, as_in_file) = match which {
                Which::Base => (&files.base, tab.as_ref().and_then(|c| c.base)),
                Which::Side(Side::Ours) => (&files.ours, id),
                Which::Side(Side::Theirs) => (&files.theirs, tab.as_ref().and_then(|c| c.theirs)),
            };
            // its own tab showed another configuration under this id
            let other = |l: &Look| l.of_tab.is_some_and(|of| of != as_in_file);
            if m.looks.get(&(which, id)).is_some_and(other) {
                m.looks.remove(&(which, id));
            }
            if m.looks.contains_key(&(which, id)) || !m.looking.insert((slot(which), id)) {
                continue;
            }
            wanted.push((
                which,
                LookParams {
                    doc,
                    file: file.clone(),
                    configuration: as_in_file,
                    linear_deflection: mesh.linear,
                    fineness: mesh.fineness,
                },
            ));
        }
        for (which, params) in wanted {
            self.worker.submit_as(Task::Background, move |k| {
                let look = block(k.merge_look(params))
                    .map(|(shape, bodies, lines)| {
                        Box::new(crate::pdm_docs::AsDefault {
                            shape,
                            bodies,
                            lines,
                        })
                    })
                    .map_err(|e| human_text(&e));
                KernelReply::MergeLook {
                    doc,
                    version,
                    which: (which, id),
                    look,
                }
            });
        }
    }

    pub(crate) fn merge_looked(
        &mut self,
        doc: DocId,
        version: VersionId,
        which: (Which, Option<ConfigurationId>),
        look: Result<Box<crate::pdm_docs::AsDefault>, cad_words::Text>,
    ) {
        let Some(d) = self.doc_mut(doc) else { return };
        if d.merging
            .as_ref()
            .is_none_or(|m| m.theirs.version != version)
        {
            return;
        }
        match look {
            Ok(look) => {
                let mut look = Look::of_version(d, &look);
                look.paint(d, which.0);
                if let Some(m) = d.merging.as_mut() {
                    log::info!(
                        "merge: the model of {:?} after {:.1} s",
                        which.0,
                        m.since.elapsed().as_secs_f32()
                    );
                    m.looks.insert(which, look);
                    // fitted with it, where the view is as it was fitted
                    d.fit_again = Some(None);
                }
            }
            // its column says so; the rows say all there is
            Err(why) => {
                log::warn!("a version to merge was not shown: {}", why.english());
                if let Some(m) = d.merging.as_mut() {
                    m.unseen.insert((slot(which.0), which.1));
                }
            }
        }
    }

    /// Changes the merge showing; `f` says whether the part changes with it.
    pub(crate) fn merge_change(
        &mut self,
        f: impl FnOnce(&mut Merging) -> bool,
    ) -> Result<(), cad_words::Text> {
        let none = || cad_words::Text::from(words::NOTHING_IS_BEING_MERGED);
        let doc = self.merge_showing().ok_or_else(none)?;
        let m = self.merge_of_mut(doc).ok_or_else(none)?;
        if f(m) {
            self.merge_set(doc);
        }
        Ok(())
    }

    /// `pdm.merge_answer {key, answer: "ours"|"theirs"|"both"|"none"}`: a
    /// conflict resolved, or not after all. `both` takes each setting from the
    /// branch that changed it and leaves those both changed as they are.
    /// `{key, unit, side: "ours"|"theirs"|"none"}`: one of its settings.
    /// `{rest: "ours"|"theirs"}`: every conflict not resolved yet.
    fn merge_answer(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or_default();
        let side = |s: &str| match s {
            "ours" => Some(Side::Ours),
            "theirs" => Some(Side::Theirs),
            _ => None,
        };
        if let Some(of) = side(text("rest")) {
            return self.merge_change(|m| {
                let open: Vec<String> = m.open().iter().map(|r| r.key.clone()).collect();
                for key in &open {
                    m.answer(key, Some(Answer::One(of)));
                }
                !open.is_empty()
            });
        }
        let key = text("key").to_owned();
        let m = self
            .merging()
            .ok_or(cad_words::Text::from(words::NOTHING_IS_BEING_MERGED))?;
        let c = m
            .all()
            .find(|r| r.key == key)
            .and_then(|r| r.conflict.as_ref())
            .ok_or(cad_words::Text::from(words::THAT_IS_NO_CONFLICT))?;
        let unit = text("unit");
        let answer = if unit.is_empty() {
            match text("answer") {
                "none" => None,
                "both" if c.both => Some(match &c.answer {
                    Some(Answer::Both(p)) => Answer::Both(p.clone()),
                    _ => Answer::Both(BTreeMap::new()),
                }),
                "both" => return Err(words::IT_CANNOT_BE_BOTH.into()),
                s => Some(Answer::One(side(s).ok_or(words::THAT_IS_NO_CONFLICT)?)),
            }
        } else {
            if !c.both {
                return Err(words::IT_CANNOT_BE_BOTH.into());
            }
            let at = c
                .units
                .iter()
                .position(|u| u.key == unit)
                .ok_or(cad_words::Text::from(words::THAT_IS_NO_CONFLICT))?;
            with_one(c, at, side(text("side")))
        };
        self.merge_change(|m| {
            m.answer(&key, answer);
            m.before = false;
            if m.all()
                .any(|r| r.key == key && r.conflict.as_ref().is_some_and(|c| !c.answered))
            {
                m.current = Some(key.clone());
            }
            m.settle_current();
            true
        })
    }

    /// `pdm.merge_step {by: 1|-1}`: the next or the previous conflict
    /// not resolved; `{key}`: that one. `{by, changes: true}`: the next or the
    /// previous of all that either branch changed.
    fn merge_step(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let by = args.get("by").and_then(Value::as_i64).unwrap_or(1);
        let key = args.get("key").and_then(Value::as_str);
        if args.get("changes").and_then(Value::as_bool) == Some(true) {
            return self.merge_change(|m| m.step_change(by));
        }
        self.merge_change(|m| {
            let open: Vec<String> = m.open().iter().map(|r| r.key.clone()).collect();
            let n = open.len() as i64;
            m.current = match key {
                Some(k) => open.iter().find(|x| *x == k).cloned(),
                None if n == 0 => None,
                None => {
                    let at = m
                        .current
                        .as_ref()
                        .and_then(|c| open.iter().position(|x| x == c));
                    let to = at.map_or(0, |i| (i as i64 + by).rem_euclid(n));
                    open.get(to as usize).cloned()
                }
            }
            .or(m.current.take());
            m.change = m.current.clone();
            m.reveal.set(key.is_none());
            // one another configuration asks: to its tab
            let at = m.all().find(|r| Some(&r.key) == m.current.as_ref());
            match at.and_then(crate::pdm_merge_configurations::own_to) {
                Some(id) => m.show_tab(id),
                None => false,
            }
        })
    }

    /// Cancel, or Finish Merge (`keep`): the merge as it stands becomes one
    /// undo step, a conflict not resolved as the branch merged into has it,
    /// and the part shows as ever. Nothing is committed: that is the user's,
    /// once they have looked it over.
    pub(crate) fn merge_end(&mut self, keep: bool) -> Result<(), cad_words::Text> {
        let none = || cad_words::Text::from(words::NOTHING_IS_BEING_MERGED);
        let doc = self.merge_showing().ok_or_else(none)?;
        let m = self.merge_of(doc).ok_or_else(none)?;
        if keep && (!m.read() || m.working()) {
            return Err(words::STILL_BUILDING.into());
        }
        if as_drawing(doc).is_some() {
            return self.merge_draw_end(doc, keep);
        }
        let Some(mut m) = self.merge_take(doc) else {
            return Ok(());
        };
        self.merge_over(doc);
        if let Some(d) = self.doc_mut(doc) {
            d.camera = m.camera;
        }
        if !m.began {
            if m.took {
                self.merge_unlock(doc);
            }
            return Ok(());
        }
        let unlock = !keep && m.took;
        self.merge_settle_looks(doc, &m, keep);
        let fails_in = (m.failing_elsewhere().into_iter())
            .filter(|_| m.assembly)
            .map(|c| (c.id, c.name.clone()))
            .collect();
        if let Some(d) = self.doc_mut(doc) {
            d.merged = keep.then(|| {
                Box::new(Finished {
                    version: m.theirs.version,
                    answers: m.answers.clone(),
                    left: m.left,
                    clean: m.clean,
                    took: m.took,
                    looks: std::mem::take(&mut m.looks),
                    failed_before: std::mem::take(&mut m.failed_before),
                    fails_in,
                    tab: m.tab,
                    with: std::mem::take(&mut m.with),
                })
            });
            d.as_saved_next = !keep && m.back && m.clean;
        }
        let name = m.theirs.branch.clone();
        self.worker.submit_as(
            Task::named(words::merging_name(&name).to_string()),
            move |k| {
                let tree = block(async {
                    if keep {
                        k.transaction_commit(doc).await?;
                    } else {
                        k.transaction_abort(doc).await?;
                    }
                    k.doc_tree(doc).await
                });
                match tree {
                    Ok(tree) if unlock => KernelReply::MergeLeft { doc, tree },
                    Ok(tree) => KernelReply::Tree { doc, tree },
                    Err(e) => KernelReply::Failed {
                        doc: Some(doc),
                        what: words::MERGE.into(),
                        message: human_text(&e),
                        leave_sketch: false,
                    },
                }
            },
        );
        Ok(())
    }

    /// A merge cancelled is taken back: the branch locked for it let go.
    pub(crate) fn merge_left(&mut self, doc: DocId, tree: cad_core::document::DocumentState) {
        self.apply_reply(KernelReply::Tree { doc, tree });
        self.merge_unlock(doc);
    }

    /// The message a commit of a merge starts with, none where `doc` has none
    /// waiting: kept on the server and read by everyone, so English.
    pub(crate) fn merge_message(&self, doc: DocId) -> Option<String> {
        let (version, branch) = self.merge_waiting(doc)?;
        let number = self
            .pdm_link(doc)
            .and_then(|l| self.pdm.details.get(&l.item)?.version(version))
            .map(|v| v.number);
        Some(match number {
            Some(n) => format!("Merged {branch} v{n}"),
            None => format!("Merged {branch}"),
        })
    }

    /// The version merged into `doc` that no commit has yet: what the next
    /// one says it merged, and the strip over the view names. A version of
    /// another item is none: a part copied as a new item keeps what was merged
    /// into the one it was copied from.
    pub(crate) fn merge_waiting(&self, doc: DocId) -> Option<(VersionId, String)> {
        let l = self.pdm_link(doc)?;
        let (version, branch) = match self.merge_draw_last(doc) {
            Some(last) => last,
            None => {
                let state = &self.doc(doc)?.state;
                let last = match (&state.part, &state.assembly) {
                    (Some(p), _) => p.merged.last()?,
                    (None, a) => a.as_ref()?.merged.last()?,
                };
                let version = VersionId(uuid::Uuid::parse_str(&last.version).ok()?);
                (version, last.branch.clone())
            }
        };
        let versions = &self.pdm.details.get(&l.item)?.versions;
        let its_own = versions.iter().any(|v| v.id == version);
        (its_own && !crate::pdm_releases::history(versions, l.version).contains(&version))
            .then_some((version, branch))
    }

    /// Whether Back to Merge can go back: the merge is the last thing changed.
    pub(crate) fn merge_can_go_back(&self, doc: DocId) -> bool {
        self.merge_steps_back(doc).is_some()
    }

    /// The steps Back to Merge undoes: the merge, and what was only shown since
    /// (another configuration, Hide). None once anything else was changed.
    fn merge_steps_back(&self, doc: DocId) -> Option<usize> {
        // this merge, not one before it that is committed
        let version = self.merge_kept(doc)?.version;
        self.merge_waiting(doc).filter(|(v, _)| *v == version)?;
        if let Some(e) = self.pdm_drawing(doc) {
            let last = e.undo_label().filter(|_| e.merged.is_some())?;
            return last.starts_with("Merge ").then_some(1);
        }
        let d = self.doc(doc).filter(|d| d.merged.is_some())?;
        // what no step of its Undo has, going back would lose: text typed in a
        // script and not run, a virtual part's changes
        if d.script.edited() || self.virtual_changed(doc) {
            return None;
        }
        let shown = |s: &&String| crate::part_state::is_shown_step(s);
        let since = d.state.undo.iter().take_while(shown).count();
        let merge = d.state.undo.get(since)?;
        merge.starts_with("Merge ").then_some(since + 1)
    }

    /// Back to Merge: the step taken back, and the merge as it was answered.
    fn merge_back(&mut self) -> Result<(), cad_words::Text> {
        let doc = self
            .merge_showing()
            .ok_or(cad_words::Text::from(words::NOTHING_IS_BEING_MERGED))?;
        let Some(steps) = self.merge_steps_back(doc) else {
            return Err(words::UNDO_WHAT_YOU_CHANGED_SINCE.into());
        };
        if as_drawing(doc).is_some() {
            return self.merge_draw_back(doc);
        }
        let kept = self.doc_mut(doc).and_then(|d| d.merged.take());
        let Some(kept) = kept else {
            return Ok(());
        };
        // unless it was saved with the merge in it
        let clean = kept.clean
            && self
                .doc(doc)
                .is_some_and(|d| Self::undone_to_saved(d, steps));
        for _ in 0..steps {
            self.run("edit.undo", Value::Null);
        }
        self.merge_start(doc, kept.version, kept.answers)?;
        if let Some(m) = self.doc_mut(doc).and_then(|d| d.merging.as_mut()) {
            (m.clean, m.back, m.took) = (clean, true, kept.took);
            m.looking = kept.looks.keys().map(|(w, id)| (slot(*w), *id)).collect();
            (m.looks, m.tab, m.with) = (kept.looks, kept.tab, kept.with);
            m.failed_before = kept.failed_before;
        }
        Ok(())
    }

    /// The features of the part showing that do not build now.
    pub(crate) fn merge_part_failing(&self) -> usize {
        let Some(d) = self.active() else { return 0 };
        if let Some(a) = &d.state.assembly {
            use cad_core::assembly::MateStatus;
            let wrong =
                |s: &MateStatus| matches!(s, MateStatus::Conflicting | MateStatus::Broken { .. });
            return a.mates.iter().filter(|m| wrong(&m.status)).count();
        }
        d.state
            .part
            .iter()
            .flat_map(|p| &p.features)
            .filter(|f| {
                d.state.objects.get(&f.name).is_some_and(|o| {
                    matches!(o.status, cad_core::document::ObjectStatus::Error { .. })
                })
            })
            .count()
    }
}

/// A conflict's answer with its `at`th setting from `side`, or from neither
/// (one only one branch changed is then the other's, as it was). One answer
/// for all of them is said as one.
fn with_one(c: &Conflict, at: usize, side: Option<Side>) -> Option<Answer> {
    let mut now = match &c.answer {
        // nothing selected yet: this one alone is, the rest as only one of
        // the two changed them
        None => c.units.iter().map(|u| u.changed_by()).collect(),
        Some(_) => taken(c),
    };
    now[at] = side.or_else(|| c.units[at].changed_by().map(Side::other));
    if now.iter().all(|s| *s == now[0]) {
        return now[0].map(Answer::One);
    }
    Some(Answer::Both(
        (c.units.iter().zip(now))
            .filter_map(|(u, s)| Some((u.key.clone(), s?)))
            .collect(),
    ))
}
