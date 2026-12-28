//! What the open documents are in the PDM: which item and version a tab
//! shows, whether it is the working copy of a branch locked here (the one
//! the app saves into) or a committed version, read-only; opening versions
//! and heads, the lock beside Draft, someone else's lock, Commit and Commit
//! All, and a part added on its first commit. No GPUI.
//!
//! A document knows what it is from where its file is: every version and
//! head has its folder in the cache (`<item>/<version | branch | main>/
//! item.vola`, `item.vola` from the app's own engine,
//! `crate::pdm_link::layout`), and a head's `head.json` says
//! which version it stands on and whether it is the working copy. So a
//! file opened any way (Open Recent, a script) is known, and nothing is
//! written into the file to say so.

use crate::app_state::{AppState, OpenDocument};
use crate::busy::Task;
use crate::pdm_diff::Facts;
use crate::pdm_link::layout::{MAIN, file_in, id_of, is_file_name};
use crate::pdm_link::{Error as ClientError, NewWork, Notice, Work};
use crate::pdm_view::Pick;
use crate::pdm_worker::Apply;
use cad_brand::PDM;
use cad_core::ids::DocId;
use cad_words::ui::pdm_docs as words;
use futures::FutureExt as _;
use pdm_protocol::methods::{Ask, AskCommit, AskUnlock, OnBranch, WaitUnlock};
use pdm_protocol::{
    BranchId, Event, Follow, Happened, ItemId, ItemKind, Lock, Manifest, ProjectId, VersionId,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// Which folder of an item a document's file is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// A version's own folder: that version, as committed.
    Version,
    /// Main's head: the latest Production release, followed.
    Main,
    /// A branch's head: its latest commit, or the working copy of a branch
    /// locked here.
    Branch(BranchId),
}

/// What an open document is in the PDM.
#[derive(Clone, Debug, PartialEq)]
pub struct DocLink {
    pub item: ItemId,
    pub line: Line,
    /// The version it shows, or (the working copy) stands on.
    pub version: VersionId,
    /// The working copy of a branch locked here: saved into, committed.
    pub editing: bool,
}

impl DocLink {
    /// The branch it is on, when its folder says (a head's); a version's
    /// comes from the server ([`AppState::pdm_branch_of`]).
    pub fn branch(&self) -> Option<BranchId> {
        match self.line {
            Line::Branch(b) => Some(b),
            _ => None,
        }
    }
}

/// What a document's lock and state let the user do.
#[derive(Clone, Debug, PartialEq)]
pub enum Access {
    /// Not the PDM's: a file of this computer's, edited as ever.
    Local,
    /// The working copy of a branch locked here.
    Editing { branch: BranchId },
    /// A released version (a revision): never changes.
    Released { label: String },
    /// A committed version, or a head of main: locking it starts a branch
    /// from it.
    Committed,
    /// A branch's head, unlocked: locking it carries its work on.
    Unlocked { branch: BranchId },
    /// A branch someone else has locked, or the user with no working copy
    /// of it here (last taken or committed from another of their
    /// computers): carrying it on moves it here.
    Locked { branch: BranchId, lock: Lock },
}

/// Start Editing's card: `AppState::pdm_start_editing`.
#[derive(Clone, Debug, PartialEq)]
pub struct StartEditing {
    pub title: String,
    /// Why the branch cannot be carried on here: who holds it.
    pub note: Option<String>,
    pub choices: Vec<EditChoice>,
}

/// One way to start editing, a row of Start Editing's card: what it does
/// and the command that does it.
#[derive(Clone, Debug, PartialEq)]
pub struct EditChoice {
    pub id: &'static str,
    pub icon: &'static str,
    pub head: String,
    pub sub: String,
    pub cmd: &'static str,
    pub args: Value,
    /// What Enter does.
    pub main: bool,
}

impl Access {
    pub fn editable(&self) -> bool {
        matches!(self, Access::Local | Access::Editing { .. })
    }

    pub fn is_editing(&self) -> bool {
        matches!(self, Access::Editing { .. })
    }
}

/// Where a working copy's commit is (`pdm_commit_state`).
#[derive(Clone, Debug, PartialEq)]
pub enum CommitState {
    /// Nothing changed since its version: nothing to commit.
    Nothing,
    /// Changed: its changes, newest first (none named: saved work found
    /// when it opened).
    Changed(Vec<String>),
    /// Saving and committing now.
    Committing,
    /// Committed here and not changed since: what it made.
    Done(cad_words::Text),
}

impl CommitState {
    /// The Commit button's words: how many changes go, or that none can.
    pub fn label(&self) -> String {
        match self {
            CommitState::Nothing | CommitState::Done(_) => words::NOTHING_TO_COMMIT.text().into(),
            CommitState::Committing => words::COMMITTING.text().into(),
            CommitState::Changed(c) => match c.len() {
                0 => words::COMMIT_CHANGES.text().into(),
                n => words::commit_n_changes(&n).to_string(),
            },
        }
    }
}

/// What waits for a save to finish.
#[derive(Clone, Debug, PartialEq)]
pub enum AfterSave {
    /// Commit it, with this message and lock choice.
    Commit { message: String, keep_lock: bool },
    /// Add it to the PDM (its first commit).
    Add(AddItem),
}

/// A part added to the PDM on its first commit (the Commit dialog's
/// first-time form).
#[derive(Clone, Debug, PartialEq)]
pub struct AddItem {
    pub project: ProjectId,
    /// A bookmark of its project it is linked into once added, `Housing/
    /// Castings` nested, made where there is none (scripts and tests).
    pub bookmark: Option<String>,
    pub title: String,
    pub part_number: Option<String>,
    pub message: String,
    pub keep_lock: bool,
    /// The id the new item takes (the Add's tree chooses it, to find its
    /// upload among the transfers); none: Imbrex Link makes one.
    pub id: Option<ItemId>,
}

/// An Add or a Commit under way: which stage it is at, since when, so
/// it shows on its tab and a stall is said.
#[derive(Clone, Debug)]
pub struct Sending {
    pub stage: Stage,
    pub since: std::time::Instant,
    /// An Add (the document not in the PDM yet), else a Commit.
    pub add: bool,
    /// That it is taking long was said once.
    pub said: bool,
    /// The item its file goes up for, to find its upload among the
    /// transfers: an Add's own (the app picks it), a Commit's link's.
    pub item: Option<ItemId>,
}

/// The stages of an Add or a Commit, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Its unsaved work saved first.
    Saving,
    /// A part weighed and its features read for the manifest.
    Weighing,
    /// The file copied into the store and the version sent to the server.
    Sending,
}

impl Stage {
    /// What it is doing, for the log and a stall's words.
    pub fn doing(self) -> &'static str {
        match self {
            Stage::Saving => words::SAVING_IT.text(),
            Stage::Weighing => words::WEIGHING_IT_FOR_ITS_MANIFEST.text(),
            Stage::Sending => words::SENDING_IT_TO_THE_IMBREX_SERVER.text(),
        }
    }
}

/// A part weighed longer than this goes on without its mass: the mass is
/// a nicety, the version is what was asked for.
pub const WEIGH_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
/// A save longer than this for an Add or a Commit lets it go, said, so it
/// can be asked again: the tab's dot turns meanwhile, and a save that never
/// answers would otherwise hold the document "being added" for good.
pub const SAVE_WAIT: std::time::Duration = std::time::Duration::from_secs(120);
/// Sending longer than this is said once, and carries on: a big file to a
/// store on a share takes time, and every call it makes ends by itself.
pub const SEND_SAY: std::time::Duration = std::time::Duration::from_secs(60);

/// Where a document's undo steps stood as a version was made of it: how many
/// there were, and the newest by its number where the engine numbers them. A
/// count alone took a step made in place of one undone for the one committed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UndoBase {
    len: usize,
    at: Option<u64>,
}

impl UndoBase {
    fn moved_to(self, now: UndoBase) -> bool {
        match (self.at, now.at) {
            (Some(a), Some(b)) => a != b,
            _ => self.len != now.len,
        }
    }
}

/// The documents' side of the PDM's state.
#[derive(Clone, Debug, Default)]
pub struct Docs {
    pub links: HashMap<DocId, DocLink>,
    /// The versions in Recent were looked at in another order since
    /// Settings were saved (`pdm_recent`).
    pub opened_moved: bool,
    /// Undo steps a document had when it was opened or last committed:
    /// the ones since are what the Commit dialog lists.
    pub undo_base: HashMap<DocId, UndoBase>,
    pub after_save: HashMap<DocId, AfterSave>,
    /// A document being added from a file of its own outside the cache,
    /// saved again into the cache's folder for new items to go from there: its own file, which it is pointed back at if the Add
    /// does not go.
    pub staged_from: HashMap<DocId, PathBuf>,
    /// The files that went to Imbrex, to be moved out of their folders
    /// once the tree going finishes.
    pub to_move: Vec<PathBuf>,
    /// A part being weighed and read for its commit: its undo history when
    /// its save was done. Changed by the time the engine answers (an edit
    /// made while it saved, run after the save), what was read is not the
    /// file's, and goes unused.
    pub weighing: HashMap<DocId, Vec<String>>,
    /// A part's default configuration meshed with its weighing, where
    /// another shows: what its commit's thumbnail is drawn from, taken by the commit.
    pub(crate) pictured: HashMap<DocId, Box<AsDefault>>,
    /// An algorithmic part's script checked with its weighing
    /// (`algo.check`): what its manifest says of it.
    pub(crate) algo_checked: HashMap<DocId, pdm_protocol::AlgoManifest>,
    /// Each body's part number in each configuration, read with its
    /// weighing (the engine's configuration table): what its
    /// manifest lists. Missing: the configuration showing's alone.
    pub(crate) body_numbers_checked: HashMap<DocId, Vec<pdm_protocol::BodyNumberUse>>,
    /// An assembly's bodies measured for its commit, where it has virtual
    /// parts: what each weighs, for its line in a bill of
    /// materials.
    pub(crate) virtual_weighed: HashMap<DocId, cad_protocol::evaluate::MassPropertiesResult>,
    /// The other items in the organisation holding the part numbers each
    /// document gives, as the server last said (`part_numbers.held`): the commit dialog and This Part's Release… say
    /// so, and Release is refused before the server is asked.
    pub numbers_held: HashMap<DocId, Vec<pdm_protocol::NumberHolder>>,
    /// Copies of other parts' items, and what each part offers.
    pub(crate) interfaces: crate::pdm_interfaces::Interfaces,
    /// Documents whose commit is under way.
    pub committing: BTreeSet<DocId>,
    /// The document whose open sketch or tool a dialog's Add or Commit
    /// accepted and waits on, to go again once it is kept
    /// (`pdm_commit_again`); where it stays open, its build refused,
    /// the dialog says why.
    pub accepting: Option<DocId>,
    /// Branches whose working copy here is being brought up to what another
    /// of the user's computers committed: their tabs take no change and no
    /// save until it is.
    pub catching_up: BTreeSet<BranchId>,
    /// The versions a working copy here was told it is behind, once each
    /// (a reconnect tells again).
    pub told_moved_on: BTreeSet<(BranchId, VersionId)>,
    /// How far each of `committing` is, and since when: the tab says it,
    /// and one that stalls is said and let go (`pdm_watch_sending`).
    pub sending: HashMap<DocId, Sending>,
    /// What a part being weighed goes on to: kept here too, so a weighing
    /// that never answers goes on without its mass.
    pub weighing_then: HashMap<DocId, AfterSave>,
    /// What the last commit or add here made ("Committed v2"): the pane
    /// says it, with a tick, while nothing has changed since.
    pub committed: HashMap<DocId, cad_words::Text>,
    /// Items being opened (the Open button says so), and the file each is
    /// opening from once the server has given it, so a file the engine
    /// cannot open lets its item go too.
    pub opening: BTreeSet<ItemId>,
    pub opening_files: HashMap<PathBuf, ItemId>,
    /// Branches locked here whose working copy is being made again
    /// (`AppState::pdm_reclaim`): `true` while it is asked, `false`
    /// once that failed or the branch was let go here, so it is not asked
    /// again over and over.
    pub reclaiming: BTreeMap<BranchId, bool>,
    /// A merge waiting for the branch it goes into to be locked and opened
    /// (`AppState::merge_wanted_tick`).
    pub merge_wanted: Option<crate::pdm_merge_start::Wanted>,
    /// Why the last merge asked for did not start: a program asking for one is
    /// told.
    pub merge_stopped: Option<cad_words::Text>,
    /// The configuration an item being opened is to show once it is open
    /// (found in the search by that configuration).
    pub show_after: HashMap<ItemId, u64>,
    /// Branches waited on, and asked to be unlocked.
    pub waiting: BTreeSet<BranchId>,
    /// The part number and description each document's file holds
    /// (the app's `pdm` section), as edited.
    pub props: HashMap<DocId, ItemProps>,
    /// A title given and on its way to the engine: the name the next save
    /// writes into the file.
    pub titles: HashMap<DocId, String>,
    /// Copy as New Item: copies being opened (by their file), and the
    /// documents that are copies, each of the version it came from.
    /// Each with the title of the item it is a copy of, which names it.
    pub copy_opening: HashMap<PathBuf, (pdm_protocol::VersionId, String)>,
    pub copies: HashMap<DocId, pdm_protocol::VersionId>,
    /// What each component's file is in the cache (`link_of`), read once
    /// rather than every frame; checked again after anything comes back
    /// from the PDM or the engine (a head moved, a lock), by its folder's
    /// [`LinkStamp`] alone: read anew only when that changed. Forgetting
    /// them all instead had every component's head read and parsed on the
    /// UI thread after each answer (the performance review).
    pub(crate) file_links: std::cell::RefCell<HashMap<PathBuf, FileLink>>,
    /// Bumped by each answer: an entry of an older one is checked first.
    pub(crate) file_links_seen: std::cell::Cell<u64>,
    /// Heads that moved while an assembly with unsaved changes used their
    /// part (which the engine keeps loaded for it): (item, line, version,
    /// the version before), followed once it is saved.
    pub moved_waiting: Vec<(ItemId, Follow, VersionId, VersionId)>,
    /// Working copies whose file holds work its version does not (saved
    /// before the app last quit), as the client found it off the UI
    /// thread when they opened: the Commit button reads this, never the
    /// files.
    pub saved_work: HashMap<DocId, bool>,
    /// Working copies whose saved work the client was asked of and did not
    /// say (an error, or Imbrex offline): the file asked of, and why. Asked
    /// again once Imbrex is online, and a Commit's tree waits for them
    /// meanwhile, never taking them as unchanged.
    pub work_unread: HashMap<DocId, (PathBuf, cad_words::Text)>,
    /// A save asked with only what shows changed: as it lands, its file is marked
    /// no work to commit (`cache::note_shown_only`).
    pub shown_save: std::collections::HashSet<DocId>,
}

impl Docs {
    /// A document closed: nothing of it stays to be taken by another that
    /// gets its id (a new kernel numbers from 1 again).
    pub fn forget(&mut self, doc: DocId) {
        self.links.remove(&doc);
        self.undo_base.remove(&doc);
        self.after_save.remove(&doc);
        self.staged_from.remove(&doc);
        self.committing.remove(&doc);
        self.committed.remove(&doc);
        self.props.remove(&doc);
        self.titles.remove(&doc);
        self.copies.remove(&doc);
        self.saved_work.remove(&doc);
        self.work_unread.remove(&doc);
        self.shown_save.remove(&doc);
        self.links_changed();
    }

    /// Something came back that may have moved a head or a lock: each
    /// file's link is checked again the next time it is asked for.
    pub(crate) fn links_changed(&self) {
        self.file_links_seen.set(self.file_links_seen.get() + 1);
    }

    /// Only what open documents hold stays (before their ids change).
    pub fn retain(&mut self, open: &dyn Fn(DocId) -> bool) {
        self.links.retain(|k, _| open(*k));
        self.undo_base.retain(|k, _| open(*k));
        self.after_save.retain(|k, _| open(*k));
        self.staged_from.retain(|k, _| open(*k));
        self.committing.retain(|k| open(*k));
        self.committed.retain(|k, _| open(*k));
        self.props.retain(|k, _| open(*k));
        self.titles.retain(|k, _| open(*k));
        self.copies.retain(|k, _| open(*k));
        self.saved_work.retain(|k, _| open(*k));
        self.work_unread.retain(|k, _| open(*k));
        self.shown_save.retain(|k| open(*k));
    }

    /// Documents' ids changed (the kernel started again).
    pub fn remap(&mut self, to: &dyn Fn(DocId) -> DocId) {
        self.links = self.links.drain().map(|(k, v)| (to(k), v)).collect();
        self.undo_base = self.undo_base.drain().map(|(k, v)| (to(k), v)).collect();
        self.after_save = self.after_save.drain().map(|(k, v)| (to(k), v)).collect();
        self.staged_from = self.staged_from.drain().map(|(k, v)| (to(k), v)).collect();
        self.props = self.props.drain().map(|(k, v)| (to(k), v)).collect();
        self.committed = self.committed.drain().map(|(k, v)| (to(k), v)).collect();
        self.copies = self.copies.drain().map(|(k, v)| (to(k), v)).collect();
        self.titles = self.titles.drain().map(|(k, v)| (to(k), v)).collect();
        self.saved_work = self.saved_work.drain().map(|(k, v)| (to(k), v)).collect();
        self.work_unread = self.work_unread.drain().map(|(k, v)| (to(k), v)).collect();
        self.shown_save = self.shown_save.drain().map(to).collect();
        self.committing = self.committing.iter().map(|d| to(*d)).collect();
    }
}

/// What the PDM keeps in an item's file beside the engine's objects
/// (the app's `pdm` section): its part number and description,
/// versioned with it. Its title is the document's name.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ItemProps {
    pub part_number: String,
    pub description: String,
}

/// The section the PDM keeps in a file.
pub const SECTION: &str = "pdm";

/// Items kept in Recent (the PDM tab's page, the start page's list).
const RECENT_ITEMS: usize = 20;

/// A file's link as last read, and what its folder looked like then.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FileLink {
    pub link: Option<DocLink>,
    pub stamp: LinkStamp,
    /// The [`Docs::file_links_seen`] it was read or checked at.
    pub seen: u64,
}

/// What `link_of` reads in a file's folder that can change while the file
/// stays: when its head's record was written, and whether it is held to a
/// version. Two `stat`s, where reading it is a canonicalised path, a read
/// and a parse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LinkStamp {
    head: Option<std::time::SystemTime>,
    held: bool,
}

impl LinkStamp {
    pub(crate) fn of(path: &Path) -> LinkStamp {
        let folder = path.parent().unwrap_or(path);
        LinkStamp {
            head: std::fs::metadata(folder.join(crate::pdm_link::cache::HEAD))
                .and_then(|m| m.modified())
                .ok(),
            held: folder.join(crate::pdm_link::cache::HELD).is_file(),
        }
    }
}

/// What a file at `path` is in the cache at `root` (`<cache>/<store>`),
/// from its folder and the head's record there.
pub fn link_of(root: &Path, path: &Path) -> Option<DocLink> {
    if !is_file_name(path.file_name()?.to_str()?) {
        return None;
    }
    let folder = path.parent()?;
    let item_dir = folder.parent()?;
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
    // a path made from the root is under it as written; only another
    // spelling of it (a link, `..`) is worth resolving
    let store = match crate::pdm_as_it_was::cache_of(item_dir) {
        // a sub-assembly as an older version had it
        Some(cache) => cache,
        None => item_dir.parent()?,
    };
    if store != root && canon(store) != canon(root) {
        return None;
    }
    let item = ItemId(id_of(item_dir)?);
    let name = folder.file_name()?.to_str()?;
    let head = || -> Option<crate::pdm_link::cache::Head> {
        let text = std::fs::read(folder.join(crate::pdm_link::cache::HEAD)).ok()?;
        serde_json::from_slice(&text).ok()
    };
    if name == MAIN {
        let h = head()?;
        return Some(DocLink {
            item,
            line: Line::Main,
            version: h.version,
            editing: false,
        });
    }
    let id = id_of(folder)?;
    if folder.join(crate::pdm_link::cache::HELD).is_file() {
        return Some(DocLink {
            item,
            line: Line::Version,
            version: VersionId(id),
            editing: false,
        });
    }
    let h = head()?;
    Some(DocLink {
        item,
        line: Line::Branch(BranchId(id)),
        version: h.version,
        editing: h.editing,
    })
}

/// A branch's name for the user and today: `leo-hughes-2026-10-21`,
/// `-2` after it if the item has one by that name.
pub fn branch_name(user: &str, today: &str, taken: &[String]) -> String {
    let mut base: String = user
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    while base.contains("--") {
        base = base.replace("--", "-");
    }
    let base = format!("{}-{today}", base.trim_matches('-'));
    if !taken.iter().any(|t| t == &base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|n| !taken.iter().any(|t| t == n))
        .expect("a free name")
}

/// A change or save refused while a working copy is brought up to what
/// another of the user's computers committed.
const CATCHING_UP: cad_words::Msg = words::BRINGING_IT_UP_TO_DATE_WITH;

/// The commands of a part's or an assembly's own that only look at it: what
/// shows, what is selected, how it is measured and where a panel is
/// scrolled, open or folded. Every other command of theirs changes it
/// ([`changes_document`]), so one added later is refused on a version that
/// cannot be changed until it is listed here.
const LOOKING: &[&str] = &[
    // an algorithmic part's arguments and Build to Here are this computer's, as is its script read again from its file
    "algo.build_all",
    "algo.build_to_here",
    "algo.edit_argument",
    "algo.go_to_line",
    "algo.reload_file",
    "algo.reset_arguments",
    "algo.set_argument",
    "algo.stop",
    "assembly.arguments",
    "assembly.edit_in_context",
    "part.show_interfaces",
    "assembly.exit_isolate",
    // what a tool began, dropped: nothing of it is kept
    "assembly.grab_cancel",
    "assembly.place_cancel",
    "assembly.split_cancel",
    "assembly.sub_cancel",
    "assembly.transform_cancel",
    "assembly.hide",
    "assembly.insert_close",
    "assembly.isolate",
    "assembly.left_tab",
    "assembly.mesh_level",
    "assembly.open_part",
    "assembly.pick_datum",
    "assembly.pick_inner",
    "assembly.show_all",
    "assembly.toggle_inner",
    "assembly.toggle_planes",
    "assembly.toggle_visible",
    "assembly.transparent",
    "body.toggle_visible",
    "configuration.rebuild_all",
    "configuration.search",
    "configuration.show",
    "configuration.stop_builds",
    "configuration.table",
    "configuration.table_layout",
    "configuration.table_show",
    "configuration.table_side",
    "curves.fit_cancel",
    "curves.transform_cancel",
    "display_state.fold",
    "display_state.revert",
    "display_state.show",
    "feature.select_pick",
    "feature.show_final",
    "feature.why",
    "feature.why_details",
    "group.select",
    "group.select_row",
    "look.edit_search",
    "look.save_to_library",
    "look.search",
    "look.section",
    "look.select",
    "look.toggle_category",
    "part.export_close",
    "part.export_option",
    "part.export_run",
    "part.left_tab",
    "part.return_to_assembly",
    "part.select",
    "part.show_context",
    "plane.resize",
    "property.body_table",
    "property.missing_table",
    "property.show",
    "property.table",
    "property.templates",
    "ref_image.toggle_visible",
    "sketch.cancel",
    "part_template.select",
    "part_template.write",
    "sketch.check",
    "sketch.comb_density",
    "sketch.comb_scale",
    "sketch.curvature_comb",
    "sketch.details",
    "sketch.find_intersections",
    "sketch.select",
    "sketch.select_chain",
    "sketch.select_held",
    "sketch.show_control_points",
    "tree.follow_view",
    "tree.select_folder",
    "tree.select_in_folder",
    "tree.toggle",
    "variable.select",
    "variable.show",
    "variable.show_bound",
];

/// What opens a feature, a sketch, a mate or a pattern in its panel, and
/// closes it again: a change where the document can be changed, and a look
/// where it cannot, its panel's controls all greyed (`AppState::viewing`).
const OPENS_TO_LOOK: &[&str] = &[
    // a double-click on a face goes to its line; where a click writes no
    // query there is none to take back
    "algo.take_back_query",
    "assembly.edit_mate",
    "assembly.edit_pattern",
    "body.edit",
    "feature.accept",
    "feature.cancel",
    "feature.edit",
    "feature.edit_copier",
    "mate.accept",
    "mate.cancel",
    "pattern.accept",
    "pattern.cancel",
    "ref_image.accept",
    "ref_image.cancel",
    "ref_image.edit",
    "sketch.discard",
    "sketch.edit",
    "sketch.exit",
];

/// Whether a command changes the part or assembly it runs on.
pub fn changes_document(id: &str) -> bool {
    let area = id.split_once('.').map_or(id, |(area, _)| area);
    match area {
        "algo" | "assembly" | "body" | "boundary" | "configuration" | "constraint" | "curves"
        | "display_state" | "document" | "feature" | "group" | "import" | "look" | "mate"
        | "part" | "pattern" | "plane" | "property" | "ref_image" | "sketch" | "tool"
        | "transform" | "tree" | "variable" => !LOOKING.contains(&id),
        "edit" => matches!(
            id,
            "edit.undo"
                | "edit.redo"
                | "edit.cut"
                | "edit.paste"
                | "edit.duplicate"
                | "edit.delete"
                | "edit.delete_answer"
                | "edit.delete_option"
        ),
        // what is typed over a body's mass, and a sheet body's bends, rule,
        // limits and table; keeping or sharing the table writes elsewhere
        "evaluate" => matches!(
            id,
            "evaluate.bend_rule"
                | "evaluate.bend_value"
                | "evaluate.body_centre"
                | "evaluate.body_mass"
                | "evaluate.body_print"
                | "evaluate.sheet_limit"
                | "evaluate.sheet_limit_clear"
                | "evaluate.sheet_rule"
                | "evaluate.sheet_table"
                | "evaluate.sheet_value"
                | "evaluate.table_add_row"
                | "evaluate.table_cell"
                | "evaluate.table_name"
                | "evaluate.table_remove_row"
                | "evaluate.table_source"
        ),
        // a script's
        "model" => id == "model.change",
        "pdm" => {
            id.starts_with("pdm.reference_") || matches!(id, "pdm.insert" | "pdm.replace_component")
        }
        _ => false,
    }
}

/// Whether a command opens something of a document, or closes it.
pub fn opens_to_look(id: &str) -> bool {
    OPENS_TO_LOOK.contains(&id)
}

/// Whether a command is refused on a document that cannot be changed here:
/// it changes it, and does not open something of it to look at.
pub fn refused_to_look(id: &str) -> bool {
    changes_document(id) && !opens_to_look(id)
}

/// Drawings in the PDM's documents layer: their own ids beside the
/// engine's documents, whose ids never reach the top bit. A drawing is an
/// item as a part is (its file `item.vola`, its versions and locks); what
/// differs (its name, its undo history, its save) branches on this.
pub const DRAWING_BIT: u32 = 0x8000_0000;

pub fn drawing_doc(id: crate::drawing_edit::DrawingId) -> DocId {
    DocId(DRAWING_BIT | id.0)
}

pub fn as_drawing(doc: DocId) -> Option<crate::drawing_edit::DrawingId> {
    (doc.0 & DRAWING_BIT != 0).then_some(crate::drawing_edit::DrawingId(doc.0 & !DRAWING_BIT))
}

/// The commands of a drawing's own that only look at it, pick in it, print
/// it or export it. Every other one of theirs changes what is saved
/// ([`changes_drawing`]): the views' Hidden Lines, Tangent and ghosts
/// toggles, Show Part and Cancel View (it removes the view) too.
const DRAWING_LOOKING: &[&str] = &[
    "drawing.cancel",
    "drawing.close_dialog",
    "drawing.create",
    "drawing.done",
    "drawing.export_option",
    "drawing.export_run",
    "drawing.hover",
    "drawing.left_tab",
    "drawing.new",
    "drawing.new_dialog",
    "drawing.new_from_part",
    "drawing.open_model",
    "drawing.properties",
    "drawing.select",
    "drawing.show_lost",
    "outline.filter",
    "outline.frame",
    "outline.select",
    "outline.toggle",
    "sheet.next",
    "sheet.previous",
    "sheet.properties",
    "style.select",
    "style.toggle_folder",
];

