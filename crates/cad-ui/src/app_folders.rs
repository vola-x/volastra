//! Folders: a name over a run of rows in the Features tree, an
//! assembly's components or its mates, with nothing of what they hold
//! changed. The model is `cad_core::folders`; the tree draws them
//! (`feature_tree`, `assembly_panels`).
//!
//! - **New Folder** (a row's Add to New Folder, the Features panel's ⋯)
//!   puts the rows selected in a folder of their own, open: rows next to
//!   each other only.
//! - **Remove from Folder** takes a row out; one from the middle takes the
//!   rows after it out too, so the folder still holds rows next to each
//!   other. **Delete Folder** keeps what it held. A folder's name is typed in
//!   its row (a double-click, its menu).
//! - A row dragged onto a folder, or between its rows, goes into it; one
//!   dragged out of it leaves it (`feature.move`'s `folder`,
//!   `assembly.drop_row`'s). A folder's row drags too, what it holds going
//!   together: in the Features tree only where every
//!   feature in it could go, never inside another folder.
//! - A click on a folder's row selects the folder alone: F2 renames it. Its menu's Select All selects what it
//!   holds.
//! - Each change is one step of the document's Undo (`AppStep::Folders`)
//!   and a change to it; the folders are kept in its file (`files`,
//!   `folders`).
//!
//! A child module of `app_state`.

use super::*;
use crate::part_state::{AppStep, PartField};
use cad_core::folders::{FolderId, FolderTree, Folders};
use cad_words::StepName;
use cad_words::ui::app_folders as words;

/// A folder or groups selected by a click on their rows:
/// themselves, not what they hold, so F2 renames one. Groups, several by
/// Shift and ⌘, in the order picked.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowPick {
    Folder(FolderId),
    Groups(Vec<cad_core::groups::GroupId>),
}

/// The steps that change the folders.
pub const NEW_STEP: cad_words::Msg = words::NEW_FOLDER;
pub const DELETE_STEP: cad_words::Msg = words::DELETE_FOLDER;
pub const REMOVE_STEP: cad_words::Msg = words::REMOVE_FROM_FOLDER;
pub const RENAME_STEP: cad_words::Msg = words::RENAME_FOLDER;
pub const MOVE_STEP: cad_words::Msg = words::MOVE_TO_FOLDER;

/// The tree's key of a folder's row in `OpenDocument::expanded` (there:
/// open).
pub fn folder_key(id: FolderId) -> ObjectName {
    ObjectName::from(format!("__folder:{id}").as_str())
}

impl OpenDocument {
    /// The rows of `tree` in the order it lists them, by lasting name: a
    /// part's features as the tree shows them (a move on its way made), an
    /// assembly's components (a pattern's copies stay under it) or its
    /// mates.
    pub fn folder_order(&self, tree: FolderTree) -> Vec<ObjectName> {
        match tree {
            FolderTree::Features => self
                .shown_part()
                .map(|p| p.features.iter().map(|f| f.name.clone()).collect())
                .unwrap_or_default(),
            FolderTree::Components => self
                .state
                .assembly
                .as_ref()
                .map(|a| {
                    a.components
                        .iter()
                        .filter(|c| c.pattern.is_none())
                        .map(|c| c.name.clone())
                        .collect()
                })
                .unwrap_or_default(),
            FolderTree::Mates => self
                .state
                .assembly
                .as_ref()
                .map(|a| a.mates.iter().map(|m| m.name.clone()).collect())
                .unwrap_or_default(),
        }
    }

    /// The tree `row` is a row of, by lasting name.
    pub fn folder_tree_of(&self, row: &ObjectName) -> Option<FolderTree> {
        match &self.state.assembly {
            Some(a) if a.mate(row).is_some() => Some(FolderTree::Mates),
            Some(a) if a.component(row).is_some_and(|c| c.pattern.is_none()) => {
                Some(FolderTree::Components)
            }
            Some(_) => None,
            None => self
                .state
                .part
                .as_ref()
                .filter(|p| p.features.iter().any(|f| &f.name == row))
                .map(|_| FolderTree::Features),
        }
    }

    /// The top-level row of the Features tree `name` is under: itself, or
    /// the feature that absorbed a sketch.
    pub fn top_row(&self, name: &ObjectName) -> Option<ObjectName> {
        let part = self.state.part.as_ref()?;
        part.features
            .iter()
            .find(|f| &f.name == name || f.children.contains(name))
            .map(|f| f.name.clone())
    }

