//! Folders in a tree the user orders: a part's features in the Features
//! tree, an assembly's components and its mates. A folder is a name over a
//! run of the tree's rows and nothing more: it changes nothing the engine
//! builds or solves, and deleting it keeps what it held.
//!
//! The rule: a folder holds rows next to each other. It is kept as
//! the rows it holds, by their lasting names, and read as the run from the
//! first of them to the last in the tree's order now ([`Folders::spans`]), so
//! a row put between two of its rows (a feature made with the rollback bar
//! inside it, one dragged there) is in it, and a row it held that the
//! document no longer has is not listed and comes back with it. Folders do
//! not nest, and a row is in one folder at most.
//!
//! The app keeps the folders with the document's file, and each change to
//! them is one step of its Undo.

use crate::ids::ObjectName;
use serde::{Deserialize, Serialize};

/// A folder's lasting number within its document: never given twice.
pub type FolderId = u32;

/// The name a folder made without one takes, with its number after
/// (`Folder1`).
pub const NAME: &str = "Folder";

/// Which of a document's trees a folder is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderTree {
    /// A part's Features tree: its features in timeline order.
    #[default]
    Features,
    /// An assembly's components, in the order its tree lists them.
    Components,
    /// An assembly's mates, in its Mates folder.
    Mates,
}

/// What folders refuse, worded for the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderError {
    Nothing,
    Apart,
    NoName,
    Missing,
}

impl FolderError {
    /// Its words, in the language showing wherever they are drawn.
    pub fn text(&self) -> cad_words::Text {
        match self {
            FolderError::Nothing => (cad_words::core::folders::SELECT_THE_ROWS_TO_PUT_IN).into(),
            FolderError::Apart => (cad_words::core::folders::A_FOLDER_HOLDS_ROWS_NEXT_TO).into(),
            FolderError::NoName => (cad_words::core::folders::A_FOLDER_NEEDS_A_NAME).into(),
            FolderError::Missing => (cad_words::core::folders::NO_SUCH_FOLDER).into(),
        }
    }
}

impl std::fmt::Display for FolderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text().render())
    }
}

impl std::error::Error for FolderError {}

/// One folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: FolderId,
    pub name: String,
    #[serde(default)]
    pub tree: FolderTree,
    /// What it holds, by lasting name: read as the run from the first of
    /// them to the last in the tree's order.
    pub members: Vec<ObjectName>,
}

/// A document's folders, in every tree.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Folders {
    #[serde(default)]
    pub list: Vec<Folder>,
    /// The number the next folder takes.
    #[serde(default)]
    pub next: FolderId,
}

/// Where a folder lies in a tree's order now: `start..=end`, positions in
/// the order given to [`Folders::spans`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub id: FolderId,
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn holds(&self, at: usize) -> bool {
        (self.start..=self.end).contains(&at)
    }

    pub fn len(&self) -> usize {
        self.end + 1 - self.start
    }

    pub fn is_empty(&self) -> bool {
        false
    }
}

impl Folders {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn get(&self, id: FolderId) -> Option<&Folder> {
        self.list.iter().find(|f| f.id == id)
    }

    /// The folders of `tree`, the order they were made.
    pub fn of(&self, tree: FolderTree) -> impl Iterator<Item = &Folder> {
        self.list.iter().filter(move |f| f.tree == tree)
    }

    /// Where each folder of `tree` lies in `order` (the tree's rows by
    /// lasting name, as it lists them now), first to last: from the first
    /// row it holds to the last. A folder holding none of `order` is not
    /// listed; one that would overlap a folder before it in `order` gives
    /// way, starting after it.
    pub fn spans(&self, tree: FolderTree, order: &[ObjectName]) -> Vec<Span> {
        let at: std::collections::HashMap<&ObjectName, usize> =
            order.iter().enumerate().map(|(i, n)| (n, i)).collect();
        let mut spans: Vec<Span> = self
            .of(tree)
            .filter_map(|f| {
                let mut places = f.members.iter().filter_map(|m| at.get(m).copied());
                let first = places.next()?;
                let (start, end) = places.fold((first, first), |(a, b), p| (a.min(p), b.max(p)));
                Some(Span {
                    id: f.id,
                    start,
                    end,
                })
            })
            .collect();
        spans.sort_by_key(|s| (s.start, s.end));
        let mut out: Vec<Span> = vec![];
        for mut s in spans {
            if let Some(last) = out.last() {
                if s.end <= last.end {
                    continue;
                }
                s.start = s.start.max(last.end + 1);
            }
            out.push(s);
        }
        out
    }

    /// The folder of `tree` whose run holds row `at` of `order`.
    pub fn folder_at(&self, tree: FolderTree, order: &[ObjectName], at: usize) -> Option<FolderId> {
        self.spans(tree, order)
            .into_iter()
            .find(|s| s.holds(at))
            .map(|s| s.id)
    }

    /// The folder holding `name` in `tree`, as `order` lists it.
    pub fn folder_of(
        &self,
        tree: FolderTree,
        order: &[ObjectName],
        name: &ObjectName,
    ) -> Option<FolderId> {
        let at = order.iter().position(|n| n == name)?;
        self.folder_at(tree, order, at)
    }