/// Whether a command changes the drawing showing: refused on one that
/// cannot be changed here, as a part's are ([`changes_document`], whose
/// Undo, clipboard and sketching it shares).
pub fn changes_drawing(id: &str) -> bool {
    let area = id.split_once('.').map_or(id, |(area, _)| area);
    match area {
        "annotate" | "dimension" | "drawing" | "model_view" | "note" | "outline" | "projected"
        | "reattach" | "section" | "sheet" | "style" => !DRAWING_LOOKING.contains(&id),
        "template" => matches!(
            id,
            "template.add_sheet"
                | "template.field"
                | "template.new_sheet_dialog"
                | "template.new_sheet_ok"
                | "template.picture"
                | "template.properties"
                | "template.set"
                | "template.set_sheet"
                | "template.symbol"
        ),
        _ => changes_document(id),
    }
}

/// Where an open document stands in the PDM (`AppState::pdm_where`).
#[derive(Clone, Debug, PartialEq)]
pub struct DocWhere {
    /// "v4", "v4→" (changed since), or a release's label.
    pub version: Option<String>,
    pub branch: Option<String>,
    pub tip: String,
}

impl AppState {
    pub(crate) fn pdm_drawing(&self, doc: DocId) -> Option<&crate::drawing_edit::DrawingEditor> {
        let id = as_drawing(doc)?;
        self.drawings.iter().find(|d| d.id == id)
    }

    /// The document the PDM's commands act on: the drawing showing, else
    /// the part or assembly.
    pub fn pdm_active_doc(&self) -> Option<DocId> {
        if let Some(e) = self.drawing() {
            return Some(drawing_doc(e.id));
        }
        self.active().map(|d| d.id)
    }

    /// A document's file (a drawing's too).
    pub(crate) fn pdm_doc_path(&self, doc: DocId) -> Option<PathBuf> {
        match as_drawing(doc) {
            Some(_) => self.pdm_drawing(doc)?.path.clone(),
            None => self.doc(doc)?.state.path.clone(),
        }
    }

    /// A document's name (a drawing's too).
    pub(crate) fn pdm_doc_label(&self, doc: DocId) -> Option<String> {
        match as_drawing(doc) {
            Some(_) => Some(self.pdm_drawing(doc)?.drawing.name.clone()),
            None => Some(self.doc(doc)?.state.label.clone()),
        }
    }

    /// What an algorithmic part opened from the cache is called: as its item.
    /// Its file is its script alone, with no name in it, so the engine calls it
    /// after the file, whose name in the cache is every item's ("item"); its
    /// commit then renamed its item to that. None for one called
    /// anything else, and until its item is known.
    fn pdm_script_title(&self, doc: DocId) -> Option<String> {
        let d = self.doc(doc).filter(|d| d.state.algo.is_some())?;
        let after_file = |f: &str| {
            let stem = f.rsplit_once('.').map_or(f, |(stem, _)| stem);
            stem == d.state.label
        };
        if !after_file(crate::pdm_link::layout::FILE) {
            return None;
        }
        let title = &self.pdm.summary(self.pdm_link(doc)?.item)?.title;
        (*title != d.state.label).then(|| title.clone())
    }

    /// The title of the item whose file in the cache `path` is; none for any
    /// other file, and until its item is known.
    pub(crate) fn pdm_file_title(&self, path: &Path) -> Option<String> {
        let link = link_of(&self.pdm_cache_root()?, path)?;
        Some(self.pdm.summary(link.item)?.title.clone())
    }

    /// Calls each algorithmic part open from the cache as its item is
    /// ([`Self::pdm_script_title`]); whether any was.
    pub(crate) fn pdm_name_scripts(&mut self) -> bool {
        let named: Vec<(DocId, String)> = self
            .documents
            .iter()
            .filter_map(|d| Some((d.id, self.pdm_script_title(d.id)?)))
            .collect();
        for (doc, title) in &named {
            if let Some(d) = self.doc_mut(*doc) {
                d.state.label.clone_from(title);
            }
            let (doc, title) = (*doc, title.clone());
            // the engine's own too, which the next reply says it by
            self.worker.submit_as(Task::Background, move |k| {
                match crate::app_state::block(async {
                    k.doc_rename(doc, &title).await?;
                    k.doc_tree(doc).await
                }) {
                    Ok(tree) => crate::app_state::KernelReply::Tree { doc, tree },
                    Err(e) => crate::app_state::KernelReply::Failed {
                        doc: Some(doc),
                        what: words::RENAME.into(),
                        message: crate::app_state::human_text(&e),
                        leave_sketch: false,
                    },
                }
            });
        }
        !named.is_empty()
    }

