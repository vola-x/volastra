//! What goes to Imbrex together: an assembly added with every part and
//! sub-assembly it uses that is not in Imbrex, at any depth, each a new
//! item, shown as the tree of what uses what. Parts go first, then what uses
//! them, so Imbrex never holds an assembly whose parts it does not have,
//! even if it stops halfway; what went stays.
//!
//! The rows are read from the assembly as it stands (each component's part,
//! what the engine read of its file), so nothing opens to show them. Add
//! opens each item not open in a tab out of sight
//! ([`OpenDocument::background`](crate::app_state::OpenDocument)), a few at
//! a time ([`AT_ONCE`]), and adds it as an open document is added
//! (`pdm_send`), each row saying what it is doing and how far its upload
//! is, and the heading the speed and the time left, which
//! makes every assembly open here use the item's working copy
//! (`pdm_follow_added`); a sub-assembly opened after its parts went
//! takes their new files as it opens ([`Tree::moved`]).
//!
//! Commit of an assembly or a drawing reads the same tree: what is new under it is added, and every
//! item it uses that is locked here with work not committed is committed with it, parts first, each
//! with the commit's message or a note of its own. Only an item that follows its branch can be left
//! out (each changed one does: a version's folder is read-only), unless what it uses is new, as its
//! file must then name the new items' copies.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cad_brand::PDM;
use cad_core::assembly::{InnerComponent, LinkedPart, PartLink};
use cad_core::ids::{DocId, ObjectName};
use cad_words::Text;
use cad_words::ui::pdm_tree as words;
use pdm_protocol::{ItemId, ItemKind, NumberHolder, ProjectId};
use serde_json::{Value, json};

use crate::app_state::AppState;
use crate::files::same_path;
use crate::pdm_docs::DocLink;

/// How long an assembly may take to use its parts' new files once it is
/// open, before its row says it did not. Opening is not timed: a big part
/// takes as long as it takes, and says so on its row.
const WAIT: Duration = Duration::from_secs(90);

/// How many items open and go at once: each part opens
/// in an engine of its own out of sight, so a few at a time, never all.
const AT_ONCE: usize = 4;

/// What waits on Imbrex's answer about the numbers typed: the Add's
/// button says it in its tooltip, never the box under the tree, which it
/// came and went in at every key typed.
pub(crate) const ASKING_NUMBERS: cad_words::Msg = words::CHECKING_THE_PART_NUMBERS_WITH;

/// What an item does as the tree goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Goes {
    /// Not in Imbrex: added, a new item.
    New,
    /// In Imbrex already: it stays as it is.
    Kept(ItemId),
    /// In Imbrex, locked here, with work not committed: a new version of
    /// it goes with the commit.
    Commit(ItemId),
    /// Its file is not on this computer: nothing goes until it is found.
    Missing,
}

impl Goes {
    /// The item in Imbrex it is.
    pub fn item(&self) -> Option<ItemId> {
        match self {
            Goes::Kept(i) | Goes::Commit(i) => Some(*i),
            _ => None,
        }
    }
}

/// Where a new item is while the tree goes.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Pending,
    /// Its file read out of sight, or an assembly taking its parts' new
    /// files, since then.
    Opening(Instant),
    Adding,
    Added,
    /// Imbrex or the app refused it: why.
    Refused(Text),
    /// What it uses was refused: it waits for it.
    Waits,
}

/// Where a document's Add is, as This Part says it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Adding {
    /// It heads the Add's tree: how many of what goes are in.
    Tree { added: usize, of: usize },
    /// In the Add's tree, its turn still to come.
    Waiting,
    /// What it does now, and the item its file goes up for.
    Doing(Doing, Option<ItemId>),
}

/// What a row says it is doing while the tree goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Doing {
    /// Its file read and built out of sight.
    Opening,
    /// Its unsaved work saved first.
    Saving,
    /// A part's mass and features worked out for what Imbrex lists.
    Measuring,
    /// Its file going up: how much of it, 0 to 100.
    Uploading(u32),
    /// The version made in Imbrex.
    Adding,
}

/// A part's bodies, as the file an assembly read says (an Add opened
/// every part of several bodies to check their numbers, each slow, the
/// assembly updating as each opened and closed).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bodies {
    /// It has several: their numbers are checked before it goes.
    pub several: bool,
    /// What the checks of their numbers found as its file was saved, over
    /// every configuration; none: a file saved before they were kept, opened
    /// out of sight as the tree opens to find out, the dialog counting them.
    pub checks: Option<cad_core::properties::BodyChecks>,
    /// Each body's number in each configuration, as its file says, given as
    /// the part's own number typed stands.
    pub given: Vec<pdm_protocol::GivenNumber>,
}

/// Each body's number of a part as the file an assembly read says: in each
/// configuration where it has several, by the configuration's name, else
/// its own. A number still a rule (`{{names}}` not filled in) and an empty
/// one are left out, as a manifest leaves them (`Manifest::numbers`).
fn body_given(l: &cad_core::assembly::LinkedPart) -> Vec<pdm_protocol::GivenNumber> {
    let each = |c: Option<&str>, numbers: &std::collections::BTreeMap<String, [String; 2]>| {
        numbers
            .iter()
            .map(|(body, [n, _])| (body, n.trim()))
            .filter(|(_, n)| !n.is_empty() && !n.contains("{{"))
            .map(|(body, n)| pdm_protocol::GivenNumber {
                number: n.to_owned(),
                configuration: c.map(str::to_owned),
                body: Some(body.clone()),
            })
            .collect::<Vec<_>>()
    };
    // one made to show something gives none; one left of
    // the rest is the part's, as its part number is
    let real: Vec<_> = l
        .configurations
        .iter()
        .filter(|c| !c.display_only)
        .collect();
    match real[..] {
        [_, _, ..] => real
            .iter()
            .flat_map(|c| each(Some(&c.name), &c.numbers))
            .collect(),
        [one] if !one.numbers.is_empty() => each(None, &one.numbers),
        _ => each(None, &l.numbers),
    }
}

/// One item of the tree: a file, used in one place or several.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub file: Option<PathBuf>,
    /// Its name, as the assembly names its part.
    pub label: String,
    pub kind: ItemKind,
    pub goes: Goes,
    /// The project chosen on its row; none: its assembly's.
    pub project: Option<ProjectId>,
    /// The item whose row it first sits under; none: the top.
    pub parent: Option<usize>,
    /// The items it uses, each once.
    pub uses: Vec<usize>,
    /// The items that go before it though it does not use them: parts it
    /// has copies of sketches or planes from.
    pub after: Vec<usize>,
    /// Its part number as the dialog opened: one typed over goes into the
    /// model, one left goes as the model has it.
    pub number_was: String,
    /// An algorithmic part: its number is its script's base number, shown
    /// and never typed.
    pub scripted: bool,
    /// A part's configurations not open here, each with what its part
    /// number comes to as the part said it (none: not said), so an Add
    /// refuses one with no number or a shared one before it sends
    /// anything. Empty for one open here, read
    /// from its document, and for a part of one configuration.
    pub configurations: Vec<(String, Option<String>)>,
    /// A part of several bodies: their numbers, and bodies of different
    /// shapes given one, checked before anything is sent (an assembly's
    /// parts go with it, none of them open here).
    pub bodies: Bodies,
    /// The document it goes from, once open.
    pub doc: Option<DocId>,
    /// Opened out of sight by the tree: closed once it went.
    pub opened: bool,
    pub state: State,
    /// Its parts' new files asked for (an assembly opened after them).
    pub followed: bool,
    /// Its file in the cache, as the tree was read (the copy, for a file
    /// that went before): what its row says, read once.
    pub link: Option<DocLink>,
    /// A changed item left out of the commit (its box unticked).
    pub left: bool,
    /// The version it went as.
    pub version: Option<u32>,
    /// The id it goes as, chosen as it is sent: a new item's, so its
    /// upload is found among the transfers for its row's percent.
    pub id: Option<ItemId>,
    /// Its file's size as Add was pressed: what the time left is worked
    /// out from.
    pub bytes: u64,
}

/// What was typed on a row of an Add closed with nothing gone, with what it was typed over: given back only where
/// that is unchanged, so a fix made meanwhile in the part shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Typed {
    pub label_was: String,
    pub title: String,
    pub number_was: String,
    pub number: String,
    pub note: String,
    pub project: Option<ProjectId>,
}

/// A row of the tree: an item where it is used, and how many times there.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub item: usize,
    pub depth: usize,
    pub count: u32,
}

/// The Add's tree: the top item first, then what it uses, depth first.
#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    /// The document Add was asked for.
    pub top: DocId,
    /// The top item's project, what every new item follows unless its row
    /// chose another.
    pub project: ProjectId,
    pub items: Vec<Item>,
    pub rows: Vec<Row>,
    /// Items whose rows are folded.
    pub folded: BTreeSet<usize>,
    /// Items in Imbrex with nothing to do hidden.
    pub hide_unchanged: bool,
    /// Add was pressed and the items are going.
    pub running: bool,
    /// The alert telling another document to wait for this one, taken down
    /// once it is done.
    pub waited: Option<u64>,
    /// The files each added item was, and its working copy now: what an
    /// assembly opened after it uses instead.
    pub moved: Vec<(Vec<PathBuf>, PathBuf)>,
    /// Who holds the new items' part numbers, as Imbrex last said, for
    /// these numbers.
    pub held: Vec<NumberHolder>,
    pub held_for: Vec<String>,
    /// Asks of who holds them not yet answered: the Add waits for them, so
    /// a number another item holds is refused before anything is sent.
    pub asking: u32,
    /// What the tree was read from, to read it again when it changes
    /// (a part located).
    pub read_from: Vec<(Option<PathBuf>, bool)>,
    /// A drawing's models opened out of sight as the tree opened, to read
    /// what they use, and parts of several bodies that go
    /// (`Item::bodies`): closed with the tree.
    pub early: Vec<PathBuf>,
    /// How many of `early` were read as who holds the numbers was last
    /// asked: asked again as each is read, its bodies' numbers known then.
    pub early_read: usize,
    /// A Commit's tree: the top is in Imbrex, locked
    /// here, and what changed under it goes with it.
    pub commit: bool,
    /// The item whose group shows under the tree: what changed, its note.
    pub picked: Option<usize>,
    /// The locks kept on what was committed.
    pub keep_locks: bool,
    /// Working copies not open here whose work is still to be asked of the
    /// store: their files, items and branches.
    pub asks: Vec<(PathBuf, ItemId, pdm_protocol::BranchId)>,
    /// Working copies whose work the store was asked and did not say (an
    /// error, or Imbrex offline), and why: the Commit waits for them, never
    /// taking them as unchanged.
    pub unread: Vec<(PathBuf, Text)>,
    /// Documents whose open sketch or tool was accepted as their item's
    /// turn came: waited for until it is kept.
    pub accepting: BTreeSet<DocId>,
    /// The document showing as it went: shown again at the end, where
    /// accepting showed another.
    pub home: Option<DocId>,
    /// When Add was last pressed: the time left is worked out from how
    /// long what went so far took.
    pub started: Option<Instant>,
}

/// A part number the review can compare: given, and not still a rule
/// (`{{names}}` not filled in), whose number is not known here.
fn known(n: &str) -> bool {
    !n.trim().is_empty() && !n.contains("{{")
}

/// The text keys of item `i`'s title and part number fields.
pub fn title_key(i: usize) -> String {
    format!("tree.title.{i}")
}

pub fn number_key(i: usize) -> String {
    format!("tree.number.{i}")
}

/// The text key of item `i`'s note: its version's message where given.
pub fn note_key(i: usize) -> String {
    format!("tree.note.{i}")
}

/// The commit's message, the one every version goes with but for a note.
pub const MESSAGE: &str = "commit.message";

/// Item `i` of a text key of the tree's (`tree.title.3`).
pub fn key_item(key: &str) -> Option<usize> {
    key.strip_prefix("tree.title.")
        .or_else(|| key.strip_prefix("tree.number."))?
        .parse()
        .ok()
}

/// A use of a part or a sub-assembly, from the top assembly's components or
/// a sub-assembly's.
#[derive(Clone, Copy)]
struct Use<'a> {
    part: &'a PartLink,
    sub: Option<&'a [InnerComponent]>,
    /// Listed and not counted, as a bill of materials has it.
    suppressed: bool,
}

impl<'a> Use<'a> {
    fn same(&self, other: &Use) -> bool {
        match (&self.part.path, &other.part.path) {
            (Some(a), Some(b)) => same_path(a, b),
            (None, None) => self.part.label == other.part.label,
            _ => false,
        }
    }
}

fn inner(sub: &[InnerComponent]) -> Vec<Use<'_>> {
    sub.iter()
        .map(|c| Use {
            part: &c.part,
            sub: c.sub.as_deref(),
            suppressed: c.suppressed,
        })
        .collect()
}

/// What an assembly shows of the parts it uses, by `PartLink::key`.
type Parts = std::collections::BTreeMap<String, LinkedPart>;

/// `uses`, a virtual sub-assembly's own in its place: it goes in its
/// assembly's file, no item of its own, so what it uses is that assembly's. Each with the parts it is found in.
fn with_virtual<'a>(uses: &[Use<'a>], parts: &'a Parts, depth: usize) -> Vec<(Use<'a>, &'a Parts)> {
    static NONE: Parts = Parts::new();
    let mut out = vec![];
    for u in uses {
        if !u.part.inside {
            out.push((*u, parts));
        } else if let Some(sub) = u.sub.filter(|_| depth < 32) {
            let theirs = parts.get(&u.part.key()).map_or(&NONE, |l| &l.parts);
            let mut sub = inner(sub);
            sub.iter_mut().for_each(|x| x.suppressed |= u.suppressed);
            out.extend(with_virtual(&sub, theirs, depth + 1));
        }
    }
    out
}

/// What the tree is read from, in order: each use's file and whether it was
/// found, at every depth.
fn fingerprint(uses: &[Use], out: &mut Vec<(Option<PathBuf>, bool)>, depth: usize) {
    for u in uses {
        out.push((u.part.path.clone(), u.part.missing));
        if let Some(sub) = u.sub
            && depth < 32
        {
            fingerprint(&inner(sub), out, depth + 1);
        }
    }
}