    /// What of the selection a folder takes, and in which tree: features
    /// (a sketch a feature absorbed stands for that feature), components or
    /// mates, those of the tree the first is in.
    pub fn folder_rows_selected(&self) -> Option<(FolderTree, Vec<ObjectName>)> {
        let mut tree = None;
        let mut rows: Vec<ObjectName> = vec![];
        for item in self.selection.items.iter().filter(|i| i.element.is_none()) {
            let row = match &self.state.assembly {
                Some(_) => Some(item.object.clone()),
                None => self.top_row(&item.object),
            };
            let Some(row) = row else { continue };
            let Some(t) = self.folder_tree_of(&row) else {
                continue;
            };
            if *tree.get_or_insert(t) == t && !rows.contains(&row) {
                rows.push(row);
            }
        }
        Some((tree?, rows))
    }

    /// The folder holding `row`, in the tree it is in.
    pub fn folder_holding(&self, row: &ObjectName) -> Option<FolderId> {
        let tree = self.folder_tree_of(row)?;
        self.folders.folder_of(tree, &self.folder_order(tree), row)
    }

    /// Whether folders are drawn in this document: Features mode's tree, an
    /// assembly's; never Freeform's, which has no timeline.
    pub fn has_folders(&self) -> bool {
        self.state.assembly.is_some() || (self.state.part.is_some() && !self.is_free())
    }

    /// The folder selected by a click on its row: while
    /// nothing else is selected and it is still there.
    pub fn folder_selected(&self) -> Option<FolderId> {
        let Some(RowPick::Folder(id)) = self.row_picked.clone() else {
            return None;
        };
        let inner = self
            .assembly
            .as_ref()
            .is_some_and(|v| !v.inner_picks.is_empty());
        (self.selection.is_empty() && !inner && self.folders.get(id).is_some()).then_some(id)
    }
}