    /// A document's undo steps that a version keeps, oldest first (a drawing's
    /// too): what commits and what is listed as changed, so no step that only
    /// changes what shows, as `changes_document` has it (`SHOWN_STEPS`; an assembly's).
    pub(crate) fn pdm_undo(&self, doc: DocId) -> Vec<String> {
        match as_drawing(doc) {
            Some(_) => self
                .pdm_drawing(doc)
                .map(|e| e.undo.iter().map(|(n, _)| n.clone()).collect())
                .unwrap_or_default(),
            // the engine names them most recent first
            None => self
                .doc(doc)
                .map(|d| {
                    d.state
                        .undo
                        .iter()
                        .rev()
                        .filter(|s| !crate::part_state::is_shown_step(s))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The numbers of the steps [`Self::pdm_undo`] names, and the newest
    /// gone from the log; a drawing's have none.
    fn pdm_undo_numbers(&self, doc: DocId) -> Option<(Vec<u64>, u64)> {
        let d = self.doc(doc).filter(|_| as_drawing(doc).is_none())?;
        let of = |s: &str| !crate::part_state::is_shown_step(s);
        crate::files::step_numbers(&d.state.undo, &d.state.undo_steps, of)
    }

    /// Where `doc`'s undo steps stand, for `undo_base`.
    pub(crate) fn pdm_undo_base(&self, doc: DocId) -> UndoBase {
        UndoBase {
            len: self.pdm_undo(doc).len(),
            at: self
                .pdm_undo_numbers(doc)
                .map(|(steps, gone)| steps.first().copied().unwrap_or(gone)),
        }
    }

    /// Where they stood as it was opened or last committed.
    fn pdm_committed_at(&self, doc: DocId) -> UndoBase {
        let base = self.pdm.docs.undo_base.get(&doc);
        base.copied().unwrap_or_default()
    }

    /// Whether its undo steps stand as they did then.
    #[cfg(test)]
    pub(crate) fn pdm_at_commit(&self, doc: DocId) -> bool {
        !self.pdm_committed_at(doc).moved_to(self.pdm_undo_base(doc))
    }

    /// Whether a document has work its file lacks that a version would keep (a
    /// drawing's too).
    pub(crate) fn pdm_unsaved(&self, doc: DocId) -> bool {
        match as_drawing(doc) {
            Some(_) => self.pdm_drawing(doc).is_some_and(|e| e.modified),
            None => self.doc(doc).is_some_and(|d| {
                self.has_unsaved_work(d) && !Self::only_shown_changed(d)
                    || self.files.dirty.contains(&d.id)
                    || self.virtual_unsaved(d)
            }),
        }
    }

    /// A save is asked: whether all it adds to a working copy is what shows, for
    /// when it lands (`pdm_saved`).
    pub(crate) fn pdm_note_shown_save(&mut self, doc: DocId) {
        // a part's model unchanged is what shows alone; an
        // assembly's undo steps say
        let shown = self.pdm_access(doc).is_editing()
            && self
                .doc(doc)
                .is_some_and(|d| d.state.assembly.is_none() || Self::only_shown_changed(d))
            && !self.pdm_has_changes(doc);
        if shown {
            self.pdm.docs.shown_save.insert(doc);
        } else {
            self.pdm.docs.shown_save.remove(&doc);
        }
    }

    /// What kind of item a document is.
    pub(crate) fn pdm_doc_kind(&self, doc: DocId) -> ItemKind {
        match as_drawing(doc) {
            Some(_) => ItemKind::Drawing,
            None if self.doc(doc).is_some_and(|d| d.state.assembly.is_some()) => ItemKind::Assembly,
            None => ItemKind::Part,
        }
    }

    /// This computer's cache for the org's store: `<cache>/<store>`.
    pub(crate) fn pdm_cache_root(&self) -> Option<PathBuf> {
        let store = self.pdm.me.as_ref()?.org.store;
        Some(PathBuf::from(&self.settings.pdm.cache).join(store.0.to_string()))
    }

    /// What `doc` is in the PDM, if anything.
    pub fn pdm_link(&self, doc: DocId) -> Option<&DocLink> {
        if !self.pdm.on() {
            return None;
        }
        self.pdm.docs.links.get(&doc)
    }

    /// The active part's, assembly's or drawing's link.
    pub fn pdm_active_link(&self) -> Option<&DocLink> {
        self.pdm_link(self.pdm_active_doc()?)
    }

    /// The branch a link's version is on, as its folder or the server says.
    pub fn pdm_branch_of(&self, l: &DocLink) -> Option<BranchId> {
        l.branch().or_else(|| {
            self.pdm
                .details
                .get(&l.item)?
                .version(l.version)
                .map(|v| v.branch)
        })
    }

    /// What the user may do with `doc`.
    pub fn pdm_access(&self, doc: DocId) -> Access {
        let Some(l) = self.pdm_link(doc) else {
            return Access::Local;
        };
        if l.editing
            && let Line::Branch(b) = l.line
        {
            return Access::Editing { branch: b };
        }
        let detail = self.pdm.details.get(&l.item);
        // a version that is a revision: released, never changes; its branch's
        // newest, nobody's lock on it, is one to carry on (below), as its
        // branch's own tab says
        let carry = l.line == Line::Version
            && matches!(self.pdm_head_of(l.item, l.version), Some((_, None)));
        if let Some(v) = detail.and_then(|d| d.version(l.version))
            && let Some(r) = v.revisions.iter().max_by_key(|r| r.at)
            && matches!(l.line, Line::Version | Line::Main)
            && !carry
        {
            return Access::Released {
                label: r.label.clone(),
            };
        }
        match l.line {
            Line::Branch(b) => match self.pdm_lock_on(l.item, b) {
                Some(lock) => Access::Locked { branch: b, lock },
                None => Access::Unlocked { branch: b },
            },
            // a branch's latest version opened as itself (its row in the
            // graph double-clicked) is that branch, nobody's lock on it:
            // locking it carries the branch on, never starts another
            Line::Version => match self.pdm_head_of(l.item, l.version) {
                Some((b, None)) => Access::Unlocked { branch: b },
                // someone else's, or the user's on another computer, says
                // whose as the branch itself does; one of
                // this computer's has its working copy to open instead
                Some((b, Some(lock)))
                    if Some(lock.user.id) != self.pdm.me_id()
                        || !self.pdm_this_computer(lock.device.id) =>
                {
                    Access::Locked { branch: b, lock }
                }
                _ => Access::Committed,
            },
            Line::Main => Access::Committed,
        }
    }

    /// The lock on `item`'s branch, as its page has it, else its row.
    pub(crate) fn pdm_lock_on(&self, item: ItemId, branch: BranchId) -> Option<pdm_protocol::Lock> {
        self.pdm
            .details
            .get(&item)
            .and_then(|d| d.item.as_ref())
            .and_then(|i| i.branches.iter().find(|x| x.id == branch))
            .and_then(|x| x.lock.clone())
            .or_else(|| {
                self.pdm
                    .summary(item)
                    .and_then(|s| s.locks.iter().find(|k| k.branch == branch).cloned())
            })
    }

    /// The branch whose latest version `version` is, and its lock: the
    /// version's own branch, when it has not moved on past it.
    pub(crate) fn pdm_head_of(
        &self,
        item: ItemId,
        version: VersionId,
    ) -> Option<(BranchId, Option<Lock>)> {
        let d = self.pdm.details.get(&item)?;
        let on = d.version(version)?.branch;
        let b = d.item.as_ref()?.branches.iter().find(|b| b.id == on)?;
        (b.head == version).then(|| (b.id, b.lock.clone()))
    }

    /// What the status bar says of the active document when it cannot be
    /// changed here ("Pump Housing is not locked · continue its branch or
    /// start a new one to edit it").
    pub(crate) fn pdm_hint(&self) -> Option<String> {
        if self.start_page {
            return (self.page_tab == crate::app_state::PageTab::Org).then(|| {
                match self.pdm.admin.page {
                    crate::pdm_admin::AdminPage::Project(p) => {
                        words::p_s_settings_a_change_here(&self.pdm.project_name(p)).to_string()
                    }
                    _ => words::ORGANISATION_SETTINGS_A_CHANGE_APPLIES_TO
                        .text()
                        .into(),
                }
            });
        }
        let doc = self.pdm_active_doc()?;
        // a branch being merged into it: what to do there
        if let Some(h) = self.merge_hint() {
            return Some(h);
        }
        let name = &self.pdm_doc_label(doc)?;
        Some(match self.pdm_access(doc) {
            Access::Unlocked { .. } => words::name_is_not_locked_click_the(&name).to_string(),
            Access::Committed => words::name_is_a_committed_version_click(&name).to_string(),
            Access::Released { label } => {
                words::name_label_is_released_and_never(&label, &name).to_string()
            }
            Access::Locked { lock, .. } if Some(lock.user.id) == self.pdm.me_id() => {
                words::you_have_name_locked_on_name2(&name, &lock.device.name).to_string()
            }
            Access::Locked { lock, .. } => {
                words::name_has_name2_locked_start_a(&lock.user.name, &name).to_string()
            }
            Access::Local | Access::Editing { .. } => return None,
        })
    }

    /// Whether `doc` may be changed here.
    pub fn pdm_editable(&self, doc: DocId) -> bool {
        self.pdm_access(doc).editable()
    }

    /// The version number a document stands on.
    pub fn pdm_number(&self, doc: DocId) -> Option<u32> {
        let l = self.pdm_link(doc)?;
        self.pdm
            .details
            .get(&l.item)?
            .version(l.version)
            .map(|v| v.number)
    }

    /// A released version's revision, when the document shows one: opened
    /// as itself or as main, or on the branch it was released from, let go
    /// since and nothing committed after it (the tab a release was made in).
    pub fn pdm_revision(&self, doc: DocId) -> Option<pdm_protocol::Revision> {
        let l = self.pdm_link(doc)?;
        if l.editing {
            return None;
        }
        let v = self.pdm.details.get(&l.item)?.version(l.version)?;
        if let Some(b) = l.branch()
            && (v.branch != b || self.pdm_lock_on(l.item, b).is_some())
        {
            return None;
        }
        crate::pdm_releases::newest(v).cloned()
    }

    /// Someone's branch a document carries on, not locked: named beside
    /// its version.
    pub fn pdm_carried_on(&self, doc: DocId) -> Option<String> {
        let Access::Unlocked { branch } = self.pdm_access(doc) else {
            return None;
        };
        let l = self.pdm_link(doc)?;
        self.pdm
            .details
            .get(&l.item)?
            .item
            .as_ref()?
            .branches
            .iter()
            .find(|b| b.id == branch)
            .filter(|b| b.from.is_some())
            .map(|b| b.name.clone())
    }

    /// The name of the branch a document's version is on, as the server has
    /// it.
    pub fn pdm_branch_name(&self, doc: DocId) -> Option<String> {
        let l = self.pdm_link(doc)?;
        let b = self.pdm_branch_of(l)?;
        self.pdm
            .details
            .get(&l.item)?
            .item
            .as_ref()?
            .branches
            .iter()
            .find(|x| x.id == b)
            .map(|x| x.name.clone())
    }

    /// Where an open document stands in the PDM, for a list naming it beside
    /// others (Insert Components, a drawing's models: the same part open
    /// three times must read as three things): its version ("→" after it when
    /// it has changes not committed, as its tab has it) or release, its
    /// branch, and a sentence for a tooltip. `None`: not in the PDM.
    pub fn pdm_where(&self, doc: DocId) -> Option<DocWhere> {
        let l = self.pdm_link(doc)?;
        let branch = self.pdm_branch_name(doc);
        let on = branch
            .as_ref()
            .map_or(String::new(), |b| words::on_b(&b).to_string());
        if let Some(r) = self.pdm_revision(doc) {
            return Some(DocWhere {
                tip: words::released_as_label_on(&r.label, &on).to_string(),
                version: Some(r.label),
                branch,
            });
        }
        let changed = l.editing && self.pdm_has_changes(doc);
        let v = self.pdm_number(doc).map(|n| format!("v{n}"));
        let tip = match (&v, changed) {
            (Some(v), true) => words::from_v_on_changes_not_committed(&on, &v).to_string(),
            (Some(v), false) => format!("{v}{on}"),
            (None, _) => words::nothing_committed_on_yet(&on).to_string(),
        };
        Some(DocWhere {
            version: v.map(|v| if changed { format!("{v}→") } else { v }),
            branch,
            tip,
        })
    }

    /// The Add dialog just opened for a copy (Copy as New Item), its own or
    /// its tree's top row: named as the copy is, and its part number empty. The model's name and number are on
    /// their way to the engine, and read as its original's until it
    /// answers. An algorithmic part's number is its script's.
    fn pdm_copy_dialog(&mut self, doc: DocId, name: String) {
        use crate::pdm_dialogs::Dialog;
        let algo = self.doc(doc).is_some_and(|d| d.state.algo.is_some());
        let (title, number) = match &self.pdm.view.dialog {
            Some(Dialog::Tree)
                if self.pdm.tree.as_ref().is_some_and(|t| {
                    t.top == doc && t.items[0].goes == crate::pdm_tree::Goes::New
                }) =>
            {
                (
                    crate::pdm_tree::title_key(0),
                    crate::pdm_tree::number_key(0),
                )
            }
            Some(Dialog::Commit(c)) if c.add.is_some() && c.docs == [doc] => {
                ("add.title".to_owned(), "add.part_number".to_owned())
            }
            _ => return,
        };
        self.pdm.view.texts.insert(title.clone(), name);
        // its name selected to type over, as the dialog opened it
        if self.pdm.view.field.as_ref().is_some_and(|f| f.key == title) {
            self.pdm_focus(&title);
            if let Some(f) = self.pdm.view.field.as_mut() {
                f.buf.select_all();
            }
        }
        if algo {
            return;
        }
        self.pdm.view.texts.insert(number, String::new());
        if matches!(self.pdm.view.dialog, Some(Dialog::Tree)) {
            self.pdm_tree_check_numbers();
        } else {
            self.pdm_check_numbers(doc);
        }
    }

    /// A document just opened: what it is in the PDM, from its file's
    /// folder.
    pub(crate) fn pdm_doc_opened(&mut self, doc: DocId, path: &Path) {
        if !self.pdm.on() {
            return;
        }
        // a copy of a version, to add as a new item
        let copied = self
            .pdm
            .docs
            .copy_opening
            .keys()
            .find(|p| crate::files::same_path(p, path))
            .cloned();
        if let Some(p) = copied {
            let from = self.pdm.docs.copy_opening.remove(&p);
            if let Some((v, title)) = from {
                self.pdm.docs.copies.insert(doc, v);
                // named from its item's title: a drawing's name is its
                // file's, which says "Copy of" already
                let name = format!("Copy of {title}");
                self.pdm_rename(doc, name.clone());
                // its original's part number, which that item holds, is
                // cleared: the user types the copy's own. An algorithmic part's is its script's.
                let numbered = self
                    .doc(doc)
                    .is_some_and(|d| d.state.algo.is_none() && !d.properties().is_empty())
                    && self
                        .pdm_props(doc)
                        .is_some_and(|p| !p.part_number.is_empty());
                if numbered {
                    self.property_set_on(doc, "part_number", String::new());
                }
                if let Some(p) = self.pdm.docs.props.get_mut(&doc) {
                    p.part_number.clear();
                }
                self.pdm_copy_clear_numbers(doc);
                self.pdm_show_doc(doc);
                let _ = self.pdm_open_commit(false);
                self.pdm_copy_dialog(doc, name);
            }
            return;
        }
        let Some(root) = self.pdm_cache_root() else {
            return;
        };
        let Some(link) = link_of(&root, path) else {
            // a file of its own: nothing of an item it is not
            self.pdm.docs.links.remove(&doc);
            return;
        };
        let item = link.item;
        self.pdm.docs.links.insert(doc, link);
        // a working copy: whether its file holds work saved and not
        // committed, asked once, off the UI thread
        self.pdm_ask_saved_work(doc, path.to_owned());
        self.pdm_reclaim(doc);
        self.pdm_check_numbers(doc);
        let undo = self.pdm_undo_base(doc);
        self.pdm.docs.undo_base.insert(doc, undo);
        self.virtual_committed(doc, u32::MAX);
        self.pdm.docs.opening.remove(&item);
        self.pdm.docs.opening_files.retain(|_, i| *i != item);
        // opened to show one of its configurations: shown now (what shows
        // is no change, whoever holds its lock)
        if let Some(want) = self.pdm.docs.show_after.remove(&item) {
            self.pdm_show_configuration(doc, want);
        }
        if !self.pdm.details.contains_key(&item) {
            self.pdm_load_item(item);
        }
        self.pdm_remember_recent(item);
        self.drawing_revisions_heard();
    }

    /// Whether the working copy open as `doc`, from `file`, holds work saved
    /// and not committed, asked of the client off the UI thread
    /// (`saved_work`). Not said, why is kept (`work_unread`) and it is asked
    /// again once Imbrex is online.
    pub(crate) fn pdm_ask_saved_work(&mut self, doc: DocId, file: PathBuf) {
        let Some(link) = self.pdm.docs.links.get(&doc).filter(|l| l.editing) else {
            return;
        };
        let (item, Some(branch)) = (link.item, link.branch()) else {
            return;
        };
        let away = file.clone();
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.has_work(item, branch).await;
                    // differing only by what shows, as a save said: no work
                    let shown = crate::pdm_link::cache::only_shown_saved(&file);
                    Box::new(move |s: &mut AppState| match r {
                        Ok(w) => {
                            s.pdm.docs.saved_work.insert(doc, w && !shown);
                            s.pdm.docs.work_unread.remove(&doc);
                        }
                        Err(e) => {
                            log::warn!(
                                "{PDM}: whether {} has work not committed was not read: {e}",
                                file.display()
                            );
                            let why = crate::pdm_state::say(&e);
                            s.pdm.docs.work_unread.insert(doc, (file, why));
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                s.pdm
                    .docs
                    .work_unread
                    .insert(doc, (away, words::IMBREX_IS_OFFLINE.into()));
            },
        );
    }

    /// An item opened or added goes first in the PDM tab's Recent,
    /// and among the start page's files by when (`recent_listed`).
    pub(crate) fn pdm_remember_recent(&mut self, item: ItemId) {
        let ps = &mut self.settings.pdm;
        ps.recent.retain(|r| *r != item);
        ps.recent.insert(0, item);
        ps.recent.truncate(RECENT_ITEMS);
        ps.recent_at.insert(item, crate::pdm_time::now_ms());
        let kept = ps.recent.clone();
        ps.recent_at.retain(|i, _| kept.contains(i));
        ps.opened.retain(|i, _| kept.contains(i));
        self.save_settings();
    }

    /// These items forgotten from Recent (the start page's ✕ and Clear).
    pub(crate) fn pdm_forget_recent(&mut self, items: &[ItemId]) {
        let ps = &mut self.settings.pdm;
        let before = ps.recent.len();
        ps.recent.retain(|r| !items.contains(r));
        ps.recent_at.retain(|i, _| !items.contains(i));
        ps.opened.retain(|i, _| !items.contains(i));
        if ps.recent.len() != before {
            self.save_settings();
        }
    }

    /// Reads what a document's file says of it (its part number and
    /// description), from its sections as opened.
    pub(crate) fn pdm_doc_sections(&mut self, doc: DocId, sections: &BTreeMap<String, Value>) {
        if let Some(mut p) = sections
            .get(SECTION)
            .and_then(|v| serde_json::from_value::<ItemProps>(v.clone()).ok())
        {
            // a copy to add starts with no number: its
            // original's is held by that item
            if self.pdm.docs.copies.contains_key(&doc) && !self.pdm.docs.links.contains_key(&doc) {
                p.part_number.clear();
            }
            self.pdm.docs.props.insert(doc, p);
            // a drawing's number is known only now
            self.pdm_check_numbers(doc);
        }
    }

    /// Signed in again: the documents open are looked at anew (a cache
    /// root now known).
    pub(crate) fn pdm_docs_connected(&mut self) {
        let mut docs: Vec<(DocId, PathBuf)> = self
            .documents
            .iter()
            .filter_map(|d| Some((d.id, d.state.path.clone()?)))
            .collect();
        docs.extend(
            self.drawings
                .iter()
                .filter_map(|e| Some((drawing_doc(e.id), e.path.clone()?))),
        );
        for (doc, path) in docs {
            if !self.pdm.docs.links.contains_key(&doc) {
                self.pdm_doc_opened(doc, &path);
            } else if let Some(l) = self.pdm.docs.links.get(&doc)
                && !self.pdm.details.contains_key(&l.item)
            {
                let item = l.item;
                self.pdm_load_item(item);
            }
        }
    }

    /// The document's link read again from its folder (after a commit, a
    /// lock, a head moved).
    /// A part just added: every open assembly that uses it by a file it
    /// was (its own, outside the cache) uses the item's working copy instead, one undo step of each, so that the assembly can be
    /// added after it. Without this, the assembly went on using the file
    /// outside the cache, and adding it was refused for a part already in
    /// Imbrex. A drawing needs nothing: it writes each model's file from
    /// the part open in its tab. An assembly in Imbrex not locked here is
    /// left as it is.
    pub(crate) fn pdm_follow_added(&mut self, added: DocId, was: &[PathBuf], to: &Path) {
        if was.is_empty() {
            return;
        }
        let went = |p: &Path| was.iter().any(|w| crate::files::same_path(p, w));
        let inside: Vec<(DocId, Vec<(PathBuf, PathBuf)>)> = (self.documents.iter())
            .filter(|d| d.id != added)
            .filter_map(|d| {
                let a = d.state.assembly.as_ref()?;
                let to = |p: &Path| went(p).then(|| to.to_owned());
                Some((d.id, crate::pdm_refs::used_inside(a, to)))
            })
            .filter(|(_, files)| !files.is_empty())
            .collect();
        for (asm, files) in inside {
            if self.pdm_link(asm).is_none() || self.pdm_editable(asm) {
                self.relink_inside(asm, files);
            }
        }
        let users: Vec<(DocId, Vec<cad_core::ids::ObjectName>)> =
            self.documents
                .iter()
                .filter(|d| d.id != added)
                .filter_map(|d| {
                    let a = d.state.assembly.as_ref()?;
                    let comps: Vec<_> =
                        a.components
                            .iter()
                            .filter(|c| {
                                c.part.path.as_deref().is_some_and(|p| {
                                    was.iter().any(|w| crate::files::same_path(p, w))
                                })
                            })
                            .map(|c| c.name.clone())
                            .collect();
                    (!comps.is_empty()).then_some((d.id, comps))
                })
                .collect();
        for (asm, comps) in users {
            if self.pdm_link(asm).is_some() && !self.pdm_editable(asm) {
                continue;
            }
            self.replace_components_from_file(asm, comps, to.to_owned());
        }
    }

    pub(crate) fn pdm_relink(&mut self, doc: DocId) {
        let (Some(root), Some(path)) = (self.pdm_cache_root(), self.pdm_doc_path(doc)) else {
            return;
        };
        match link_of(&root, &path) {
            Some(l) => {
                self.pdm.docs.links.insert(doc, l);
            }
            None => {
                self.pdm.docs.links.remove(&doc);
            }
        }
        // committed or added: who holds its numbers asked again, as the item
        // it is now
        self.pdm_check_numbers(doc);
    }

    /// What of `doc`'s manifest gives part numbers: its own,
    /// its configurations', its bodies'; cheap enough to work out as a view
    /// draws, unlike the whole manifest (references, properties).
    pub(crate) fn pdm_numbers_manifest(&self, doc: DocId) -> Manifest {
        let mut m = Manifest {
            part_number: self
                .pdm_adding_number(doc)
                .or_else(|| self.pdm_props(doc).map(|p| p.part_number))
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty()),
            ..Default::default()
        };
        // a drawing: its own number alone
        let Some(d) = self.doc(doc) else {
            return m;
        };
        m.configurations = manifest_configurations(d);
        // a configuration's number typed in a single part's Add counts as
        // typed, as the part's own does: the dialog's check follows each
        // key, never refusing the last one for not being in the part yet
        if self.pdm_adding_number(doc).is_some() {
            for c in &mut m.configurations {
                let key = format!("{}{}", ADD_CONFIGURATION, c.id);
                if !self.pdm.view.texts.contains_key(&key) {
                    continue;
                }
                let typed = self.pdm.view.text(&key).trim();
                let own = d
                    .configurations()
                    .iter()
                    .any(|x| x.id.0 == c.id && x.properties.contains_key("part_number"));
                if !typed.is_empty() {
                    c.part_number = Some(typed.to_owned());
                } else if own {
                    c.part_number = None;
                }
            }
        }
        m.clashes = crate::app_state::body_numbers::manifest_clashes(d);
        m.body_numbers = self.pdm_body_numbers(d);
        m
    }

    /// Each body's number in each configuration, as a commit's manifest
    /// lists them: as read with its weighing, else the configuration
    /// showing's. An algorithmic part's are those of the set
    /// of arguments showing, never the part's: none.
    fn pdm_body_numbers(&self, d: &OpenDocument) -> Vec<pdm_protocol::BodyNumberUse> {
        if d.state.algo.is_some() {
            return vec![];
        }
        self.pdm
            .docs
            .body_numbers_checked
            .get(&d.id)
            .cloned()
            .unwrap_or_else(|| crate::app_state::body_numbers::showing_uses(d))
    }

    /// The part number typed in the Add or Commit dialog open for `doc`: what
    /// it is added or committed with, in place of the model's (a number
    /// changed for a commit is checked as an Add's is). Commit All has no
    /// field: none. An algorithmic part's is its script's base number, never
    /// typed: none.
    pub(crate) fn pdm_adding_number(&self, doc: DocId) -> Option<String> {
        if self.pdm_scripted(doc) {
            return None;
        }
        match &self.pdm.view.dialog {
            Some(crate::pdm_dialogs::Dialog::Commit(cd))
                if cd.add.is_some() && cd.docs == [doc] =>
            {
                Some(self.pdm.view.text("add.part_number").to_owned())
            }
            Some(crate::pdm_dialogs::Dialog::Commit(cd)) if !cd.all && cd.docs == [doc] => {
                Some(self.pdm.view.text(COMMIT_NUMBER).to_owned())
            }
            _ => None,
        }
    }

    /// The configurations a single part's Add dialog lists, each with its
    /// own part number and Display Only: a
    /// part's, with more than one; an assembly's tree and an algorithmic
    /// part (its script numbers it) list none.
    pub(crate) fn pdm_add_configurations(&self, doc: DocId) -> Vec<AddConfiguration> {
        let Some(d) = self.doc(doc) else {
            return Vec::new();
        };
        if d.state.part.is_none() || d.state.algo.is_some() || d.configurations().len() < 2 {
            return Vec::new();
        }
        d.configurations()
            .iter()
            .map(|c| AddConfiguration {
                id: c.id,
                name: c.name.clone(),
                default: c.default,
                display_only: c.display_only,
                number: c
                    .properties
                    .get("part_number")
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty()),
            })
            .collect()
    }

    /// A configuration's part number typed in a single part's Add dialog,
    /// into the part as its field is left: one step of
    /// its Undo, as the Configuration table's cell would be; empty, the
    /// part's number again. Its numbers are asked again as the change lands
    /// (`pdm_dialog_doc_changed`).
    pub(crate) fn pdm_add_configuration_number(&mut self, key: &str) {
        let Some(id) = key
            .strip_prefix(ADD_CONFIGURATION)
            .and_then(|n| n.parse::<u64>().ok())
            .map(cad_core::ids::ConfigurationId)
        else {
            return;
        };
        let Some(crate::pdm_dialogs::Dialog::Commit(cd)) = &self.pdm.view.dialog else {
            return;
        };
        let [doc] = cd.docs[..] else {
            return;
        };
        let typed = self.pdm.view.text(key).trim().to_owned();
        let Some(c) = self
            .pdm_add_configurations(doc)
            .into_iter()
            .find(|c| c.id == id)
        else {
            return;
        };
        if c.number.as_deref().unwrap_or_default() == typed {
            return;
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            self.pdm.view.dialog_error = Some(why);
            return;
        }
        self.configuration_property_set_on(doc, id, "part_number".into(), typed);
    }

    /// Whether a configuration's number typed in `doc`'s Add dialog has not
    /// reached the part yet.
    pub(crate) fn pdm_add_numbers_pending(&self, doc: DocId) -> bool {
        self.pdm_add_configurations(doc)
            .into_iter()
            .filter(|c| !c.display_only)
            .any(|c| {
                let key = format!("{}{}", ADD_CONFIGURATION, c.id.0);
                self.pdm.view.texts.contains_key(&key)
                    && self.pdm.view.text(&key).trim() != c.number.as_deref().unwrap_or_default()
            })
    }

    /// `doc` changed while its Add's or Commit's dialog is open (a
    /// configuration's number or Display Only set there):
    /// who holds its numbers asked again, and an Add pressed meanwhile goes
    /// once the numbers typed are the part's.
    pub(crate) fn pdm_dialog_doc_changed(&mut self, doc: DocId) {
        let Some(crate::pdm_dialogs::Dialog::Commit(cd)) = &self.pdm.view.dialog else {
            return;
        };
        if cd.docs != [doc] {
            return;
        }
        let waiting = cd.waiting;
        self.pdm_check_numbers(doc);
        if waiting && !self.pdm_add_numbers_pending(doc) {
            if let Some(crate::pdm_dialogs::Dialog::Commit(cd)) = &mut self.pdm.view.dialog {
                cd.waiting = false;
            }
            self.run("pdm.dialog", serde_json::json!({ "what": "go" }));
        }
    }

    /// A change to `doc` failed: an Add waiting for it goes no further, its
    /// button pressed again says why.
    pub(crate) fn pdm_dialog_doc_failed(&mut self, doc: DocId) {
        if let Some(crate::pdm_dialogs::Dialog::Commit(cd)) = &mut self.pdm.view.dialog
            && cd.docs == [doc]
        {
            cd.waiting = false;
        }
    }

    /// Asks the server which other items in the organisation hold the part
    /// numbers `doc` gives: its own, its configurations',
    /// its bodies'. Kept until asked again; a document giving none holds
    /// nothing to ask.
    pub(crate) fn pdm_check_numbers(&mut self, doc: DocId) {
        let open = self.doc(doc).is_some() || self.pdm_drawing(doc).is_some();
        if !open || !self.pdm.online() {
            return;
        }
        // and which versions have the items it has copies of, at each of the
        // same times
        self.pdm_check_interfaces(doc);
        let numbers: Vec<String> = self
            .pdm_numbers_manifest(doc)
            .numbers()
            .into_iter()
            .map(|g| g.number)
            .collect();
        if numbers.is_empty() {
            self.pdm.docs.numbers_held.remove(&doc);
            return;
        }
        let item = self.pdm_link(doc).map(|l| l.item);
        let asked = numbers.clone();
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::NumbersHeld>(
                            &pdm_protocol::methods::HeldNumbers { numbers, item },
                        )
                        .await;
                    Box::new(move |s: &mut AppState| {
                        // the numbers changed since (typed in the Add): a
                        // later answer says
                        let now: Vec<String> = s
                            .pdm_numbers_manifest(doc)
                            .numbers()
                            .into_iter()
                            .map(|g| g.number)
                            .collect();
                        if now != asked {
                            return;
                        }
                        match r {
                            Ok(held) if held.is_empty() => {
                                s.pdm.docs.numbers_held.remove(&doc);
                            }
                            Ok(held) => {
                                s.pdm.docs.numbers_held.insert(doc, held);
                            }
                            Err(e) => {
                                log::warn!("{PDM}: who holds the part numbers not read: {e}")
                            }
                        }
                    }) as Apply
                })
            },
            |_| {},
        );
    }

    /// Who holds the open documents' part numbers asked again: another item committed, released or lost a version,
    /// which may have taken a number or given one up.
    pub(crate) fn pdm_numbers_moved(&mut self) {
        let docs: Vec<DocId> = self.pdm.docs.links.keys().copied().collect();
        for doc in docs {
            self.pdm_check_numbers(doc);
        }
    }

    /// Why `doc`'s version cannot be released for its part numbers, and what
    /// to do: bodies of different shapes
    /// under one number, configurations sharing one, or a number another
    /// item holds. Said in the commit dialog, on This Part's Release… and
    /// when a release is asked for; the server refuses it too.
    pub(crate) fn pdm_numbers_refused(
        &self,
        doc: DocId,
    ) -> Option<(cad_words::Text, &'static str)> {
        // a drawing has no bodies or configurations: only whether another
        // item holds its number (a drawing never shares its part's)
        self.pdm_own_numbers_refused(doc)
            // words that say what to do: no fix
            .or_else(|| self.pdm_held_blocker(doc).map(|why| (why, "")))
    }

    /// Why `doc`'s own numbers stop its release, not another item's: bodies
    /// of different shapes on one number, or configurations sharing one.
    /// Neither an Add nor a commit goes with them either
    /// (`pdm_numbers_blocker`).
    pub(crate) fn pdm_own_numbers_refused(
        &self,
        doc: DocId,
    ) -> Option<(cad_words::Text, &'static str)> {
        self.pdm_part_numbers_refused(self.doc(doc)?, doc)
    }

    /// Why a part's own numbers stop its release: bodies of different
    /// shapes on one number, or configurations sharing one.
    fn pdm_part_numbers_refused(
        &self,
        d: &OpenDocument,
        doc: DocId,
    ) -> Option<(cad_words::Text, &'static str)> {
        // the fix, whose numbers to give: crate::pdm_release::numbers_refusal
        if let Some(why) = crate::app_state::body_numbers::release_refused(d) {
            return Some((why, "bodies"));
        }
        // what each configuration's number comes to, as the manifest's
        // `configuration_numbers` reads it, without copying the
        // configurations as a view draws
        let item = self.pdm_props(doc).map(|p| p.part_number);
        fn given(n: Option<&String>) -> Option<&str> {
            n.map(|n| n.trim()).filter(|n| !n.is_empty())
        }
        let shared = pdm_protocol::shared_numbers_of(d.configurations().iter().filter_map(|c| {
            let n = given(c.shown.get("part_number"))
                .or_else(|| given(c.properties.get("part_number")))
                .or_else(|| given(item.as_ref()))?;
            // still a rule: what it comes to is not known here
            (!n.contains("{{")).then_some((c.name.as_str(), n))
        }));
        if let Some(sh) = shared.first() {
            return Some((
                cad_words::ui::pdm_release::names_share_the_part_number(
                    crate::pdm_release::names_said(&sh.configurations),
                    &sh.number,
                ),
                "configurations",
            ));
        }
        None
    }

    /// Where a save of `doc` goes: a working copy is saved where it is,
    /// keeping its name (every item's file is `item.vola`, or `item.vola` from
    /// the app's own engine; its name is its title). `None`: as the app saves
    /// any file.
    pub(crate) fn pdm_save_path(&self, doc: DocId) -> Option<PathBuf> {
        let l = self.pdm_link(doc)?;
        if !l.editing {
            return None;
        }
        let item_root = self.pdm_cache_root()?.join(l.item.0.to_string());
        Some(file_in(
            &item_root.join(self.pdm_branch_of(l)?.0.to_string()),
        ))
    }

    /// Whether `path` is in this computer's PDM cache.
    pub(crate) fn pdm_in_cache(&self, path: &Path) -> bool {
        self.pdm.on()
            && self
                .pdm_cache_root()
                .is_some_and(|root| path.starts_with(&root))
    }

    /// Whether `path` is in a folder the PDM keeps for itself: a store's
    /// folder in the cache (named by its id) or the store as this
    /// computer sees it. Only the PDM writes there: the
    /// cache is the PDM's and the system's to clear, the store the
    /// server's, and a file saved beside an item's is in neither's
    /// records. From Settings, so it holds signed out too.
    pub(crate) fn pdm_owns(&self, path: &Path) -> bool {
        let st = &self.settings.pdm;
        let under = |folder: &str| {
            let folder = Path::new(folder.trim());
            if folder.as_os_str().is_empty() {
                None
            } else {
                path.strip_prefix(folder).ok()
            }
        };
        under(&st.store).is_some()
            || under(&st.cache)
                .and_then(|rest| rest.iter().next())
                .and_then(|store| id_of(Path::new(store)))
                .is_some()
    }

    /// Whether a document's file is the PDM's, so what is hidden or shown
    /// in it is display-only: linked, or, signed out, in
    /// its folders still.
    pub(crate) fn pdm_holds(&self, d: &OpenDocument) -> bool {
        self.pdm_link(d.id).is_some() || d.state.path.as_deref().is_some_and(|p| self.pdm_owns(p))
    }

    /// Refuses a save of a document that is not editable here.
    pub(crate) fn pdm_save_refused(&self, doc: DocId) -> Option<cad_words::Text> {
        self.pdm_change_refused(doc)
    }

    /// Why `id` is refused on the document showing, if it is: the command
    /// changes it, and it cannot be changed here (a released or committed
    /// version, a branch not locked here). What only looks goes on, and so
    /// does what opens a feature or a sketch, to look at. Nothing offers itself: the banner's New Branch From is where
    /// new work starts.
    pub(crate) fn pdm_refuses(&self, id: &str) -> Option<cad_words::Text> {
        self.read_only().refuses(id).cloned()
    }

    /// A command refused on a document that cannot be changed here
    /// (`execute`): said, and the banner over it lit for a moment, where its
    /// New Branch From is.
    pub(crate) fn pdm_gate(&mut self, id: &str) -> Option<Result<(), cad_words::Text>> {
        let why = self.pdm_refuses(id)?;
        self.pdm_light_banner();
        Some(Err(why))
    }

    /// The banner over the document showing lit for a moment: something
    /// tried to change what cannot be changed here.
    pub(crate) fn pdm_light_banner(&mut self) {
        let lit = &mut self.pdm.view.banner_lit;
        *lit = Some(lit.map_or(0, |n| n + 1));
    }

    /// A change to `doc` that reached past the command gate (a typed
    /// value committed by a click): refused with the
    /// gate's words when `doc` cannot be changed here.
    pub(crate) fn pdm_refuse_change(&mut self, doc: DocId) -> Option<cad_words::Text> {
        let why = self.pdm_change_refused(doc)?;
        self.pdm_light_banner();
        Some(why)
    }

    /// Why a change to `doc` is refused, if it is.
    pub(crate) fn pdm_change_refused(&self, doc: DocId) -> Option<cad_words::Text> {
        if !self.pdm.on() {
            return None;
        }
        if self.pdm_catching_up(doc) {
            return Some(CATCHING_UP.into());
        }
        // a branch being merged into it: answered in the merge view alone
        if self.merging_in(doc) {
            return Some(cad_words::ui::pdm_merge::FINISH_OR_CANCEL_THE_MERGE.into());
        }
        Some(match self.pdm_access(doc) {
            Access::Local | Access::Editing { .. } => return None,
            Access::Released { label } => words::label_is_released_start_a_branch(&label),
            Access::Locked { lock, .. } if Some(lock.user.id) == self.pdm.me_id() => {
                words::you_have_it_locked_continue_here(&lock.device.name)
            }
            Access::Locked { lock, .. } => {
                words::name_has_it_locked_start_a_branch(&lock.user.name)
            }
            Access::Committed | Access::Unlocked { .. } => match self.pdm_number(doc) {
                Some(n) => words::v_n_is_committed_start_a_branch(&n),
                None => words::IT_IS_COMMITTED_START_A_BRANCH.into(),
            },
        })
    }

    // ------------------------------------------------------------ opening

    /// Opens an item: `{"item"}` alone opens its working copy here last
    /// worked on (`Cache::worked_on`), else the branch locked here (of
    /// several, the one locked latest), else main, else the latest
    /// version's branch; `"version"` that version, `"line": "main"` or
    /// `{"branch": id}` that head.
    ///
    /// Its tab shows on the click, with how far the
    /// download is where its file is not here, and the file opens in it;
    /// closed meanwhile, nothing opens. Only what is most likely open here
    /// already (`pdm_likely_open`) waits for the answer, its own tab
    /// showing then, rather than flash an empty one first.
    pub(crate) fn pdm_open(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let uid = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
        };
        let item = self
            .pdm_item_arg(args)
            .or_else(|| self.pdm_active_link().map(|l| l.item))
            .ok_or(cad_words::Text::from(words::WHICH_ITEM))?;
        // by id, or (scripts) by its number
        let number = args.get("number").and_then(Value::as_u64).map(|n| n as u32);
        let version = uid("version").map(VersionId).or_else(|| {
            let n = number?;
            self.pdm
                .details
                .get(&item)?
                .versions
                .iter()
                .find(|v| v.number == n)
                .map(|v| v.id)
        });
        if number.is_some() && version.is_none() {
            return Err(words::THAT_VERSION_IS_NOT_KNOWN_YET.into());
        }
        let line = match args.get("line") {
            Some(Value::String(s)) if s == "main" => Some(Follow::Main),
            Some(v @ Value::Object(_)) => serde_json::from_value::<Follow>(v.clone()).ok(),
            _ => None,
        };
        // a branch's newest version is the branch, which goes on following its
        // models; an older one, or a release, opens as it was
        let (version, line) = match version.and_then(|v| self.pdm_newest_on(item, v)) {
            Some(branch) => (None, Some(Follow::Branch(branch))),
            None => (version, line),
        };
        // a branch open here already (its working copy, the Versions
        // list's "Work in progress" double-clicked): its tab
        if let (None, Some(Follow::Branch(b))) = (version, line)
            && let Some(doc) = self.pdm_doc_on(b)
            && self.pdm_show_doc(doc)
        {
            self.pdm_remember_recent(item);
            return Ok(());
        }
        // a version, or main, that a tab shows already, opened another way:
        // that tab, with nothing asked of the server
        let shown = match (version, line) {
            (Some(v), _) => Some((v, Line::Version)),
            (None, Some(Follow::Main)) => self
                .pdm
                .summary(item)
                .and_then(|s| s.main.as_ref())
                .map(|r| (r.version, Line::Main)),
            _ => None,
        };
        if let Some((version, line)) = shown
            && let Some(doc) = self.pdm_showing(&DocLink {
                item,
                line,
                version,
                editing: false,
            })
            && self.pdm_show_doc(doc)
        {
            self.pdm_remember_recent(item);
            if let Some(want) = args.get("configuration").and_then(Value::as_u64) {
                self.pdm_show_configuration(doc, want);
            }
            return Ok(());
        }
        // to show one of its configurations once open
        match args.get("configuration").and_then(Value::as_u64) {
            Some(c) => {
                self.pdm.docs.show_after.insert(item, c);
            }
            None => {
                self.pdm.docs.show_after.remove(&item);
            }
        }
        let me = self.pdm.me_id();
        let summary = self.pdm.summary(item).cloned();
        let explicit = match (version, line) {
            (Some(v), _) => Some((Some(v), None)),
            (None, Some(l)) => Some((None, Some(l))),
            (None, None) => None,
        };
        if self.pdm.worker.is_none() {
            return Err(crate::pdm_state::TURN_ON.into());
        }
        // asked already: the tab waiting for it
        let waiting = self
            .tabs_opening()
            .find(|(_, o)| {
                o.fetch()
                    .is_some_and(|f| (f.item, f.version, f.line) == (item, version, line))
            })
            .map(|(k, _)| k);
        if let Some(tab) = waiting {
            self.show_key(tab);
            return Ok(());
        }
        self.pdm.docs.opening.insert(item);
        let kind = summary.as_ref().map_or(ItemKind::Part, |s| s.kind);
        let title = summary
            .map(|s| s.title)
            .unwrap_or_else(|| words::THE_ITEM.text().into());
        // (open already, its tab is shown: nothing opens, and nothing would
        // take the line back)
        let open = self.pdm_likely_open(item, version, line);
        if !open {
            self.say_status(words::opening_title(&title), false);
        }
        let stop = crate::pdm_link::Stop::default();
        let tab = (!open).then(|| {
            let fetch = crate::files::Fetch {
                item,
                version,
                line,
                from: self.shown_tab(),
                asked: std::time::Instant::now(),
                stop: stop.clone(),
            };
            self.open_fetch_tab(fetch, title, kind)
        });
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client_kept(
            move |c| {
                async move {
                    // nothing named: its working copy here, the one last worked on of several
                    // (never the oldest branch the server lists first), as the cache has it
                    // whatever the server says of the lock (a few small files, read as the client
                    // reads heads); else the branch the user holds, from any of their computers,
                    // else main, else the branch of its newest version a working copy that cannot
                    // be read is said, never passed over for another branch
                    let kept = match explicit {
                        Some(_) => Ok(None),
                        None => c.worked_on(item).await.map(|b| b.map(Follow::Branch)),
                    };
                    let pick = match (explicit, kept) {
                        (Some(e), _) => Ok(e),
                        (None, Err(e)) => Err(e),
                        (None, Ok(Some(l))) => Ok((None, Some(l))),
                        (None, Ok(None)) => c
                            .call::<pdm_protocol::methods::GetItem>(
                                &pdm_protocol::methods::OnItem { item },
                            )
                            .await
                            .map(|it| {
                                let mine = it
                                    .branches
                                    .iter()
                                    .filter_map(|b| {
                                        let l = b.lock.as_ref()?;
                                        (Some(l.user.id) == me).then_some((b, l))
                                    })
                                    .max_by_key(|(_, l)| l.taken_at)
                                    .map(|(b, _)| Follow::Branch(b.id));
                                let main = it.summary.main.as_ref().map(|_| Follow::Main);
                                let latest = it
                                    .branches
                                    .iter()
                                    .find(|b| b.head == it.summary.latest)
                                    .map(|b| Follow::Branch(b.id));
                                match mine.or(main).or(latest) {
                                    Some(l) => (None, Some(l)),
                                    None => (Some(it.summary.latest), None),
                                }
                            }),
                    };
                    let r = match pick {
                        Ok((Some(v), _)) => c.open_until(item, v, &stop).await,
                        Ok((None, Some(l))) => c.open_line(item, l, &stop).await,
                        Ok((None, None)) => {
                            Err(ClientError::Protocol(words::NOTHING_TO_OPEN.text().into()))
                        }
                        Err(e) => Err(e),
                    };
                    Box::new(move |s: &mut AppState| {
                        // its tab closed meanwhile: it opens no more
                        if tab.is_some_and(|t| s.fetch_of(t).is_none()) {
                            return;
                        }
                        s.pdm_fetched(item, tab, r);
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                if let Some(t) = tab {
                    if s.fetch_of(t).is_none() {
                        return;
                    }
                    s.drop_fetch(t);
                }
                s.pdm.docs.opening.remove(&item);
                s.pdm_say_failed(s.pdm.away());
            },
        );
        Ok(())
    }

    /// The branch whose newest version `version` is, where it was not
    /// released.
    fn pdm_newest_on(&self, item: ItemId, version: VersionId) -> Option<BranchId> {
        let v = self.pdm.details.get(&item)?.version(version)?;
        let (branch, _) = self.pdm_head_of(item, version)?;
        v.revisions.is_empty().then_some(branch)
    }

    /// Whether what is asked of `item` is most likely open here already, so
    /// the answer shows its tab: the version or the line itself, or, the
    /// item alone asked for, any of its branches or main.
    fn pdm_likely_open(
        &self,
        item: ItemId,
        version: Option<VersionId>,
        line: Option<Follow>,
    ) -> bool {
        // what main is now, as its version's own tab shows it too
        // (`pdm_open_as`)
        let main = self
            .pdm
            .summary(item)
            .and_then(|s| s.main.as_ref())
            .map(|r| Pick::Version(r.version));
        self.pdm.docs.links.values().any(|l| {
            let viewed = self.pdm_viewed(l);
            let is_main = l.line == Line::Main || (main.is_some() && viewed == main);
            l.item == item
                && match (version, line) {
                    (Some(v), _) => viewed == Some(Pick::Version(v)),
                    (None, Some(Follow::Main)) => is_main,
                    (None, Some(Follow::Branch(b))) => l.line == Line::Branch(b),
                    (None, None) => l.line != Line::Version || is_main,
                }
        })
    }

    /// The file of an item being opened is here, or will not come: it opens
    /// in `tab`, which waited for it (none: one of its own).
    fn pdm_fetched(
        &mut self,
        item: ItemId,
        tab: Option<crate::windows::TabKey>,
        r: Result<PathBuf, ClientError>,
    ) {
        // kept past the tab that waited, where the file is open in another
        let want = self.pdm.docs.show_after.get(&item).copied();
        let path = match r {
            Ok(path) => path,
            Err(e) => {
                if let Some(t) = tab {
                    self.drop_fetch(t);
                }
                self.pdm.docs.opening.remove(&item);
                self.pdm_action_failed(words::NOT_OPENED, e);
                // deleted since, perhaps: its pill in Recent goes once the
                // item has been read
                if self.settings.pdm.opened.contains_key(&item) {
                    self.pdm_load_item(item);
                }
                return;
            }
        };
        // open in a tab already, opened another way: that tab, shown unless
        // the user went to another meanwhile
        if let Some(doc) = self.pdm_open_as(&path) {
            let front = tab.is_none_or(|t| self.shown_tab() == Some(t));
            if let Some(t) = tab {
                self.drop_fetch(t);
            }
            self.pdm.docs.opening.remove(&item);
            self.pdm.docs.show_after.remove(&item);
            if front {
                // nothing is opening: the status bar stops saying so
                if self.status.as_ref().is_some_and(|(_, error)| !error) {
                    self.status = None;
                }
                self.pdm_show_doc(doc);
                if let Some(want) = want {
                    self.pdm_show_configuration(doc, want);
                }
            }
            return;
        }
        let opened = match tab {
            Some(t) => self.open_fetched(t, path.clone()),
            None => self.open_path(path.clone()),
        };
        if let Err(e) = opened {
            self.pdm.docs.opening.remove(&item);
            self.pdm_say_failed(e);
            return;
        }
        // its file being read: done when it opens, or when the engine
        // cannot open it
        if self
            .files
            .opening
            .iter()
            .any(|p| crate::files::same_path(p, &path))
        {
            self.pdm.docs.opening_files.insert(path, item);
            return;
        }
        // open in a tab already: shown, so done (Open stayed Opening… for
        // good)
        self.pdm.docs.opening.remove(&item);
        self.pdm.docs.show_after.remove(&item);
        let doc = self
            .documents
            .iter()
            .find(|d| {
                d.state
                    .path
                    .as_deref()
                    .is_some_and(|p| crate::files::same_path(p, &path))
            })
            .map(|d| d.id);
        if let (Some(want), Some(doc)) = (want, doc) {
            self.pdm_show_configuration(doc, want);
        }
    }

    /// Document `doc` shows its configuration `want`, where it has it and
    /// shows another.
    fn pdm_show_configuration(&mut self, doc: DocId, want: u64) {
        let Some(i) = self.documents.iter().position(|d| d.id == doc) else {
            return;
        };
        let d = &self.documents[i];
        let has = d.configurations().iter().any(|c| c.id.0 == want);
        let showing = d.configuration_showing().map(|c| c.id.0);
        if !has || showing == Some(want) {
            return;
        }
        // asked for by the user: one the Add's tree opened out of sight
        // takes a tab
        self.unhide(i);
        self.show_part(i);
        if let Err(e) = self.run_result("configuration.show", json!({ "id": want })) {
            self.pdm_say_failed(e);
        }
    }

    /// A file the engine could not open: an item opening from it is not
    /// opening any more.
    pub(crate) fn pdm_open_failed(&mut self, path: &Path) {
        let docs = &mut self.pdm.docs;
        let failed: Vec<PathBuf> = docs
            .opening_files
            .keys()
            .filter(|p| crate::files::same_path(p, path))
            .cloned()
            .collect();
        for p in failed {
            if let Some(item) = docs.opening_files.remove(&p) {
                docs.opening.remove(&item);
            }
        }
    }

    // ------------------------------------------------------------ locks

    /// The lock beside Draft was clicked (`pdm.lock`): an unlocked
    /// branch is locked to carry on; a committed version offers carrying
    /// its branch on or a new one, never starting one by itself; one's own lock is let go (`pdm.unlock`);
    /// someone else's offers what can be done. `{"branch"}` (Start
    /// Editing's Carry On, the document showing an older version): that
    /// branch locked, its latest opening in the document.
    fn pdm_lock(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.pdm_doc_arg(args)?;
        if let Some(branch) = args
            .get("branch")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(BranchId)
        {
            let item = self
                .pdm_link(doc)
                .map(|l| l.item)
                .ok_or(cad_words::Text::from(words::NO_ITEM))?;
            self.pdm_take_lock(Some(doc), item, branch);
            return Ok(());
        }
        match self.pdm_access(doc) {
            Access::Local => Err(words::NOT_IN_IMBREX_YET_ADD_TO.into()),
            Access::Editing { .. } => self.pdm_unlock(&json!({ "doc": doc.0 })),
            Access::Unlocked { branch } => {
                let item = self
                    .pdm_link(doc)
                    .map(|l| l.item)
                    .ok_or(cad_words::Text::from(words::NO_ITEM))?;
                self.pdm_take_lock(Some(doc), item, branch);
                Ok(())
            }
            _ => {
                self.pdm_offer_lock(doc);
                Ok(())
            }
        }
    }

    /// The item named in `args`: `"item"` by id, or (scripts) by title.
    pub(crate) fn pdm_item_arg(&self, args: &Value) -> Option<ItemId> {
        let s = args.get("item").and_then(Value::as_str)?;
        uuid::Uuid::parse_str(s).ok().map(ItemId).or_else(|| {
            self.pdm
                .lists
                .known()
                .find(|x| x.title.eq_ignore_ascii_case(s))
                .map(|x| x.id)
        })
    }

    /// The document named in `args` (`{"doc": n}`), else the active one.
    pub(crate) fn pdm_doc_arg(&self, args: &Value) -> Result<DocId, cad_words::Text> {
        args.get("doc")
            .and_then(Value::as_u64)
            .map(|n| DocId(n as _))
            .or_else(|| self.pdm_active_doc())
            .ok_or_else(|| words::OPEN_A_PART_AN_ASSEMBLY_OR.into())
    }

    /// Locks an unlocked branch here: its head becomes the working copy
    /// (the document showing it reopens if the branch moved on). With no
    /// document it opens in a tab of its own.
    pub(crate) fn pdm_take_lock(&mut self, doc: Option<DocId>, item: ItemId, branch: BranchId) {
        // asked from a version of it (its latest, or an older one) while the
        // branch is open in a tab already: locked there, that tab in front,
        // never a second tab on its working copy
        let doc = match self.pdm_doc_on(branch).filter(|d| Some(*d) != doc) {
            Some(open) => {
                self.pdm_show_doc(open);
                self.pdm.view.popover = None;
                Some(open)
            }
            None => doc,
        };
        self.say_status(words::LOCKING, false);
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client_kept(
            move |c| {
                async move {
                    let r = c.lock(item, branch).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(path) => {
                            s.pdm.docs.reclaiming.remove(&branch);
                            // a working copy set anew lost its picture with
                            // its file (`pdm_work`): loaded again
                            s.pdm.work.changed(branch);
                            match doc {
                                Some(doc) => s.pdm_now_editing(doc, path),
                                None => {
                                    s.pdm_load_item(item);
                                    if let Err(e) = s.open_path(path) {
                                        s.merge_let_go(&e);
                                        s.pdm_say_failed(e);
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            if let Some(asked) = s.pdm.docs.reclaiming.get_mut(&branch) {
                                *asked = false;
                            }
                            s.pdm_lock_failed(item, e)
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                if let Some(asked) = s.pdm.docs.reclaiming.get_mut(&branch) {
                    *asked = false;
                }
                let away: cad_words::Text = words::away_locks_wait(s.pdm.away());
                s.merge_let_go(&away);
                s.pdm_say_failed(away)
            },
        );
    }

    fn pdm_lock_failed(&mut self, item: ItemId, e: ClientError) {
        if e.code() == Some(pdm_protocol::ErrorCode::Locked) {
            // someone was quicker: what they hold is said where it sits
            self.pdm_load_item(item);
        }
        // a merge that waited for it goes
        self.merge_let_go(&crate::pdm_state::say(&e));
        self.pdm_action_failed(words::NOT_LOCKED, e);
    }

    /// A document's file is the working copy at `path` now (a branch
    /// started from it, or locked): the same file, so the document stays
    /// as it is and saves there from now on; a head that moved on reopens.
    fn pdm_now_editing(&mut self, doc: DocId, path: PathBuf) {
        let before = self.pdm.docs.links.get(&doc).map(|l| l.version);
        // it showed an older version with what that used: the branch started
        // from it follows, so it is read again
        let was = match as_drawing(doc) {
            Some(id) => (self.drawings.iter().find(|e| e.id == id)).and_then(|e| e.path.clone()),
            None => self.doc(doc).and_then(|d| d.state.path.clone()),
        };
        let as_it_was = (was.as_deref().and_then(Path::parent))
            .is_some_and(|f| f.join(cad_files::as_it_was::BESIDE).is_file());
        if let Some(id) = as_drawing(doc) {
            match self.drawings.iter_mut().find(|e| e.id == id) {
                Some(e) => e.path = Some(path.clone()),
                None => {
                    let _ = self.open_path(path);
                    return;
                }
            }
        } else {
            // an open assembly uses this very file (pinned to the version):
            // the working copy opens as a document of its own, so saving it
            // never re-points the assembly's component to the branch
            let shown = self.doc(doc).and_then(|d| d.state.path.clone());
            let used = shown.as_ref().is_some_and(|p| {
                self.documents.iter().any(|a| {
                    a.state.assembly.as_ref().is_some_and(|asm| {
                        asm.components.iter().any(|c| {
                            c.part.path.as_deref().is_some_and(|q| {
                                crate::files::same_path(std::path::Path::new(q), p)
                            })
                        })
                    })
                })
            });
            if used && shown.as_deref() != Some(path.as_path()) {
                // edited in that assembly: the branch is too
                self.context_moves_to(doc, &path);
                if let Err(e) = self.open_path(path) {
                    self.pdm_say_failed(e);
                }
                self.pdm.view.popover = None;
                return;
            }
            let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
                // closed meanwhile: it opens
                let _ = self.open_path(path);
                return;
            };
            let _ = d;
            self.pdm_point_file(doc, path.clone());
        }
        self.pdm_relink(doc);
        let after = self.pdm.docs.links.get(&doc).map(|l| l.version);
        if before.is_some() && (before != after || as_it_was) {
            // its version's file afresh: the history starts again with it,
            // so nothing is changed (the count kept from before made a clean
            // working copy read "v2→", Commit Changes)
            self.pdm.docs.undo_base.insert(doc, UndoBase::default());
            self.virtual_committed(doc, u32::MAX);
            self.pdm.docs.saved_work.remove(&doc);
            self.pdm_reload(doc);
        }
        if let Some(item) = self.pdm.docs.links.get(&doc).map(|l| l.item) {
            self.pdm_load_item(item);
        }
        self.pdm.view.popover = None;
        self.say_status(words::LOCKED_YOUR_CHANGES_SAVE_INTO_YOUR, false);
    }

    /// The document is `path` from now on (a working copy made from the
    /// file Add saved, a branch's): the tab's, and for a part or assembly
    /// the engine's too, or its next tree would say the old file and an
    /// assembly inserting it would link that.
    pub(crate) fn pdm_point_file(&mut self, doc: DocId, path: PathBuf) {
        if let Some(id) = as_drawing(doc) {
            if let Some(e) = self.drawings.iter_mut().find(|e| e.id == id) {
                e.path = Some(path);
            }
            return;
        }
        let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        if d.state.path.as_deref() == Some(path.as_path()) {
            return;
        }
        d.state.path = Some(path.clone());
        self.worker.submit_as(Task::Background, move |k| {
            match crate::app_state::block(async {
                k.doc_set_file(doc, &path).await?;
                k.doc_tree(doc).await
            }) {
                // the same part by another file: nothing of it is drawn
                // again, so a feature or a sketch open on it keeps its view
                Ok(tree) => crate::app_state::KernelReply::Cancelled { doc, tree },
                Err(e) => crate::app_state::KernelReply::Failed {
                    doc: Some(doc),
                    what: words::POINTING_IT_AT_ITS_WORKING_COPY.into(),
                    message: crate::app_state::human_text(&e),
                    leave_sketch: false,
                },
            }
        });
    }

    /// Opens a document again from its file, in its tab (a head moved on,
    /// a working copy put back): nothing of the user's is lost, since only
    /// what is not theirs moves.
    pub(crate) fn pdm_reload(&mut self, doc: DocId) {
        // a drawing: read from its file again, in its tab
        if let Some(id) = as_drawing(doc) {
            let item = self.pdm_link(doc).map(|l| l.item);
            let Some(i) = self.drawings.iter().position(|e| e.id == id) else {
                return;
            };
            let Some(path) = self.drawings[i].path.clone() else {
                return;
            };
            let again = match item {
                Some(item) => self.read_drawing_again(i, path, item),
                None => {
                    let _ = self.close_drawing(i, true);
                    self.open_path(path)
                }
            };
            if let Err(e) = again {
                self.pdm_say_failed(e);
            }
            return;
        }
        let Some(path) = self.doc(doc).and_then(|d| d.state.path.clone()) else {
            return;
        };
        let label = self
            .doc(doc)
            .map(|d| d.state.label.clone())
            .unwrap_or_default();
        if let Some(d) = self.doc_mut(doc) {
            d.let_go_open();
        }
        self.worker.submit_as(
            Task::named(words::opening_label(&label).to_string()),
            move |k| {
                let r = crate::app_state::block(async {
                    k.doc_close(doc).await?;
                    let info = k.doc_open(&path).await?;
                    k.doc_tree(info.id).await
                });
                crate::app_state::KernelReply::Files(match r {
                    Ok(tree) => crate::files::FileReply::Reopened {
                        old: doc,
                        tree: Box::new(tree),
                        changed: false,
                    },
                    Err(e) => crate::files::FileReply::OpenFailed {
                        path,
                        message: crate::app_state::human_text(&e),
                        gone: false,
                    },
                })
            },
        );
    }

    /// The tabs on a release of `item`, nobody carrying its branch on, show it
    /// with what it was released with from now on. On the
    /// branch they went on following its models: a drawing that said A had a
    /// model's later draft in it.
    pub(crate) fn pdm_show_released(&mut self, item: ItemId) {
        let Some(detail) = self.pdm.details.get(&item) else {
            return;
        };
        let released = |l: &DocLink| {
            let v = detail.version(l.version)?;
            let on = match l.line {
                Line::Version => false,
                Line::Main => true,
                Line::Branch(b) => v.branch == b && self.pdm_lock_on(item, b).is_none(),
            };
            let follows = v.manifest.references.iter().any(|r| r.follows.is_some());
            (on && follows && !l.editing && !v.revisions.is_empty()).then_some(v.id)
        };
        let idle = |doc: DocId| match self.pdm_drawing(doc) {
            Some(e) => e.opening.is_none() && e.merging.is_none() && !e.modified,
            None => (self.doc(doc))
                .is_some_and(|d| !d.background && d.opening.is_none() && d.merging.is_none()),
        };
        let links = self.pdm.docs.links.iter();
        let shown: Vec<(DocId, VersionId)> = links
            .filter(|(doc, l)| l.item == item && idle(**doc))
            .filter_map(|(doc, l)| Some((*doc, released(l)?)))
            .collect();
        for (doc, version) in shown {
            let Some(w) = self.pdm.worker.as_mut() else {
                return;
            };
            w.with_client(
                move |c| {
                    async move {
                        let r = c.open(item, version).await;
                        Box::new(move |s: &mut AppState| match r {
                            Ok(path) => s.pdm_is_released(doc, version, path),
                            Err(e) => log::warn!("{item} is not shown as released: {e}"),
                        }) as Apply
                    }
                    .boxed()
                },
                |_| {},
            );
        }
    }

    /// The tab `doc`, on its branch, is of the release at `path` from now on.
    fn pdm_is_released(&mut self, doc: DocId, version: VersionId, path: PathBuf) {
        // carried on, moved on or closed meanwhile
        let still = self
            .pdm_link(doc)
            .is_some_and(|l| !l.editing && l.version == version && l.line != Line::Version);
        let kept = (path.parent()).is_some_and(|f| f.join(cad_files::as_it_was::BESIDE).is_file());
        if !still || !kept {
            return;
        }
        let was = self
            .doc(doc)
            .map(|d| (d.state.path.clone(), d.state.uid.clone()));
        self.pdm_point_file(doc, path);
        self.pdm_relink(doc);
        // what follows the branch follows its file, not this tab any more
        if let Some((path, uid)) = was {
            self.part_closed_under_assemblies(path, uid);
            for e in &mut self.drawings {
                for (model, m) in e.models.iter_mut().filter(|(_, m)| m.doc == doc) {
                    m.missing = true;
                    e.to_link.push(*model);
                }
            }
        }
        self.pdm_reload(doc);
        self.open_merged_models();
    }

    /// The lock offered where it sits:
    /// someone else's lock offers Branch From, Ask to Unlock, Wait; else
    /// Start Editing, carrying the branch on beside a new branch from the
    /// version shown.
    pub(crate) fn pdm_offer_lock(&mut self, doc: DocId) {
        let access = self.pdm_access(doc);
        let Some(l) = self.pdm_link(doc).cloned() else {
            return;
        };
        use crate::pdm_dialogs::Popover;
        let me = self.pdm.me_id();
        self.pdm.view.popover = Some(match access {
            // the user's own, from another of their computers, is carried
            // on as Start Editing offers it
            Access::Locked { branch, lock } if Some(lock.user.id) != me => Popover::OtherLock {
                doc,
                item: l.item,
                branch,
                lock,
                version: l.version,
            },
            _ => Popover::StartEditing {
                doc,
                item: l.item,
                from: l.version,
                carry: self.pdm_carry(doc, &access),
            },
        });
    }

    /// The branch the document in front can carry on, as Start Editing
    /// offers it.
    pub(crate) fn pdm_carry_of(&self, doc: DocId) -> Option<BranchId> {
        self.pdm_carry(doc, &self.pdm_access(doc))
    }

    /// The branch a document not editable here can carry on: its own,
    /// unlocked; else the branch of the version it shows, unlocked or the
    /// user's, from any of their computers. None when
    /// someone else holds it.
    fn pdm_carry(&self, doc: DocId, access: &Access) -> Option<BranchId> {
        if let Access::Unlocked { branch } = access {
            return Some(*branch);
        }
        let l = self.pdm_link(doc)?;
        let d = self.pdm.details.get(&l.item)?;
        let on = d.version(l.version)?.branch;
        let b = d.item.as_ref()?.branches.iter().find(|b| b.id == on)?;
        match &b.lock {
            None => Some(b.id),
            Some(k) if Some(k.user.id) == self.pdm.me_id() => Some(b.id),
            Some(_) => None,
        }
    }

    /// Start Editing's card: its title, why there is
    /// nothing to carry on (someone holds the branch), and its choices.
    /// Carrying on is the main one where the document shows the branch's
    /// latest version; else a new branch from what it shows.
    pub(crate) fn pdm_start_editing(
        &self,
        doc: DocId,
        item: ItemId,
        from: VersionId,
        carry: Option<BranchId>,
    ) -> StartEditing {
        let d = self.pdm.details.get(&item);
        let number = |v: VersionId| d.and_then(|d| d.version(v)).map_or(0, |v| v.number);
        let n = number(from);
        let shown = d.and_then(|d| d.version(from));
        let label = shown
            .and_then(crate::pdm_releases::newest)
            .map_or_else(|| format!("v{n}"), |r| r.label.clone());
        let branches = d
            .and_then(|d| d.item.as_ref())
            .map_or(&[][..], |i| i.branches.as_slice());
        let own = shown.and_then(|v| branches.iter().find(|b| b.id == v.branch));
        // what Commit would number the next version now
        let next = d.map_or(n + 1, |d| {
            d.versions.iter().map(|v| v.number).max().unwrap_or(0) + 1
        });
        let carry = carry.and_then(|c| branches.iter().find(|b| b.id == c));
        let carry_main = carry.is_some_and(|b| b.head == from);
        let mut choices = Vec::new();
        if let Some(b) = carry {
            let h = number(b.head);
            // the user's: last taken or committed from this computer, its
            // working copy is here; from another, carrying on moves it here
            let mine = b
                .lock
                .as_ref()
                .filter(|k| Some(k.user.id) == self.pdm.me_id());
            let mine_here = mine.is_some_and(|k| self.pdm_this_computer(k.device.id));
            choices.push(if mine_here {
                EditChoice {
                    id: "pdm-edit-carry",
                    icon: "lock",
                    head: words::open_name(&b.name).to_string(),
                    sub: words::you_have_it_locked_here_at(&h).to_string(),
                    cmd: "pdm.open_branch_head",
                    args: json!({ "item": item, "line": { "branch": b.id } }),
                    main: carry_main,
                }
            } else if let Some(k) = mine {
                EditChoice {
                    id: "pdm-edit-carry",
                    icon: "lock",
                    head: words::carry_on_name_here(&b.name).to_string(),
                    sub: words::you_have_it_locked_on_name(&h, &k.device.name).to_string(),
                    cmd: "pdm.lock",
                    args: json!({ "doc": doc.0, "branch": b.id }),
                    main: carry_main,
                }
            } else if b.head == from {
                EditChoice {
                    id: "pdm-edit-carry",
                    icon: "lock",
                    head: words::carry_on_name(&b.name).to_string(),
                    sub: words::your_changes_become_v_next_after(&label, &next).to_string(),
                    cmd: "pdm.lock",
                    args: json!({ "doc": doc.0 }),
                    main: carry_main,
                }
            } else {
                EditChoice {
                    id: "pdm-edit-carry",
                    icon: "lock",
                    head: words::carry_on_name(&b.name).to_string(),
                    sub: words::from_its_latest_v_h_your(&h, &next).to_string(),
                    cmd: "pdm.lock",
                    args: json!({ "doc": doc.0, "branch": b.id }),
                    main: carry_main,
                }
            });
        }
        choices.push(EditChoice {
            id: "pdm-edit-branch",
            icon: "branch",
            head: words::new_branch_from_label(&label).to_string(),
            sub: match own {
                Some(b) => words::locked_to_you_name_stays_as(&b.name).to_string(),
                None => words::LOCKED_TO_YOU.text().to_owned(),
            },
            cmd: "pdm.branch",
            args: json!({ "doc": doc.0, "item": item, "from": from }),
            main: !carry_main,
        });
        let note = own.filter(|_| carry.is_none()).and_then(|b| {
            let k = b.lock.as_ref()?;
            Some(words::name_has_name2_locked(&k.user.name, &b.name).to_string())
        });
        let title = self
            .pdm
            .summary(item)
            .map(|s| s.title.clone())
            .or_else(|| self.doc(doc).map(|d| d.state.label.clone()));
        StartEditing {
            title: match title {
                Some(title) => words::start_editing_title(&title).to_string(),
                None => words::START_EDITING_IT.text().to_owned(),
            },
            note,
            choices,
        }
    }

    /// Start Editing's main choice, for Enter: its command and arguments.
    pub(crate) fn pdm_start_editing_main(&self, doc: DocId) -> (&'static str, Value) {
        match self.pdm.view.popover {
            Some(crate::pdm_dialogs::Popover::StartEditing {
                doc: d,
                item,
                from,
                carry,
            }) if d == doc => self
                .pdm_start_editing(doc, item, from, carry)
                .choices
                .into_iter()
                .find(|c| c.main)
                .map_or(("pdm.dismiss", json!({})), |c| (c.cmd, c.args)),
            _ => ("pdm.dismiss", json!({})),
        }
    }

    /// New Branch's name asked for (branches are named by the
    /// user): the field starts empty. `at`: where its button was
    /// clicked.
    fn pdm_ask_branch_name(
        &mut self,
        doc: Option<DocId>,
        item: ItemId,
        from: VersionId,
        at: Option<(f32, f32)>,
    ) {
        self.pdm
            .view
            .texts
            .insert("branch.name".into(), String::new());
        self.pdm.view.field = Some(crate::pdm_view::Field {
            key: "branch.name".into(),
            original: String::new(),
            buf: crate::text_field::TextField::new(String::new(), false),
            secret: false,
        });
        self.pdm.view.popover = Some(crate::pdm_dialogs::Popover::StartBranch {
            doc,
            item,
            from,
            keep_lock: false,
            at,
        });
    }

    /// `pdm.branch`: a branch from a version, locked here, named
    /// `name`: `{"doc"?, "item"?, "from"?, "name"?, "keep_lock"?}` (the
    /// document's item and version by default). With no name given or
    /// typed, New Branch asks for one first. The branch `from` is on,
    /// when locked here, is let go unless `keep_lock` (the popover's
    /// switch), or its work is not committed.
    fn pdm_branch(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let uid = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
        };
        let doc = self.pdm_doc_arg(args).ok();
        let link = doc.and_then(|d| self.pdm_link(d).cloned());
        let item = self
            .pdm_item_arg(args)
            .or(link.as_ref().map(|l| l.item))
            .ok_or(cad_words::Text::from(words::WHICH_ITEM))?;
        let from = uid("from")
            .map(VersionId)
            .or(link.as_ref().filter(|l| l.item == item).map(|l| l.version))
            .ok_or(cad_words::Text::from(words::BRANCH_FROM_WHICH_VERSION))?;
        // named by the user: the name given, else the one typed in New
        // Branch's field; with neither, the name is asked for first
        let asking = matches!(
            self.pdm.view.popover,
            Some(crate::pdm_dialogs::Popover::StartBranch { .. })
        );
        let typed = args
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                asking
                    .then(|| self.pdm.view.text("branch.name").trim().to_owned())
                    .filter(|n| !n.is_empty())
            });
        let Some(name) = typed else {
            if asking {
                return Err(words::NAME_THE_NEW_BRANCH_FIRST.into());
            }
            let doc = doc.filter(|d| {
                self.pdm_link(*d)
                    .is_some_and(|l| l.item == item && l.version == from)
            });
            // by the button clicked
            let at = args
                .get("at")
                .and_then(|v| serde_json::from_value::<(f32, f32)>(v.clone()).ok());
            self.pdm_ask_branch_name(doc, item, from, at);
            return Ok(());
        };
        if name.eq_ignore_ascii_case("main") {
            return Err(words::MAIN_IS_THE_ITEMS_PRODUCTION_RELEASES.into());
        }
        let keep_lock = args
            .get("keep_lock")
            .and_then(Value::as_bool)
            .or(match &self.pdm.view.popover {
                Some(crate::pdm_dialogs::Popover::StartBranch { keep_lock, .. }) => {
                    Some(*keep_lock)
                }
                _ => None,
            })
            .unwrap_or(false);
        // the branch left, unless kept; one open here with work its file
        // lacks yet stays locked, as one whose file holds work does
        let leaves = self.pdm_branch_leaves(item, from).filter(|_| !keep_lock);
        let leaves_unsaved = leaves.is_some_and(|b| {
            self.pdm
                .docs
                .links
                .iter()
                .any(|(d, l)| l.line == Line::Branch(b) && l.editing && self.pdm_unsaved(*d))
        });
        // the document showing that very version becomes its working copy
        let doc = doc.filter(|d| {
            self.pdm_link(*d)
                .is_some_and(|l| l.item == item && l.version == from)
        });
        self.pdm.view.popover = None;
        self.pdm.view.field = None;
        self.say_status(words::starting_name(&name), false);
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client_kept(
            move |c| {
                async move {
                    let r = c.start_branch(item, from, &name).await;
                    let left = match (leaves, &r) {
                        (Some(b), Ok(_)) if leaves_unsaved => {
                            Some((b, Err(ClientError::Uncommitted(b))))
                        }
                        (Some(b), Ok(_)) => Some((b, c.unlock(item, b, false).await)),
                        _ => None,
                    };
                    Box::new(move |s: &mut AppState| match r {
                        Ok((_, path)) => {
                            match doc {
                                Some(doc) => s.pdm_now_editing(doc, path),
                                None => {
                                    if let Err(e) = s.open_path(path) {
                                        s.pdm_say_failed(e);
                                    }
                                }
                            }
                            match left {
                                Some((b, Ok(()))) => {
                                    s.pdm_let_go(item, b);
                                    s.say_status(
                                        words::started_name_the_branch_it_came(&name),
                                        false,
                                    );
                                }
                                Some((_, Err(ClientError::Uncommitted(_)))) => s.say_status(
                                    words::started_name_the_branch_it_came_2(&name),
                                    false,
                                ),
                                Some((_, Err(e))) => {
                                    s.pdm_say_failed(words::started_name_the_branch_it_came_3(
                                        &name,
                                        crate::pdm_state::say(&e),
                                    ))
                                }
                                None => {}
                            }
                        }
                        Err(e) => s.pdm_action_failed(words::NO_BRANCH_STARTED, e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(words::away_branches_wait(s.pdm.away())),
        );
        Ok(())
    }

    /// `pdm.unlock {"doc"?, "discard"?}`: lets the branch go. Work not
    /// committed asks first; with `discard` it goes and the file is put
    /// back as its version was.
    pub(crate) fn pdm_unlock(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.pdm_doc_arg(args)?;
        let Access::Editing { branch } = self.pdm_access(doc) else {
            return Err(words::IT_IS_NOT_LOCKED_HERE.into());
        };
        let item = self
            .pdm_link(doc)
            .map(|l| l.item)
            .ok_or(cad_words::Text::from(words::NO_ITEM))?;
        // a tool or a sketch open to change it is kept or cancelled first:
        // after, it could be neither
        if self.doc(doc).is_some_and(OpenDocument::changing) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let discard = args.get("discard").and_then(Value::as_bool) == Some(true);
        // a drawing's edits too (`pdm_unsaved` knows both)
        let unsaved = self.pdm_unsaved(doc);
        if unsaved && !discard {
            self.pdm.view.popover = Some(crate::pdm_dialogs::Popover::Unlock { doc, item, branch });
            return Ok(());
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        self.pdm.view.popover = None;
        w.with_client_kept(
            move |c| {
                async move {
                    let r = c.unlock(item, branch, discard).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(()) => s.pdm_unlocked(doc, discard),
                        Err(ClientError::Uncommitted(_)) => {
                            s.pdm.view.popover =
                                Some(crate::pdm_dialogs::Popover::Unlock { doc, item, branch });
                        }
                        Err(e) => s.pdm_action_failed(words::NOT_UNLOCKED, e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(words::away_locks_wait(s.pdm.away())),
        );
        Ok(())
    }

    /// A head in the cache moved on (`Notice::HeadMoved`): what shows it
    /// follows. A working copy whose lock went to another computer is one
    /// no more (its work kept aside by the client): reopened when nothing
    /// of it is unsaved, else told. A drawing on the line opens again from
    /// the new file, or, with edits not saved, keeps the version it shows
    /// and says so. Parts and the assemblies following them reopen
    /// together (`pdm_follow_moved`).
    pub(crate) fn pdm_head_moved(
        &mut self,
        item: ItemId,
        line: Follow,
        version: VersionId,
        was: VersionId,
    ) {
        let docs: Vec<DocId> = self
            .pdm
            .docs
            .links
            .iter()
            .filter(|(_, l)| {
                l.item == item
                    && match (l.line, line) {
                        (Line::Main, Follow::Main) => true,
                        (Line::Branch(a), Follow::Branch(b)) => a == b,
                        _ => false,
                    }
            })
            .map(|(d, _)| *d)
            .collect();
        let title = self
            .pdm
            .summary(item)
            .map(|x| x.title.clone())
            .unwrap_or_else(|| words::IT.text().into());
        let mut parts = Vec::new();
        for doc in docs {
            let editing = self.pdm_link(doc).is_some_and(|l| l.editing);
            let unsaved = self.pdm_unsaved(doc);
            let label = self.pdm_doc_label(doc).unwrap_or_else(|| title.clone());
            if editing {
                // the lock went elsewhere: read-only from now on
                self.pdm_relink(doc);
                if self.pdm_link(doc).is_some_and(|l| l.editing) {
                    continue;
                }
                if unsaved {
                    self.toast(
                        false,
                        words::label_is_not_locked_here_any(&label),
                        Some(words::THE_BRANCH_WAS_UNLOCKED_FROM_ANOTHER.into()),
                        None,
                    );
                    continue;
                }
            } else if as_drawing(doc).is_some() {
                if unsaved {
                    self.toast(
                        false,
                        words::title_moved_on(&title),
                        Some(words::label_has_unsaved_changes_so_it(&label)),
                        None,
                    );
                    continue;
                }
                self.pdm_relink(doc);
            }
            // a part's tab is relinked as it reopens (`pdm_follow_moved`)
            if as_drawing(doc).is_some() {
                self.pdm_reload(doc);
            } else {
                parts.push(doc);
            }
        }
        // the part tabs and the assemblies following it, together
        self.pdm_follow_moved(item, line, version, was, parts);
    }

    /// Unlocks a branch locked here with no document open on it (from a    /// Unlocks a branch locked here with no document open on it (from a
    /// notice): the item comes with the notice; work not committed stays,
    /// and says to open it.
    fn pdm_unlock_closed(&mut self, args: &Value, branch: BranchId) -> Result<(), cad_words::Text> {
        let item = args
            .get("item")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(ItemId)
            .ok_or(cad_words::Text::from(words::OPEN_IT_TO_UNLOCK_IT))?;
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client_kept(
            move |c| {
                async move {
                    let r = c.unlock(item, branch, false).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(()) => {
                            s.pdm_load_item(item);
                            s.say_status(words::UNLOCKED_ANYONE_MAY_LOCK_THE_BRANCH, false);
                        }
                        Err(ClientError::Uncommitted(_)) => {
                            s.pdm_say_failed(words::IT_HAS_WORK_NOT_COMMITTED_OPEN)
                        }
                        Err(e) => s.pdm_action_failed(words::NOT_UNLOCKED, e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(words::away_locks_wait(s.pdm.away())),
        );
        Ok(())
    }

    /// Brings a document's tab (a part's, an assembly's or a drawing's) to
    /// the front; whether it is open. One the Add's tree opened out of sight
    /// takes a tab and stays, unless a tab here shows
    /// the same version already: that one.
    pub(crate) fn pdm_show_doc(&mut self, doc: DocId) -> bool {
        let doc = match self.doc(doc) {
            Some(d) if d.background => self
                .pdm_link(doc)
                .and_then(|l| self.pdm_showing(l))
                .unwrap_or(doc),
            _ => doc,
        };
        if let Some(id) = as_drawing(doc) {
            return match self.drawings.iter().position(|e| e.id == id) {
                Some(i) => {
                    self.show_drawing(i);
                    true
                }
                None => false,
            };
        }
        match self.documents.iter().position(|d| d.id == doc) {
            Some(i) => {
                self.unhide(i);
                self.show_part(i);
                true
            }
            None => false,
        }
    }

    fn pdm_unlocked(&mut self, doc: DocId, discarded: bool) {
        if let Some(Line::Branch(branch)) = self.pdm.docs.links.get(&doc).map(|l| l.line) {
            self.pdm.docs.reclaiming.insert(branch, false);
        }
        self.pdm_relink(doc);
        if discarded {
            // the file is as its version was; so is the document
            self.files.dirty.remove(&doc);
            self.pdm_reload(doc);
        }
        if let Some(item) = self.pdm.docs.links.get(&doc).map(|l| l.item) {
            self.pdm_load_item(item);
        }
        self.say_status(words::UNLOCKED_ANYONE_MAY_LOCK_THE_BRANCH, false);
    }

    /// A branch let go here by a release or a branch started from it: the
    /// documents showing its working copy are read-only again.
    pub(crate) fn pdm_let_go(&mut self, item: ItemId, branch: BranchId) {
        let docs: Vec<DocId> = self
            .pdm
            .docs
            .links
            .iter()
            .filter(|(_, l)| l.item == item && l.line == Line::Branch(branch))
            .map(|(d, _)| *d)
            .collect();
        self.pdm.docs.reclaiming.insert(branch, false);
        for d in docs {
            self.pdm_relink(d);
        }
        self.pdm_load_item(item);
    }

    /// A branch the user holds locked from this computer, opened with no
    /// working copy here (its cache cleared, or its folder deleted): it is
    /// the user's own work in progress, so its latest version is made the
    /// working copy again as Carry On Here would, never a banner saying it is
    /// locked on this very computer. Asked again
    /// only once it worked, never over and over after it failed, nor of a
    /// branch let go here: what the server said before it was let go can come
    /// after, still saying it is locked here, and it was locked again.
    pub(crate) fn pdm_reclaim(&mut self, doc: DocId) {
        let Some(l) = self.pdm_link(doc) else {
            return;
        };
        let (item, editing) = (l.item, l.editing);
        let Line::Branch(branch) = l.line else {
            return;
        };
        if editing
            || self.pdm.docs.reclaiming.contains_key(&branch)
            || !self.pdm_held_here(item, branch)
        {
            return;
        }
        log::info!("{PDM}: branch {branch} is locked here with no working copy: made again");
        self.pdm.docs.reclaiming.insert(branch, true);
        self.pdm_take_lock(Some(doc), item, branch);
    }

    /// Whether the user holds `branch`'s lock as last taken or committed
    /// from this computer, where its working copy is (a lock is the
    /// person's, and says the computer it was last
    /// used from).
    pub(crate) fn pdm_held_here(&self, item: ItemId, branch: BranchId) -> bool {
        let Some(me) = self.pdm.me.as_ref() else {
            return false;
        };
        let lock = self
            .pdm
            .details
            .get(&item)
            .and_then(|d| d.item.as_ref())
            .and_then(|i| i.branches.iter().find(|b| b.id == branch))
            .and_then(|b| b.lock.as_ref())
            .or_else(|| {
                self.pdm
                    .summary(item)
                    .and_then(|s| s.locks.iter().find(|k| k.branch == branch))
            });
        lock.is_some_and(|k| k.user.id == me.user.id && self.pdm_this_computer(k.device.id))
    }

    /// The branch a new branch from `from` lets go of unless kept: `from`'s own, when it is locked here.
    pub fn pdm_branch_leaves(&self, item: ItemId, from: VersionId) -> Option<BranchId> {
        let b = self.pdm.details.get(&item)?.version(from)?.branch;
        self.pdm_held_here(item, b).then_some(b)
    }

    /// The branches of `item` the user has locked, by their latest version:
    /// what a release's banner and This Part offer to open ("Open locked
    /// branch: v3 v4"). Each with its latest version's number, when known,
    /// and its name.
    pub fn pdm_locked_branches(&self, item: ItemId) -> Vec<(BranchId, Option<u32>, String)> {
        let me = self.pdm.me_id();
        let detail = self.pdm.details.get(&item);
        let branch = |b: BranchId| {
            detail
                .and_then(|d| d.item.as_ref())
                .and_then(|i| i.branches.iter().find(|x| x.id == b))
        };
        let mut out: Vec<_> = self
            .pdm
            .summary(item)
            .map(|s| s.locks.as_slice())
            .unwrap_or_default()
            .iter()
            .filter(|k| Some(k.user.id) == me)
            .map(|k| {
                let x = branch(k.branch);
                let n = x.and_then(|x| detail?.version(x.head)).map(|v| v.number);
                let name = x.map(|x| x.name.clone()).unwrap_or_default();
                (k.branch, n, name)
            })
            .collect();
        out.sort_by_key(|(_, n, _)| *n);
        out
    }

    /// Ask to Unlock, Ask to Commit, Wait: `{"branch", "message"?}`.
    fn pdm_ask(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        let branch = args
            .get("branch")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(BranchId)
            .or_else(|| {
                let doc = self.active()?.id;
                match self.pdm_access(doc) {
                    Access::Locked { branch, .. } => Some(branch),
                    _ => None,
                }
            })
            .ok_or(cad_words::Text::from(words::WHICH_BRANCH))?;
        let who = args
            .get("who")
            .and_then(Value::as_str)
            .unwrap_or(words::ITS_HOLDER.text())
            .to_owned();
        let message = args
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let id = id.to_owned();
        self.pdm.view.popover = None;
        if id != "pdm.ask_commit" {
            self.pdm.docs.waiting.insert(branch);
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client_kept(
            move |c| {
                async move {
                    let ask = Ask { branch, message };
                    let r = match id.as_str() {
                        "pdm.ask_unlock" => c.call::<AskUnlock>(&ask).await.map(|_| ()),
                        "pdm.ask_commit" => c.call::<AskCommit>(&ask).await.map(|_| ()),
                        _ => c.call::<WaitUnlock>(&OnBranch { branch }).await.map(|_| ()),
                    };
                    Box::new(move |s: &mut AppState| match r {
                        Ok(()) => s.say_status(
                            match id.as_str() {
                                "pdm.ask_unlock" => words::asked_who_to_unlock_you_are(&who),
                                "pdm.ask_commit" => words::asked_who_to_commit(&who),
                                _ => words::VOLASTRA_TELLS_YOU_WHEN_IT_IS.into(),
                            },
                            false,
                        ),
                        Err(e) => s.pdm_action_failed(words::NOT_ASKED, e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    // ------------------------------------------------------------ commit

    /// The Commit dialog for the active document, or Commit All's.
    pub(crate) fn pdm_open_commit(&mut self, all: bool) -> Result<(), cad_words::Text> {
        use crate::pdm_dialogs::{CommitDialog, Dialog};
        if all {
            let docs: Vec<DocId> = self.pdm_committable();
            if docs.is_empty() {
                return Err(words::NOTHING_TO_COMMIT_NO_CHANGES_ON.into());
            }
            let message = self.pdm_message_kept(None).unwrap_or_default();
            self.pdm.view.texts.insert("commit.message".into(), message);
            self.pdm.view.dialog = Some(Dialog::Commit(CommitDialog {
                docs: docs.clone(),
                picked: docs.into_iter().collect(),
                keep_lock: false,
                all: true,
                add: None,
                waiting: false,
            }));
            self.pdm_focus("commit.message");
            return Ok(());
        }
        let doc = self
            .pdm_active_doc()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_AN_ASSEMBLY_OR))?;
        // one at a time: a second Add would make a second item. One being
        // sent with a tree shows the tree's progress
        if self.pdm.docs.committing.contains(&doc) {
            if self.pdm_tree_shown_again(doc) {
                return Ok(());
            }
            return Err(match self.pdm_access(doc) {
                Access::Local => words::IT_IS_BEING_ADDED_TO_IMBREX.into(),
                _ => words::IT_IS_BEING_COMMITTED_WAIT_FOR.into(),
            });
        }
        match self.pdm_access(doc) {
            Access::Local => {
                let project = self
                    .pdm
                    .view
                    .pane_project
                    .or_else(|| self.pdm.projects.first().map(|p| p.id));
                let Some(project) = project else {
                    if !self.pdm.projects_loaded {
                        // asked for again, the dialog opening once they come
                        // (`pdm_add_waited`), or why not said: never a
                        // refusal that holds until the app restarts, as one
                        // did after a reconnect whose reads were dropped
                        if !self.pdm.online() {
                            return Err(words::away_your_work_is_saved_add(self.pdm.away()));
                        }
                        self.pdm.add_waiting = Some(doc);
                        self.pdm_load_projects();
                        self.say_status(words::READING_IMBREXS_PROJECTS_THE_ADD_OPENS, false);
                        return Ok(());
                    }
                    // no project yet (a server just set up): an admin names
                    // the first, and the Add goes on into it
                    if self.pdm.org_admin() {
                        self.admin_ask_project(crate::pdm_admin::AfterProject::Add(doc));
                        return Ok(());
                    }
                    return Err(words::YOU_ARE_IN_NO_PROJECT_YET.into());
                };
                // an assembly: with every part and sub-assembly it uses that
                // is not in Imbrex, shown as a tree
                if self.pdm_tree_open(doc, project) {
                    return Ok(());
                }
                let label = self.pdm_doc_label(doc).unwrap_or_default();
                self.pdm.view.texts.insert("add.title".into(), label);
                // the model's part number, which the field types over
                let number = self
                    .pdm_props(doc)
                    .map(|p| p.part_number)
                    .unwrap_or_default();
                self.pdm.view.texts.insert("add.part_number".into(), number);
                // each configuration's own number, to change in place
                for c in self.pdm_add_configurations(doc) {
                    self.pdm.view.texts.insert(
                        format!("{}{}", ADD_CONFIGURATION, c.id.0),
                        c.number.unwrap_or_default(),
                    );
                }
                // no message to write: the title is typed first
                self.pdm.view.dialog = Some(Dialog::Commit(CommitDialog {
                    docs: vec![doc],
                    picked: [doc].into_iter().collect(),
                    keep_lock: true,
                    all: false,
                    add: Some(project),
                    waiting: false,
                }));
                self.pdm_check_numbers(doc);
                // its name selected, as a Mac dialog's first field: typing
                // replaces it (it was typed onto the end of it)
                self.pdm_focus("add.title");
                if let Some(f) = self.pdm.view.field.as_mut() {
                    f.buf.select_all();
                }
                return Ok(());
            }
            // an assembly or a drawing: with what is new under it and what
            // changed in what it uses, shown as a tree
            Access::Editing { .. } => {
                if self.pdm_tree_open_commit(doc) {
                    return Ok(());
                }
            }
            _ => {
                return Err(self
                    .pdm_refuse_change(doc)
                    .unwrap_or(words::IT_IS_COMMITTED_START_A_BRANCH.into()));
            }
        }
        if !self.pdm_has_changes(doc) {
            return Err(words::NOTHING_TO_COMMIT_NO_CHANGES_SINCE.into());
        }
        // a merge says what it merged, to be typed over
        let message = self
            .pdm_message_kept(Some(doc))
            .or_else(|| self.merge_message(doc))
            .unwrap_or_default();
        self.pdm.view.texts.insert("commit.message".into(), message);
        // its part number as the model has it, to change for this version
        let number = self
            .pdm_props(doc)
            .map(|p| p.part_number)
            .unwrap_or_default();
        self.pdm.view.texts.insert(COMMIT_NUMBER.into(), number);
        self.pdm.view.dialog = Some(Dialog::Commit(CommitDialog {
            docs: vec![doc],
            picked: [doc].into_iter().collect(),
            keep_lock: true,
            all: false,
            add: None,
            waiting: false,
        }));
        // what changed since its version, where its history does not say
        self.pdm_want_working(doc);
        self.pdm_check_numbers(doc);
        self.pdm_focus("commit.message");
        Ok(())
    }

    /// Opens `key` for typing.
    pub(crate) fn pdm_focus(&mut self, key: &str) {
        let text = self.pdm.view.texts.get(key).cloned().unwrap_or_default();
        self.pdm.view.field = Some(crate::pdm_view::Field {
            key: key.into(),
            original: text.clone(),
            buf: crate::text_field::TextField::new(text, false),
            // Tab comes to a password too: never to be copied out
            secret: crate::pdm_marks::is_secret(key),
        });
    }

    /// What of `item` is open in a tab here (`only`: in that document), for
    /// the versions graph to mark Open (which one is open must be plain): the
    /// versions open as they were committed, and the branches whose working
    /// copy has changes not committed, or that have nothing committed on them
    /// yet (their work row is what is open, not the version they began at,
    /// which is another branch's), the user's or a colleague's looked at.
    pub fn pdm_open_of(
        &self,
        item: ItemId,
        only: Option<DocId>,
    ) -> (BTreeSet<VersionId>, BTreeSet<BranchId>) {
        let mut versions = BTreeSet::new();
        let mut work = BTreeSet::new();
        let docs = self
            .documents
            .iter()
            .map(|d| d.id)
            .chain(self.drawings.iter().map(|e| drawing_doc(e.id)))
            .filter(|d| only.is_none_or(|o| o == *d));
        for doc in docs {
            let Some(l) = self.pdm_link(doc) else {
                continue;
            };
            if l.item != item {
                continue;
            }
            let shows = match l.branch() {
                Some(b) if l.editing && (self.pdm_begun_only(l) || self.pdm_has_changes(doc)) => {
                    Pick::Work(b)
                }
                _ => self.pdm_viewed(l).unwrap_or(Pick::Version(l.version)),
            };
            match shows {
                Pick::Work(b) => work.insert(b),
                Pick::Version(v) => versions.insert(v),
            };
        }
        (versions, work)
    }

    /// Whether `l` is on a branch with nothing committed on it: its version
    /// is the one the branch started from, another branch's.
    fn pdm_begun_only(&self, l: &DocLink) -> bool {
        l.branch().is_some_and(|b| {
            let detail = self.pdm.details.get(&l.item);
            detail
                .and_then(|d| d.version(l.version))
                .is_some_and(|v| v.branch != b)
        })
    }

    /// What a document only looked at shows of its item: a version, or a
    /// branch. A branch is its latest version but where that is another
    /// thing to look at: nothing is committed on it yet, or that version is
    /// a release and somebody has locked the branch to carry it on, which
    /// the release itself never says, or what it uses follows anything, which
    /// a release does not. `None` for a working copy, which is
    /// never taken for its version, and where the item's versions are not
    /// here to tell.
    pub(crate) fn pdm_viewed(&self, l: &DocLink) -> Option<Pick> {
        if l.editing {
            return None;
        }
        let Some(b) = l.branch() else {
            return Some(Pick::Version(l.version));
        };
        let v = self.pdm.details.get(&l.item)?.version(l.version)?;
        let follows = || v.manifest.references.iter().any(|r| r.follows.is_some());
        let carried_on =
            !v.revisions.is_empty() && (self.pdm_lock_on(l.item, b).is_some() || follows());
        Some(if v.branch != b || carried_on {
            Pick::Work(b)
        } else {
            Pick::Version(l.version)
        })
    }

    /// The document open here that shows what `path` holds, opened another
    /// way: a release is main's file and its version's own,
    /// and a branch's latest version its branch's and its own, so the paths
    /// alone opened one thing in two tabs.
    pub(crate) fn pdm_open_as(&self, path: &Path) -> Option<DocId> {
        self.pdm_showing(&link_of(&self.pdm_cache_root()?, path)?)
    }

    /// The document open here that shows what `want` does: one with a tab
    /// before one a drawing or an assembly has open out of sight, and of
    /// several the one opened the same way.
    fn pdm_showing(&self, want: &DocLink) -> Option<DocId> {
        let shows = self.pdm_viewed(want)?;
        let links = &self.pdm.docs.links;
        links
            .iter()
            .filter(|(_, l)| l.item == want.item && self.pdm_viewed(l) == Some(shows))
            .min_by_key(|(d, l)| {
                let hidden = self.doc(**d).is_some_and(|x| x.background);
                (hidden, l.line != want.line, **d)
            })
            .map(|(d, _)| *d)
    }

    /// Whether `doc` shows a branch with nothing committed on it: its
    /// version is the one the branch started from, never its last commit.
    pub fn pdm_nothing_committed(&self, doc: DocId) -> bool {
        self.pdm_link(doc).is_some_and(|l| self.pdm_begun_only(l))
    }

    /// Whether another tab here shows `doc`'s item too, at another version
    /// or on another branch: then each says plainly which it is.
    pub fn pdm_beside(&self, doc: DocId) -> bool {
        let Some(item) = self.pdm_link(doc).map(|l| l.item) else {
            return false;
        };
        self.documents
            .iter()
            .filter(|d| !d.background)
            .map(|d| d.id)
            .chain(self.drawings.iter().map(|e| drawing_doc(e.id)))
            .any(|d| d != doc && self.pdm_link(d).is_some_and(|l| l.item == item))
    }

    /// The row picked in `item`'s graph in the PDM's tab:
    /// a version of it, or a row of work it still has. `None`: nothing
    /// picked, or what was is gone (committed, its branch deleted).
    pub fn pdm_picked(&self, item: ItemId) -> Option<Pick> {
        let p = &self.pdm;
        let d = p.details.get(&item)?;
        if let Some(b) = p.view.work {
            return self
                .pdm_work_rows(item)
                .contains(&b)
                .then_some(Pick::Work(b));
        }
        p.view
            .version
            .filter(|v| d.version(*v).is_some())
            .map(Pick::Version)
    }

    /// What `item`'s graph in the right island shows selected: the row
    /// picked, else the work here once it has a row of its own (what the
    /// picture shows then), else the newest version. `None` while its
    /// versions load.
    pub fn pdm_pick(&self, item: ItemId) -> Option<Pick> {
        if let Some(pick) = self.pdm_picked(item) {
            return Some(pick);
        }
        let s = self.pdm.summary(item)?;
        let d = self.pdm.details.get(&item)?;
        let here = self
            .pdm_work_here(s)
            .map(|w| w.branch)
            .filter(|b| self.pdm_work_rows(item).contains(b));
        match here {
            Some(b) => Some(Pick::Work(b)),
            None => d.version(s.latest).map(|v| Pick::Version(v.id)),
        }
    }

    /// The branches with a row of work in `item`'s graph.
    fn pdm_work_rows(&self, item: ItemId) -> Vec<BranchId> {
        let Some((d, it)) = self
            .pdm
            .details
            .get(&item)
            .and_then(|d| Some((d, d.item.as_ref()?)))
        else {
            return Vec::new();
        };
        crate::pdm_graph::work_branches(
            &it.branches,
            &d.versions,
            &self.pdm_working_of(item),
            self.pdm.me_id(),
        )
    }

    /// The branches of `item` whose working copy here has changes not
    /// committed: the versions graph's rows of work.
    pub fn pdm_working_of(&self, item: ItemId) -> BTreeSet<BranchId> {
        self.documents
            .iter()
            .map(|d| d.id)
            .chain(self.drawings.iter().map(|e| drawing_doc(e.id)))
            .filter_map(|doc| {
                let l = self.pdm_link(doc)?;
                (l.item == item && l.editing && self.pdm_has_changes(doc))
                    .then_some(l.branch())
                    .flatten()
            })
            .collect()
    }

    /// Documents locked here with something to commit, in tab order.
    pub fn pdm_committable(&self) -> Vec<DocId> {
        self.documents
            .iter()
            .map(|d| d.id)
            .chain(self.drawings.iter().map(|e| drawing_doc(e.id)))
            .filter(|d| matches!(self.pdm_access(*d), Access::Editing { .. }))
            .filter(|d| self.pdm_has_changes(*d))
            .collect()
    }

    /// Whether a working copy has something its version lacks: unsaved
    /// work, edits since it was opened or committed, or a file saved since.
    pub fn pdm_has_changes(&self, doc: DocId) -> bool {
        if self.pdm_doc_path(doc).is_none()
            && self.doc(doc).is_none()
            && self.pdm_drawing(doc).is_none()
        {
            return false;
        }
        if self.pdm_unsaved(doc) || self.pdm_open_changes(doc) {
            return true;
        }
        let base = self.pdm_committed_at(doc);
        if base.moved_to(self.pdm_undo_base(doc)) || self.virtual_changed(doc) {
            return true;
        }
        // saved before the app last quit: the file is not its version's,
        // as the client found when it opened (never read here: this runs
        // every frame)
        match self.pdm.docs.saved_work.get(&doc) {
            Some(w) => *w,
            None => false,
        }
    }

    /// Where a working copy's commit is, for the buttons and the pane (a
    /// Commit that cannot commit says so on its face, one that can says how
    /// many changes go, and one under way shows it).
    pub fn pdm_commit_state(&self, doc: DocId) -> CommitState {
        if self.pdm.docs.committing.contains(&doc) {
            return CommitState::Committing;
        }
        if self.pdm_has_changes(doc) {
            return CommitState::Changed(self.pdm_changes(doc));
        }
        match self.pdm.docs.committed.get(&doc) {
            Some(done) => CommitState::Done(done.clone()),
            None => CommitState::Nothing,
        }
    }

    /// What changed since a document's version: its undo steps since it
    /// was opened or committed, as the user named them by doing them.
    pub fn pdm_changes(&self, doc: DocId) -> Vec<String> {
        let base = self.pdm_committed_at(doc);
        // a step made since has a higher number than any there was
        let base = match (base.at, self.pdm_undo_numbers(doc)) {
            (Some(at), Some((steps, _))) => steps.iter().filter(|s| **s <= at).count(),
            _ => base.len,
        };
        // the newest first, as the Commit dialog lists them
        let mut v: Vec<String> = self.pdm_undo(doc).into_iter().skip(base).collect();
        // what is open goes first, accepted as it goes,
        // named as its step will be
        if self.pdm_open_changes(doc)
            && let Some(d) = self.doc(doc)
        {
            let edited = |l: &String| format!("Edit {l}");
            let step = match (&d.feature_tool, d.session()) {
                (Some(t), _) => t
                    .editing
                    .as_ref()
                    .map_or_else(|| t.kind.title().to_owned(), edited),
                (None, Some(s)) if s.is_new => s.label.clone(),
                (None, Some(s)) => edited(&s.label),
                (None, None) => String::new(),
            };
            if !step.is_empty() {
                v.push(step);
            }
        }
        // what its virtual ones came to, in their own histories
        let inside = self.virtual_work(doc);
        v.extend(inside.iter().map(|name| format!("Edit {name}")));
        v.reverse();
        v
    }

    /// Whether a sketch or a tool open in `doc` holds a change the part's
    /// undo steps take only once it is kept: a sketch edited since it was
    /// opened, a tool that built. An Add or a Commit accepts it first, so
    /// it is a change to commit: without it, a part whose
    /// only change was in its open sketch said Nothing to Commit and its
    /// row in a tree stayed as it was.
    pub(crate) fn pdm_open_changes(&self, doc: DocId) -> bool {
        let Some(d) = self.doc(doc) else {
            return false;
        };
        if d.session().is_some_and(|s| s.changed) {
            return true;
        }
        d.feature_tool.as_ref().is_some_and(|t| t.begun())
    }

    /// Commit (the dialog's button): `{"message", "keep_lock"}`; Commit
    /// All's names its documents (`"docs": [n]`). Unsaved work is saved
    /// first; a part not in the PDM is added (`"project"`, `"title"`,
    /// `"part_number"`; scripts may link it into a `"bookmark"`), its first
    /// version "Added to the PDM" and locked to its maker unless the
    /// args say otherwise.
    pub(crate) fn pdm_commit(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.pdm_commit_again(args, "pdm.commit", args.clone())
    }

    /// [`Self::pdm_commit`], with what runs again once a sketch or a
    /// tool open in what goes is kept: it is accepted first as OK accepts
    /// it, never refused or discarded; its
    /// tab shown, and `again` run once it is in.
    pub(crate) fn pdm_commit_again(
        &mut self,
        args: &Value,
        again: &str,
        again_args: Value,
    ) -> Result<(), cad_words::Text> {
        let docs: Vec<DocId> = match args.get("docs").and_then(Value::as_array) {
            Some(a) => a
                .iter()
                .filter_map(Value::as_u64)
                .map(|n| DocId(n as _))
                .collect(),
            None => self.pdm_doc_arg(args).into_iter().collect(),
        };
        if let Some(doc) = docs
            .iter()
            .copied()
            .find(|d| self.pdm_open_work(*d).is_some())
        {
            self.pdm_accept_open(doc)?;
            self.wait_then(again, again_args);
            self.pdm.docs.accepting = Some(doc);
            return Ok(());
        }
        self.pdm.docs.accepting = None;
        self.pdm_send(args)?;
        self.pdm.view.dialog = None;
        self.pdm.view.field = None;
        Ok(())
    }

    /// `pdm_commit`'s work, the dialog left as it is: each document
    /// saved, then added or committed. The Add's tree sends its items one
    /// at a time through it, its dialog open.
    pub(crate) fn pdm_send(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let message = args
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let keep_lock = args
            .get("keep_lock")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let docs: Vec<DocId> = match args.get("docs").and_then(Value::as_array) {
            Some(a) => a
                .iter()
                .filter_map(Value::as_u64)
                .map(|n| DocId(n as _))
                .collect(),
            None => vec![self.pdm_doc_arg(args)?],
        };
        if docs.is_empty() {
            return Err(words::PICK_SOMETHING_TO_COMMIT.into());
        }
        // each is saved first, and a sketch or a tool still open refuses it
        // (a version is never made mid-edit, though a Save is; `pdm_commit_again` and the tree accept it
        // first, so this is only what reopened since):
        // said before anything changes (its title, its part number), and
        // one under way is not sent twice
        for doc in &docs {
            let add = matches!(self.pdm_access(*doc), Access::Local);
            // a part number given with it (a script, the Terminal, the
            // tree's row) is the one checked, as it goes in before the save;
            // else the dialog's, read with the model's
            let numbered = args
                .get("part_number")
                .and_then(Value::as_str)
                .filter(|_| !self.pdm_scripted(*doc));
            if let Some(why) = self
                .pdm_edit_blocker(*doc, add)
                .or_else(|| self.pdm_outside_blocker(*doc))
                .or_else(|| self.pdm_numbers_blocker(*doc, numbered))
            {
                return Err(why);
            }
            if self.pdm.docs.committing.contains(doc) {
                return Err(if add {
                    words::IT_IS_BEING_ADDED_TO_IMBREX.into()
                } else {
                    words::IT_IS_BEING_COMMITTED_WAIT_FOR.into()
                });
            }
        }
        // a commit says what changed; an add has nothing changed to say
        let typed = message
            .clone()
            .unwrap_or_else(|| self.pdm.view.text("commit.message").to_owned());
        let commits = docs
            .iter()
            .any(|d| matches!(self.pdm_access(*d), Access::Editing { .. }));
        if commits && typed.trim().is_empty() {
            return Err(words::SAY_WHAT_CHANGED_THE_MESSAGE_IS.into());
        }
        // a version references each item once: two instances of one item
        // at two versions would be refused by the server after the file
        // went up, so it is said first, with what to do
        for doc in &docs {
            if let Some(title) = self.pdm_item_twice(*doc) {
                return Err(words::title_is_used_at_two_versions(&title));
            }
        }
        // by id, or (scripts) by name
        let project = args.get("project").and_then(Value::as_str).and_then(|s| {
            uuid::Uuid::parse_str(s).ok().map(ProjectId).or_else(|| {
                self.pdm
                    .projects
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(s))
                    .map(|p| p.id)
            })
        });
        for doc in docs {
            let then = match (self.pdm_access(doc), project) {
                (Access::Local, Some(project)) => AfterSave::Add(AddItem {
                    project,
                    bookmark: args
                        .get("bookmark")
                        .and_then(Value::as_str)
                        .map(|f| f.trim().to_owned())
                        .filter(|f| !f.is_empty()),
                    title: args
                        .get("title")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| self.pdm.view.text("add.title").trim().to_owned()),
                    part_number: args
                        .get("part_number")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| Some(self.pdm.view.text("add.part_number").to_owned()))
                        .map(|p| p.trim().to_owned())
                        .filter(|p| !p.is_empty()),
                    message: message
                        .clone()
                        .filter(|m| !m.trim().is_empty())
                        // kept on the server, read by everyone: English,
                        // as a name in a document is
                        .unwrap_or_else(|| words::ADDED_TO_IMBREX.english().into()),
                    keep_lock,
                    // picked here, not by Imbrex Link, so This Part finds
                    // its upload as it goes
                    id: Some(
                        args.get("item")
                            .and_then(Value::as_str)
                            .and_then(|i| i.parse().ok())
                            .map_or_else(ItemId::new, ItemId),
                    ),
                }),
                (Access::Local, None) => {
                    return Err(words::A_PART_NOT_IN_IMBREX_IS.into());
                }
                (Access::Editing { .. }, _) => AfterSave::Commit {
                    message: typed.clone(),
                    keep_lock,
                },
                _ => return Err(words::ONLY_WHAT_YOU_HAVE_LOCKED_HERE.into()),
            };
            if let AfterSave::Add(a) = &then
                && a.title.is_empty()
            {
                return Err(words::GIVE_IT_A_TITLE_IT_IS.into());
            }
            // its part number goes into its file, versioned with it: a
            // change of the document's, so the file is saved before it goes;
            // the model's own, one step of its Undo. A
            // commit's too, typed in its dialog or on its tree row: a drawing has nowhere else to change it
            let number = match &then {
                AfterSave::Add(a) => a.part_number.clone(),
                AfterSave::Commit { .. } => args
                    .get("part_number")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| self.pdm_adding_number(doc))
                    .map(|p| p.trim().to_owned())
                    .filter(|p| !p.is_empty()),
            };
            if let Some(pn) = &number
                && self.pdm_props(doc).map(|p| p.part_number).as_deref() != Some(pn.as_str())
                && self.doc(doc).is_none_or(|d| d.state.algo.is_none())
            {
                if self.doc(doc).is_some_and(|d| !d.properties().is_empty()) {
                    // queued before the save, which then always goes: the
                    // file and the commit hold it
                    self.property_set_on(doc, "part_number", pn.clone());
                } else {
                    self.pdm.docs.props.entry(doc).or_default().part_number = pn.clone();
                }
                self.pdm_mark_changed(doc);
            }
            // a part, an assembly or a drawing added takes its title as its
            // name
            if let AfterSave::Add(a) = &then
                && !a.title.is_empty()
                && self.pdm_doc_label(doc).as_deref() != Some(a.title.as_str())
            {
                self.pdm_rename(doc, a.title.clone());
            }
            self.pdm.docs.committing.insert(doc);
            let add = matches!(then, AfterSave::Add(_));
            let item = match &then {
                AfterSave::Add(a) => a.id,
                AfterSave::Commit { .. } => self.pdm.docs.links.get(&doc).map(|l| l.item),
            };
            self.pdm.docs.sending.insert(
                doc,
                Sending {
                    stage: Stage::Saving,
                    since: std::time::Instant::now(),
                    add,
                    said: false,
                    item,
                },
            );
            self.pdm_save_then(doc, then)?;
        }
        Ok(())
    }

    /// A part number of `doc`'s that another item holds, which the server
    /// refuses at Add and at Commit: the first item to take a number keeps it.
    /// The words say what to do, and go once the number typed is free.
    pub(crate) fn pdm_held_blocker(&self, doc: DocId) -> Option<cad_words::Text> {
        self.pdm_held_blocker_as(doc, None)
    }

    /// The same, `doc` giving `number` as its own part number in place of
    /// what it has now: the number an Add was given.
    pub(crate) fn pdm_held_blocker_as(
        &self,
        doc: DocId,
        number: Option<&str>,
    ) -> Option<cad_words::Text> {
        let held = self.pdm.docs.numbers_held.get(&doc)?;
        held.first()?;
        // an answer about a number it no longer gives (changed in its
        // properties since it was asked) stops nothing: the answer is asked
        // again as a dialog opens, and the server says the rest
        let mut m = self.pdm_numbers_manifest(doc);
        if let Some(n) = number {
            m.part_number = Some(n.trim().to_owned()).filter(|n| !n.is_empty());
        }
        let gives: Vec<String> = m
            .numbers()
            .iter()
            .map(|g| pdm_protocol::number_key(&g.number))
            .collect();
        let numbers: Vec<&str> = held
            .iter()
            .map(|h| h.number.as_str())
            .filter(|n| gives.contains(&pdm_protocol::number_key(n)))
            .collect();
        numbers.first()?;
        Some(crate::pdm_release::held_said(&numbers))
    }

    /// Why `doc` cannot be added to Imbrex or committed for its part numbers
    /// (an item and each of its configurations has a part number of its own,
    /// checked before anything is sent, at an Add and at every commit): none
    /// given, configurations sharing one, bodies of different shapes on one
    /// (`Manifest::numbers_refused`, the server's own check and words), or one
    /// another item holds. `number`: the one an Add gives it in place of the
    /// model's. An algorithmic part with no base number is told what to write.
    pub(crate) fn pdm_numbers_blocker(
        &self,
        doc: DocId,
        number: Option<&str>,
    ) -> Option<cad_words::Text> {
        let mut m = self.pdm_numbers_manifest(doc);
        if let Some(n) = number {
            m.part_number = Some(n.trim().to_owned()).filter(|n| !n.is_empty());
        }
        let label = self.pdm_doc_label(doc).unwrap_or_default();
        m.numbers_refusal()
            .map(|r| match r {
                pdm_protocol::NumbersRefusal::Needed(_) if self.pdm_scripted(doc) => {
                    crate::pdm_release::base_numbers_needed_said(&[label.as_str()])
                        .unwrap_or_default()
                }
                r => crate::pdm_release::numbers_refusal_said(&r, &label),
            })
            .or_else(|| self.pdm_held_blocker_as(doc, number))
    }

    /// Whether `doc` is an algorithmic part: its script gives its part
    /// number, never a field.
    pub(crate) fn pdm_scripted(&self, doc: DocId) -> bool {
        self.doc(doc).is_some_and(|d| d.state.algo.is_some())
    }

    /// What it uses that is not in the PDM, which the
    /// server refuses: nobody else could open it.
    pub(crate) fn pdm_outside_blocker(&self, doc: DocId) -> Option<cad_words::Text> {
        let outside = match self.pdm_drawing(doc) {
            Some(e) => crate::pdm_refs::drawing_outside(self, e),
            None => crate::pdm_refs::outside(self, self.doc(doc)?),
        };
        let first = outside.first()?;
        let missing: Vec<&str> = outside
            .iter()
            .filter(|o| o.missing)
            .map(|o| o.label.as_str())
            .collect();
        if let Some(m) = missing.first() {
            return Some(words::first_cannot_be_found_on_this(m, missing.len() - 1));
        }
        Some(words::first_is_not_in_imbrex_yet(
            &first.label,
            outside.len() - 1,
        ))
    }

    /// What is open in the document that keeps its save from going.
    pub(crate) fn pdm_edit_blocker(&self, doc: DocId, add: bool) -> Option<cad_words::Text> {
        let then = if add {
            words::ADD_IT_TO_IMBREX
        } else {
            words::COMMIT_IT
        };
        // a drawing's save ends a sketch tool itself and a selection never
        // stops it: only a sketch change under way waits
        if let Some(e) = self.pdm_drawing(doc) {
            return e
                .sketch_unsettled()
                .then(|| words::a_sketch_on_label_is_still(&e.label(), then));
        }
        let d = self.doc(doc)?;
        if let Some(s) = d.session() {
            let exit = self.with_key(words::EXIT_SKETCH.text(), "sketch.exit");
            return Some(words::label_is_open_exit_or_discard(&exit, &s.label, then));
        }
        d.feature_tool
            .as_ref()
            .map(|t| words::title_is_open_ok_or_cancel(then, &t.kind.title()))
    }

    /// What is open in `doc` that an Add or a Commit accepts first, as OK
    /// accepts it (never refused, never discarded): a tool's title, an open
    /// sketch's name, New Sketch waiting for its plane. None in a drawing,
    /// whose save ends its sketch tool.
    pub(crate) fn pdm_open_work(&self, doc: DocId) -> Option<cad_words::Text> {
        use crate::app_state::Mode;
        if as_drawing(doc).is_some() {
            return None;
        }
        let d = self.doc(doc)?;
        // named as its panel names it: Boss-Extrude or Cut-Extrude, the
        // panel's own name in the language at hand
        if let Some(t) = &d.feature_tool {
            return Some(cad_words::Text::verbatim(t.result_name()));
        }
        // the sketch's name
        if let Some(s) = d.session() {
            return Some(cad_words::Text::verbatim(s.label.clone()));
        }
        matches!(d.mode, Mode::Picking { .. }).then(|| words::NEW_SKETCH.into())
    }

    /// Accepts what is open in `doc` as OK does (`finish_what_is_open`),
    /// its tab shown first: a tool still building in a tab not shown is
    /// kept only once it shows. Err: it stays open, and why.
    pub(crate) fn pdm_accept_open(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        use crate::app_state::make_way::Finishing;
        let what = self.pdm_open_work(doc).unwrap_or_default();
        if self.pdm_active_doc() != Some(doc) && !self.pdm_show_doc(doc) {
            return Err(words::what_could_not_be_accepted_its(what));
        }
        // a tool that makes nothing yet is refused, as OK refuses it,
        // never dropped with what it holds
        if let Some(why) = self
            .doc(doc)
            .and_then(|d| d.feature_tool.as_ref())
            .and_then(crate::feature_edit::FeatureTool::not_ready)
        {
            return Err(words::what_makes_nothing_yet_why(what, why));
        }
        match self.finish_what_is_open() {
            Ok(Finishing::Going) => {
                // what the sketch's tool was drawing went first: Exit is
                // asked again once that is in (`close_sketch`)
                if self
                    .doc(doc)
                    .and_then(|d| d.session())
                    .is_some_and(|s| !s.closing)
                {
                    self.wait_then("sketch.exit", Value::Null);
                }
                Ok(())
            }
            // Exit Sketch stops once for what it finds wrong with the profile
            // pressed again, it is accepted as it is
            Ok(Finishing::Stopped) => Err(words::what_has_a_problem_marked_in(what)),
            Err(why) => Err(words::what_could_not_be_accepted_why(what, why)),
        }
    }

    /// A dialog's Add or Commit waiting on what it accepted: where the
    /// tool stayed open (its build refused) and the wait for it was given
    /// up, the dialog says why rather than staying silent; true when it
    /// said so.
    pub(crate) fn pdm_accepting_tick(&mut self) -> bool {
        let Some(doc) = self.pdm.docs.accepting else {
            return false;
        };
        if self.pdm.view.dialog.is_none() {
            self.pdm.docs.accepting = None;
            return false;
        }
        // still waiting to go again
        if self.pending_start.is_some() {
            return false;
        }
        self.pdm.docs.accepting = None;
        match self.pdm_accepted(doc) {
            Some(Err(why)) => {
                self.pdm.view.dialog_error = Some(why);
                true
            }
            _ => false,
        }
    }

    /// A copy's other numbers its original's item holds, cleared as its
    /// own is: each configuration's own part number (the
    /// model's again, now empty), and each body's typed for every
    /// configuration or for the one showing (the part's rule again, which
    /// reads the part number). A body's number typed for another
    /// configuration is left: its table is not read here.
    fn pdm_copy_clear_numbers(&mut self, doc: DocId) {
        use cad_core::properties::{BodyField, BodySource};
        let Some(d) = self.doc(doc).filter(|d| d.state.algo.is_none()) else {
            return;
        };
        let configurations: Vec<_> = d
            .configurations()
            .iter()
            .filter(|c| {
                c.properties
                    .get("part_number")
                    .is_some_and(|n| !n.trim().is_empty())
            })
            .map(|c| c.id)
            .collect();
        let showing = d.configurations().iter().find(|c| c.showing).map(|c| c.id);
        let bodies: Vec<_> = crate::app_state::body_numbers::numbers(d)
            .iter()
            .filter_map(|n| match n.part_number.source {
                BodySource::Body => Some((None, n.body.clone())),
                BodySource::Configuration => showing.map(|id| (Some(id), n.body.clone())),
                BodySource::Part => None,
            })
            .collect();
        for id in configurations {
            self.configuration_property_set_on(doc, id, "part_number".into(), String::new());
        }
        for (id, body) in bodies {
            self.body_text_set_on(doc, id, body, BodyField::PartNumber, String::new());
        }
    }

    /// Whether what was accepted in `doc` is kept: `None` while it is still
    /// out (a build, the sketch closing, the rebuild after), `Some(Err)`
    /// where the tool stayed open, its build refused, saying why.
    pub(crate) fn pdm_accepted(&self, doc: DocId) -> Option<Result<(), cad_words::Text>> {
        let Some(d) = self.doc(doc) else {
            return Some(Ok(()));
        };
        if let Some(t) = &d.feature_tool {
            if t.accept_after_build || t.busy() {
                return None;
            }
            let why = t
                .ok_refused()
                .or(t.error.as_ref())
                .cloned()
                .unwrap_or_else(|| crate::app_state::FINISH_FIRST.into());
            // the panel's own name, in the language at hand
            let what = cad_words::Text::verbatim(t.result_name());
            return Some(Err(words::what_could_not_be_accepted_why(what, why)));
        }
        if d.session().is_some() || d.editor.as_ref().is_some_and(|e| e.busy()) {
            return None;
        }
        if self.held_task().is_some() {
            return None;
        }
        Some(Ok(()))
    }

    /// Something only the PDM keeps in a document's file changed (its
    /// part number): saved with the next save, as the user's own change.
    fn pdm_mark_changed(&mut self, doc: DocId) {
        match as_drawing(doc) {
            Some(id) => {
                if let Some(e) = self.drawings.iter_mut().find(|e| e.id == id) {
                    e.mark_unsaved();
                }
            }
            None => {
                self.files.dirty.insert(doc);
            }
        }
    }

    /// Names a document (its title), outside its
    /// undo history: a change of the user's, saved and committed as one.
    pub(crate) fn pdm_rename(&mut self, doc: DocId, name: String) {
        // a drawing's name is its own
        if let Some(id) = as_drawing(doc) {
            if let Some(e) = self.drawings.iter_mut().find(|e| e.id == id) {
                e.drawing.name = name;
                e.mark_unsaved();
            }
            return;
        }
        let n = name.clone();
        // the row says the new name; nothing holds the app
        self.worker.submit_as(Task::Background, move |k| {
            match crate::app_state::block(async {
                k.doc_rename(doc, &n).await?;
                k.doc_tree(doc).await
            }) {
                Ok(tree) => crate::app_state::KernelReply::Tree { doc, tree },
                Err(e) => crate::app_state::KernelReply::Failed {
                    doc: Some(doc),
                    what: words::RENAME.into(),
                    message: crate::app_state::human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        self.pdm.docs.titles.insert(doc, name);
        self.files.dirty.insert(doc);
    }

    /// The name a document's next save writes into its file: the title
    /// given, else its name.
    pub(crate) fn pdm_title(&self, doc: DocId) -> Option<String> {
        self.pdm
            .docs
            .titles
            .get(&doc)
            .cloned()
            .or_else(|| self.pdm_doc_label(doc))
    }

    /// Saves `doc` if it has unsaved work, then does `then`; else does it
    /// now.
    fn pdm_save_then(&mut self, doc: DocId, then: AfterSave) -> Result<(), cad_words::Text> {
        // a new version going anyway takes what shows now with it; alone,
        // what shows makes none
        let unsaved = self.pdm_unsaved(doc)
            || (self.pdm_has_changes(doc) && self.doc(doc).is_some_and(AppState::part_unsaved));
        let add = matches!(then, AfterSave::Add(_));
        if !unsaved && !(add && self.pdm_doc_path(doc).is_none()) {
            self.pdm_after_save(doc, then);
            return Ok(());
        }
        let target = match as_drawing(doc) {
            Some(id) => crate::files::Target::Drawing(id),
            None => crate::files::Target::Part(doc),
        };
        let path = match self.pdm_doc_path(doc) {
            Some(_) => None,
            // never saved: into the cache's own folder for new items, as
            // it is named, a file of its engine's
            None => {
                let Some(root) = self.pdm_cache_root() else {
                    self.pdm.docs.committing.remove(&doc);
                    return Err(words::NOT_SIGNED_IN.into());
                };
                Some(
                    root.join("new")
                        .join(uuid::Uuid::now_v7().to_string())
                        .join(crate::pdm_link::layout::FILE),
                )
            }
        };
        self.pdm.docs.after_save.insert(doc, then);
        let r = self.save_target(target, path, false, crate::files::Then::Nothing);
        if r.is_err() {
            // refused at once (a sketch open, no path): what waited for it
            // never fires on a later save of another's. Said by the dialog,
            // still open (`pdm_command`), so not by a toast too
            self.pdm.docs.after_save.remove(&doc);
            self.pdm.docs.committing.remove(&doc);
            self.pdm.docs.sending.remove(&doc);
        }
        r
    }

    /// A save finished (`files`): what waited for it goes on.
    pub(crate) fn pdm_saved(&mut self, doc: DocId) {
        if self.pdm.docs.shown_save.remove(&doc)
            && let Some(d) = self.doc(doc)
            && let Some(file) = d.state.path.clone()
        {
            if d.state.assembly.is_some() {
                // an assembly's file holds no bodies: small enough to hash
                // here. Not marked: at worst its next opening offers a commit
                let _ = crate::pdm_link::cache::note_shown_only(&file);
            } else {
                // a part's may be big: hashed off the UI thread, left
                // unnoted if a later save writes it first
                let saved = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
                std::thread::spawn(move || {
                    let _ = crate::pdm_link::cache::note_shown_only_since(&file, saved);
                });
            }
        }
        self.pdm.docs.titles.remove(&doc);
        // a working copy's picture, for the lists here (`pdm_work`)
        self.pdm_draw_work(doc);
        if let Some(then) = self.pdm.docs.after_save.remove(&doc) {
            self.pdm_after_save(doc, then);
        }
        // heads that moved while an assembly with unsaved changes held
        // their part: the reopen it waited for
        for (item, line, version, was) in std::mem::take(&mut self.pdm.docs.moved_waiting) {
            self.pdm_head_moved(item, line, version, was);
        }
    }

    /// A save failed or was cancelled: what waited for it does not happen,
    /// and says so (the save says why it failed; this, that the Add or the
    /// Commit it held up did not go).
    pub(crate) fn pdm_save_failed(&mut self, doc: DocId) {
        if let Some(then) = self.pdm.docs.after_save.remove(&doc) {
            self.pdm_not_sent(
                doc,
                matches!(then, AfterSave::Add(_)),
                words::IT_WAS_NOT_SAVED_AND_WHAT.into(),
                None,
            );
        }
    }

    /// An Add or a Commit that did not go: let go of, so it can be asked again,
    /// and said in an error's toast, in the log too (`toast_failure`), never
    /// only in the status bar for a few seconds. `raw` is what the server or
    /// the system said, behind Details.
    pub(crate) fn pdm_not_sent(
        &mut self,
        doc: DocId,
        add: bool,
        why: cad_words::Text,
        raw: Option<String>,
    ) {
        self.pdm.docs.committing.remove(&doc);
        self.pdm.docs.sending.remove(&doc);
        self.pdm.docs.weighing.remove(&doc);
        self.pdm.docs.weighing_then.remove(&doc);
        // saved into the cache to be added: its own file again, which holds
        // the same, so nothing of the user's is left only in the cache
        if let Some(own) = self.pdm.docs.staged_from.remove(&doc) {
            self.pdm_point_file(doc, own);
        }
        let name = self
            .pdm_doc_label(doc)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| words::IT.text().into());
        let title = if add {
            words::name_was_not_added_to_imbrex(&name)
        } else {
            words::name_was_not_committed(&name)
        };
        self.pdm.last_error = Some(cad_words::app::what_and_why(title.clone(), why.clone()));
        // one of the Add's tree's, its dialog open: said on its row there
        if self.pdm_tree_not_sent(doc, &why) {
            if matches!(&self.status, Some((m, false)) if *m == words::ADDING_TO_IMBREX) {
                self.status = None;
                self.status_until = None;
            }
            return;
        }
        // "Adding to the PDM…" is over: not left under the toast
        if matches!(&self.status, Some((m, false)) if *m == words::ADDING_TO_IMBREX || *m == words::COMMITTING)
        {
            self.status = None;
            self.status_until = None;
        }
        self.toast_failure(title, Some(why.into()), raw);
    }

    /// The stage an Add or a Commit under way has reached, from now.
    fn pdm_stage(&mut self, doc: DocId, stage: Stage) {
        if let Some(s) = self.pdm.docs.sending.get_mut(&doc) {
            s.stage = stage;
            s.since = std::time::Instant::now();
            s.said = false;
        }
    }

    /// Each Add and Commit under way, held to how long its stage takes
    /// (every tick; nothing to do when none is): a weighing that never
    /// answers goes on without the mass, a save that never ends lets it go
    /// and says so, and sending says once that it is slow, so none sits
    /// "being added" with nothing on screen.
    pub(crate) fn pdm_watch_sending(&mut self, now: std::time::Instant) -> bool {
        if self.pdm.docs.sending.is_empty() {
            return false;
        }
        let committing = self.pdm.docs.committing.clone();
        self.pdm.docs.sending.retain(|d, _| committing.contains(d));
        let mut changed = false;
        let due: Vec<(DocId, Sending)> = self
            .pdm
            .docs
            .sending
            .iter()
            .filter(|(_, s)| {
                let waited = now.saturating_duration_since(s.since);
                match s.stage {
                    Stage::Weighing => waited >= WEIGH_WAIT,
                    Stage::Saving => waited >= SAVE_WAIT,
                    Stage::Sending => waited >= SEND_SAY && !s.said,
                }
            })
            .map(|(d, s)| (*d, s.clone()))
            .collect();
        for (doc, s) in due {
            changed = true;
            let waited = now.saturating_duration_since(s.since).as_secs();
            match s.stage {
                Stage::Weighing => {
                    // the engine never answered (busy, or the job lost):
                    // the version goes without its mass, as it does when
                    // the part changed while it was weighed
                    log::error!(
                        "{PDM}: weighing {doc:?} for its manifest took {waited} s; it goes without its mass"
                    );
                    self.pdm.docs.weighing.remove(&doc);
                    if let Some(then) = self.pdm.docs.weighing_then.remove(&doc) {
                        self.pdm_go_on(doc, then, None, None);
                    }
                }
                Stage::Saving => {
                    log::error!(
                        "{PDM}: saving {doc:?} for its Add or Commit took {waited} s; let go"
                    );
                    self.pdm.docs.after_save.remove(&doc);
                    self.pdm_not_sent(
                        doc,
                        s.add,
                        words::its_save_had_not_finished_after(&waited),
                        None,
                    );
                }
                Stage::Sending => {
                    // logged once, never a toast: an upload of minutes is
                    // usual, and the Transfers popover shows how far it is
                    log::warn!("{PDM}: sending {doc:?} has taken {waited} s");
                    if let Some(x) = self.pdm.docs.sending.get_mut(&doc) {
                        x.said = true;
                    }
                }
            }
        }
        changed
    }

    fn pdm_after_save(&mut self, doc: DocId, then: AfterSave) {
        // a file of its own outside the cache, now saved: saved again into
        // the cache's folder for new items, as one never saved is, and added
        // from there. Copied as it is, the files it links (an
        // assembly's parts, a drawing's models, an Import's file), kept
        // relative to its own folder, would point nowhere from its version's
        // folder, and its name, its file's, would read "item" there
        if matches!(then, AfterSave::Add(_))
            && let Some(own) = self.pdm_doc_path(doc).filter(|p| !self.pdm_in_cache(p))
        {
            let Some(root) = self.pdm_cache_root() else {
                return self.pdm_not_sent(doc, true, words::NOT_SIGNED_IN.into(), None);
            };
            let to = root
                .join("new")
                .join(uuid::Uuid::now_v7().to_string())
                .join(crate::pdm_link::layout::FILE);
            let target = match as_drawing(doc) {
                Some(id) => crate::files::Target::Drawing(id),
                None => crate::files::Target::Part(doc),
            };
            self.pdm.docs.staged_from.insert(doc, own);
            self.pdm.docs.after_save.insert(doc, then);
            if let Err(why) = self.save_target(target, Some(to), false, crate::files::Then::Nothing)
            {
                self.pdm.docs.after_save.remove(&doc);
                self.pdm.docs.staged_from.remove(&doc);
                self.pdm_not_sent(doc, true, why, None);
            }
            return;
        }
        // a part is weighed first, for its manifest's mass, and its features
        // read to keep beside the version
        // for Compare: the part is open now, and read
        // later it would have to be opened; an assembly is measured only for
        // the virtual parts in it, its default configuration
        // meshed where another shows, and one with neither to
        // do, or a drawing, goes on at once
        self.pdm.docs.virtual_weighed.remove(&doc);
        let default = self.doc(doc).and_then(OpenDocument::picture_configuration);
        let mesh = self.view_mesh();
        let assembly = self.doc(doc).and_then(|d| d.state.assembly.as_ref());
        let virtual_parts = assembly.is_some_and(|a| a.components.iter().any(|c| c.part.inside));
        if assembly.is_some() && (virtual_parts || default.is_some()) {
            self.pdm.docs.weighing.insert(doc, self.pdm_undo(doc));
            self.pdm.docs.weighing_then.insert(doc, then.clone());
            self.pdm_stage(doc, Stage::Weighing);
            let params = self.mass_params(doc);
            self.worker.submit_as(Task::Background, move |k| {
                let result = virtual_parts.then(|| {
                    crate::app_state::block(k.part_mass_properties(params))
                        .map_err(|e| crate::app_state::human_text(&e))
                });
                let pictured = crate::app_state::block(AsDefault::of(k, doc, default, mesh));
                crate::app_state::KernelReply::PdmWeighed {
                    doc,
                    result,
                    facts: None,
                    pictured,
                    checked: None,
                    body_numbers: None,
                    then,
                }
            });
            return;
        }
        let part =
            as_drawing(doc).is_none() && self.doc(doc).is_some_and(|d| d.state.assembly.is_none());
        if !part {
            return self.pdm_go_on(doc, then, None, None);
        }
        let saved = self.pdm_undo(doc);
        self.pdm.docs.weighing.insert(doc, saved);
        self.pdm.docs.weighing_then.insert(doc, then.clone());
        self.pdm.docs.algo_checked.remove(&doc);
        self.pdm_stage(doc, Stage::Weighing);
        self.pdm_offers_ask(doc);
        let algo = self.doc(doc).is_some_and(|d| d.state.algo.is_some());
        // its thumbnail is its default configuration's, meshed here where
        // another shows
        // each body's part number in each configuration:
        // read from the engine's table where it has bodies given numbers
        self.pdm.docs.body_numbers_checked.remove(&doc);
        let bodies = self
            .doc(doc)
            .filter(|d| crate::app_state::body_numbers::rule(d).is_some())
            .map(|d| {
                // a configuration made to show something gives none; one left of the rest is the part's
                let real: Vec<_> = d
                    .configurations()
                    .iter()
                    .filter(|c| !c.display_only)
                    .collect();
                let names: HashMap<_, _> = if d.configurations().len() > 1 {
                    real.iter()
                        .map(|c| (c.id, (real.len() > 1).then(|| c.name.clone())))
                        .collect()
                } else {
                    HashMap::new()
                };
                names
            });
        let params = self.mass_params(doc);
        self.worker.submit_as(Task::Background, move |k| {
            let result = crate::app_state::block(k.part_mass_properties(params))
                .map_err(|e| crate::app_state::human_text(&e));
            let pictured = crate::app_state::block(AsDefault::of(k, doc, default, mesh));
            // not read, the version goes without them (Compare reads its
            // file instead)
            let facts = crate::app_state::block(crate::pdm_compare::read_facts(k, doc))
                .map_err(|e| log::warn!("features not read for the commit: {e}"))
                .ok()
                .flatten()
                .map(Box::new);
            // an algorithmic part's script built at its defaults and its part
            // number checked: what a release reads
            let checked = algo
                .then(|| {
                    use cad_protocol::methods::algo as pa;
                    crate::app_state::block(k.call_typed::<pa::CheckResult>(
                        pa::CHECK,
                        cad_protocol::methods::doc::DocParams { doc },
                    ))
                    .map_err(|e| log::warn!("the script was not checked for the commit: {e}"))
                    .ok()
                })
                .flatten()
                .map(|c| algo_manifest(&c));
            let body_numbers = bodies.and_then(|names| {
                let table = crate::app_state::block(k.configuration_table(
                    cad_protocol::methods::configuration::TableParams {
                        doc,
                        configurations: vec![],
                    },
                ))
                .map_err(|e| log::warn!("the bodies' numbers were not read for the commit: {e}"))
                .ok()?;
                // none (one configuration: a table of no columns): the
                // configuration showing's are what it has
                Some(crate::app_state::body_numbers::table_uses(&table, &names))
                    .filter(|uses| !uses.is_empty())
            });
            crate::app_state::KernelReply::PdmWeighed {
                doc,
                result: Some(result),
                facts,
                pictured,
                checked,
                body_numbers,
                then,
            }
        });
    }

    /// The part weighed: its mass in kilograms when its solids have
    /// materials (none weighs nothing, and says no mass), then the commit.
    /// `result` none: an assembly with nothing in it to weigh.
    pub(crate) fn pdm_weighed(
        &mut self,
        doc: DocId,
        result: Option<Result<cad_protocol::evaluate::MassPropertiesResult, cad_words::Text>>,
        facts: Option<Box<Facts>>,
        then: AfterSave,
    ) {
        // changed since its save: what the engine weighed and read is not
        // the file being committed, so the version goes without them
        // (Compare reads its file instead)
        // gone on without it already (`pdm_watch_sending`: it took too
        // long), or let go: this answer is late, and goes nowhere
        if self.pdm.docs.weighing_then.remove(&doc).is_none() {
            log::warn!("{PDM}: a weighing answered after its Add or Commit went on without it");
            // its thumbnail too: the version went without it
            self.pdm.docs.pictured.remove(&doc);
            return;
        }
        let saved = self.pdm.docs.weighing.remove(&doc);
        if saved.is_some_and(|u| u != self.pdm_undo(doc)) {
            self.pdm.docs.body_numbers_checked.remove(&doc);
            return self.pdm_go_on(doc, then, None, None);
        }
        if self.doc(doc).is_some_and(|d| d.state.assembly.is_some()) {
            // its own mass is in no manifest: a bill weighs what is in it
            match result {
                Some(Ok(r)) => {
                    self.pdm.docs.virtual_weighed.insert(doc, r);
                }
                Some(Err(e)) => {
                    log::warn!("{PDM}: its virtual parts were not weighed: {}", e.english())
                }
                None => {}
            }
            return self.pdm_go_on(doc, then, None, facts);
        }
        let kg = result
            .and_then(Result::ok)
            .zip(self.doc(doc))
            .map(|(r, d)| crate::evaluate::part_mass(d, &r, &d.library).mass)
            .filter(|kg| *kg > 0.0);
        self.pdm_go_on(doc, then, kg, facts);
    }

    fn pdm_go_on(
        &mut self,
        doc: DocId,
        then: AfterSave,
        mass_kg: Option<f64>,
        facts: Option<Box<Facts>>,
    ) {
        // its tab closed while it was weighed: nothing goes, nothing of an
        // empty manifest
        if self.doc(doc).is_none() && self.pdm_drawing(doc).is_none() {
            self.pdm.docs.committing.remove(&doc);
            self.pdm.docs.sending.remove(&doc);
            self.pdm.docs.pictured.remove(&doc);
            // one of the Add's tree's: its row says so
            self.pdm_tree_not_sent(doc, &words::IT_WAS_CLOSED_BEFORE_IT_WENT.into());
            return;
        }
        self.pdm_stage(doc, Stage::Sending);
        match then {
            AfterSave::Commit { message, keep_lock } => {
                self.pdm_commit_now(doc, message, keep_lock, mass_kg, facts)
            }
            AfterSave::Add(add) => self.pdm_add_now(doc, add, mass_kg, facts),
        }
    }

    /// The manifest of a document as it is: its title, part number,
    /// description and what it references (its mass is weighed apart,
    /// before the commit: `pdm_weighed`).
    pub(crate) fn pdm_manifest(&self, doc: DocId) -> Manifest {
        let mut m = Manifest::default();
        if let Some(d) = self.doc(doc) {
            let title = self.pdm_script_title(doc);
            m.title = title.unwrap_or_else(|| d.state.label.clone());
            m.references = self.pdm_references(d);
            // what it keeps in its own file, no item of the server's: lines of its bill of materials
            let weighed = self.pdm.docs.virtual_weighed.get(&doc);
            m.virtual_parts =
                crate::pdm_refs::virtual_parts(self, d, weighed.or(d.evaluate.mass.as_ref()));
            // what it uses that is not in the PDM: the
            // server refuses the version
            m.outside = crate::pdm_refs::outside(self, d);
            // what its bodies are made of, for a bill of materials' Material: each name once, in the bodies' order
            // by name: Imbrex has no library
            let mut made_of: Vec<String> = Vec::new();
            for b in d.bodies() {
                if let Some(m) = b.material.as_deref() {
                    let name = d.look_name(cad_core::materials::LookKind::Material, m);
                    if !made_of.contains(&name) {
                        made_of.push(name);
                    }
                }
            }
            if !made_of.is_empty() {
                m.properties.insert("material".into(), made_of.join(", "));
            }
            // its configurations, each with its own part number and
            // description
            m.configurations = manifest_configurations(d);
            m.weighed = d.configuration_showing().map(|c| c.id.0);
            // what is required and not set: a release of
            // this version is refused, here and by the server
            let names: std::collections::BTreeMap<_, _> = d
                .configurations()
                .iter()
                .map(|c| (c.id, c.name.clone()))
                .collect();
            // part numbers given to bodies of different shapes: worked out here, read by the server
            m.clashes = crate::app_state::body_numbers::manifest_clashes(d);
            m.body_numbers = self.pdm_body_numbers(d);
            m.unset = d
                .missing()
                .iter()
                .map(|x| pdm_protocol::UnsetProperty {
                    key: x.key.clone(),
                    name: x.name.clone(),
                    configurations: x
                        .configurations
                        .iter()
                        .filter_map(|id| names.get(id).cloned())
                        .collect(),
                    of: names.len() as u32,
                })
                .collect();
            // the model's properties, each by its key:
            // search finds the item by any, its page and a diff list them; an
            // algorithmic part's description is its script's, below
            let scripted = d.state.algo.is_some();
            for p in d.properties() {
                if scripted && p.property.key == "description" {
                    continue;
                }
                let v = crate::app_state::model_properties::model_value(p);
                let v = v.trim();
                if !v.is_empty() && p.property.key != "part_number" {
                    m.properties.insert(p.property.key.clone(), v.to_owned());
                }
            }
        }
        // an algorithmic part: its script as checked
        // with its weighing, else as the tab last ran it
        if let Some(algo) = self.doc(doc).and_then(|d| d.state.algo.as_ref()) {
            m.algo = Some(
                self.pdm
                    .docs
                    .algo_checked
                    .get(&doc)
                    .cloned()
                    .unwrap_or_else(|| pdm_protocol::AlgoManifest {
                        script: String::new(),
                        api: 0,
                        arguments: algo
                            .declared
                            .iter()
                            .map(|a| serde_json::to_value(a).unwrap_or_default())
                            .collect(),
                        refused: match &algo.run {
                            cad_core::algo::Run::Failed { line, message, .. } => {
                                // Imbrex keeps it in English
                                Some(refused_words(*line, &message.english()))
                            }
                            _ => None,
                        },
                    }),
            );
        }
        if let Some(e) = self.pdm_drawing(doc) {
            m.title = e.drawing.name.clone();
            m.references = crate::pdm_refs::drawing_references(self, e);
            m.outside = crate::pdm_refs::drawing_outside(self, e);
            let next = e.drawing.revisions.next_text();
            m.next_revision = (!next.is_empty()).then(|| next.to_owned());
        }
        if let Some(p) = self.pdm_props(doc) {
            if !p.part_number.trim().is_empty() {
                m.part_number = Some(p.part_number.trim().to_owned());
            }
            if !p.description.trim().is_empty() {
                m.properties
                    .insert("description".into(), p.description.trim().to_owned());
            }
        }
        m
    }

    /// The items a version just committed uses, whose details are shown
    /// here, read again: their where-used lists it now.
    fn pdm_reload_used(&mut self, used: &[ItemId]) {
        for item in used {
            if self.pdm.details.contains_key(item) {
                self.pdm_load_item(*item);
            }
        }
    }

    /// The organisation's sketch entity templates the document's sketches
    /// keep copies of, each at its version with how many copies: a part's from its sketches as the engine read them
    /// for the commit (`facts`), a drawing's from its views' and sheets'.
    pub(crate) fn pdm_template_uses(
        &self,
        doc: DocId,
        facts: Option<&Facts>,
    ) -> Vec<pdm_protocol::EntityTemplateUse> {
        let mut states: Vec<&cad_protocol::sketch::SketchState> = vec![];
        if let Some(f) = facts {
            states.extend(f.sketches.iter().map(|(_, s, _)| s));
        }
        if let Some(e) = self.pdm_drawing(doc) {
            let d = &e.drawing;
            states.extend(
                d.views
                    .iter()
                    .filter_map(|v| v.sketch.as_ref())
                    .map(|s| &s.state),
            );
            states.extend(
                d.sheets
                    .iter()
                    .filter_map(|s| s.sketch.as_ref())
                    .map(|s| &s.state),
            );
        }
        crate::app_entity_library::template_uses(states)
    }

    fn pdm_commit_now(
        &mut self,
        doc: DocId,
        message: String,
        keep_lock: bool,
        mass_kg: Option<f64>,
        facts: Option<Box<Facts>>,
    ) {
        // what it would go onto went while it saved (unlocked elsewhere,
        // the link let go): said, never a commit that just stops
        let Some(l) = self.pdm_link(doc).cloned() else {
            return self.pdm_not_sent(doc, false, words::IT_IS_NOT_IN_IMBREX_NOW.into(), None);
        };
        let Some(branch) = self.pdm_branch_of(&l) else {
            return self.pdm_not_sent(doc, false, words::ITS_BRANCH_IS_NOT_LOCKED_ON.into(), None);
        };
        let mut work = Work {
            manifest: Manifest {
                mass_kg,
                entity_templates: self.pdm_template_uses(doc, facts.as_deref()),
                ..self.pdm_manifest(doc)
            },
            message,
            keep_lock,
            merged: self.merge_waiting(doc).map(|(v, _)| v),
            ..Default::default()
        };
        match self.pdm_offers(doc) {
            Ok(o) => work.manifest.offers = o,
            Err(why) => return self.pdm_not_sent(doc, false, why, None),
        }
        let (copies, wait) = self.pdm_commit_copies(doc);
        let thumb = self.pdm_commit_thumbnail(doc);
        let item = l.item;
        let undo = self.pdm_undo_base(doc);
        let inside = self.files.virtuals.marked(doc);
        self.say_status(words::COMMITTING, false);
        if self.pdm.worker.is_none() {
            return self.pdm_not_sent(doc, false, crate::pdm_state::TURN_ON.into(), None);
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client_kept(
            move |c| {
                async move {
                    let kept = Kept::make(thumb, facts).await;
                    kept.fill(&mut work);
                    // which version has each item it has a copy of; what must
                    // be committed first is said before anything is sent
                    let mut used = vec![];
                    let r = match crate::pdm_interfaces::committed(&c, copies, wait).await {
                        Ok(Ok(uses)) => {
                            work.manifest.interface_uses = uses;
                            used = used_items(&work.manifest);
                            c.commit(item, branch, work).await
                        }
                        Ok(Err(why)) => {
                            kept.remove();
                            return Box::new(move |s: &mut AppState| {
                                s.pdm_check_interfaces(doc);
                                s.pdm_not_sent(doc, false, why, None)
                            }) as Apply;
                        }
                        Err(e) => Err(e),
                    };
                    kept.remove();
                    Box::new(move |s: &mut AppState| {
                        s.pdm.docs.committing.remove(&doc);
                        match r {
                            Ok(v) => {
                                s.pdm.docs.undo_base.insert(doc, undo);
                                s.virtual_committed(doc, inside);
                                // the file is the version now
                                s.pdm.docs.saved_work.remove(&doc);
                                s.pdm_relink(doc);
                                s.pdm_load_item(item);
                                s.pdm_reload_used(&used);
                                s.pdm_check_store();
                                let done = words::committed_v_number(&v.number);
                                s.pdm.docs.committed.insert(doc, done.clone());
                                // its row in a Commit's tree
                                s.pdm_tree_committed(doc, Some(v.number));
                                s.say_status(
                                    if keep_lock {
                                        done
                                    } else {
                                        words::committed_v_number_the_branch_is_unlocked(&v.number)
                                    },
                                    false,
                                );
                            }
                            Err(ClientError::NothingToCommit(_)) => {
                                s.pdm_tree_committed(doc, None);
                                s.say_status(words::NOTHING_TO_COMMIT_THE_FILE_IS, false)
                            }
                            // committed from another of the user's
                            // computers meanwhile
                            Err(ClientError::MovedOn(branch)) => {
                                s.status = None;
                                s.status_until = None;
                                s.pdm_load_item(item);
                                // a Commit's tree says it on the row; the
                                // item committed alone offers to carry on
                                if s.pdm_tree_not_sent(
                                    doc,
                                    &words::IT_WAS_COMMITTED_FROM_ANOTHER_COMPUTER.into(),
                                ) {
                                    return;
                                }
                                s.pdm.view.dialog =
                                    Some(crate::pdm_dialogs::Dialog::MovedOn { doc, item, branch });
                            }
                            Err(e) => s.pdm_send_failed(doc, false, e),
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                let why = words::away_your_work_is_saved_commit(s.pdm.away());
                s.pdm_not_sent(doc, false, why, None);
            },
        );
    }

    fn pdm_add_now(
        &mut self,
        doc: DocId,
        add: AddItem,
        mass_kg: Option<f64>,
        facts: Option<Box<Facts>>,
    ) {
        let Some(file) = self.pdm_doc_path(doc) else {
            return self.pdm_not_sent(doc, true, words::IT_WAS_NOT_SAVED_TO_A.into(), None);
        };
        let kind = self.pdm_doc_kind(doc);
        let mut manifest = self.pdm_manifest(doc);
        if !add.title.is_empty() {
            manifest.title = add.title.clone();
        }
        // an algorithmic part's is its script's base number, never typed
        if !self.pdm_scripted(doc) {
            manifest.part_number = add.part_number.clone();
        }
        manifest.mass_kg = mass_kg;
        match self.pdm_offers(doc) {
            Ok(o) => manifest.offers = o,
            Err(why) => return self.pdm_not_sent(doc, true, why, None),
        }
        let (copies, wait) = self.pdm_commit_copies(doc);
        manifest.entity_templates = self.pdm_template_uses(doc, facts.as_deref());
        let branch_name = {
            let user = self
                .pdm
                .me
                .as_ref()
                .map(|m| m.user.name.clone())
                .unwrap_or_default();
            let today = if self.fixed_clock {
                "2026-10-11".to_owned()
            } else {
                crate::drawing_state::system_now("").date
            };
            branch_name(&user, &today, &[])
        };
        let (bookmark, project) = (add.bookmark.clone(), add.project);
        let mut new = NewWork {
            project: add.project,
            kind,
            file,
            branch_name,
            work: Work {
                manifest,
                message: add.message,
                keep_lock: add.keep_lock,
                ..Default::default()
            },
            copied_from: self.pdm.docs.copies.get(&doc).copied(),
            // read from its file as it goes, off this thread
            uid: None,
            item: add.id,
        };
        let thumb = self.pdm_commit_thumbnail(doc);
        let undo = self.pdm_undo_base(doc);
        let inside = self.files.virtuals.marked(doc);
        self.say_status(words::ADDING_TO_IMBREX, false);
        if self.pdm.worker.is_none() {
            return self.pdm_not_sent(doc, true, crate::pdm_state::TURN_ON.into(), None);
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client_kept(
            move |c| {
                async move {
                    let kept = Kept::make(thumb, facts).await;
                    kept.fill(&mut new.work);
                    // the document its file is: one item per document
                    new.uid = document_uid(&new.file);
                    let mut used = vec![];
                    let r = match crate::pdm_interfaces::committed(&c, copies, wait).await {
                        Ok(Ok(uses)) => {
                            new.work.manifest.interface_uses = uses;
                            used = used_items(&new.work.manifest);
                            c.add_item(new).await
                        }
                        Ok(Err(why)) => {
                            kept.remove();
                            return Box::new(move |s: &mut AppState| {
                                s.pdm_check_interfaces(doc);
                                s.pdm_not_sent(doc, true, why, None)
                            }) as Apply;
                        }
                        Err(e) => Err(e),
                    };
                    kept.remove();
                    Box::new(move |s: &mut AppState| {
                        s.pdm.docs.committing.remove(&doc);
                        match r {
                            Ok((item, path)) => {
                                // the files it was: the one it went from, and
                                // its own outside the cache
                                let own = s.pdm.docs.staged_from.remove(&doc);
                                let was: Vec<PathBuf> =
                                    s.pdm_doc_path(doc).into_iter().chain(own.clone()).collect();
                                // the document is the item's working copy now
                                s.pdm_point_file(doc, path.clone());
                                s.pdm_follow_added(doc, &was, &path);
                                // the Add's tree: its row, and what goes next
                                s.pdm_tree_added(doc, &was, &path);
                                // its own file leaves its folder, so it is
                                // never edited in place of the item
                                if let Some(own) = own {
                                    s.pdm_went_from(own);
                                }
                                s.pdm.docs.undo_base.insert(doc, undo);
                                s.virtual_committed(doc, inside);
                                // the file is the version now
                                s.pdm.docs.saved_work.remove(&doc);
                                s.pdm_relink(doc);
                                let id = item.summary.id;
                                s.pdm_summary_changed(item.summary);
                                s.pdm_remember_recent(id);
                                s.pdm_load_item(id);
                                s.pdm_reload_used(&used);
                                s.pdm
                                    .docs
                                    .committed
                                    .insert(doc, words::ADDED_TO_IMBREX_AS_V1.into());
                                s.say_status(words::ADDED_TO_IMBREX_V1, false);
                                if let Some(path) = bookmark {
                                    s.pdm_file_in(id, project, path);
                                }
                            }
                            Err(e) => s.pdm_send_failed(doc, true, e),
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                let why = words::away_your_work_is_saved_add_2(s.pdm.away());
                s.pdm_not_sent(doc, true, why, None);
            },
        );
    }

    /// What the thumbnail committed with a version draws: the document as
    /// its default configuration and default display state show it, in its
    /// bodies' materials and finishes, the thumbnails' grey where a body has
    /// none, whatever the theme (`cad_theme::builtin::thumbnail`),
    /// drawn off the UI thread (`thumbnail_file`). `as_default`: a part's
    /// default configuration as the engine meshed it, where another shows; without it the part is drawn as it shows.
    pub(crate) fn pdm_thumbnail_as(
        &self,
        doc: DocId,
        as_default: Option<&AsDefault>,
    ) -> Option<Thumb> {
        // a drawing: its first sheet
        if let Some(e) = self.pdm_drawing(doc) {
            return e.layout().sheets.first().cloned().map(Thumb::Sheet);
        }
        let d = self.doc(doc)?;
        // as its default display state shows it
        let scene = match as_default {
            Some(m) => d.picture_as(m),
            None => d.default_picture(),
        };
        (!scene.objects.is_empty()).then(|| Thumb::Model(Box::new(scene)))
    }

    /// A commit's thumbnail: the default configuration meshed with its
    /// weighing, where another shows, else the part as it shows.
    fn pdm_commit_thumbnail(&mut self, doc: DocId) -> Option<Thumb> {
        let pictured = self.pdm.docs.pictured.remove(&doc);
        self.pdm_thumbnail_as(doc, pictured.as_deref())
    }

    /// What a document references in the PDM: its components' (an
    /// assembly) items and versions, as their files' folders say.
    fn pdm_references(&self, d: &OpenDocument) -> Vec<pdm_protocol::Reference> {
        crate::pdm_refs::references(self, d)
    }

    /// An item a document uses at two versions or lines (its title): one
    /// a version may not reference.
    pub(crate) fn pdm_item_twice(&self, doc: DocId) -> Option<String> {
        let refs = match self.pdm_drawing(doc) {
            Some(e) => crate::pdm_refs::drawing_references(self, e),
            None => self.doc(doc).map(|d| self.pdm_references(d))?,
        };
        let mut seen = BTreeSet::new();
        let item = refs
            .iter()
            .find(|r| !seen.insert((r.item, r.kind as u8)))?
            .item;
        Some(
            self.pdm
                .summary(item)
                .map(|s| s.title.clone())
                .unwrap_or_else(|| words::A_PART.text().into()),
        )
    }

    // ------------------------------------------------------------ heard

    /// A branch whose working copy is here moved on to `version` from
    /// another of the user's computers (a lock is the person's). With nothing here to lose (no work in it, no
    /// tab on it with changes not saved) the new version is fetched, then
    /// the working copy brought to it and its tabs reopened; else it stays
    /// as it was, its version honest, so a commit of it is refused and
    /// offers to carry on (the work kept aside then), and the user is told,
    /// once a version.
    fn pdm_moved_on(&mut self, item: ItemId, branch: BranchId, version: VersionId, work: bool) {
        self.pdm_load_item(item);
        if work || self.pdm_branch_unsaved(item, branch) {
            return self.pdm_moved_on_told(item, branch, version);
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        // fetched with its tabs still editable: a change made meanwhile
        // leaves the working copy as it was (`pdm_catch_up`)
        w.with_client_kept(
            move |c| {
                async move {
                    let r = c.fetch_head(item, branch).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(_) => s.pdm_catch_up(item, branch, version),
                        Err(e) => log::warn!(
                            "{PDM}: the latest of branch {branch} could not be fetched: {e}"
                        ),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    /// The working copy brought to the version fetched, its tabs taking no
    /// change and no save meanwhile (`catching_up`), and reopened after: those
    /// open now, so one opened while it was fetched is reopened too, and one
    /// closed is not opened again. A tab that took changes while it was
    /// fetched leaves it as it was, said as work is.
    fn pdm_catch_up(&mut self, item: ItemId, branch: BranchId, version: VersionId) {
        if self.pdm_branch_unsaved(item, branch) {
            return self.pdm_moved_on_told(item, branch, version);
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.docs.catching_up.insert(branch);
        w.with_client_kept(
            move |c| {
                async move {
                    let r = c.catch_up(item, branch).await;
                    Box::new(move |s: &mut AppState| {
                        s.pdm.docs.catching_up.remove(&branch);
                        match r {
                            Ok(Some(path)) => {
                                s.pdm.work.changed(branch);
                                for doc in s.pdm_tabs_on(item, branch) {
                                    s.pdm_now_editing(doc, path.clone());
                                }
                            }
                            Ok(None) => {}
                            Err(e) => log::warn!(
                                "{PDM}: the working copy of branch {branch} could not be brought up to date: {e}"
                            ),
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                s.pdm.docs.catching_up.remove(&branch);
            },
        );
    }

    /// The tabs on `branch`'s working copy here.
    fn pdm_tabs_on(&self, item: ItemId, branch: BranchId) -> Vec<DocId> {
        self.pdm
            .docs
            .links
            .iter()
            .filter(|(_, l)| l.item == item && l.line == Line::Branch(branch) && l.editing)
            .map(|(d, _)| *d)
            .collect()
    }

    /// Whether a tab on `branch`'s working copy has changes not saved.
    fn pdm_branch_unsaved(&self, item: ItemId, branch: BranchId) -> bool {
        self.pdm_tabs_on(item, branch)
            .into_iter()
            .any(|d| self.pdm_unsaved(d))
    }

    /// Whether `doc`'s working copy is being brought up to date
    /// (`catching_up`).
    pub(crate) fn pdm_catching_up(&self, doc: DocId) -> bool {
        match self.pdm_link(doc) {
            Some(l) if l.editing => match l.line {
                Line::Branch(b) => self.pdm.docs.catching_up.contains(&b),
                _ => false,
            },
            _ => false,
        }
    }

    /// The user told that a working copy here is behind `version`, once a
    /// version: its number is not known yet (the item is read again), so
    /// the words name none.
    fn pdm_moved_on_told(&mut self, item: ItemId, branch: BranchId, version: VersionId) {
        if !self.pdm.docs.told_moved_on.insert((branch, version)) {
            return;
        }
        let title = self
            .pdm
            .summary(item)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| words::A_BRANCH.text().into());
        self.toast(
            false,
            words::title_moved_on_from_another_of(&title),
            Some(words::A_NEWER_VERSION_WAS_COMMITTED_THERE.into()),
            None,
        );
    }

    /// What the client tells of the cache: a head moved on, work kept, a
    /// bad file named or put back.
    pub(crate) fn pdm_docs_notice(&mut self, n: Notice) {
        match n {
            Notice::HeadMoved {
                item,
                line,
                version,
                was,
                ..
            } => self.pdm_head_moved(item, line, version, was),
            Notice::WorkKept { path, why, .. } => {
                let what = match why {
                    crate::pdm_link::Kept::Unlocked => {
                        words::THE_BRANCH_WAS_UNLOCKED_FROM_ANOTHER_2.text()
                    }
                    crate::pdm_link::Kept::Deleted => {
                        words::THE_BRANCH_WAS_DELETED_FROM_ANOTHER.text()
                    }
                    crate::pdm_link::Kept::MovedOn => {
                        words::THE_BRANCH_MOVED_ON_FROM_ANOTHER.text()
                    }
                };
                self.toast(
                    false,
                    words::YOUR_WORK_WAS_KEPT_ASIDE,
                    Some(words::what_it_is_kept_here_open(&what).into()),
                    Some(path),
                );
            }
            Notice::MovedOn {
                item,
                branch,
                version,
                work,
            } => self.pdm_moved_on(item, branch, version, work),
            Notice::BadFile { item, version, .. } => {
                let title = self
                    .pdm
                    .summary(item)
                    .map(|s| s.title.clone())
                    .unwrap_or_else(|| words::A_VERSION.text().into());
                let n = self
                    .pdm
                    .details
                    .get(&item)
                    .and_then(|d| d.version(version))
                    .map(|v| format!(" v{}", v.number))
                    .unwrap_or_default();
                self.toast(
                    false,
                    words::title_n_in_the_store_was(&n, &title),
                    Some(words::ITS_FILE_DIFFERS_FROM_THE_SERVERS.into()),
                    None,
                );
            }
            Notice::PutBack(p) => {
                let title = self
                    .pdm
                    .summary(p.item)
                    .map(|s| s.title.clone())
                    .unwrap_or_else(|| words::A_VERSION.text().into());
                let n = self
                    .pdm
                    .details
                    .get(&p.item)
                    .and_then(|d| d.version(p.version))
                    .map(|v| format!(" v{}", v.number))
                    .unwrap_or_default();
                self.pdm_toast_warning(
                    words::title_n_in_the_store_was(&n, &title),
                    words::ITS_FILE_DIFFERED_FROM_THE_SERVERS.into(),
                    p.kept.clone(),
                );
            }
            _ => {}
        }
    }

    /// An event about locks or asks that concerns the documents open.
    pub(crate) fn pdm_docs_event(&mut self, h: &Happened) {
        let by = h.by.as_ref().map(|u| u.name.clone()).unwrap_or_default();
        let title = |s: &AppState, item: ItemId| {
            s.pdm
                .summary(item)
                .map(|x| x.title.clone())
                .unwrap_or_else(|| words::AN_ITEM.text().into())
        };
        match &h.event {
            Event::UnlockAsked {
                item,
                branch,
                message,
            } => {
                let t = title(self, *item);
                let mut detail = words::by_would_like_to_work_on(&by, &t);
                if !message.is_empty() {
                    detail = words::said_and_message(message, detail);
                }
                self.pdm_toast_actions(
                    words::by_asks_you_to_unlock_t(&by, &t),
                    detail,
                    vec![
                        (
                            words::COMMIT,
                            "pdm.commit",
                            json!({ "branch": branch, "item": item }),
                        ),
                        (
                            words::UNLOCK,
                            "pdm.unlock",
                            json!({ "branch": branch, "item": item }),
                        ),
                    ],
                );
            }
            Event::CommitAsked {
                item,
                branch,
                message,
            } => {
                let t = title(self, *item);
                let mut detail = words::by_would_like_your_latest_work(&by, &t);
                if !message.is_empty() {
                    detail = words::said_and_message(message, detail);
                }
                self.pdm_toast_actions(
                    words::by_asks_you_to_commit_t(&by, &t),
                    detail,
                    vec![(
                        words::COMMIT,
                        "pdm.commit",
                        json!({ "branch": branch, "item": item }),
                    )],
                );
            }
            Event::WaitOver { item, branch } => {
                self.pdm.docs.waiting.remove(branch);
                let t = title(self, *item);
                let doc = self
                    .pdm
                    .docs
                    .links
                    .iter()
                    .find(|(_, l)| l.line == Line::Branch(*branch))
                    .map(|(d, _)| *d);
                let actions = match doc {
                    Some(d) => vec![(words::LOCK, "pdm.lock", json!({ "doc": d.0 }))],
                    None => vec![(
                        words::OPEN,
                        "pdm.open_version",
                        json!({ "item": item, "line": { "branch": branch } }),
                    )],
                };
                self.pdm_toast_actions(
                    words::t_is_unlocked(&t),
                    words::LOCK_IT_NOW_TO_CARRY_ON.into(),
                    actions,
                );
            }
            // deleted from another computer: a head of it shown here
            // (read-only: its lock was not here) goes with it
            Event::BranchDeleted { item, branch, name } => {
                let docs: Vec<DocId> = self
                    .pdm_docs_on_branch(*item, *branch)
                    .into_iter()
                    .filter(|d| !self.pdm_link(*d).is_some_and(|l| l.editing))
                    .collect();
                for d in &docs {
                    self.run("file.close", json!({ "doc": d.0, "force": true }));
                }
                if !docs.is_empty() {
                    self.say_status(words::name_was_deleted_its_document_closed(&name), false);
                }
            }
            Event::LockReleased { item, branch }
            | Event::LockTaken {
                item,
                lock: Lock { branch, .. },
            } => {
                // a document on that branch reads its lock anew (its
                // details reload with the event)
                let _ = (item, branch);
            }
            _ => {}
        }
    }

    /// Copy as New Item (`{"item", "version"?}`): the version's file copied
    /// to Documents and opened as a part of its own, then added as a new
    /// item that says what it was copied from (its Add dialog opens).
    fn pdm_copy_as_new(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let item = self
            .pdm_item_arg(args)
            .ok_or(cad_words::Text::from(words::WHICH_ITEM))?;
        let version = args
            .get("version")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(VersionId)
            .or_else(|| self.pdm.summary(item).map(|s| s.latest))
            .ok_or(cad_words::Text::from(words::WHICH_VERSION))?;
        let title = self
            .pdm
            .summary(item)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| words::PART.text().into());
        // named with its kind's extension, as a file the user keeps is
        let ext =
            crate::files::extension_of(self.pdm.summary(item).map_or("part", |s| s.kind.as_str()));
        // the user's Documents; tests and scripts keep to a scratch folder
        let dir = if self.files.native {
            crate::files::documents_dir()
        } else {
            std::env::temp_dir().join("cad-copies")
        };
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client_kept(
            move |c| {
                async move {
                    let r = c.open(item, version).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(src) => {
                            let _ = std::fs::create_dir_all(&dir);
                            let mut dst = dir.join(format!("Copy of {title}.{ext}"));
                            let mut n = 2;
                            while dst.exists() {
                                dst = dir.join(format!("Copy of {title} {n}.{ext}"));
                                n += 1;
                            }
                            // its links written for its new folder: copied as
                            // it is, an assembly lost its parts;
                            // a document of its own, so Imbrex never takes it
                            // for the item it came from
                            let copied = cad_files::copy_to(&src, &dst).and_then(|()| {
                                cad_files::give_uid(&dst, &uuid::Uuid::now_v7().to_string())
                            });
                            match copied {
                                Ok(()) => {
                                    // the cache's copy is read-only; this is the user's
                                    if let Ok(meta) = std::fs::metadata(&dst) {
                                        let mut p = meta.permissions();
                                        #[allow(clippy::permissions_set_readonly_false)]
                                        p.set_readonly(false);
                                        let _ = std::fs::set_permissions(&dst, p);
                                    }
                                    s.pdm
                                        .docs
                                        .copy_opening
                                        .insert(dst.clone(), (version, title));
                                    if let Err(e) = s.open_path(dst) {
                                        s.pdm_say_failed(e);
                                    }
                                }
                                Err(e) => {
                                    s.pdm_say_failed(words::the_copy_could_not_be_written(e.text()))
                                }
                            }
                        }
                        Err(e) => s.pdm_action_failed(words::NO_COPY_MADE, e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    /// The documents' commands; `None` when `id` is not one.
    pub(crate) fn pdm_docs_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if let Some(r) = self.pdm_merge_command(id, args) {
            return Some(r);
        }
        let r = match id {
            "pdm.open_version" | "pdm.open_branch_head" => {
                if id == "pdm.open_branch_head" && args.get("line").is_none() {
                    let mut a = args.clone();
                    if let Some(m) = a.as_object_mut() {
                        m.insert("line".into(), json!("main"));
                    }
                    self.pdm_open(&a)
                } else {
                    self.pdm_open(args)
                }
            }
            "pdm.lock" => self.pdm_lock(args),
            "pdm.unlock" => {
                // from a notice: the document on that branch, or the branch
                // itself when none is open; never the one in front
                if let Some(b) = args
                    .get("branch")
                    .and_then(Value::as_str)
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .map(BranchId)
                {
                    return Some(match self.pdm_doc_on(b) {
                        Some(d) => {
                            let mut a = args.clone();
                            if let Some(m) = a.as_object_mut() {
                                m.insert("doc".into(), json!(d.0));
                            }
                            self.pdm_unlock(&a)
                        }
                        None => self.pdm_unlock_closed(args, b),
                    });
                }
                self.pdm_unlock(args)
            }
            "pdm.branch" => self.pdm_branch(args),
            "pdm.delete_branch" => self.pdm_delete_branch(args),
            "pdm.ask_unlock" | "pdm.ask_commit" | "pdm.wait_unlock" => self.pdm_ask(id, args),
            "pdm.commit" => {
                if args.get("message").is_some() {
                    self.pdm_commit(args)
                } else {
                    // the document named (a notice's branch, a popover's
                    // document) in front first, a drawing too; never
                    // another's dialog
                    let branch = args
                        .get("branch")
                        .and_then(Value::as_str)
                        .and_then(|s| uuid::Uuid::parse_str(s).ok())
                        .map(BranchId);
                    let named = args
                        .get("doc")
                        .and_then(Value::as_u64)
                        .map(|n| DocId(n as _));
                    let target = match (named, branch) {
                        (Some(d), _) => Some(d),
                        (None, Some(b)) => match self.pdm_doc_on(b) {
                            Some(d) => Some(d),
                            None => {
                                return Some(Err(words::OPEN_IT_TO_COMMIT_IT_IT.into()));
                            }
                        },
                        (None, None) => None,
                    };
                    if let Some(d) = target {
                        self.pdm.view.popover = None;
                        if !self.pdm_show_doc(d) {
                            return Some(Err(words::THAT_DOCUMENT_IS_NOT_OPEN.into()));
                        }
                    }
                    self.pdm_open_commit(false)
                }
            }
            "pdm.commit_all" => {
                if args.get("message").is_some() {
                    self.pdm_commit_again(args, "pdm.commit_all", args.clone())
                } else {
                    self.pdm_open_commit(true)
                }
            }
            "pdm.add" => self.pdm_commit_again(args, "pdm.add", args.clone()),
            "pdm.copy_as_new" => self.pdm_copy_as_new(args),
            "pdm.open_local" => {
                // Open from This Computer: the native dialog, as File › Open
                self.run("file.open", Value::Null);
                Ok(())
            }
            _ => return None,
        };
        Some(r)
    }

    /// The open document on `branch`, if any: its working copy before one
    /// only following it.
    pub(crate) fn pdm_doc_on(&self, branch: BranchId) -> Option<DocId> {
        let on = || {
            self.pdm
                .docs
                .links
                .iter()
                .filter(|(_, l)| l.line == Line::Branch(branch))
        };
        on().find(|(_, l)| l.editing)
            .or_else(|| on().next())
            .map(|(d, _)| *d)
    }
}

/// A part's bodies as its default configuration, meshed by the engine
/// (`configuration.mesh`) while another configuration shows: what its
/// thumbnail and its working copy's picture are drawn from then (the
/// default configuration's is the main thumbnail; each
/// configuration's own is a release's).
#[derive(Clone, Debug)]
pub(crate) struct AsDefault {
    pub shape: cad_protocol::attachments::TessellatedShape,
    pub bodies: Vec<cad_protocol::methods::configuration::MeshBody>,
    /// A version of an algorithmic part: the line of its script that made each
    /// feature.
    pub lines: std::collections::BTreeMap<cad_core::ids::ObjectName, u32>,
}

impl AsDefault {
    /// Configuration `id` of `doc` meshed (`OpenDocument::
    /// picture_configuration`) as `mesh` says, the view's Mesh quality
    /// when it was asked; none when there is none to ask for, or the
    /// engine could not (the part is then drawn as it shows, and the log
    /// says why).
    pub(crate) async fn of(
        k: &cad_kernel::KernelClient,
        doc: DocId,
        id: Option<cad_core::ids::ConfigurationId>,
        mesh: crate::app_state::ViewMesh,
    ) -> Option<Box<AsDefault>> {
        let id = id?;
        match k.configuration_mesh(mesh.configuration(doc, id)).await {
            Ok((shape, bodies)) => Some(Box::new(AsDefault {
                shape,
                bodies,
                lines: Default::default(),
            })),
            Err(e) => {
                log::warn!("the default configuration was not meshed for its thumbnail: {e}");
                None
            }
        }
    }
}

/// A document's picture, to draw off the UI thread: a part's or an
/// assembly's scene, or a drawing's first sheet.
pub(crate) enum Thumb {
    /// Drawn in the thumbnails' look, not the user's theme.
    Model(Box<cad_render::Scene>),
    Sheet(cad_drawing::display::SheetDisplay),
}

impl Thumb {
    /// Drawn at each of `sizes` (the thumbnail's and the picture's), as
    /// PNGs.
    pub(crate) fn pngs(&self, sizes: &[u32]) -> Result<Vec<Vec<u8>>, cad_words::Text> {
        match self {
            Thumb::Model(scene) => {
                cad_render::thumbnail::pictures_png(scene, sizes).map_err(|e| e.text())
            }
            Thumb::Sheet(sheet) => sizes
                .iter()
                .map(|&px| crate::sheet_thumbnail::sheet_png(sheet, px))
                .collect(),
        }
    }
}

/// How big a thumbnail is drawn, square: for lists and grids.
pub(crate) const THUMB_PX: u32 = 256;
/// How big the large picture is drawn, square:
/// for the item's own page, sharp on a high-density screen.
pub(crate) const PICTURE_PX: u32 = 1024;

/// A document's configurations as a commit's manifest lists them: each with its own part number and description, and
/// what every property comes to in it.
/// The one-item Commit dialog's part number field: the model's, changed there for the version it makes.
pub(crate) const COMMIT_NUMBER: &str = "commit.part_number";

/// A configuration's part number field in a single part's Add dialog, its
/// id after it.
pub(crate) const ADD_CONFIGURATION: &str = "add.configuration.";

/// A configuration as a single part's Add dialog lists it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AddConfiguration {
    pub id: cad_core::ids::ConfigurationId,
    pub name: String,
    pub default: bool,
    pub display_only: bool,
    /// Its own part number; none: the part's.
    pub number: Option<String>,
}

fn manifest_configurations(d: &OpenDocument) -> Vec<pdm_protocol::ItemConfiguration> {
    // an algorithmic part has none: what shows is a set of its arguments,
    // whose number and description are not the part's
    if d.state.algo.is_some() {
        return vec![];
    }
    // past those the engine fills in (`STATUSES`, 64) a configuration's
    // values are not worked out: one taking the model's number takes its
    // text, a rule (`{{names}}`) is then not known, never the number the
    // configuration showing comes to, so a part numbered by a rule does not
    // read as its configurations sharing one
    let many = d.configurations().len() > 1;
    let rule = d
        .properties()
        .iter()
        .find(|p| p.property.key == "part_number")
        .map(|p| p.property.value.clone());
    d.configurations()
        .iter()
        .map(|c| pdm_protocol::ItemConfiguration {
            id: c.id.0,
            name: c.name.clone(),
            default: c.default,
            part_number: c
                .properties
                .get("part_number")
                .cloned()
                .or_else(|| (many && c.shown.is_empty()).then(|| rule.clone()).flatten()),
            description: c.properties.get("description").cloned(),
            properties: c
                .shown
                .iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            display_only: c.display_only,
        })
        .collect()
}

/// What a commit keeps beside its file, drawn and written into the
/// temporary folder off the UI thread: the thumbnail and the large picture
/// (`Thumb`), and a part's features (`Facts`, for Compare). What could not
/// be made is left out: a version is committed without it rather than not
/// at all (no GPU, nothing to draw).
#[derive(Default)]
pub(crate) struct Kept {
    thumbnail: Option<PathBuf>,
    picture: Option<PathBuf>,
    features: Option<PathBuf>,
}

impl Kept {
    pub(crate) async fn make(thumb: Option<Thumb>, facts: Option<Box<Facts>>) -> Kept {
        tokio::task::spawn_blocking(move || {
            let write = |ext: &str, bytes: &[u8]| {
                let p =
                    std::env::temp_dir().join(format!("cad-kept-{}.{ext}", uuid::Uuid::new_v4()));
                std::fs::write(&p, bytes).ok().map(|_| p)
            };
            let mut k = Kept::default();
            if let Some(t) = thumb {
                match t.pngs(&[THUMB_PX, PICTURE_PX]) {
                    Ok(pngs) => {
                        k.thumbnail = write("png", &pngs[0]);
                        k.picture = write("png", &pngs[1]);
                    }
                    Err(e) => log::warn!("no thumbnail: {e}"),
                }
            }
            if let Some(f) = facts {
                match serde_json::to_vec(&*f) {
                    Ok(json) => k.features = write("json", &json),
                    Err(e) => log::warn!("features not written: {e}"),
                }
            }
            k
        })
        .await
        .unwrap_or_default()
    }

    /// Into what is committed.
    pub(crate) fn fill(&self, work: &mut Work) {
        work.thumbnail = self.thumbnail.clone();
        work.picture = self.picture.clone();
        work.features = self.features.clone();
    }

    /// Gone from the temporary folder, once the store has its copies.
    pub(crate) fn remove(&self) {
        for p in [&self.thumbnail, &self.picture, &self.features]
            .into_iter()
            .flatten()
        {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_brand::pdm;

    /// An algorithmic part from the cache is its item's title, in its tab and in
    /// what a commit sends: its file has no name in it, and a commit renamed
    /// the item to the cache's "item".
    #[test]
    fn a_script_from_the_cache_is_called_as_its_item() {
        let mut s = crate::files::tests::state();
        let doc = s.active().unwrap().id;
        let item = ItemId::new();
        s.pdm.link = crate::pdm_state::Link::Online;
        s.pdm.docs.links.insert(
            doc,
            DocLink {
                item,
                line: Line::Version,
                version: VersionId::new(),
                editing: false,
            },
        );
        let summary = json!({
            "id": item, "project": ProjectId::new(), "kind": "part",
            "title": "Plate", "latest": VersionId::new()
        });
        let label = |s: &AppState| s.doc(doc).unwrap().state.label.clone();
        s.doc_mut(doc).unwrap().state.label = "item".into();
        // a part's file names it: "item" is what the user called it
        s.pdm.lists.put(serde_json::from_value(summary).unwrap());
        assert!(!s.pdm_name_scripts());
        assert_eq!(s.pdm_manifest(doc).title, "item");

        s.doc_mut(doc).unwrap().state.algo = Some(Default::default());
        assert_eq!(s.pdm_manifest(doc).title, "Plate");
        assert!(s.pdm_name_scripts());
        assert_eq!(label(&s), "Plate");
        assert!(!s.pdm_name_scripts(), "once");
    }

    #[test]
    fn what_changes_a_drawing_is_refused_on_one_not_editable() {
        for id in [
            "drawing.set",
            "drawing.edit",
            "drawing.field_value",
            "outline.move",
            "outline.lock",
            "outline.hide",
            "style.apply",
            "style.new",
        ] {
            assert!(changes_drawing(id), "{id} changes it");
        }
        for id in [
            "outline.select",
            "outline.toggle",
            "outline.filter",
            "style.select",
        ] {
            assert!(!changes_drawing(id), "{id} only looks");
        }
        // looking at a drawing (next sheet, Esc, the export) passes, changing
        // it is refused
        for id in DRAWING_LOOKING {
            assert!(!changes_drawing(id), "{id} only looks");
        }
        for id in [
            "drawing.toggle_hidden_lines",
            "drawing.toggle_ghosts",
            "drawing.toggle_tangent_edges",
            "drawing.show_part",
            "drawing.cancel_projection",
            "drawing.line",
            "sheet.add",
        ] {
            assert!(changes_drawing(id), "{id} changes it");
        }
    }

    #[test]
    fn a_branch_is_named_for_its_maker_and_day() {
        assert_eq!(
            branch_name("Leo Hughes", "2026-10-21", &[]),
            "leo-hughes-2026-10-21"
        );
        assert_eq!(
            branch_name(
                "Leo Hughes",
                "2026-10-21",
                &["leo-hughes-2026-10-21".into()]
            ),
            "leo-hughes-2026-10-21-2"
        );
        assert_eq!(
            branch_name("Ann  O'Neil", "2026-01-02", &[]),
            "ann-o-neil-2026-01-02"
        );
    }

    #[test]
    fn a_file_in_the_cache_says_what_it_is() {
        use pdm_client::layout::FILE;
        let dir = std::env::temp_dir().join(format!("pdm-link-{}", uuid::Uuid::now_v7()));
        let root = dir.join("store");
        let (item, version, branch) = (ItemId::new(), VersionId::new(), BranchId::new());
        // a version's folder
        let vdir = root.join(item.0.to_string()).join(version.0.to_string());
        std::fs::create_dir_all(&vdir).unwrap();
        std::fs::write(vdir.join(FILE), b"x").unwrap();
        std::fs::write(vdir.join(pdm_client::cache::HELD), b"{}").unwrap();
        let l = link_of(&root, &vdir.join(FILE)).unwrap();
        assert_eq!(
            (l.item, l.line, l.version, l.editing),
            (item, Line::Version, version, false)
        );
        // a branch's head, the working copy
        let bdir = root.join(item.0.to_string()).join(branch.0.to_string());
        std::fs::create_dir_all(&bdir).unwrap();
        std::fs::write(bdir.join(FILE), b"x").unwrap();
        let head = pdm_client::cache::Head {
            item,
            line: Follow::Branch(branch),
            version,
            file: pdm_protocol::FileRef {
                sha256: "0".repeat(64),
                size: 1,
            },
            editing: true,
        };
        std::fs::write(
            bdir.join(pdm_client::cache::HEAD),
            serde_json::to_vec(&head).unwrap(),
        )
        .unwrap();
        let l = link_of(&root, &bdir.join(FILE)).unwrap();
        assert_eq!(l.line, Line::Branch(branch));
        assert!(l.editing);
        // named for the app's own engine's files: the same
        std::fs::rename(bdir.join(FILE), bdir.join("item.vola")).unwrap();
        let l = link_of(&root, &bdir.join("item.vola")).unwrap();
        assert_eq!((l.line, l.editing), (Line::Branch(branch), true));
        // anywhere else: nothing
        assert!(link_of(&root, &dir.join("Bracket.vola")).is_none());
        assert!(link_of(&root, &bdir.join("Bracket.vola")).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn editing_commands_are_told_from_looking() {
        assert!(changes_document("feature.extrude"));
        assert!(changes_document("edit.undo"));
        assert!(!changes_document("edit.copy"));
        assert!(!changes_document("view.fit"));
        assert!(!changes_document("assembly.isolate"));
        assert!(!changes_document("assembly.toggle_planes"));
        // what shows, on any version
        assert!(!changes_document("selection.hide"));
        assert!(!changes_document("selection.show_all"));
        assert!(!changes_document("view.toggle_planes"));
        assert!(!changes_document("body.toggle_visible"));
        assert!(!changes_document("plane.resize"));
        assert!(changes_document("look.apply"));
        assert!(!changes_document("display_state.show"));
        assert!(!changes_document("display_state.revert"));
        assert!(changes_document("display_state.new"));
        assert!(changes_document("display_state.update"));
        assert!(changes_document("display_state.make_default"));
        assert!(changes_document("look.set"));
        assert!(changes_document("look.new"));
        assert!(changes_document("evaluate.body_mass"));
        assert!(changes_document("evaluate.body_centre"));
    }

    /// A part open on the mock kernel, its Add or Commit at `stage` since
    /// `ago`.
    fn sending(stage: Stage, ago: std::time::Duration, add: bool) -> (AppState, DocId) {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        let doc = s.active().unwrap().id;
        s.pdm.docs.committing.insert(doc);
        s.pdm.docs.sending.insert(
            doc,
            Sending {
                stage,
                since: std::time::Instant::now() - ago,
                add,
                said: false,
                item: None,
            },
        );
        (s, doc)
    }

    fn adding() -> AfterSave {
        AfterSave::Add(AddItem {
            project: ProjectId(uuid::Uuid::nil()),
            bookmark: None,
            title: "Bracket".into(),
            part_number: None,
            message: concat!("Added to ", pdm!()).into(),
            keep_lock: true,
            id: None,
        })
    }

    #[test]
    fn a_weighing_that_never_answers_goes_on_without_the_mass() {
        let (mut s, doc) = sending(Stage::Weighing, WEIGH_WAIT, true);
        s.pdm.docs.weighing.insert(doc, s.pdm_undo(doc));
        s.pdm.docs.weighing_then.insert(doc, adding());
        assert!(s.pdm_watch_sending(std::time::Instant::now()));
        // it went on: here with no PDM to send to, which it says for
        // an error's time, the document let go so it can be asked again
        assert!(!s.pdm.docs.committing.contains(&doc));
        assert!(s.pdm.docs.weighing_then.is_empty());
        let t = s.toasts.last().expect("a toast");
        assert!(
            !t.ok && t.due() == t.shown + crate::app_state::TOAST_ERROR,
            "an error's time"
        );
        assert!(
            t.title.ends_with(concat!("was not added to ", pdm!())),
            "{}",
            t.title
        );
        // the engine's answer, late, goes nowhere: no second Add
        let toasts = s.toasts.len();
        let late = Some(Err(cad_words::Text::verbatim("late")));
        s.pdm_weighed(doc, late, None, adding());
        assert_eq!(s.toasts.len(), toasts);
    }

    #[test]
    fn a_weighing_in_time_is_waited_for() {
        let (mut s, doc) = sending(Stage::Weighing, WEIGH_WAIT / 2, true);
        s.pdm.docs.weighing_then.insert(doc, adding());
        assert!(!s.pdm_watch_sending(std::time::Instant::now()));
        assert!(s.pdm.docs.committing.contains(&doc));
        assert!(s.toasts.is_empty());
    }

    #[test]
    fn a_save_that_never_ends_lets_the_commit_go_and_says_so() {
        let (mut s, doc) = sending(Stage::Saving, SAVE_WAIT, false);
        s.pdm.docs.after_save.insert(
            doc,
            AfterSave::Commit {
                message: "Thicker".into(),
                keep_lock: true,
            },
        );
        assert!(s.pdm_watch_sending(std::time::Instant::now()));
        assert!(!s.pdm.docs.committing.contains(&doc));
        assert!(
            s.pdm.docs.after_save.is_empty(),
            "a later save sends nothing"
        );
        let t = s.toasts.last().expect("a toast");
        assert!(t.title.ends_with("was not committed"), "{}", t.title);
    }

    #[test]
    fn sending_that_is_slow_is_said_once_and_carries_on() {
        let (mut s, doc) = sending(Stage::Sending, SEND_SAY, true);
        assert!(s.pdm_watch_sending(std::time::Instant::now()));
        assert!(s.pdm.docs.committing.contains(&doc), "finish loading");
        // in the log, never a toast: the Transfers popover shows it
        assert!(s.pdm.docs.sending[&doc].said);
        assert!(s.toasts.is_empty());
        assert!(!s.pdm_watch_sending(std::time::Instant::now()), "said once");
    }

    #[test]
    fn a_save_that_failed_says_the_add_did_not_go() {
        let (mut s, doc) = sending(Stage::Saving, std::time::Duration::ZERO, true);
        s.pdm.docs.after_save.insert(doc, adding());
        s.pdm_save_failed(doc);
        assert!(!s.pdm.docs.committing.contains(&doc));
        assert!(s.pdm.docs.sending.is_empty());
        assert!(
            s.toasts
                .last()
                .is_some_and(|t| t.title.ends_with(concat!("was not added to ", pdm!())))
        );
    }

    #[test]
    fn what_is_let_go_stops_being_watched() {
        let (mut s, doc) = sending(Stage::Saving, SAVE_WAIT, true);
        s.pdm.docs.committing.remove(&doc);
        assert!(!s.pdm_watch_sending(std::time::Instant::now()));
        assert!(s.pdm.docs.sending.is_empty());
        assert!(s.toasts.is_empty());
    }
}

/// What an algorithmic part's manifest says of its script, from the engine's
/// check.
fn algo_manifest(c: &cad_protocol::methods::algo::CheckResult) -> pdm_protocol::AlgoManifest {
    pdm_protocol::AlgoManifest {
        script: c.script.clone(),
        api: c.api,
        arguments: c
            .declared
            .iter()
            .map(|a| serde_json::to_value(a).unwrap_or_default())
            .collect(),
        refused: c
            .refused
            .as_ref()
            .map(|r| refused_words(r.line, &r.message)),
    }
}

/// Why a script stops a release, as the server and the release dialog say it:
/// "line 5 of its script: the part number does not use: Length. …".
fn refused_words(line: Option<u32>, message: &str) -> String {
    let mut chars = message.trim_end_matches('.').chars();
    let message: String = match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    };
    match line {
        Some(l) => words::line_l_of_its_script_message(&l, &message).to_string(),
        None => words::its_script_message(&message).to_string(),
    }
}

/// The uid of the document whose file is at `path`: its
/// manifest's, or a script's first line's. Read where the file is read,
/// off the UI thread.
pub(crate) fn document_uid(path: &std::path::Path) -> Option<String> {
    if let Ok(Some((_, uid))) = cad_files::script_and_uid(path) {
        return uid;
    }
    cad_files::read_meta(path).ok().map(|(meta, _)| meta.uid)
}

/// The items `m` references or has copies of items of, each once.
fn used_items(m: &Manifest) -> Vec<ItemId> {
    let mut out: Vec<ItemId> = vec![];
    let copied = m.interface_uses.iter().map(|u| u.item);
    for item in m.references.iter().map(|r| r.item).chain(copied) {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}