impl Tree {
    /// The project item `i` goes into: its own, else its assembly's.
    pub fn project_of(&self, i: usize) -> ProjectId {
        let mut at = i;
        for _ in 0..64 {
            let it = &self.items[at];
            if let Some(p) = it.project {
                return p;
            }
            match it.parent {
                Some(p) => at = p,
                None => break,
            }
        }
        self.project
    }

    /// The new items, how many.
    pub fn new_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i.goes, Goes::New))
            .count()
    }

    /// The order the items go in: depth first, what an item uses before it.
    pub fn order(&self) -> Vec<usize> {
        fn walk(t: &Tree, i: usize, seen: &mut BTreeSet<usize>, out: &mut Vec<usize>) {
            if !seen.insert(i) {
                return;
            }
            for &u in t.items[i].uses.iter().chain(&t.items[i].after) {
                walk(t, u, seen, out);
            }
            out.push(i);
        }
        let mut out = vec![];
        if !self.items.is_empty() {
            walk(self, 0, &mut BTreeSet::new(), &mut out);
        }
        out
    }

    /// The rows that show, in order: none under a folded item, and no item
    /// in Imbrex while Hide unchanged is on. One pass, as the dialog draws.
    pub fn shown_rows(&self) -> Vec<usize> {
        let mut out = vec![];
        // the depth of the folded row the rows after it hide under
        let mut under: Option<usize> = None;
        for (r, row) in self.rows.iter().enumerate() {
            match under {
                Some(d) if row.depth > d => continue,
                _ => under = None,
            }
            if self.folded.contains(&row.item) {
                under = Some(row.depth);
            }
            if self.hide_unchanged && matches!(self.items[row.item].goes, Goes::Kept(_)) {
                continue;
            }
            out.push(r);
        }
        out
    }

    /// The changed items that go, how many.
    pub fn commit_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i.goes, Goes::Commit(_)) && !i.left)
            .count()
    }

    /// Whether item `i` goes: new, or changed and not left out.
    pub fn goes_now(&self, i: usize) -> bool {
        let it = &self.items[i];
        match it.goes {
            Goes::New => true,
            Goes::Commit(_) => !it.left,
            _ => false,
        }
    }

    /// Why changed item `i` cannot be left out; none: it can. The top is
    /// what is committed; one that uses a new item must name its copy.
    pub fn fixed(&self, i: usize) -> Option<Text> {
        let it = &self.items[i];
        if !matches!(it.goes, Goes::Commit(_)) {
            return None;
        }
        if i == 0 {
            return Some(words::label_is_what_is_being_committed(&it.label));
        }
        it.uses
            .iter()
            .find(|&&u| self.items[u].goes == Goes::New)
            .map(|&u| words::label_uses_new_which_is_not(&it.label, &self.items[u].label))
    }

    /// Whether item `i`'s uses have all gone, or have nothing to go.
    fn uses_done(&self, i: usize) -> bool {
        self.items[i]
            .uses
            .iter()
            .chain(&self.items[i].after)
            .all(|&u| !self.goes_now(u) || self.items[u].state == State::Added)
    }
}

/// How the tree is read: the top item, then what it uses.
struct Reader<'s> {
    s: &'s AppState,
    tree: Tree,
    texts: Vec<(String, String)>,
    /// Each part's uid, and the parts its copies of other parts' items are
    /// from.
    uids: Vec<(String, usize)>,
    copies: Vec<(usize, cad_core::interface::InterfaceSource)>,
}

impl Reader<'_> {
    /// Each part after the parts its copies are from, where they go too:
    /// Imbrex takes a part's copies only of what is committed. Two parts that
    /// each have a copy from the other go in the order found.
    fn order_copies(&mut self) {
        for (i, from) in std::mem::take(&mut self.copies) {
            let by_uid = from
                .uid
                .as_ref()
                .and_then(|u| self.uids.iter().find(|(x, _)| x == u))
                .map(|(_, j)| *j);
            let source = by_uid.or_else(|| {
                let p = from.path.as_ref()?;
                self.tree
                    .items
                    .iter()
                    .position(|it| it.file.as_deref().is_some_and(|f| same_path(f, p)))
            });
            let Some(j) = source.filter(|&j| j != i) else {
                continue;
            };
            let items = &self.tree.items;
            let (mut stack, mut seen) = (vec![j], BTreeSet::new());
            let mut round = false;
            while let Some(k) = stack.pop() {
                round |= k == i;
                if seen.insert(k) {
                    stack.extend(&items[k].after);
                }
            }
            if !round && !items[i].after.contains(&j) {
                self.tree.items[i].after.push(j);
            }
        }
    }

    /// What one use or model is, as an item: one already read for the same
    /// file, or for the same item in Imbrex whatever file names it, else a
    /// new one under `parent`.
    fn item_for(
        &mut self,
        path: Option<&PathBuf>,
        label: &str,
        missing: bool,
        assembly: bool,
        model_number: Option<String>,
        configurations: Vec<(String, Option<String>)>,
        bodies: Bodies,
        parent: usize,
    ) -> usize {
        // what it is: not found, an item in Imbrex (by its file in the
        // cache, or a file outside it Imbrex holds by its uid), or new
        let mut went: Option<&crate::pdm_found::Went> = None;
        // its file in the cache: the one named, or the version a file
        // Imbrex holds became
        let mut link: Option<(DocLink, PathBuf)> = None;
        let goes = match path {
            _ if missing => Goes::Missing,
            None => Goes::Missing,
            Some(p) => match self.s.pdm_file_link(p) {
                Some(l) => {
                    let item = l.item;
                    link = Some((l, p.clone()));
                    Goes::Kept(item)
                }
                // a document Imbrex holds already, asked by its uid as the
                // tree opened: never added twice
                None => match self.s.pdm_went(p) {
                    Some(w) => {
                        link = self.s.pdm_file_link(&w.copy).map(|l| (l, w.copy.clone()));
                        went = Some(w);
                        Goes::Kept(w.item)
                    }
                    None => Goes::New,
                },
            },
        };
        // a Commit's: a working copy locked here with work not committed
        // goes with it
        let goes = match (goes, &link) {
            (Goes::Kept(item), Some((l, f))) if self.tree.commit && l.editing => {
                match self.work_of(f, l) {
                    Some(true) => Goes::Commit(item),
                    _ => Goes::Kept(item),
                }
            }
            (g, _) => g,
        };
        // an assembly using a file Imbrex holds is pointed at its version
        if let (Some(w), Some(own)) = (went, path)
            && !self
                .tree
                .moved
                .iter()
                .any(|(was, _)| was.iter().any(|f| same_path(f, own)))
        {
            self.tree.moved.push((vec![own.clone()], w.copy.clone()));
        }
        // one item per file, and per item in Imbrex whatever file names it
        let known = self.tree.items.iter().position(|it| {
            match (&it.file, path) {
                (Some(a), Some(b)) if same_path(a, b) => return true,
                (None, None) => return it.label == label,
                _ => {}
            }
            it.goes.item().is_some() && it.goes.item() == goes.item()
        });
        if let Some(i) = known {
            return i;
        }
        // a changed one's as its working copy has it now, none too: what it
        // is committed with (checked as an Add's is); its working copy not
        // read (`model_number` none), Imbrex's, a number never taken for
        // none, the send reading the model's
        let number = match (&goes, model_number) {
            (Goes::Commit(_), Some(n)) => n,
            (Goes::Kept(item) | Goes::Commit(item), _) => self
                .s
                .pdm
                .summary(*item)
                .and_then(|s| s.part_number.clone())
                .or_else(|| went.and_then(|w| w.number.clone()))
                .unwrap_or_default(),
            (_, n) => n.unwrap_or_default(),
        };
        let i = self.tree.items.len();
        self.texts.push((title_key(i), label.to_owned()));
        self.texts.push((number_key(i), number.clone()));
        self.tree.items.push(Item {
            file: path.cloned(),
            label: label.to_owned(),
            kind: if assembly {
                ItemKind::Assembly
            } else {
                ItemKind::Part
            },
            goes,
            project: None,
            parent: Some(parent),
            uses: vec![],
            after: vec![],
            number_was: number,
            scripted: false,
            configurations,
            bodies,
            doc: None,
            opened: false,
            state: State::Pending,
            followed: false,
            link: link.map(|(l, _)| l),
            left: false,
            version: None,
            id: None,
            bytes: 0,
        });
        i
    }

    /// Whether the working copy at `f` has work not committed: its document
    /// open here says, else the store, asked once (none: not yet known).
    fn work_of(&mut self, f: &Path, l: &DocLink) -> Option<bool> {
        let branch = l.branch()?;
        if let Some(d) = self.s.pdm_tree_open_doc(f) {
            let changed = self.s.pdm_has_changes(d);
            // open, its saved work not read: never taken as unchanged
            if !changed && let Some((_, why)) = self.s.pdm.docs.work_unread.get(&d) {
                if !self.tree.unread.iter().any(|(p, _)| same_path(p, f)) {
                    self.tree.unread.push((f.to_path_buf(), why.clone()));
                }
                return None;
            }
            return Some(changed);
        }
        match self.s.pdm.tree_work.get(f) {
            Some(Some(Ok(w))) => return Some(*w),
            // not read: never taken as unchanged
            Some(Some(Err(why))) => {
                if !self.tree.unread.iter().any(|(p, _)| same_path(p, f)) {
                    self.tree.unread.push((f.to_path_buf(), why.clone()));
                }
                return None;
            }
            _ => {}
        }
        if !self.tree.asks.iter().any(|(p, _, _)| same_path(p, f)) {
            self.tree.asks.push((f.to_path_buf(), l.item, branch));
        }
        None
    }

    /// Whether what item `i` uses is read too: a new item's, and in a
    /// Commit a working copy's locked here, where work may be.
    fn opens(&self, i: usize) -> bool {
        let it = &self.tree.items[i];
        it.goes == Goes::New || (self.tree.commit && it.link.as_ref().is_some_and(|l| l.editing))
    }

    /// Item `item` used by `parent`, shown on a row of the tree.
    fn row(&mut self, item: usize, parent: usize, depth: usize, count: u32) {
        if !self.tree.items[parent].uses.contains(&item) && item != parent {
            self.tree.items[parent].uses.push(item);
        }
        self.tree.rows.push(Row { item, depth, count });
    }

    fn uses(
        &mut self,
        uses: &[Use],
        parts: &std::collections::BTreeMap<String, LinkedPart>,
        parent: usize,
        depth: usize,
    ) {
        // each file once among its siblings, counted, those in the virtual
        // ones with them
        let mut groups: Vec<(Use, &Parts, u32)> = vec![];
        for (u, parts) in with_virtual(uses, parts, 0) {
            let one = u32::from(!u.suppressed);
            match groups.iter_mut().find(|(g, ..)| g.same(&u)) {
                Some((.., n)) => *n += one,
                None => groups.push((u, parts, one)),
            }
        }
        for (u, parts, count) in groups {
            let linked = parts.get(&u.part.key());
            // none: its file not read; read, its number or none: an
            // algorithmic part's base number, never the number of the set
            // used here
            let scripted = linked.is_some_and(|l| l.algo.is_some());
            let number = linked.map(|l| {
                match &l.algo {
                    Some(set) => set.base_number.clone(),
                    None => l.properties.get("part_number").cloned(),
                }
                .unwrap_or_default()
            });
            let configurations = linked
                .map(|l| {
                    // one made to show something needs no number of its
                    // own
                    l.configurations
                        .iter()
                        .filter(|c| !c.display_only)
                        .map(|c| (c.name.clone(), c.part_number.clone()))
                        .collect()
                })
                .unwrap_or_default();
            // a part of several bodies, as its file says (a body number
            // each, or several bodies drawn), with their numbers and what the
            // checks of them found as it was saved
            let bodies = match linked {
                Some(l) if u.sub.is_none() && (l.numbers.len() > 1 || l.bodies.len() > 1) => {
                    Bodies {
                        several: true,
                        // else as an Add this session found them
                        checks: l.body_checks.clone().or_else(|| {
                            let f = u.part.path.as_deref()?;
                            let (when, found) = self
                                .s
                                .pdm
                                .checks_seen
                                .iter()
                                .find(|(p, _)| same_path(p, f))?
                                .1;
                            (when.is_some() && *when == file_time(f)).then(|| found.clone())
                        }),
                        // a set's, not the part's
                        given: if scripted { vec![] } else { body_given(l) },
                    }
                }
                _ => Bodies::default(),
            };
            // a script in Imbrex by its item's title: a use made while its
            // tab was open was called after the cache's file, "item"
            let title = (scripted)
                .then(|| self.s.pdm_file_title(u.part.path.as_deref()?))
                .flatten();
            let item = self.item_for(
                u.part.path.as_ref(),
                title.as_deref().unwrap_or(&u.part.label),
                u.part.missing,
                u.sub.is_some(),
                number,
                configurations,
                bodies,
                parent,
            );
            self.tree.items[item].scripted |= scripted;
            self.row(item, parent, depth, count);
            if let Some(uid) = &u.part.uid {
                self.uids.push((uid.clone(), item));
            }
            for x in linked.map_or(&[][..], |l| &l.interface_uses) {
                self.copies.push((item, x.from.source.clone()));
            }
            // what a new sub-assembly uses, under it wherever it is used;
            // one in Imbrex already has what it uses there
            if let Some(sub) = u.sub
                && self.opens(item)
                && depth < 32
            {
                let empty = Default::default();
                let inside = linked.map_or(&empty, |l| &l.parts);
                self.uses(&inner(sub), inside, item, depth + 1);
            }
        }
    }

    /// A drawing's models, each with what it uses where it
    /// is a new assembly: the model's document open beside the drawing, else
    /// its file as the drawing names it.
    fn models(&mut self, e: &crate::drawing_edit::DrawingEditor) {
        for link in &e.drawing.models {
            let d = self.s.pdm_tree_model_doc(e, link);
            let path = d
                .and_then(|d| d.state.path.clone())
                .or_else(|| link.path.as_ref().map(PathBuf::from));
            let missing = d.is_none() && path.as_deref().is_none_or(|p| !p.is_file());
            // what it uses, once it is read
            let asm = d
                .filter(|d| model_ready(d))
                .and_then(|d| d.state.assembly.as_ref());
            let number = d
                .and_then(|d| self.s.pdm_props(d.id))
                .map(|p| p.part_number);
            let label = d.map_or_else(|| link.label.clone(), |d| d.state.label.clone());
            let item = self.item_for(
                path.as_ref(),
                &label,
                missing,
                asm.is_some(),
                number,
                vec![],
                Bodies::default(),
                0,
            );
            // two models of one file: one row, counted
            if let Some(r) = self
                .tree
                .rows
                .iter_mut()
                .find(|r| r.item == item && r.depth == 1)
            {
                r.count += 1;
                continue;
            }
            self.row(item, 0, 1, 1);
            if let Some(a) = asm
                && self.opens(item)
            {
                let uses = top_uses(a);
                self.uses(&uses, &a.parts, item, 2);
            }
        }
    }
}