impl AppState {
    /// The folders' commands; `None` for any other.
    pub(super) fn folders_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let folder = || {
            args.get("folder")
                .and_then(Value::as_u64)
                .map(|f| f as FolderId)
                .ok_or_else(|| cad_words::Text::from(words::WHICH_FOLDER))
        };
        let r = match id {
            "tree.new_folder" => self.new_folder(args),
            "tree.remove_from_folder" => self.remove_from_folder(args),
            "tree.delete_folder" => folder().and_then(|id| {
                self.change_folders(DELETE_STEP, |f, _| f.delete(id).map_err(|e| e.text()))
            }),
            "tree.select_folder" => folder().and_then(|id| self.select_folder(id)),
            "tree.select_in_folder" => folder().and_then(|id| {
                let extend = args.get("extend").and_then(Value::as_bool).unwrap_or(false);
                self.select_in_folder(id, extend)
            }),
            // {"folder"?}: else the folder selected (F2 on it)
            "tree.rename_folder" => folder()
                .or_else(|e| self.active().and_then(|d| d.folder_selected()).ok_or(e))
                .and_then(|id| {
                    let d = self
                        .active_mut()
                        .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
                    let name = d
                        .folders
                        .get(id)
                        .ok_or(cad_words::Text::from(words::NO_SUCH_FOLDER))?
                        .name
                        .clone();
                    d.begin_typing(PartField::FolderName(id), name);
                    Ok(())
                }),
            _ => return None,
        };
        Some(r)
    }

    /// A change to the document's folders (`f`, given them and the
    /// document), one step of its Undo called `step`: not in Freeform, nor
    /// while a sketch or a tool holds a step open, nor in what the PDM
    /// holds read-only. Nothing changed, no step.
    pub(crate) fn change_folders(
        &mut self,
        step: impl Into<StepName>,
        f: impl FnOnce(&mut Folders, &OpenDocument) -> Result<(), cad_words::Text>,
    ) -> Result<(), cad_words::Text> {
        let step = step.into();
        self.folders_may_change()?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let doc = d.id;
        let before = d.folders.clone();
        let mut after = before.clone();
        f(&mut after, d)?;
        if after == before {
            return Ok(());
        }
        d.folders = after.clone();
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps
            .insert(number, AppStep::Folders(Box::new(before), Box::new(after)));
        self.send_folders_step(doc, step, number);
        Ok(())
    }

    /// The step of the app's `number` sent to the engine as one of `doc`'s
    /// Undo: a part's answers with its tree, an assembly's with its own
    /// (`send_assembly_step`, as its display states do).
    pub(crate) fn send_folders_step(&mut self, doc: DocId, step: impl Into<StepName>, number: u64) {
        let step = step.into();
        let assembly = self
            .doc_mut(doc)
            .is_some_and(|d| d.state.assembly.is_some());
        if assembly {
            self.send_assembly_step(doc, step, number, vec![]);
        } else {
            self.send_library_step(doc, step, number, vec![]);
        }
    }

    /// New Folder: `{"rows"?}` (by lasting name), else what is selected, in
    /// a folder of its own, open in the tree, its name ready to type.
    fn new_folder(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let named: Option<Vec<ObjectName>> = args.get("rows").and_then(Value::as_array).map(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect()
        });
        // made by hand, it opens on its name; one an agent
        // asked for by its rows does not
        let by_hand = named.is_none();
        let (tree, rows) = match named {
            Some(rows) => {
                let tree = rows
                    .first()
                    .and_then(|r| d.folder_tree_of(r))
                    .ok_or(cad_words::Text::from(words::THOSE_ROWS_GO_IN_NO_FOLDER))?;
                (tree, rows)
            }
            None => d
                .folder_rows_selected()
                .ok_or(cad_words::Text::from(words::SELECT_THE_ROWS_TO_PUT_IN))?,
        };
        let mut made = None;
        self.change_folders(NEW_STEP, |f, d| {
            let id = f
                .make(tree, &d.folder_order(tree), &rows)
                .map_err(|e| e.text())?;
            made = Some(id);
            Ok(())
        })?;
        let Some(id) = made else { return Ok(()) };
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.expanded.insert(folder_key(id));
        // the Mates folder open too, to see it
        if tree == FolderTree::Mates {
            d.expanded
                .insert(ObjectName::from(crate::assembly_edit::MATES_FOLDER));
        }
        let name = d
            .folders
            .get(id)
            .map(|f| f.name.clone())
            .unwrap_or_default();
        if by_hand {
            d.begin_typing(PartField::FolderName(id), name.clone());
        }
        self.say_status(words::name_made_drag_rows_into_it(&name), false);
        Ok(())
    }

    /// Remove from Folder: `{"rows"?}`, else what is selected.
    fn remove_from_folder(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let named: Option<Vec<ObjectName>> = args.get("rows").and_then(Value::as_array).map(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect()
        });
        let (tree, rows) = match named {
            Some(rows) => (
                rows.first()
                    .and_then(|r| d.folder_tree_of(r))
                    .ok_or(cad_words::Text::from(words::THOSE_ROWS_ARE_IN_NO_FOLDER))?,
                rows,
            ),
            None => d
                .folder_rows_selected()
                .ok_or(cad_words::Text::from(words::SELECT_ROWS_IN_A_FOLDER_FIRST))?,
        };
        if !rows.iter().any(|r| d.folder_holding(r).is_some()) {
            return Err(words::NOTHING_SELECTED_IS_IN_A_FOLDER.into());
        }
        self.change_folders(REMOVE_STEP, |f, d| {
            f.remove(tree, &d.folder_order(tree), &rows);
            Ok(())
        })
    }

    /// Where a row dragged lands in its tree's folders (`into`: the folder
    /// it was let go in; none, out of every one): the folders as that
    /// leaves them, shown at once, their step kept but not sent; its number,
    /// for the move that takes the row there to send in one transaction with
    /// it (`part.library_step`), so one Undo takes both. The folders before
    /// are kept until the move answers (`folders_before`), put back if it
    /// fails. `None` where the folders do not change.
    pub(crate) fn stage_folders(
        &mut self,
        row: &ObjectName,
        into: Option<FolderId>,
    ) -> Result<Option<u64>, cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let Some(tree) = d.folder_tree_of(row) else {
            return Ok(None);
        };
        // where it is now: in that folder by name, or in none
        let named =
            into.is_none_or(|id| d.folders.get(id).is_some_and(|f| f.members.contains(row)));
        if d.folder_holding(row) == into && named {
            return Ok(None);
        }
        self.folders_may_change()?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let before = d.folders.clone();
        let mut after = before.clone();
        after.land(tree, &d.folder_order(tree), row, into);
        if after == before {
            return Ok(None);
        }
        d.folders = after.clone();
        d.folders_before = Some(before.clone());
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps
            .insert(number, AppStep::Folders(Box::new(before), Box::new(after)));
        Ok(Some(number))
    }

    /// The move that went with a staged change of the folders answered
    /// (`stage_folders`): kept, or, failed, the folders put back.
    pub(crate) fn folders_settled(&mut self, doc: DocId, ok: bool) {
        if let Some(d) = self.doc_mut(doc)
            && let Some(before) = d.folders_before.take()
            && !ok
        {
            d.folders = before;
        }
    }

    /// A click on a folder's row: the folder
    /// itself selected, nothing else, so F2 renames it. Nothing while a
    /// sketch or a tool is open, whose picks are its own.
    fn select_folder(&mut self, id: FolderId) -> Result<(), cad_words::Text> {
        if self.assembly_tool_running() {
            return Ok(());
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.folders.get(id).is_none() {
            return Err(words::NO_SUCH_FOLDER.into());
        }
        if d.session().is_some() || d.feature_tool.is_some() {
            return Ok(());
        }
        d.why = None;
        d.selection.items.clear();
        d.pane.part_picked = false;
        if let Some(v) = d.assembly.as_mut() {
            v.inner_picks.clear();
            v.datum_picks.clear();
        }
        d.row_picked = Some(RowPick::Folder(id));
        let doc = d.id;
        self.measure_selection(doc);
        Ok(())
    }

    /// Select All of a folder's menu: what it holds selected; `extend`
    /// (Shift, ⌘) adds it, or takes it out where all of it is selected
    /// already.
    fn select_in_folder(&mut self, id: FolderId, extend: bool) -> Result<(), cad_words::Text> {
        use cad_core::selection::SelectionItem;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.row_picked = None;
        let f = d
            .folders
            .get(id)
            .ok_or(cad_words::Text::from(words::NO_SUCH_FOLDER))?;
        let order = d.folder_order(f.tree);
        let Some(s) = d
            .folders
            .spans(f.tree, &order)
            .into_iter()
            .find(|s| s.id == id)
        else {
            return Ok(());
        };
        let items: Vec<SelectionItem> = order[s.start..=s.end]
            .iter()
            .map(|o| SelectionItem {
                object: o.clone(),
                element: None,
            })
            .collect();
        d.why = None;
        if extend {
            let all = items.iter().all(|i| d.selection.items.contains(i));
            if all {
                d.selection.items.retain(|i| !items.contains(i));
            } else {
                for i in items {
                    if !d.selection.items.contains(&i) {
                        d.selection.items.push(i);
                    }
                }
            }
        } else {
            d.selection.items = items;
        }
        let doc = d.id;
        self.measure_selection(doc);
        self.ask_element_ids(doc);
        Ok(())
    }

    /// Why the folders cannot change now, if they cannot.
    fn folders_may_change(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let doc = d.id;
        if !d.has_folders() {
            return Err(words::FOLDERS_ARE_THE_FEATURES_TREES_FREEFORM.into());
        }
        if d.session().is_some() || d.feature_tool.is_some() || self.assembly_tool_running() {
            return Err(FINISH_FIRST.into());
        }
        if d.folders_before.is_some() {
            return Err(words::A_MOVE_IS_ON_ITS_WAY.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        Ok(())
    }

    /// A folder's row right-clicked: the folder selected, as a row is, and
    /// its menu (`menus::folder_menu`).
    pub fn open_folder_menu(&mut self, id: FolderId, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        if d.feature_tool.is_some() || d.session().is_some() || d.folders.get(id).is_none() {
            return;
        }
        if self.assembly_tool_running() {
            return;
        }
        let _ = self.select_folder(id);
        self.menu = Some(crate::menus::OpenMenu::new(
            at,
            crate::menus::folder_menu(id),
        ));
    }

    /// A folder's name typed, kept: one step.
    pub(crate) fn commit_folder_name(
        &mut self,
        id: FolderId,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let Some(now) = d.folders.get(id).map(|f| f.name.clone()) else {
            return Ok(());
        };
        if text.trim().is_empty() || text == now {
            return Ok(());
        }
        self.change_folders(RENAME_STEP, |f, _| {
            f.rename(id, &text).map_err(|e| e.text())
        })
    }
}