    /// Each folder's members made the run it lies over in `order` now, so a
    /// row that came between two of them is held by name too: what a change
    /// starts from, so the folders read the same after it.
    fn settle(&mut self, tree: FolderTree, order: &[ObjectName]) {
        let spans = self.spans(tree, order);
        for f in self.list.iter_mut().filter(|f| f.tree == tree) {
            if let Some(s) = spans.iter().find(|s| s.id == f.id) {
                // what it holds that `order` does not list stays, to come
                // back with it
                let mut members: Vec<ObjectName> = order[s.start..=s.end].to_vec();
                members.extend(f.members.iter().filter(|m| !order.contains(m)).cloned());
                f.members = members;
            }
        }
    }

    /// A new folder of `tree` holding `rows` (by lasting name), which must
    /// be next to each other in `order` with nothing of `order` between
    /// them; they leave the folders they were in. Named `Folder<n>`.
    pub fn make(
        &mut self,
        tree: FolderTree,
        order: &[ObjectName],
        rows: &[ObjectName],
    ) -> Result<FolderId, FolderError> {
        let mut places: Vec<usize> = rows
            .iter()
            .filter_map(|r| order.iter().position(|n| n == r))
            .collect();
        places.sort_unstable();
        places.dedup();
        let (Some(&first), Some(&last)) = (places.first(), places.last()) else {
            return Err(FolderError::Nothing);
        };
        if last + 1 - first != places.len() {
            return Err(FolderError::Apart);
        }
        self.settle(tree, order);
        let held: Vec<ObjectName> = order[first..=last].to_vec();
        self.take_out(tree, &held);
        let id = self.next;
        self.next += 1;
        let taken: Vec<&str> = self.list.iter().map(|f| f.name.as_str()).collect();
        let name = (1..)
            .map(|n| format!("{NAME}{n}"))
            .find(|n| !taken.contains(&n.as_str()))
            .unwrap_or_else(|| NAME.to_owned());
        self.list.push(Folder {
            id,
            name,
            tree,
            members: held,
        });
        Ok(id)
    }

    /// `rows` out of every folder of `tree` they are in; a folder left
    /// holding nothing goes. A row taken from the middle of a folder takes
    /// the rows after it out with it, as a folder holds rows next to each
    /// other.
    fn take_out(&mut self, tree: FolderTree, rows: &[ObjectName]) {
        for f in self.list.iter_mut().filter(|f| f.tree == tree) {
            f.members.retain(|m| !rows.contains(m));
        }
        self.list
            .retain(|f| f.tree != tree || !f.members.is_empty());
    }

    /// `rows` taken out of their folders in `tree` (Remove from Folder): a
    /// folder holds rows next to each other, so one taken from the middle
    /// of its folder takes the rows after it out too.
    pub fn remove(&mut self, tree: FolderTree, order: &[ObjectName], rows: &[ObjectName]) {
        self.settle(tree, order);
        let mut out: Vec<ObjectName> = rows.to_vec();
        for f in self.list.iter().filter(|f| f.tree == tree) {
            if let Some(first) = f.members.iter().position(|m| rows.contains(m)) {
                out.extend(
                    f.members[first..]
                        .iter()
                        .filter(|m| order.contains(m))
                        .cloned(),
                );
            }
        }
        self.take_out(tree, &out);
    }

    /// Where a row of `tree` lands, as a drag says it: `row` moved to
    /// before position `slot` of `order` (its order before the move),
    /// joining folder `into` (none: in no folder). What `order` becomes is
    /// the caller's (the engine's move); this keeps the folders right for
    /// it: `row` leaves its folder and, with `into`, joins that one.
    pub fn land(
        &mut self,
        tree: FolderTree,
        order: &[ObjectName],
        row: &ObjectName,
        into: Option<FolderId>,
    ) {
        self.settle(tree, order);
        for f in self.list.iter_mut().filter(|f| f.tree == tree) {
            f.members.retain(|m| m != row);
        }
        if let Some(f) = into.and_then(|id| self.list.iter_mut().find(|f| f.id == id)) {
            f.members.push(row.clone());
        }
        self.list
            .retain(|f| f.tree != tree || !f.members.is_empty());
    }

    /// Folder `id` gone, what it held kept, in no folder.
    pub fn delete(&mut self, id: FolderId) -> Result<(), FolderError> {
        let before = self.list.len();
        self.list.retain(|f| f.id != id);
        if self.list.len() == before {
            return Err(FolderError::Missing);
        }
        Ok(())
    }

    pub fn rename(&mut self, id: FolderId, name: &str) -> Result<(), FolderError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(FolderError::NoName);
        }
        let f = self
            .list
            .iter_mut()
            .find(|f| f.id == id)
            .ok_or(FolderError::Missing)?;
        f.name = name.to_owned();
        Ok(())
    }

    /// A row renamed in the document (an object's name changing, never its
    /// label): followed in every folder.
    pub fn renamed(&mut self, from: &ObjectName, to: &ObjectName) {
        for f in &mut self.list {
            for m in &mut f.members {
                if m == from {
                    *m = to.clone();
                }
            }
        }
    }
}