/// The items whose files the tree opened as it opened: theirs to close.
fn mark_early(tree: &mut Tree) {
    let early = tree.early.clone();
    for it in &mut tree.items {
        if it
            .file
            .as_deref()
            .is_some_and(|f| early.iter().any(|e| same_path(e, f)))
        {
            it.opened = true;
        }
    }
}

/// Whether a document is read and built: what it uses can be read.
/// When the file at `f` was last written, where that reads.
fn file_time(f: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(f).and_then(|m| m.modified()).ok()
}

fn model_ready(d: &crate::app_state::OpenDocument) -> bool {
    d.opening.is_none()
        && !d.loading
        && !d
            .rebuild
            .as_ref()
            .is_some_and(crate::open_rebuild::Rebuild::running)
}

/// An assembly's components, as the tree reads them.
fn top_uses(a: &cad_core::assembly::Assembly) -> Vec<Use<'_>> {
    a.components
        .iter()
        .map(|c| Use {
            part: &c.part,
            sub: c.sub.as_deref(),
            suppressed: c.suppressed || c.left_out,
        })
        .collect()
}

impl AppState {
    /// `debug.pdm_transfers {"show": "tree"}`: the open tree's first
    /// three items still to go, each going up part way under its own id, a
    /// few tens of seconds in, as a capture mid-upload would show them.
    pub(crate) fn harness_tree_transfers(&mut self) -> Result<(), Text> {
        use crate::pdm_link::{Direction, FileState, FileTransfer, Transfer, Transfers};
        let Some(t) = self.pdm.tree.as_mut() else {
            return Err(words::NO_ADD_TO_IMBREX_IS_OPEN.into());
        };
        let now = Instant::now();
        let order: Vec<usize> = t
            .order()
            .into_iter()
            .filter(|&i| t.goes_now(i) && t.items[i].state != State::Added)
            .take(3)
            .collect();
        let mut list = vec![];
        for (n, i) in order.into_iter().enumerate() {
            let it = &mut t.items[i];
            let id = it.id.unwrap_or_else(ItemId::new);
            it.id = Some(id);
            it.state = State::Adding;
            let size: u64 = 48 << 20;
            it.bytes = size;
            // as an upload goes: its file in pieces, eight at a time, each
            // part way, and the files beside it, each named
            let version = pdm_protocol::VersionId::new();
            let checked = [1usize, 2, 4][n];
            use crate::pdm_link::Piece;
            let pieces: Vec<Piece> = (0..6)
                .map(|k| {
                    if k < checked {
                        Piece::Checked
                    } else {
                        Piece::Moving
                    }
                })
                .collect();
            let moved: Vec<u64> = (0..6u64)
                .map(|k| {
                    if (k as usize) < checked {
                        8 << 20
                    } else {
                        (8 << 20) * (10 + (k * 29 + n as u64 * 17) % 85) / 100
                    }
                })
                .collect();
            let done: u64 = moved.iter().sum();
            let file = |name: &str, size: u64, done: u64, state, pieces, moved| FileTransfer {
                item: id,
                version,
                title: it.label.clone(),
                name: name.into(),
                size,
                done,
                state,
                pieces,
                moved,
            };
            use pdm_client::layout;
            let files = vec![
                file(layout::FILE, size, done, FileState::Moving, pieces, moved),
                file(
                    layout::THUMBNAIL,
                    13 << 10,
                    13 << 10,
                    FileState::Done,
                    vec![],
                    vec![],
                ),
                file(
                    layout::PICTURE,
                    105 << 10,
                    60 << 10,
                    FileState::Moving,
                    vec![],
                    vec![],
                ),
                file(
                    layout::FEATURES,
                    256 << 10,
                    40 << 10,
                    FileState::Moving,
                    vec![],
                    vec![],
                ),
            ];
            let total = files.iter().map(|f| f.size).sum();
            let done = files.iter().map(|f| f.done).sum();
            list.push(Transfer {
                id: 7_000 + n as u64,
                direction: Direction::Up,
                files,
                total,
                done,
                rate: Some(4.1e6),
                left: None,
                started: now.checked_sub(Duration::from_secs(2)).unwrap_or(now),
                finished: None,
                failed: None,
            });
        }
        t.running = true;
        t.started = now.checked_sub(Duration::from_secs(20)).or(Some(now));
        self.pdm_transfers_told(Transfers { list });
        Ok(())
    }

    /// How many items of the tree going are still to go (waiting, opening,
    /// saving, sending, or refused): what the Transfers popover lists and
    /// the status bar counts while nothing moves.
    pub(crate) fn pdm_tree_queued(&self) -> usize {
        let Some(t) = self.pdm.tree.as_ref().filter(|t| t.running) else {
            return 0;
        };
        (0..t.items.len())
            .filter(|&i| t.goes_now(i) && t.items[i].state != State::Added)
            .count()
    }

    /// Where `doc`'s Add (or Commit) is, for This Part while it goes: from the Add's tree when the document is in it
    /// and it runs, else from the document's own send. None: nothing goes.
    pub(crate) fn pdm_doc_adding(&self, doc: DocId) -> Option<Adding> {
        if let Some(t) = self.pdm.tree.as_ref().filter(|t| t.running) {
            if t.top == doc {
                let added = (0..t.items.len())
                    .filter(|&i| t.goes_now(i) && t.items[i].state == State::Added)
                    .count();
                return Some(Adding::Tree {
                    added,
                    of: t.new_count() + t.commit_count(),
                });
            }
            if let Some(i) =
                (0..t.items.len()).find(|&i| t.items[i].doc == Some(doc) && t.goes_now(i))
            {
                return match t.items[i].state {
                    State::Pending => Some(Adding::Waiting),
                    State::Opening(_) | State::Adding => self
                        .pdm_tree_doing(i)
                        .map(|d| Adding::Doing(d, t.items[i].id)),
                    _ => None,
                };
            }
        }
        let s = self.pdm.docs.sending.get(&doc)?;
        let doing = match s.stage {
            crate::pdm_docs::Stage::Saving => Doing::Saving,
            crate::pdm_docs::Stage::Weighing => Doing::Measuring,
            crate::pdm_docs::Stage::Sending => {
                let ts = crate::pdm_transfers::shown(&self.pdm.transfers, Instant::now());
                match s
                    .item
                    .and_then(|id| crate::pdm_transfers::sending(&ts, id))
                    .filter(|x| x.finished.is_none())
                {
                    Some(x) => Doing::Uploading(crate::pdm_transfers::percent(x)),
                    None => Doing::Adding,
                }
            }
        };
        Some(Adding::Doing(doing, s.item))
    }

    /// What item `i` is doing while the tree goes; none: it is not going.
    pub(crate) fn pdm_tree_doing(&self, i: usize) -> Option<Doing> {
        let t = self.pdm.tree.as_ref()?;
        let it = t.items.get(i)?;
        match it.state {
            State::Opening(_) => return Some(Doing::Opening),
            State::Adding => {}
            _ => return None,
        }
        let ts = crate::pdm_transfers::shown(&self.pdm.transfers, Instant::now());
        if let Some(x) = it
            .id
            .and_then(|id| crate::pdm_transfers::sending(&ts, id))
            .filter(|x| x.finished.is_none())
        {
            return Some(Doing::Uploading(crate::pdm_transfers::percent(x)));
        }
        Some(
            match it
                .doc
                .and_then(|d| self.pdm.docs.sending.get(&d))
                .map(|s| s.stage)
            {
                Some(crate::pdm_docs::Stage::Saving) => Doing::Saving,
                Some(crate::pdm_docs::Stage::Weighing) => Doing::Measuring,
                _ => Doing::Adding,
            },
        )
    }

    /// How fast the tree's files go up now, in bytes a second, and how long
    /// the rest will take at the pace so far: the bytes of what goes, by how
    /// long what went took, opening each item counted in.
    /// None of either until it is known.
    pub(crate) fn pdm_tree_pace(&self) -> (Option<f64>, Option<Duration>) {
        let Some(t) = self.pdm.tree.as_ref().filter(|t| t.running) else {
            return (None, None);
        };
        let ts = crate::pdm_transfers::shown(&self.pdm.transfers, Instant::now());
        let mut rate = None;
        let (mut total, mut done) = (0u64, 0f64);
        for it in &t.items {
            total += it.bytes;
            let moving = it
                .id
                .filter(|_| it.state == State::Adding)
                .and_then(|id| crate::pdm_transfers::sending(&ts, id))
                .filter(|x| x.finished.is_none());
            if let Some(r) = moving.and_then(|x| x.rate) {
                *rate.get_or_insert(0.) += r;
            }
            done += match (&it.state, moving) {
                (State::Added, _) => it.bytes as f64,
                (_, Some(x)) => it.bytes as f64 * f64::from(crate::pdm_transfers::fraction(x)),
                _ => 0.,
            };
        }
        let took = t.started.map(|s| s.elapsed()).unwrap_or_default();
        let left = (done >= 1. && took >= Duration::from_secs(2) && total as f64 > done)
            .then(|| took.mul_f64((total as f64 - done) / done));
        (rate, left)
    }
    /// Add to Imbrex of an assembly: the tree of it and what it uses, in
    /// place of the one item's dialog. False where `doc` is not an assembly
    /// that uses anything.
    pub(crate) fn pdm_tree_open(&mut self, doc: DocId, project: ProjectId) -> bool {
        if self.pdm_tree_shown_again(doc) {
            return true;
        }
        let Some((tree, texts)) = self.pdm_tree_read(doc, project, false) else {
            return false;
        };
        if self.pdm_tree_waits(doc) {
            return true;
        }
        self.pdm_tree_show(tree, texts);
        // the top's title, selected to type over, as the one item's Add
        self.pdm_focus(&title_key(0));
        if let Some(f) = self.pdm.view.field.as_mut() {
            f.buf.select_all();
        }
        true
    }

    /// Commit of an assembly or a drawing: the tree of it, what is new
    /// under it and what changed, in place of the one item's dialog. False
    /// where nothing under it is new, changed, or still to be asked about:
    /// the one item's dialog says the rest.
    pub(crate) fn pdm_tree_open_commit(&mut self, doc: DocId) -> bool {
        if self.pdm_tree_shown_again(doc) {
            return true;
        }
        // what the store said of the working copies, asked again
        self.pdm.tree_work.clear();
        // new items go into the top's project
        let project = self
            .pdm_link(doc)
            .and_then(|l| self.pdm.summary(l.item))
            .map(|s| s.project)
            .or(self.pdm.view.pane_project)
            .or_else(|| self.pdm.projects.first().map(|p| p.id));
        let Some(project) = project else {
            return false;
        };
        let Some((tree, texts)) = self.pdm_tree_read(doc, project, true) else {
            return false;
        };
        let more = tree
            .items
            .iter()
            .skip(1)
            .any(|it| matches!(it.goes, Goes::New | Goes::Commit(_)))
            || !tree.asks.is_empty();
        if !more {
            return false;
        }
        if self.pdm_tree_waits(doc) {
            return true;
        }
        let message = self.pdm_message_kept(Some(doc)).unwrap_or_default();
        self.pdm.view.texts.insert(MESSAGE.into(), message);
        self.pdm_tree_show(tree, texts);
        self.pdm_tree_ask_work();
        self.pdm_focus(MESSAGE);
        true
    }

    /// The tree of `doc` going or stopped on a refusal, or another's going
    /// with `doc` in it, where its progress is: shown again as it is. Any
    /// other document opens its own dialog (`pdm_tree_waits` where it
    /// needs a tree too). Stopped, what it refused is ready to go again: the
    /// user closed it to fix that, and a reason kept from before would hide
    /// what is open in it now.
    pub(crate) fn pdm_tree_shown_again(&mut self, doc: DocId) -> bool {
        let path = self.pdm_doc_path(doc);
        let Some(t) = self.pdm.tree.as_mut() else {
            return false;
        };
        let in_it = t.running
            && t.items.iter().any(|it| {
                it.doc == Some(doc)
                    || it
                        .file
                        .as_deref()
                        .zip(path.as_deref())
                        .is_some_and(|(f, p)| same_path(f, p))
            });
        if !(t.top == doc || in_it) {
            return false;
        }
        let again = !t.running;
        if again {
            for it in &mut t.items {
                if matches!(it.state, State::Refused(_) | State::Waits) {
                    it.state = State::Pending;
                }
            }
            self.pdm.view.dialog_error = None;
            // what was not read, asked again
            self.pdm_tree_ask_work_again();
        }
        self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Tree);
        true
    }

    /// `doc` needs a tree of its own while another's goes: one goes at a
    /// time, so it waits for it, said where the user is looking, with the
    /// one going a click away. False when none is going.
    fn pdm_tree_waits(&mut self, doc: DocId) -> bool {
        let Some((top, commit)) = self
            .pdm
            .tree
            .as_ref()
            .filter(|t| t.running)
            .map(|t| (t.top, t.commit))
        else {
            return false;
        };
        let going = self.pdm_doc_label(top).unwrap_or_default();
        let name = self.pdm_doc_label(doc).unwrap_or_default();
        // the reader's own button, Add or Commit
        let then = if self.pdm_link(doc).is_some() {
            "commit"
        } else {
            "add"
        };
        let what = if commit { "committed" } else { "added" };
        let id = self.pdm_alert(
            words::wait_for_going_to_finish(&going),
            Some(words::going_and_what_it_uses_are(&going, &name, then, what)),
            vec![(
                words::SHOW_PROGRESS.into(),
                "pdm.commit",
                json!({ "doc": top.0 }),
            )],
        );
        if let Some(t) = self.pdm.tree.as_mut() {
            t.waited = id;
        }
        true
    }

    /// A tree read, shown in its dialog: another idle one let go of, a
    /// drawing's models opened to read what they use, what is in Imbrex
    /// asked for its versions.
    fn pdm_tree_show(&mut self, mut tree: Tree, texts: Vec<(String, String)>) {
        // another's, idle: what it opened out of sight closed
        if self.pdm.tree.is_some() {
            self.pdm_tree_drop();
        }
        // a drawing's models whose uses are read (new ones, and in a Commit
        // those locked here) not open: opened out of sight, the tree read
        // again as they come
        if tree.items[0].kind == ItemKind::Drawing {
            let commit = tree.commit;
            let wanted: Vec<PathBuf> = tree
                .rows
                .iter()
                .filter(|r| r.depth == 1)
                .map(|r| &tree.items[r.item])
                .filter(|it| {
                    it.goes == Goes::New || (commit && it.link.as_ref().is_some_and(|l| l.editing))
                })
                .filter_map(|it| it.file.clone())
                .filter(|f| f.is_file() && self.pdm_tree_open_doc(f).is_none())
                .collect();
            for f in wanted {
                if self.open_path_hidden(f.clone()).is_ok() {
                    tree.early.push(f);
                }
            }
        }
        // a part of several bodies that goes, not open: opened out of sight
        // now, so its bodies' numbers, and bodies of different shapes given
        // one, are checked before anything is sent
        let several: Vec<PathBuf> = tree
            .items
            .iter()
            .enumerate()
            // its file keeps what the checks found: nothing to open
            .filter(|(i, it)| it.bodies.several && it.bodies.checks.is_none() && tree.goes_now(*i))
            .filter_map(|(_, it)| it.file.clone())
            .filter(|f| f.is_file() && self.pdm_tree_open_doc(f).is_none())
            .collect();
        for f in several {
            if !tree.early.iter().any(|e| same_path(e, &f))
                && self.open_path_hidden(f.clone()).is_ok()
            {
                tree.early.push(f);
            }
        }
        mark_early(&mut tree);
        for (k, v) in texts {
            self.pdm.view.texts.insert(k, v);
        }
        // what was typed before Go to Configurations or Cancel, given back
        // where what it was typed over is unchanged
        for i in 0..tree.items.len() {
            let Some(path) = self.pdm_tree_row_path(&tree, i) else {
                continue;
            };
            let Some(was) = self.pdm.tree_typed.remove(&path) else {
                continue;
            };
            let it = &mut tree.items[i];
            if was.label_was == it.label {
                self.pdm.view.texts.insert(title_key(i), was.title);
            }
            if was.number_was == it.number_was {
                self.pdm.view.texts.insert(number_key(i), was.number);
            }
            if !was.note.is_empty() {
                self.pdm.view.texts.insert(note_key(i), was.note);
            }
            match was.project {
                Some(p) if i == 0 => tree.project = p,
                Some(p) => it.project = Some(p),
                None => {}
            }
        }
        // the versions of what is in Imbrex already, for its rows' words
        let kept: BTreeSet<ItemId> = tree
            .items
            .iter()
            .filter_map(|it| it.goes.item())
            .filter(|item| !self.pdm.details.contains_key(item))
            .collect();
        for item in kept {
            self.pdm_load_item(item);
        }
        self.pdm.tree = Some(tree);
        self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Tree);
        self.pdm.view.dialog_error = None;
        self.pdm_tree_check_numbers();
        self.pdm_tree_check_uids();
    }

    /// The working copies whose work is not known yet asked of the store,
    /// each once; the tree read again as each answer comes.
    pub(crate) fn pdm_tree_ask_work(&mut self) {
        let Some(t) = self.pdm.tree.as_ref() else {
            return;
        };
        let asks: Vec<(PathBuf, ItemId, pdm_protocol::BranchId)> = t
            .asks
            .iter()
            .filter(|(f, _, _)| !self.pdm.tree_work.contains_key(f))
            .cloned()
            .collect();
        for (f, item, branch) in asks {
            self.pdm.tree_work.insert(f.clone(), None);
            let Some(w) = self.pdm.worker.as_mut() else {
                return;
            };
            let away = f.clone();
            w.with_client(
                move |c| {
                    Box::pin(async move {
                        let r = c.has_work(item, branch).await;
                        // differing only by what shows, as a save said: no work
                        let shown = crate::pdm_link::cache::only_shown_saved(&f);
                        Box::new(move |s: &mut AppState| {
                            // not read is said and holds the Commit back,
                            // never taken as no work
                            let w = r.map(|w| w && !shown).map_err(|e| {
                                log::warn!(
                                    "{PDM}: whether {} has work not committed was not read: {e}",
                                    f.display()
                                );
                                crate::pdm_state::say(&e)
                            });
                            s.pdm_tree_worked(f, w);
                        }) as crate::pdm_worker::Apply
                    })
                },
                // offline: said, and asked again once online
                move |s| {
                    s.pdm_tree_worked(away, Err(words::IMBREX_IS_OFFLINE.into()));
                },
            );
        }
    }

    /// What the store said of the work in the working copy at `f`, or why
    /// it said nothing: the tree read again with it.
    fn pdm_tree_worked(&mut self, f: PathBuf, work: Result<bool, Text>) {
        self.pdm.tree_work.insert(f, Some(work));
        if let Some(t) = self.pdm.tree.as_mut() {
            t.read_from.clear();
        }
    }

    /// The working copies whose work was not read, asked again (Imbrex
    /// online again, the Commit asked for again): the tree read again,
    /// which asks.
    pub(crate) fn pdm_tree_ask_work_again(&mut self) {
        self.pdm.tree_work.retain(|_, w| !matches!(w, Some(Err(_))));
        // and the open working copies' saved work not read
        let docs: Vec<(DocId, PathBuf)> = self
            .pdm
            .docs
            .work_unread
            .iter()
            .map(|(d, (f, _))| (*d, f.clone()))
            .collect();
        for (d, f) in docs {
            self.pdm_ask_saved_work(d, f);
        }
        if let Some(t) = self.pdm.tree.as_mut().filter(|t| !t.running) {
            t.read_from.clear();
        }
    }

    /// The tree of `doc` and the texts of its rows' fields.
    fn pdm_tree_read(
        &self,
        doc: DocId,
        project: ProjectId,
        commit: bool,
    ) -> Option<(Tree, Vec<(String, String)>)> {
        // an assembly's components, or a drawing's models
        let drawing = self.pdm_drawing(doc);
        let assembly = match drawing {
            Some(e) if e.drawing.models.is_empty() => return None,
            Some(_) => None,
            None => {
                let a = self.doc(doc)?.state.assembly.as_ref()?;
                if a.components.is_empty() {
                    return None;
                }
                Some(a)
            }
        };
        let read_from = self.pdm_tree_source(doc)?;
        let label = self.pdm_doc_label(doc).unwrap_or_default();
        let number = self
            .pdm_props(doc)
            .map(|p| p.part_number)
            .unwrap_or_default();
        // a Commit's top: its item, committed where it changed
        let link = commit.then(|| self.pdm_link(doc).cloned()).flatten();
        let goes = match &link {
            Some(l) if self.pdm_has_changes(doc) => Goes::Commit(l.item),
            Some(l) => Goes::Kept(l.item),
            None if commit => return None,
            None => Goes::New,
        };
        let mut r = Reader {
            s: self,
            tree: Tree {
                top: doc,
                project,
                items: vec![Item {
                    file: self.pdm_doc_path(doc),
                    label: label.clone(),
                    kind: if drawing.is_some() {
                        ItemKind::Drawing
                    } else {
                        ItemKind::Assembly
                    },
                    goes,
                    project: None,
                    parent: None,
                    uses: vec![],
                    after: vec![],
                    number_was: number.clone(),
                    scripted: false,
                    configurations: vec![],
                    bodies: Bodies::default(),
                    doc: Some(doc),
                    opened: false,
                    state: State::Pending,
                    // an assembly's components on files Imbrex holds:
                    // pointed at their versions as it goes; a
                    // drawing's models are their open documents, which follow
                    // their own Adds
                    followed: false,
                    link,
                    left: false,
                    version: None,
                    id: None,
                    bytes: 0,
                }],
                rows: vec![Row {
                    item: 0,
                    depth: 0,
                    count: 1,
                }],
                folded: BTreeSet::new(),
                hide_unchanged: false,
                running: false,
                waited: None,
                moved: vec![],
                held: vec![],
                held_for: vec![],
                asking: 0,
                read_from,
                early: vec![],
                early_read: 0,
                commit,
                picked: None,
                keep_locks: true,
                asks: vec![],
                unread: vec![],
                accepting: BTreeSet::new(),
                home: None,
                started: None,
            },
            texts: vec![(title_key(0), label), (number_key(0), number)],
            uids: vec![],
            copies: vec![],
        };
        match (drawing, assembly) {
            (Some(e), _) => r.models(e),
            (None, Some(a)) => {
                let uses = top_uses(a);
                r.uses(&uses, &a.parts, 0, 1);
            }
            (None, None) => return None,
        }
        r.order_copies();
        let mut tree = r.tree;
        // one locked here that uses a new item names its copy: committed
        if commit {
            for i in 0..tree.items.len() {
                let it = &tree.items[i];
                let editing = it.link.as_ref().is_some_and(|l| l.editing);
                if let Goes::Kept(item) = it.goes
                    && editing
                    && it.uses.iter().any(|&u| tree.items[u].goes == Goes::New)
                {
                    tree.items[i].goes = Goes::Commit(item);
                }
            }
        }
        Some((tree, r.texts))
    }

    /// What the tree of `top` is read from, to know when to read it again:
    /// each use's or model's file and whether it was found, at every depth.
    fn pdm_tree_source(&self, top: DocId) -> Option<Vec<(Option<PathBuf>, bool)>> {
        let mut out = vec![];
        match self.pdm_drawing(top) {
            Some(e) => {
                for link in &e.drawing.models {
                    let d = self.pdm_tree_model_doc(e, link);
                    let path = d
                        .and_then(|d| d.state.path.clone())
                        .or_else(|| link.path.as_ref().map(PathBuf::from));
                    out.push((path, !d.is_some_and(model_ready)));
                    if let Some(a) = d
                        .filter(|d| model_ready(d))
                        .and_then(|d| d.state.assembly.as_ref())
                    {
                        fingerprint(&top_uses(a), &mut out, 1);
                    }
                }
            }
            None => {
                let a = self.doc(top)?.state.assembly.as_ref()?;
                fingerprint(&top_uses(a), &mut out, 0);
            }
        }
        Some(out)
    }

    /// The tree read again where what it was read from changed (a part
    /// located): what was typed and chosen kept by file.
    pub(crate) fn pdm_tree_reread(&mut self) {
        let Some(t) = self.pdm.tree.as_ref() else {
            return;
        };
        // once anything went, the assemblies use the added items' new files:
        // read again, the tree would lose what went and what was refused
        if t.running || t.items.iter().any(|it| it.state != State::Pending) {
            return;
        }
        let Some(now) = self.pdm_tree_source(t.top) else {
            return;
        };
        if now == t.read_from {
            return;
        }
        let (top, project, commit) = (t.top, t.project, t.commit);
        let Some((mut new, texts)) = self.pdm_tree_read(top, project, commit) else {
            return;
        };
        let Some(old) = self.pdm.tree.take() else {
            return;
        };
        let typed = |i: usize, s: &AppState| {
            (
                s.pdm.view.text(&title_key(i)).to_owned(),
                s.pdm.view.text(&number_key(i)).to_owned(),
                s.pdm.view.text(&note_key(i)).to_owned(),
            )
        };
        let mut keep = vec![];
        for (j, it) in new.items.iter_mut().enumerate() {
            let was = old.items.iter().position(|o| match (&o.file, &it.file) {
                (Some(a), Some(b)) => same_path(a, b),
                (None, None) => o.label == it.label,
                _ => false,
            });
            if let Some(i) = was {
                it.project = old.items[i].project;
                it.left = old.items[i].left && matches!(it.goes, Goes::Commit(_));
                // a new row Imbrex holds already takes
                // the item's words, not what was typed for a new one
                if old.items[i].goes.item().is_some() == it.goes.item().is_some() {
                    keep.push((j, typed(i, self)));
                }
                if old.picked == Some(i) {
                    new.picked = Some(j);
                }
            }
        }
        // notes of items no longer in it not carried onto others
        for i in 0..old.items.len() {
            self.pdm.view.texts.remove(&note_key(i));
        }
        for (k, v) in texts {
            self.pdm.view.texts.insert(k, v);
        }
        for (j, (title, number, note)) in keep {
            self.pdm.view.texts.insert(title_key(j), title);
            // a script's number is as it reads now, never as it was shown
            if !new.items[j].scripted {
                self.pdm.view.texts.insert(number_key(j), number);
            }
            if !note.is_empty() {
                self.pdm.view.texts.insert(note_key(j), note);
            }
        }
        new.folded = old.folded;
        new.hide_unchanged = old.hide_unchanged;
        new.early = old.early;
        new.early_read = old.early_read;
        new.keep_locks = old.keep_locks;
        mark_early(&mut new);
        self.pdm.tree = Some(new);
        self.pdm_tree_check_numbers();
        self.pdm_tree_check_uids();
        self.pdm_tree_ask_work();
    }

    /// The fields Tab goes through: each new row's title, then its part
    /// number, as the rows are drawn.
    pub(crate) fn pdm_tree_fields(&self) -> Vec<String> {
        let Some(t) = self.pdm.tree.as_ref() else {
            return vec![];
        };
        let mut seen = BTreeSet::new();
        let mut out = vec![];
        if t.commit {
            out.push(MESSAGE.to_owned());
        }
        for r in t.shown_rows() {
            let row = &t.rows[r];
            let it = &t.items[row.item];
            if matches!(it.goes, Goes::New) && it.state != State::Added && seen.insert(row.item) {
                out.push(title_key(row.item));
                if !it.scripted {
                    out.push(number_key(row.item));
                }
            } else if t.goes_now(row.item)
                && !it.scripted
                && it.state != State::Added
                && seen.insert(row.item)
            {
                out.push(number_key(row.item));
            }
        }
        if let Some(i) = t.picked {
            out.push(note_key(i));
        }
        out
    }

    /// What an item in Imbrex already says on its row: the version its
    /// assembly uses, as it is (`Rev A, as it is`).
    pub(crate) fn pdm_tree_kept_words(&self, i: usize) -> String {
        let Some(t) = self.pdm.tree.as_ref() else {
            return String::new();
        };
        let it = &t.items[i];
        // its file in the cache, or the copy a file that went became, as
        // the tree was read: never a file read as the dialog draws
        let v = it.link.as_ref().and_then(|l| {
            self.pdm
                .details
                .get(&l.item)
                .and_then(|d| d.version(l.version))
                .cloned()
        });
        // a Commit's working copy locked here with nothing to commit
        let editing = it.link.as_ref().is_some_and(|l| l.editing);
        match v {
            Some(v) if t.commit && editing => words::vn_no_changes(v.number).to_string(),
            Some(v) => match v.revisions.iter().max_by_key(|r| r.at) {
                Some(r) => words::rev_label_as_it_is(&r.label).to_string(),
                None => words::vn_as_it_is(v.number).to_string(),
            },
            None => words::AS_IT_IS.text().to_owned(),
        }
    }

    /// What a changed item says on its row before it goes: the version it
    /// will be and how much changed (`v5 · 3 changes`); work saved before
    /// and not open here, the undo history knowing none of it, says so.
    pub(crate) fn pdm_tree_commit_words(&self, i: usize) -> String {
        let Some(t) = self.pdm.tree.as_ref() else {
            return String::new();
        };
        let it = &t.items[i];
        let next = it
            .goes
            .item()
            .and_then(|item| self.pdm.details.get(&item))
            .and_then(|d| d.versions.iter().map(|v| v.number).max())
            .map(|n| n + 1);
        let doc = it
            .doc
            .or_else(|| it.file.as_deref().and_then(|f| self.pdm_tree_open_doc(f)));
        let changes = match doc.map(|d| self.pdm_changes(d).len()) {
            Some(n) if n > 0 => words::count_changes(n),
            _ => words::SAVED_CHANGES.into(),
        };
        match next {
            Some(v) => words::vn_changes(changes, v).to_string(),
            None => words::new_version_changes(changes).to_string(),
        }
    }

    /// The part number a new item goes with: typed, else its model's.
    fn pdm_tree_number(&self, i: usize) -> String {
        self.pdm.view.text(&number_key(i)).trim().to_owned()
    }

    /// Item `i`'s document open here, a part's or an assembly's.
    fn pdm_tree_doc_open(&self, i: usize) -> Option<DocId> {
        let it = self.pdm.tree.as_ref()?.items.get(i)?;
        it.doc
            .or_else(|| it.file.as_deref().and_then(|f| self.pdm_tree_open_doc(f)))
            .filter(|d| self.doc(*d).is_some())
    }

    /// The part numbers new item `i` gives as it goes (an item and each of
    /// its configurations has one of its own, checked before anything is
    /// sent): with one configuration its own, as typed; with several each
    /// one's, one that takes the part's own taking the number typed. A
    /// number empty is none; a configuration whose number the part did not
    /// say is left out. Open here, its bodies' too while the number they
    /// are made from stands, as the server reads them.
    pub(crate) fn pdm_tree_gives(&self, i: usize) -> Vec<pdm_protocol::GivenNumber> {
        use pdm_protocol::GivenNumber;
        let Some(it) = self.pdm.tree.as_ref().and_then(|t| t.items.get(i)) else {
            return vec![];
        };
        let typed = self.pdm_tree_number(i);
        let was = it.number_was.trim();
        let given = |configuration: Option<String>, number: &str| GivenNumber {
            number: number.trim().to_owned(),
            configuration,
            body: None,
        };
        if let Some(doc) = self.pdm_tree_doc_open(i) {
            let mut m = self.pdm_numbers_manifest(doc);
            // a number left as it was goes as the model has it now, as
            // `pdm_tree_send` sends it
            if typed != was {
                m.part_number = Some(typed.clone()).filter(|n| !n.is_empty());
                // a configuration that takes the model's number takes the
                // one typed, as it will once that goes into the model: its
                // number as shown was the model's before it
                if let Some(d) = self.doc(doc) {
                    for c in &mut m.configurations {
                        let own = d
                            .configurations()
                            .iter()
                            .find(|o| o.id.0 == c.id)
                            .and_then(|o| o.properties.get("part_number"))
                            .is_some_and(|n| !n.trim().is_empty());
                        if !own {
                            c.part_number = None;
                            c.properties.remove("part_number");
                        }
                    }
                }
            }
            let mut out: Vec<GivenNumber> = m
                .numbers_each()
                .into_iter()
                .map(|(c, n)| given(c.map(str::to_owned), n))
                .collect();
            if typed == was {
                out.extend(m.numbers().into_iter().filter(|g| g.body.is_some()));
            }
            return out;
        }
        // its bodies' numbers as its file says, while the number they are
        // made from stands
        let bodies = if typed == was {
            it.bodies.given.clone()
        } else {
            vec![]
        };
        if it.configurations.len() < 2 {
            let mut out = vec![given(None, &typed)];
            out.extend(bodies);
            return out;
        }
        let said: Vec<GivenNumber> = it
            .configurations
            .iter()
            .filter_map(|(name, n)| {
                let n = n.as_deref()?.trim();
                let n = if n == was { typed.as_str() } else { n };
                Some(given(Some(name.clone()), n))
            })
            .collect();
        // none said (a file from before they were kept): its own, as typed
        let mut out = if said.is_empty() {
            vec![given(None, &typed)]
        } else {
            said
        };
        out.extend(bodies);
        out
    }

    /// The numbers of every item still to go, new or committed, each with its
    /// item: what the review checks (a commit is checked as an Add is).
    fn pdm_tree_all_gives(&self) -> Vec<(usize, pdm_protocol::GivenNumber)> {
        let Some(t) = self.pdm.tree.as_ref() else {
            return vec![];
        };
        t.items
            .iter()
            .enumerate()
            .filter(|(i, it)| t.goes_now(*i) && it.state != State::Added)
            .flat_map(|(i, _)| self.pdm_tree_gives(i).into_iter().map(move |g| (i, g)))
            .collect()
    }

    /// Whether item `i`'s number field is ringed: a number of it none, one
    /// of `bad` (`pdm_tree_bad_numbers`), or its bodies of different
    /// shapes given one (`pdm_tree_clashes`).
    pub(crate) fn pdm_tree_row_bad(&self, i: usize, bad: &BTreeSet<String>) -> bool {
        self.pdm_tree_gives(i).iter().any(|g| {
            (g.body.is_none() && g.number.is_empty())
                || (known(&g.number) && bad.contains(&pdm_protocol::number_key(&g.number)))
        }) || self.pdm_tree_clashes(i).is_some()
    }

    /// Why item `i`'s bodies of different shapes share a part number, while
    /// the number they are made from stands, read from the part open (out
    /// of sight too, `Item::bodies`).
    fn pdm_tree_clashes(&self, i: usize) -> Option<Text> {
        let it = self.pdm.tree.as_ref()?.items.get(i)?;
        if self.pdm_tree_number(i) != it.number_was.trim() {
            return None;
        }
        match self.pdm_tree_doc_open(i).and_then(|d| self.doc(d)) {
            Some(d) => crate::app_state::body_numbers::release_refused(d),
            // not open: as its file kept them
            None => it
                .bodies
                .checks
                .as_ref()
                .and_then(crate::app_state::body_numbers::refused_by),
        }
    }

    /// What item `i`'s number `g` is called: its title, then its
    /// configuration's name.
    fn pdm_tree_named(&self, i: usize, g: &pdm_protocol::GivenNumber) -> Text {
        let title = self.pdm.view.text(&title_key(i)).trim().to_owned();
        match &g.configuration {
            Some(c) => crate::pdm_release::item_configuration(&title, c),
            None => Text::verbatim(title),
        }
    }

    /// Who holds the part numbers of the items that go, asked of Imbrex
    /// once for all: their configurations' and bodies' too, as the server
    /// checks them. A committed item's own holding is told apart from the
    /// answer (`pdm_tree_held`).
    pub(crate) fn pdm_tree_check_numbers(&mut self) {
        if self.pdm.tree.is_none() {
            return;
        }
        let mut numbers: Vec<String> = vec![];
        for (_, g) in self.pdm_tree_all_gives() {
            if known(&g.number)
                && !numbers
                    .iter()
                    .any(|n| pdm_protocol::number_key(n) == pdm_protocol::number_key(&g.number))
            {
                numbers.push(g.number);
            }
        }
        if numbers.is_empty() || !self.pdm.online() {
            if let Some(t) = self.pdm.tree.as_mut() {
                t.held.clear();
                t.held_for = numbers;
            }
            return;
        }
        let asked = numbers.clone();
        if self.pdm.worker.is_none() {
            return;
        }
        if let Some(t) = self.pdm.tree.as_mut() {
            t.asking += 1;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                Box::pin(async move {
                    let r = c
                        .call::<pdm_protocol::methods::NumbersHeld>(
                            &pdm_protocol::methods::HeldNumbers {
                                numbers,
                                item: None,
                            },
                        )
                        .await;
                    Box::new(move |s: &mut AppState| {
                        let Some(t) = s.pdm.tree.as_mut() else {
                            return;
                        };
                        // not answered (offline, a failure): the server
                        // says the rest as each goes
                        t.asking = t.asking.saturating_sub(1);
                        match r {
                            Ok(held) => {
                                t.held = held;
                                t.held_for = asked;
                            }
                            Err(e) => {
                                log::warn!("{PDM}: who holds the part numbers not read: {e}")
                            }
                        }
                    }) as crate::pdm_worker::Apply
                })
            },
            // no connection: nothing asked, nothing to wait for
            |s: &mut AppState| {
                if let Some(t) = s.pdm.tree.as_mut() {
                    t.asking = t.asking.saturating_sub(1);
                }
            },
        );
    }

    /// The numbers another item holds among those of the items that go, as
    /// typed now: an item being committed holds its own already, which is
    /// no other's.
    pub(crate) fn pdm_tree_held(&self) -> Vec<String> {
        let Some(t) = self.pdm.tree.as_ref() else {
            return vec![];
        };
        let mut out: Vec<String> = vec![];
        for (i, g) in self.pdm_tree_all_gives() {
            if !known(&g.number) {
                continue;
            }
            let k = pdm_protocol::number_key(&g.number);
            let own = t.items[i].goes.item();
            if t.held
                .iter()
                .any(|h| pdm_protocol::number_key(&h.number) == k && Some(h.item) != own)
                && !out.iter().any(|o| pdm_protocol::number_key(o) == k)
            {
                out.push(g.number);
            }
        }
        out
    }

    /// The part numbers whose fields are ringed: one another item holds,
    /// one two new items give, or one an item's configurations share; by
    /// `number_key`, worked out once a draw.
    pub(crate) fn pdm_tree_bad_numbers(&self) -> BTreeSet<String> {
        let Some(t) = self.pdm.tree.as_ref() else {
            return BTreeSet::new();
        };
        let gives = self.pdm_tree_all_gives();
        let shared = t.items.iter().enumerate().flat_map(|(i, _)| {
            pdm_protocol::shared_numbers_of(gives.iter().filter_map(|(j, g)| {
                (*j == i && g.body.is_none() && known(&g.number))
                    .then_some((g.configuration.as_deref()?, g.number.as_str()))
            }))
            .into_iter()
            .map(|sh| pdm_protocol::number_key(&sh.number))
        });
        self.pdm_tree_held()
            .iter()
            .map(|h| pdm_protocol::number_key(h))
            .chain(
                self.pdm_tree_twice()
                    .iter()
                    .map(|(_, _, n)| pdm_protocol::number_key(n)),
            )
            .chain(shared.collect::<Vec<_>>())
            .collect()
    }

    /// Two new items, or their configurations or bodies, given one part
    /// number: what each is called and the number.
    fn pdm_tree_twice(&self) -> Vec<(Text, Text, String)> {
        let mut seen: Vec<(String, usize, Text)> = vec![];
        let mut out = vec![];
        for (i, g) in self.pdm_tree_all_gives() {
            if !known(&g.number) {
                continue;
            }
            let k = pdm_protocol::number_key(&g.number);
            match seen.iter().find(|(s, _, _)| *s == k) {
                // one item's own configurations and bodies are its own
                // check's
                Some((_, j, _)) if *j == i => {}
                Some((_, _, a)) => out.push((a.clone(), self.pdm_tree_named(i, &g), g.number)),
                None => seen.push((k, i, self.pdm_tree_named(i, &g))),
            }
        }
        out
    }

    /// What keeps the tree from going, said above its buttons and in the
    /// greyed button's tooltip; none: it can go.
    pub(crate) fn pdm_tree_blocker(&self) -> Option<Text> {
        let t = self.pdm.tree.as_ref()?;
        if t.running {
            return None;
        }
        if let Some(why) = self.pdm_tree_blocker_early() {
            return Some(why);
        }
        self.pdm_tree_numbers_blocker(t)
    }

    /// Go to Configurations is offered: what keeps the
    /// tree from going is its part numbers, and some item's configurations
    /// have none or share one. The item it goes to.
    pub(crate) fn pdm_tree_configurations_offer(&self) -> Option<usize> {
        let t = self.pdm.tree.as_ref()?;
        if t.running || self.pdm_tree_blocker_early().is_some() {
            return None;
        }
        self.pdm_tree_configurations_stopped().first().copied()
    }

    /// What keeps the tree from going before its part numbers are looked
    /// at: parts still being read, a Commit's reading, a part not found, a
    /// new item with no title.
    fn pdm_tree_blocker_early(&self) -> Option<Text> {
        let t = self.pdm.tree.as_ref()?;
        // a drawing's models, and parts of several bodies whose files kept
        // no checks, still being read: said as a count with a bar
        // (`pdm_tree_checking`), the button's tooltip saying it too
        if let Some(words) = self.pdm_tree_checking_words() {
            return Some(words);
        }
        // a Commit's: what changed asked of the store, something to go, and
        // a message for the versions that take it
        if t.commit {
            if let Some((_, asked, _)) = t.asks.first() {
                let name = t
                    .items
                    .iter()
                    .find(|it| it.goes.item() == Some(*asked))
                    .map(|it| it.label.clone())
                    .unwrap_or_default();
                return Some(words::reading_what_changed_in_name(&name));
            }
            // not read: it may have changed, so nothing goes without it
            if let Some((f, why)) = t.unread.first() {
                let name = t
                    .items
                    .iter()
                    .find(|it| it.file.as_deref().is_some_and(|x| same_path(x, f)))
                    .map(|it| it.label.clone())
                    .unwrap_or_default();
                // offline, it is read again as Imbrex comes back; else a
                // Commit asked for again asks again
                return Some(if self.pdm.online() {
                    words::could_not_read_whether_name_changed(&name, why.clone())
                } else {
                    words::could_not_read_whether_name_offline(&name, why.clone())
                });
            }
            if t.commit_count() == 0 && t.new_count() == 0 {
                return Some(words::NOTHING_TO_COMMIT_NO_CHANGES_SINCE.into());
            }
        }
        // a part not found: located, or taken out of what uses it, first
        if let Some(it) = t.items.iter().find(|it| it.goes == Goes::Missing) {
            let user = it
                .parent
                .map(|p| self.pdm.view.text(&title_key(p)).trim().to_owned())
                .unwrap_or_default();
            return Some(words::label_cannot_be_found_on_this(&it.label, &user));
        }
        for (i, it) in t.items.iter().enumerate() {
            if matches!(it.goes, Goes::New)
                && it.state != State::Added
                && self.pdm.view.text(&title_key(i)).trim().is_empty()
            {
                return Some(words::GIVE_EACH_NEW_ITEM_A_TITLE.into());
            }
        }
        None
    }

    /// What keeps the tree from going in its part numbers.
    fn pdm_tree_numbers_blocker(&self, t: &Tree) -> Option<Text> {
        // every new item and each of its configurations has a part number
        // of its own, checked before anything is sent: an item with none cannot be found by its number in
        // Imbrex, and one another has is refused
        // a body an assembly uses on its own that its part says is a piece
        // of it has no part number
        for i in 0..t.items.len() {
            if !t.goes_now(i) || t.items[i].state == State::Added {
                continue;
            }
            let Some(a) = self
                .pdm_tree_doc_open(i)
                .and_then(|d| self.doc(d))
                .and_then(|d| d.state.assembly.as_ref())
            else {
                continue;
            };
            if let Some(c) = a.components.iter().find(|c| c.piece && !c.out()) {
                let title = self.pdm.view.text(&title_key(i)).trim().to_owned();
                return Some(words::make_body_of_part_its_own(
                    &c.label,
                    &c.part.label,
                    &title,
                ));
            }
        }
        let gives = self.pdm_tree_all_gives();
        let (scripts, blank): (Vec<_>, Vec<_>) = gives
            .iter()
            .filter(|(_, g)| g.body.is_none() && g.number.is_empty())
            .partition(|(i, _)| t.items[*i].scripted);
        let blank: Vec<Text> = blank
            .into_iter()
            .map(|(i, g)| self.pdm_tree_named(*i, g))
            .collect();
        if let Some(why) = crate::pdm_release::numbers_needed_said(&blank) {
            return Some(why);
        }
        // an algorithmic part's is given in its script
        let scripts: Vec<&str> = scripts
            .into_iter()
            .map(|(i, _)| self.pdm.view.text(&title_key(*i)).trim())
            .collect();
        if let Some(why) = crate::pdm_release::base_numbers_needed_said(&scripts) {
            return Some(why);
        }
        // every item whose configurations share a number is named, not
        // only the first; one alone says which share
        // which number
        let mut sharing: Vec<(usize, pdm_protocol::SharedNumber)> = vec![];
        for (i, it) in t.items.iter().enumerate() {
            if !t.goes_now(i) || it.state == State::Added {
                continue;
            }
            let shared = pdm_protocol::shared_numbers_of(gives.iter().filter_map(|(j, g)| {
                (*j == i && g.body.is_none() && known(&g.number))
                    .then_some((g.configuration.as_deref()?, g.number.as_str()))
            }));
            if let Some(sh) = shared.into_iter().next() {
                sharing.push((i, sh));
            }
        }
        match sharing.as_slice() {
            [] => {}
            [(i, sh)] => {
                let title = self.pdm.view.text(&title_key(*i)).trim().to_owned();
                return Some(crate::pdm_release::configurations_share_said(
                    &title,
                    &sh.configurations,
                    &sh.number,
                ));
            }
            many => {
                let titles: Vec<String> = many
                    .iter()
                    .map(|(i, _)| self.pdm.view.text(&title_key(*i)).trim().to_owned())
                    .collect();
                return Some(words::give_each_configuration_its_own(
                    cad_words::few_names_text(&titles),
                ));
            }
        }
        for (i, it) in t.items.iter().enumerate() {
            if !t.goes_now(i) || it.state == State::Added {
                continue;
            }
            // bodies of different shapes on one number, while the number
            // they are made from stands
            if let Some(why) = self.pdm_tree_clashes(i) {
                let title = self.pdm.view.text(&title_key(i)).trim().to_owned();
                return Some(crate::pdm_release::bodies_share_said(&title, why));
            }
        }
        if t.asking > 0 {
            return Some(ASKING_NUMBERS.into());
        }
        let held = self.pdm_tree_held();
        if !held.is_empty() {
            let held: Vec<&str> = held.iter().map(String::as_str).collect();
            return Some(crate::pdm_release::held_said(&held));
        }
        if let Some((a, b, n)) = self.pdm_tree_twice().into_iter().next() {
            return Some(words::a_and_b_are_both_given(a, b, &n));
        }
        // a sketch or a tool open in one that goes is accepted as its turn
        // comes, never refused: its row says so
        None
    }

    /// What is open in item `i`'s document that is accepted as its turn
    /// comes ("Sketch2 will be accepted").
    pub(crate) fn pdm_tree_open_work(&self, i: usize) -> Option<Text> {
        let t = self.pdm.tree.as_ref()?;
        let it = t.items.get(i)?;
        if !t.goes_now(i) || it.state == State::Added {
            return None;
        }
        let doc = match &it.file {
            Some(f) if it.doc.is_none() => self.pdm_tree_open_doc(f),
            _ => it.doc,
        }?;
        self.pdm_open_work(doc)
    }

    /// A Commit's message not written, where a version would go without
    /// one: said on the greyed button, not as an error before anything was
    /// typed.
    pub(crate) fn pdm_tree_unsaid(&self) -> Option<Text> {
        let t = self.pdm.tree.as_ref()?;
        if !t.commit || t.running {
            return None;
        }
        let unsaid = t.items.iter().enumerate().any(|(i, it)| {
            matches!(it.goes, Goes::Commit(_))
                && !it.left
                && it.state != State::Added
                && self.pdm.view.text(&note_key(i)).trim().is_empty()
        });
        (unsaid && self.pdm.view.text(MESSAGE).trim().is_empty())
            .then(|| words::WRITE_A_COMMIT_MESSAGE_EACH.into())
    }

    /// The document open here of file `f`, in a tab or out of sight.
    /// A drawing's model's document: the one the drawing shows, else one
    /// open on its file (the tree's, out of sight).
    fn pdm_tree_model_doc(
        &self,
        e: &crate::drawing_edit::DrawingEditor,
        link: &cad_drawing::model::ModelLink,
    ) -> Option<&crate::app_state::OpenDocument> {
        e.models
            .get(&link.id)
            .filter(|m| !m.missing)
            .and_then(|m| self.doc(m.doc))
            .or_else(|| {
                let p = PathBuf::from(link.path.as_deref()?);
                self.pdm_tree_open_doc(&p).and_then(|d| self.doc(d))
            })
    }

    /// Go to Configurations: the dialog closed as Cancel
    /// closes it, what was typed in it kept, and item `item` (else the first
    /// its configurations' numbers stop) shown in its tab, opened if it is
    /// not, with its Configurations panel and table.
    fn pdm_tree_go_configurations(&mut self, item: Option<usize>) -> Result<(), Text> {
        let Some(t) = self.pdm.tree.as_ref() else {
            return Ok(());
        };
        let i = item
            .or_else(|| self.pdm_tree_configurations_stopped().first().copied())
            .ok_or(Text::from(words::NO_PARTS_CONFIGURATIONS_NEED_A))?;
        let path = self.pdm_tree_row_path(t, i);
        let shown = self
            .pdm_tree_doc_open(i)
            .and_then(|d| self.documents.iter().position(|x| x.id == d))
            .filter(|at| !self.documents[*at].background);
        let gone = t.running || t.items.iter().any(|it| it.state == State::Added);
        self.pdm_tree_keep_typed();
        let v = &mut self.pdm.view;
        v.popover = None;
        v.field = None;
        v.dialog = None;
        v.dialog_error = None;
        // shown before the tree lets go, so a part it opened out of sight
        // stays open as the user's
        match (shown, path) {
            (Some(at), _) => {
                self.show_part(at);
                self.show_configurations_for_numbers();
            }
            (None, Some(path)) => {
                self.files.configurations_after = Some(path.clone());
                self.open_path(path.clone())?;
                // open already (out of sight): shown now
                if let Some(at) = self.documents.iter().position(|d| {
                    !d.background && d.state.path.as_deref().is_some_and(|p| same_path(p, &path))
                }) && self.active_document == Some(at)
                {
                    self.files.configurations_after = None;
                    self.show_configurations_for_numbers();
                }
            }
            (None, None) => return Err(words::THAT_PART_HAS_NO_FILE.into()),
        }
        if !gone {
            self.pdm_tree_drop();
        }
        Ok(())
    }

    /// The items whose configurations' part numbers keep the tree from
    /// going: those with one that has none first, as the
    /// blocker says them first, then those with several sharing one.
    pub(crate) fn pdm_tree_configurations_stopped(&self) -> Vec<usize> {
        let Some(t) = self.pdm.tree.as_ref() else {
            return vec![];
        };
        let gives = self.pdm_tree_all_gives();
        let (mut blank, mut shared): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
        for (i, it) in t.items.iter().enumerate() {
            if !t.goes_now(i) || it.state == State::Added {
                continue;
            }
            let mine = || gives.iter().filter(|(j, g)| *j == i && g.body.is_none());
            if mine().any(|(_, g)| g.configuration.is_some() && g.number.is_empty()) {
                blank.push(i);
            } else if !pdm_protocol::shared_numbers_of(mine().filter_map(|(_, g)| {
                known(&g.number).then_some((g.configuration.as_deref()?, g.number.as_str()))
            }))
            .is_empty()
            {
                shared.push(i);
            }
        }
        blank.extend(shared);
        blank
    }

    /// The file of row `i` of `tree`: the top's from its document where the
    /// tree has none for it.
    fn pdm_tree_row_path(&self, tree: &Tree, i: usize) -> Option<PathBuf> {
        let it = tree.items.get(i)?;
        it.file
            .clone()
            .or_else(|| (i == 0).then(|| self.pdm_doc_path(tree.top)).flatten())
    }

    /// What was typed on each row, kept by its file as the dialog closes
    /// with nothing gone, for the next Add this session.
    pub(crate) fn pdm_tree_keep_typed(&mut self) {
        let Some(t) = self.pdm.tree.as_ref() else {
            return;
        };
        let mut kept = vec![];
        for (i, it) in t.items.iter().enumerate() {
            if it.state == State::Added || !matches!(it.goes, Goes::New | Goes::Commit(_)) {
                continue;
            }
            let Some(path) = self.pdm_tree_row_path(t, i) else {
                continue;
            };
            let typed = Typed {
                label_was: it.label.clone(),
                title: self.pdm.view.text(&title_key(i)).to_owned(),
                number_was: it.number_was.clone(),
                number: self.pdm.view.text(&number_key(i)).to_owned(),
                note: self.pdm.view.text(&note_key(i)).to_owned(),
                project: if i == 0 { Some(t.project) } else { it.project },
            };
            // nothing typed over: nothing to give back
            if typed.title == typed.label_was
                && typed.number == typed.number_was
                && typed.note.is_empty()
                && typed.project.is_none()
            {
                continue;
            }
            kept.push((path, typed));
        }
        let commit = t.commit.then_some(t.top);
        self.pdm.tree_typed.extend(kept);
        if let Some(top) = commit {
            self.pdm_keep_message(Some(top));
        }
    }

    /// The message typed in the Commit of `doc` (none: Commit All), kept as
    /// its dialog closes before it went.
    pub(crate) fn pdm_keep_message(&mut self, doc: Option<DocId>) {
        let typed = self.pdm.view.text(MESSAGE).trim().to_owned();
        if !typed.is_empty() {
            self.pdm.message_typed.insert(doc, typed);
        }
    }

    /// The message a Commit of `doc` opens with: the one typed before, where
    /// it closed before it went.
    pub(crate) fn pdm_message_kept(&mut self, doc: Option<DocId>) -> Option<String> {
        self.pdm.message_typed.remove(&doc)
    }

    /// The tree let go of (its dialog closed before anything went, or
    /// another's read): what it opened out of sight closed.
    pub(crate) fn pdm_tree_drop(&mut self) {
        self.pdm_tree_close(true);
        self.pdm.tree = None;
    }

    /// Whether `doc` is still open: a part's or assembly's document, or a
    /// drawing.
    fn pdm_tree_has(&self, doc: DocId) -> bool {
        self.doc(doc).is_some() || self.pdm_drawing(doc).is_some()
    }

    /// The document open here of file `f`, for the dialog.
    pub(crate) fn pdm_tree_doc_of(&self, f: &Path) -> Option<DocId> {
        self.pdm_tree_open_doc(f)
    }

    fn pdm_tree_open_doc(&self, f: &Path) -> Option<DocId> {
        self.documents
            .iter()
            .find(|d| {
                d.opening.is_none() && d.state.path.as_deref().is_some_and(|p| same_path(p, f))
            })
            .map(|d| d.id)
    }

    /// Whether the file at `f` is being read or built here: opening, or
    /// open and loading or rebuilding. The files the tree opened out of
    /// sight to check, read and in all, while any is still being read
    /// ("Still reading" said nothing of how far, nor why). None: none
    /// being read.
    pub(crate) fn pdm_tree_checking(&self) -> Option<(usize, usize)> {
        let t = self.pdm.tree.as_ref().filter(|t| !t.running)?;
        let reading = t.early.iter().filter(|f| self.pdm_tree_reading(f)).count();
        (reading > 0).then(|| (t.early.len() - reading, t.early.len()))
    }

    /// [`Self::pdm_tree_checking`] said: a drawing's tree reads its
    /// models to list what they use, a part's or an assembly's its parts of
    /// several bodies to check their numbers.
    pub(crate) fn pdm_tree_checking_words(&self) -> Option<Text> {
        let (done, all) = self.pdm_tree_checking()?;
        let drawing = self
            .pdm
            .tree
            .as_ref()
            .is_some_and(|t| t.items.first().is_some_and(|i| i.kind == ItemKind::Drawing));
        Some(if drawing {
            words::reading_the_drawings_models_done(all, done)
        } else {
            words::checking_part_numbers_done_of(all, done)
        })
    }

    fn pdm_tree_reading(&self, f: &Path) -> bool {
        self.files.opening.iter().any(|p| same_path(p, f))
            || self.documents.iter().any(|d| {
                d.state.path.as_deref().is_some_and(|p| same_path(p, f)) && !model_ready(d)
            })
    }

    /// `pdm.dialog` while the tree's dialog is open: its rows' and
    /// buttons' actions.
    pub(crate) fn pdm_tree_command(&mut self, what: &str, args: &Value) -> Result<(), Text> {
        let item = args.get("item").and_then(Value::as_u64).map(|n| n as usize);
        match what {
            "go" | "retry" => self.pdm_tree_go(),
            // the configurations of the item its part numbers stop, where
            // they are given: the dialog closes, what was
            // typed in it kept for the next Add
            "configurations" => self.pdm_tree_go_configurations(item),
            "hide_unchanged" => {
                if let Some(t) = self.pdm.tree.as_mut() {
                    t.hide_unchanged = args
                        .get("value")
                        .and_then(Value::as_bool)
                        .unwrap_or(!t.hide_unchanged);
                }
                Ok(())
            }
            // a row going picked: its group under the tree (again: none)
            "pick" => {
                let Some(t) = self.pdm.tree.as_mut() else {
                    return Ok(());
                };
                let Some(i) = item.filter(|&i| i < t.items.len()) else {
                    t.picked = None;
                    return Ok(());
                };
                if !matches!(t.items[i].goes, Goes::New | Goes::Commit(_)) {
                    return Ok(());
                }
                t.picked = (t.picked != Some(i)).then_some(i);
                let (picked, doc, file) =
                    (t.picked == Some(i), t.items[i].doc, t.items[i].file.clone());
                // what changed in it, where its history does not say
                let doc = doc.or_else(|| file.and_then(|f| self.pdm_tree_open_doc(&f)));
                if let Some(doc) = doc
                    && picked
                {
                    self.pdm_want_working(doc);
                }
                Ok(())
            }
            // a changed item's box: left out of the commit, or back in
            "tick" => {
                let Some(t) = self.pdm.tree.as_mut() else {
                    return Ok(());
                };
                let i = item
                    .filter(|&i| i < t.items.len())
                    .ok_or(Text::from(words::SELECT_AN_ITEM))?;
                if t.running {
                    return Ok(());
                }
                if let Some(why) = t.fixed(i) {
                    return Err(why);
                }
                if !matches!(t.items[i].goes, Goes::Commit(_)) {
                    return Ok(());
                }
                let on = args
                    .get("value")
                    .and_then(Value::as_bool)
                    .unwrap_or(t.items[i].left);
                t.items[i].left = !on;
                Ok(())
            }
            "keep_locks" => {
                if let Some(t) = self.pdm.tree.as_mut() {
                    t.keep_locks = args
                        .get("value")
                        .and_then(Value::as_bool)
                        .unwrap_or(!t.keep_locks);
                }
                Ok(())
            }
            "fold" => {
                if let (Some(t), Some(i)) = (self.pdm.tree.as_mut(), item)
                    && !t.folded.remove(&i)
                {
                    t.folded.insert(i);
                }
                Ok(())
            }
            // {"project": id or name}, as the organisation's commands take
            "project" => {
                let project = args
                    .get("project")
                    .and_then(Value::as_str)
                    .and_then(|s| {
                        uuid::Uuid::parse_str(s).ok().map(ProjectId).or_else(|| {
                            self.pdm
                                .projects
                                .iter()
                                .find(|p| p.name.eq_ignore_ascii_case(s))
                                .map(|p| p.id)
                        })
                    })
                    .ok_or(Text::from(words::SELECT_A_PROJECT))?;
                let Some(t) = self.pdm.tree.as_mut() else {
                    return Ok(());
                };
                match item.unwrap_or(0) {
                    0 => t.project = project,
                    i if i < t.items.len() => {
                        // its assembly's project again: it follows it once more
                        let follows = t.items[i].parent.map(|p| t.project_of(p));
                        t.items[i].project = (follows != Some(project)).then_some(project);
                    }
                    _ => {}
                }
                Ok(())
            }
            // a part not found, located from the top assembly
            "locate" => {
                let Some(t) = self.pdm.tree.as_ref() else {
                    return Ok(());
                };
                let i = item.ok_or(Text::from(words::SELECT_THE_PART_TO_LOCATE))?;
                let (top, label) = (
                    t.top,
                    t.items
                        .get(i)
                        .map(|it| it.label.clone())
                        .unwrap_or_default(),
                );
                // a drawing's model
                if let Some(e) = self.pdm_drawing(top) {
                    let model = e
                        .drawing
                        .models
                        .iter()
                        .find(|l| {
                            l.label == label
                                && e.models
                                    .get(&l.id)
                                    .is_none_or(|m| m.missing || self.doc(m.doc).is_none())
                        })
                        .map(|l| l.id.0);
                    let Some(model) = model else {
                        return Err(words::label_is_found_already(&label));
                    };
                    let mut ask = json!({ "drawing": e.id.0, "model": model });
                    if let Some(p) = args.get("path") {
                        ask["path"] = p.clone();
                    }
                    self.run("drawing.locate_model", ask);
                    return Ok(());
                }
                let comp: Option<ObjectName> = self
                    .doc(top)
                    .and_then(|d| d.state.assembly.as_ref())
                    .and_then(|a| {
                        a.components
                            .iter()
                            .find(|c| c.part.missing && c.part.label == label)
                            .map(|c| c.name.clone())
                    });
                match comp {
                    Some(c) => {
                        // a path given (the harness) is taken, else a file
                        // panel asks
                        let mut ask = json!({ "component": c.0 });
                        if let Some(p) = args.get("path") {
                            ask["path"] = p.clone();
                        }
                        self.run("assembly.locate_part", ask);
                        Ok(())
                    }
                    None => Err(words::label_is_inside_a_sub_assembly(&label)),
                }
            }
            _ => Ok(()),
        }
    }

    /// Enter in a row's name or part number, `key`: adds, as a single
    /// part's Add does, once nothing keeps it from going; until then on to
    /// the next box with nothing in it. A Commit's never comes back: its
    /// key is ⌘↵.
    pub(crate) fn pdm_tree_enter(&mut self, key: &str) {
        if self.pdm.tree.as_ref().is_none_or(|t| t.commit) {
            return;
        }
        if self.pdm_tree_blocker().is_none() {
            self.pdm_enter();
            return;
        }
        let fields = self.pdm_tree_fields();
        let at = fields.iter().position(|f| f == key).unwrap_or_default();
        let next = fields[at..]
            .iter()
            .chain(&fields[..at])
            .find(|f| self.pdm.view.text(f).trim().is_empty())
            .cloned();
        if let Some(next) = next {
            self.pdm_focus(&next);
        }
    }

    /// Add (or Try Again): every new item not yet added goes, parts first.
    fn pdm_tree_go(&mut self) -> Result<(), Text> {
        self.pdm_commit_field();
        if let Some(why) = self.pdm_tree_blocker().or_else(|| self.pdm_tree_unsaid()) {
            return Err(why);
        }
        if !self.pdm.online() {
            return Err(cad_words::ui::pdm_docs::away_your_work_is_saved_add(
                self.pdm.away(),
            ));
        }
        let Some(t) = self.pdm.tree.as_mut() else {
            return Ok(());
        };
        if t.running {
            return Ok(());
        }
        for it in &mut t.items {
            if matches!(it.state, State::Refused(_) | State::Waits) {
                it.state = State::Pending;
            }
            // what the time left is worked out from: what goes this time
            it.bytes = match it.state {
                State::Added => 0,
                _ => it
                    .file
                    .as_deref()
                    .and_then(|f| std::fs::metadata(f).ok())
                    .map_or(0, |m| m.len()),
            };
        }
        t.started = Some(Instant::now());
        // accepted again as each comes; the tab it started from is kept
        // through Try Again, to show again once all went
        t.accepting.clear();
        t.running = true;
        self.pdm.view.dialog_error = None;
        self.pdm.view.field = None;
        self.pdm_tree_tick();
        Ok(())
    }

    /// The tree going on (each tick, and as an item lands): each item being
    /// opened is added once it is ready, and the next items whose parts have
    /// all gone open, a few at once. One whose sketch or
    /// tool is open goes alone, as its tab shows while it is accepted.
    pub(crate) fn pdm_tree_tick(&mut self) -> bool {
        let Some(t) = self.pdm.tree.as_ref() else {
            return false;
        };
        if !t.running {
            // a part opened out of sight now read: who holds its bodies'
            // numbers asked of Imbrex
            let read = t.early.iter().filter(|f| !self.pdm_tree_reading(f)).count();
            if read != t.early_read {
                if let Some(t) = self.pdm.tree.as_mut() {
                    t.early_read = read;
                }
                self.pdm_tree_check_numbers();
            }
            self.pdm_tree_reread();
            return false;
        }
        let mut changed = false;
        let opening: Vec<usize> = t
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| matches!(it.state, State::Opening(_)))
            .map(|(i, _)| i)
            .collect();
        for i in opening {
            changed |= self.pdm_tree_ready(i);
        }
        // what went: closed, so few engines stay open
        self.pdm_tree_close(false);
        let going = |t: &Tree| {
            t.items
                .iter()
                .filter(|it| matches!(it.state, State::Adding | State::Opening(_)))
                .count()
        };
        let Some(t) = self.pdm.tree.as_ref() else {
            return changed;
        };
        // one being accepted has the view: the rest wait for it
        let alone = t.items.iter().any(|it| {
            matches!(it.state, State::Adding | State::Opening(_))
                && it.doc.is_some_and(|d| t.accepting.contains(&d))
        });
        if !alone {
            for i in t.order() {
                let Some(t) = self.pdm.tree.as_ref() else {
                    return changed;
                };
                let now = going(t);
                if now >= AT_ONCE {
                    break;
                }
                if !(t.goes_now(i) && t.items[i].state == State::Pending && t.uses_done(i)) {
                    continue;
                }
                let work = self.pdm_tree_open_work(i).is_some();
                if work && now > 0 {
                    break;
                }
                self.pdm_tree_start(i);
                changed = true;
                if work {
                    break;
                }
            }
        }
        let Some(t) = self.pdm.tree.as_ref() else {
            return changed;
        };
        if going(t) == 0 {
            self.pdm_tree_finish();
            return true;
        }
        changed
    }

    /// Item `i`'s document found, or its file opened out of sight.
    fn pdm_tree_start(&mut self, i: usize) {
        let Some(t) = self.pdm.tree.as_ref() else {
            return;
        };
        let it = &t.items[i];
        let file = it.file.clone();
        let doc = it
            .doc
            .filter(|d| self.pdm_tree_has(*d))
            .or_else(|| file.as_deref().and_then(|f| self.pdm_tree_open_doc(f)));
        let opened = match (doc, &file) {
            (Some(_), _) => false,
            (None, Some(f)) => {
                if let Err(e) = self.open_path_hidden(f.clone()) {
                    return self.pdm_tree_refuse(i, e);
                }
                true
            }
            (None, None) => {
                return self.pdm_tree_refuse(i, words::IT_WAS_NEVER_SAVED_TO.into());
            }
        };
        if let Some(t) = self.pdm.tree.as_mut() {
            let it = &mut t.items[i];
            it.doc = doc;
            it.opened = it.opened || opened;
            it.state = State::Opening(Instant::now());
        }
    }

    /// Item `i`, being opened: added once its document is read and built,
    /// and an assembly's parts are its new files.
    fn pdm_tree_ready(&mut self, i: usize) -> bool {
        let Some(t) = self.pdm.tree.as_ref() else {
            return false;
        };
        let it = &t.items[i];
        let State::Opening(since) = it.state else {
            return false;
        };
        let late = since.elapsed() > WAIT;
        let file = it.file.clone();
        let doc = it
            .doc
            .filter(|d| self.pdm_tree_has(*d))
            .or_else(|| file.as_deref().and_then(|f| self.pdm_tree_open_doc(f)));
        let Some(doc) = doc else {
            // its read failed or stopped: no document, no read under way.
            // A big file's read takes as long as it takes
            let reading = file
                .as_deref()
                .is_some_and(|f| self.files.opening.iter().any(|p| same_path(p, f)));
            if !reading {
                self.pdm_tree_refuse(i, words::IT_COULD_NOT_BE_OPENED.into());
                return true;
            }
            return false;
        };
        if let Some(t) = self.pdm.tree.as_mut() {
            t.items[i].doc = Some(doc);
        }
        // a drawing is read with its models: nothing to wait for
        let ready = self.pdm_drawing(doc).is_some()
            || self.doc(doc).is_some_and(|d| {
                d.opening.is_none()
                    && !d.loading
                    && !d
                        .rebuild
                        .as_ref()
                        .is_some_and(crate::open_rebuild::Rebuild::running)
            });
        // still loading or rebuilding as it opened: waited for, however
        // long a big part takes
        if !ready {
            return false;
        }
        // an assembly opened after its parts went: their new files, the
        // wait for them timed from now
        if !self.pdm.tree.as_ref().is_some_and(|t| t.items[i].followed) {
            self.pdm_tree_follow(doc);
            if let Some(t) = self.pdm.tree.as_mut() {
                t.items[i].followed = true;
                t.items[i].state = State::Opening(Instant::now());
            }
            return true;
        }
        // a drawing's models still moving to their copies
        if self.pdm_drawing(doc).is_some() && !self.pdm_tree_drawing_follow(doc) && !late {
            return false;
        }
        // a sketch on a drawing still solving: in a moment
        if self.pdm_drawing(doc).is_some_and(|e| e.sketch_unsettled()) {
            return false;
        }
        // a sketch or a tool open in it: accepted as OK accepts it, its tab
        // shown, then waited for until it is kept
        let asked = self
            .pdm
            .tree
            .as_ref()
            .is_some_and(|t| t.accepting.contains(&doc));
        if !asked && self.pdm_open_work(doc).is_some() {
            let home = self.pdm_active_doc();
            if let Some(t) = self.pdm.tree.as_mut() {
                t.accepting.insert(doc);
                t.home = t.home.or(home);
            }
            if let Err(why) = self.pdm_accept_open(doc) {
                self.pdm_tree_refuse(i, why);
            }
            return true;
        }
        if asked {
            match self.pdm_accepted(doc) {
                None => return false,
                Some(Err(why)) => {
                    self.pdm_tree_refuse(i, why);
                    return true;
                }
                Some(Ok(())) => {}
            }
        }
        // a working copy opened out of sight: whether its file holds work,
        // as the store says, before it is committed (else "nothing to
        // commit" for work saved before)
        let changed = self
            .pdm
            .tree
            .as_ref()
            .is_some_and(|t| matches!(t.items[i].goes, Goes::Commit(_)));
        if changed
            && !self.pdm.docs.saved_work.contains_key(&doc)
            && !self.pdm_has_changes(doc)
            && !late
        {
            return false;
        }
        // its parts' new files still on their way from the engine
        if let Some(why) = self.pdm_outside_blocker(doc) {
            if late {
                self.pdm_tree_refuse(i, why);
                return true;
            }
            return false;
        }
        self.pdm_tree_send(i, doc);
        true
    }

    /// The assembly `doc`'s components that use a file an item was before it
    /// was added: its working copy instead.
    fn pdm_tree_follow(&mut self, doc: DocId) {
        let Some(t) = self.pdm.tree.as_ref() else {
            return;
        };
        let moved = t.moved.clone();
        if self.pdm_drawing(doc).is_some() {
            self.pdm_tree_drawing_follow(doc);
            return;
        }
        let Some(a) = self.doc(doc).and_then(|d| d.state.assembly.as_ref()) else {
            return;
        };
        let mut asks: Vec<(Vec<ObjectName>, PathBuf)> = vec![];
        for (was, to) in &moved {
            let comps: Vec<ObjectName> = a
                .components
                .iter()
                .filter(|c| {
                    c.part
                        .path
                        .as_deref()
                        .is_some_and(|p| was.iter().any(|w| same_path(p, w)))
                })
                .map(|c| c.name.clone())
                .collect();
            if !comps.is_empty() {
                asks.push((comps, to.clone()));
            }
        }
        let files = crate::pdm_refs::used_inside(a, |p| {
            let went = |(was, _): &&(Vec<PathBuf>, PathBuf)| was.iter().any(|w| same_path(p, w));
            moved.iter().find(went).map(|(_, to)| to.clone())
        });
        for (comps, to) in asks {
            self.replace_components_from_file(doc, comps, to);
        }
        self.relink_inside(doc, files);
    }

    /// A drawing's models whose files went before as items (`Tree::moved`)
    /// moved to their copies: a model not open names its copy's file; one
    /// open at the file that went is swapped for its copy, opened out of
    /// sight, once that is read. False while a copy is
    /// still being read.
    fn pdm_tree_drawing_follow(&mut self, doc: DocId) -> bool {
        let Some(t) = self.pdm.tree.as_ref() else {
            return true;
        };
        let moved = t.moved.clone();
        let Some(id) = crate::pdm_docs::as_drawing(doc) else {
            return true;
        };
        let copy_of = |p: &Path| {
            moved
                .iter()
                .find(|(was, _)| was.iter().any(|w| same_path(w, p)))
                .map(|(_, to)| to.clone())
        };
        let Some(e) = self.pdm_drawing(doc) else {
            return true;
        };
        // each model to move: its copy, and whether it is open here
        let plan: Vec<(cad_drawing::model::ModelId, PathBuf, bool)> = e
            .drawing
            .models
            .iter()
            .filter_map(|l| {
                let d = self.pdm_tree_model_doc(e, l);
                let path = d
                    .and_then(|d| d.state.path.clone())
                    .or_else(|| l.path.as_ref().map(PathBuf::from))?;
                Some((l.id, copy_of(&path)?, d.is_some()))
            })
            .collect();
        let mut ready = true;
        let mut changed = false;
        for (model, to, open) in plan {
            let copy = if open {
                match self.pdm_tree_open_doc(&to) {
                    Some(c) if self.doc(c).is_some_and(model_ready) => Some(c),
                    Some(_) => {
                        ready = false;
                        continue;
                    }
                    None => {
                        if !self.pdm_tree_reading(&to)
                            && self.open_path_hidden(to.clone()).is_ok()
                            && let Some(t) = self.pdm.tree.as_mut()
                        {
                            t.early.push(to.clone());
                            mark_early(t);
                        }
                        ready = false;
                        continue;
                    }
                }
            } else {
                None
            };
            let uid = copy
                .and_then(|c| self.doc(c))
                .and_then(|d| d.state.uid.clone());
            let Some(e) = self.drawings.iter_mut().find(|e| e.id == id) else {
                return true;
            };
            if let Some(c) = copy
                && let Some(m) = e.models.get_mut(&model)
            {
                m.doc = c;
                m.missing = false;
            }
            if let Some(link) = e.drawing.models.iter_mut().find(|l| l.id == model) {
                link.path = Some(to.display().to_string());
                link.rel = None;
                if uid.is_some() {
                    link.uid = uid;
                }
            }
            if let Some(c) = copy {
                e.model_opened(c);
            }
            changed = true;
        }
        if changed {
            if let Some(e) = self.drawings.iter_mut().find(|e| e.id == id) {
                e.mark_unsaved();
            }
            self.flush_drawings();
        }
        ready
    }

    /// Item `i` added as one open document is (`pdm_send`), with its
    /// row's title, part number and project.
    fn pdm_tree_send(&mut self, i: usize, doc: DocId) {
        let Some(t) = self.pdm.tree.as_ref() else {
            return;
        };
        let project = t.project_of(i);
        let typed = self.pdm_tree_number(i);
        // a number left as it was goes as the model has it now
        let number = if typed == t.items[i].number_was.trim() {
            self.pdm_props(doc).map(|p| p.part_number).unwrap_or(typed)
        } else {
            typed
        };
        let title = self.pdm.view.text(&title_key(i)).trim().to_owned();
        // its note, else the commit's message (an Add's: what Add says)
        let note = self.pdm.view.text(&note_key(i)).trim().to_owned();
        let message = if !note.is_empty() {
            note
        } else if t.items[i].goes == Goes::New {
            // kept on the server, read by everyone: English, as a single
            // Add's is
            cad_words::ui::pdm_docs::ADDED_TO_IMBREX
                .english()
                .to_owned()
        } else {
            self.pdm.view.text(MESSAGE).trim().to_owned()
        };
        // a new item's id chosen here, the same through Try Again, so its
        // upload is found among the transfers for its row
        let id = match t.items[i].goes {
            Goes::Commit(item) => item,
            _ => t.items[i].id.unwrap_or_else(ItemId::new),
        };
        let args = json!({
            "docs": [doc.0],
            "project": project.0.to_string(),
            "title": title,
            "part_number": number,
            "message": message,
            "keep_lock": !t.commit || t.keep_locks,
            "item": id.0.to_string(),
        });
        if let Some(t) = self.pdm.tree.as_mut() {
            t.items[i].state = State::Adding;
            t.items[i].id = Some(id);
        }
        if let Err(why) = self.pdm_send(&args) {
            self.pdm_tree_refuse(i, why);
        }
    }

    /// Item `i` did not go: why, on its row; what uses it waits.
    fn pdm_tree_refuse(&mut self, i: usize, why: Text) {
        if let Some(t) = self.pdm.tree.as_mut()
            && let Some(it) = t.items.get_mut(i)
        {
            it.state = State::Refused(why);
        }
    }

    /// An add finished (`pdm_add_now`): its row says so, and what it
    /// was is what assemblies opened later use instead.
    pub(crate) fn pdm_tree_added(&mut self, doc: DocId, was: &[PathBuf], to: &Path) {
        let Some(t) = self.pdm.tree.as_mut() else {
            return;
        };
        let Some(i) = t
            .items
            .iter()
            .position(|it| it.doc == Some(doc) && it.state == State::Adding)
        else {
            return;
        };
        t.items[i].state = State::Added;
        t.items[i].version = Some(1);
        t.items[i].file = Some(to.to_owned());
        t.moved.push((was.to_vec(), to.to_owned()));
    }

    /// A commit finished (`pdm_commit_now`): its row says the version
    /// it made (none: there was nothing to commit after all).
    pub(crate) fn pdm_tree_committed(&mut self, doc: DocId, version: Option<u32>) {
        let Some(t) = self.pdm.tree.as_mut() else {
            return;
        };
        if let Some(it) = t
            .items
            .iter_mut()
            .find(|it| it.doc == Some(doc) && it.state == State::Adding)
        {
            it.state = State::Added;
            it.version = version;
        }
    }

    /// An add or its save did not go (`pdm_not_sent`): said on its row.
    /// True where the tree took it, so the dialog open says it, not a toast.
    pub(crate) fn pdm_tree_not_sent(&mut self, doc: DocId, why: &Text) -> bool {
        let open = matches!(self.pdm.view.dialog, Some(crate::pdm_dialogs::Dialog::Tree));
        let Some(t) = self.pdm.tree.as_mut() else {
            return false;
        };
        let Some(i) = t.items.iter().position(|it| {
            it.doc == Some(doc) && matches!(it.state, State::Adding | State::Opening(_))
        }) else {
            return false;
        };
        t.items[i].state = State::Refused(why.clone());
        open
    }

    /// The documents the tree opened out of sight closed: those that went
    /// (`all`: every one, the tree over).
    fn pdm_tree_close(&mut self, all: bool) {
        let Some(t) = self.pdm.tree.as_mut() else {
            return;
        };
        let done = |s: &State| matches!(s, State::Added | State::Refused(_) | State::Waits);
        // a drawing's model stays open until the drawing went: the drawing
        // names it by its document
        let waited: Vec<bool> = (0..t.items.len())
            .map(|i| {
                t.items
                    .iter()
                    .any(|p| p.kind == ItemKind::Drawing && p.uses.contains(&i) && !done(&p.state))
            })
            .collect();
        let mut close = vec![];
        for (i, it) in t.items.iter_mut().enumerate() {
            if it.opened
                && (all || (done(&it.state) && !waited[i]))
                && let Some(doc) = it.doc.or_else(|| {
                    // opened as the tree opened, not yet started
                    it.file.as_deref().and_then(|f| {
                        self.documents
                            .iter()
                            .find(|d| {
                                d.background
                                    && d.state.path.as_deref().is_some_and(|p| same_path(p, f))
                            })
                            .map(|d| d.id)
                    })
                })
            {
                // opened again, if it goes again (Try Again)
                it.opened = false;
                it.doc = None;
                it.followed = false;
                close.push(doc);
            }
        }
        // the tree over: whatever it opened early goes too, a drawing's
        // model's copy among them
        if all {
            let early = std::mem::take(&mut t.early);
            for d in &self.documents {
                if d.background
                    && !close.contains(&d.id)
                    && d.state
                        .path
                        .as_deref()
                        .is_some_and(|p| early.iter().any(|e| same_path(e, p)))
                {
                    close.push(d.id);
                }
            }
        }
        for doc in close {
            // one shown meanwhile (opened by the user) stays
            let Some(d) = self.doc(doc).filter(|d| d.background) else {
                continue;
            };
            // what the checks of its bodies' numbers found, its file as it
            // is: the next Add reads them, not the part
            let seen = d
                .state
                .path
                .clone()
                .filter(|_| model_ready(d) && !AppState::part_unsaved(d))
                .map(|p| {
                    let found = crate::app_state::body_numbers::checks(d).cloned();
                    (p, found.unwrap_or_default())
                });
            if let Some((p, found)) = seen {
                let when = file_time(&p);
                self.pdm.checks_seen.insert(p, (when, found));
            }
            self.run("file.close", json!({ "doc": doc.0, "force": true }));
        }
    }

    /// Nothing more can go: all went, and the dialog closes, or some was
    /// refused, and what uses it waits for Try Again.
    fn pdm_tree_finish(&mut self) {
        let Some(t) = self.pdm.tree.as_mut() else {
            return;
        };
        t.running = false;
        // the others may go now
        if let Some(id) = t.waited.take() {
            self.toasts.retain(|x| x.id != id);
        }
        let Some(t) = self.pdm.tree.as_mut() else {
            return;
        };
        // what uses a refused one, at any depth, waits for it
        for _ in 0..t.items.len() {
            let mut changed = false;
            for i in 0..t.items.len() {
                if t.items[i].state == State::Pending
                    && t.items[i]
                        .uses
                        .iter()
                        .chain(&t.items[i].after)
                        .any(|&u| matches!(t.items[u].state, State::Refused(_) | State::Waits))
                {
                    t.items[i].state = State::Waits;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let added = t
            .items
            .iter()
            .filter(|it| it.state == State::Added && it.goes == Goes::New)
            .count();
        let committed = t
            .items
            .iter()
            .filter(|it| it.state == State::Added && matches!(it.goes, Goes::Commit(_)))
            .count();
        let commit = t.commit;
        let refused = t
            .items
            .iter()
            .any(|it| matches!(it.state, State::Refused(_) | State::Waits));
        let top = self.pdm.view.text(&title_key(0)).trim().to_owned();
        let kind = t.items[0].kind;
        // what showed as it went shows again, where accepting showed
        // another (on this pass or one before Try Again); a refusal leaves
        // the tool that stayed showing
        let home = (!refused).then_some(t.home).flatten();
        self.pdm_tree_close(true);
        // what went leaves its folder now nothing more reads it, also where
        // some was refused
        self.pdm_move_went();
        if let Some(h) = home
            && self.pdm_active_doc() != Some(h)
        {
            self.pdm_show_doc(h);
        }
        if refused {
            return;
        }
        let shown = matches!(self.pdm.view.dialog, Some(crate::pdm_dialogs::Dialog::Tree));
        if shown {
            self.pdm.view.dialog = None;
            self.pdm.view.field = None;
        }
        self.pdm.tree = None;
        let (title, detail) = if commit {
            let detail = match (committed, added) {
                (c, 0) => words::count_items_were_committed(c),
                (0, a) => words::count_items_were_added(a),
                (c, a) => words::count_items_were_committed_and(a, c),
            };
            (words::top_and_what_changed_in_it(&top), detail)
        } else {
            let title = match kind {
                ItemKind::Drawing => words::top_and_its_models_were_added(&top),
                _ => words::top_and_its_components_were_added(&top),
            };
            (title, words::count_items_were_added(added))
        };
        self.toast(true, title, Some(detail), None);
    }
}
