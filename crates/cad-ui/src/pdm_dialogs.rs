//! The PDM's dialogs and popovers, their state and keys: Commit and
//! Commit All, the lock's popovers (start a branch, someone else's lock,
//! unlocking with work), Reject's comment, and toasts that carry
//! buttons. No GPUI; the views are `pdm_dialog_views`.

use crate::app_state::AppState;
use cad_core::ids::DocId;
use cad_words::ui::pdm_dialogs as words;
use pdm_protocol::{BranchId, ItemId, Lock, ProjectId, ReleaseId, VersionId};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// A popover by the lock beside Draft, or under the command bar when a
/// tool was tried.
#[derive(Clone, Debug, PartialEq)]
pub enum Popover {
    /// "New Branch From v14": its name is the `branch.name` field, empty
    /// until the user names it (branches are named by the user).
    /// The branch `from` is on, when locked here, is let go unless
    /// `keep_lock`. `doc`: the document showing
    /// `from`, which becomes the branch's working copy (none from the
    /// item page: the branch opens in a tab of its own).
    StartBranch {
        doc: Option<DocId>,
        item: ItemId,
        from: VersionId,
        keep_lock: bool,
        /// Where its button was clicked, to open by it; none (the palette): by
        /// the panes.
        at: Option<(f32, f32)>,
    },
    /// Starting to edit what is not locked:
    /// carrying its branch on and a new branch from the version shown, side
    /// by side, so one is never taken for the other. `carry`: the branch
    /// that can be carried on here (unlocked, or locked by the user here),
    /// none when someone else holds it.
    StartEditing {
        doc: DocId,
        item: ItemId,
        from: VersionId,
        carry: Option<BranchId>,
    },
    /// Merge…: which branch goes into `into`, by the button
    /// clicked, or with none (the palette) by the panes.
    Merge {
        item: ItemId,
        into: BranchId,
        at: Option<(f32, f32)>,
    },
    /// Someone else's lock: Branch From, Ask to Unlock, Wait.
    OtherLock {
        doc: DocId,
        item: ItemId,
        branch: BranchId,
        lock: Lock,
        version: VersionId,
    },
    /// Unlocking with work not committed: Commit first, or let it go.
    Unlock {
        doc: DocId,
        item: ItemId,
        branch: BranchId,
    },
    /// Bookmark…: the bookmarks of the projects the user edits, ticked
    /// where the item is linked, by where it was asked
    /// from (window pixels).
    Bookmarks { item: ItemId, at: (f32, f32) },
    /// A component's reference, by its mark in the tree: what it uses and
    /// the ways it can go. `at` is the mark (window pixels).
    Reference {
        doc: DocId,
        item: ItemId,
        components: Vec<cad_core::ids::ObjectName>,
        at: (f32, f32),
    },
}

/// The Commit dialog: one document, or Commit All's.
#[derive(Clone, Debug, PartialEq)]
pub struct CommitDialog {
    pub docs: Vec<DocId>,
    /// Commit All's ticked documents.
    pub picked: BTreeSet<DocId>,
    pub keep_lock: bool,
    pub all: bool,
    /// A part not in the PDM yet: added to this project.
    pub add: Option<ProjectId>,
    /// Add pressed while a configuration's number typed in it was still on
    /// its way into the part: it goes once the part has it
    /// (`pdm_dialog_doc_changed`).
    pub waiting: bool,
}

/// A dialog of the PDM's over the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Commit(CommitDialog),
    /// Add to the PDM of an assembly, with what it uses:
    /// the tree is `Pdm::tree`, which goes on with this closed.
    Tree,
    Release(crate::pdm_release::ReleaseDialog),
    /// Reject with a comment (`reject.comment`).
    Reject {
        release: ReleaseId,
    },
    /// The organisation's dialogs (`pdm_admin`).
    Admin(crate::pdm_admin::AdminDialog),
    /// Quitting while a release's outputs are on their way.
    Outputs,
    /// Make Obsolete: why (`obsolete.reason`), for the revision named.
    Obsolete {
        item: ItemId,
        level: pdm_protocol::Level,
        revision: String,
    },
    /// Delete a branch, its `versions` with it; `work`:
    /// its working copy here holds work not committed, which goes too.
    DeleteBranch {
        item: ItemId,
        branch: BranchId,
        versions: usize,
        work: bool,
    },
    /// New Bookmark, Rename, Delete, Save as Smart Bookmark
    /// (`pdm_browse`).
    Bookmark(crate::pdm_browse::BookmarkDialog),
    /// Insert from the PDM: the PDM's library, the
    /// right pane's Browse, to pick a part or assembly for the assembly
    /// `doc`; Insert (or a double-click) puts it in, following the pointer
    /// as one from Insert Components' list does.
    Insert {
        doc: DocId,
        /// Import's: a part whose bodies an
        /// Import brings into the part `doc`, not a component.
        import: bool,
    },
    /// A commit refused because its branch moved on from another of the
    /// user's computers (a lock is the person's): Carry
    /// On From the latest keeps this computer's work aside as a file, and
    /// opens the latest in `doc`.
    MovedOn {
        doc: DocId,
        item: ItemId,
        branch: BranchId,
    },
    /// A merge left with sides selected (`pdm_merge_leave`).
    LeaveMerge {
        doc: DocId,
        leaving: crate::pdm_merge_leave::Leaving,
    },
}

impl AppState {
    /// `pdm.dialog`: the open dialog's own buttons and switches,
    /// `{"what": …}`.
    pub(crate) fn pdm_dialog_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let what = args.get("what").and_then(Value::as_str).unwrap_or_default();
        match (&mut self.pdm.view.dialog, what) {
            (_, "close") => {
                self.pdm_dismiss();
                Ok(())
            }
            // the Add's tree's rows and buttons
            (Some(Dialog::Tree), w) => {
                let w = w.to_owned();
                self.pdm_tree_command(&w, args)
            }
            (Some(Dialog::Commit(c)), "keep_lock") => {
                c.keep_lock = args
                    .get("value")
                    .and_then(Value::as_bool)
                    .unwrap_or(!c.keep_lock);
                Ok(())
            }
            // Start a branch's: keep the one it starts from locked
            (None, "keep_lock") => match self.pdm.view.popover.as_mut() {
                Some(Popover::StartBranch { keep_lock, .. }) => {
                    *keep_lock = args
                        .get("value")
                        .and_then(Value::as_bool)
                        .unwrap_or(!*keep_lock);
                    Ok(())
                }
                _ => Err(words::NO_LOCK_TO_KEEP_HERE.into()),
            },
            (Some(Dialog::Commit(c)), "pick") => {
                if let Some(d) = args
                    .get("doc")
                    .and_then(Value::as_u64)
                    .map(|n| DocId(n as _))
                    && !c.picked.remove(&d)
                {
                    c.picked.insert(d);
                }
                Ok(())
            }
            (Some(Dialog::Commit(c)), "pick_all") => {
                c.picked = if c.picked.len() == c.docs.len() {
                    BTreeSet::new()
                } else {
                    c.docs.iter().copied().collect()
                };
                Ok(())
            }
            (Some(Dialog::Commit(c)), "project") => {
                c.add = args
                    .get("project")
                    .and_then(Value::as_str)
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .map(ProjectId);
                Ok(())
            }
            (Some(Dialog::Commit(c)), "go") => {
                let c = c.clone();
                let mut a = json!({
                    "docs": c.picked.iter().map(|d| d.0).collect::<Vec<_>>(),
                });
                // Add has neither a message nor a lock to keep
                match c.add {
                    Some(p) => a["project"] = json!(p),
                    None => {
                        a["message"] = json!(self.pdm.view.text("commit.message"));
                        a["keep_lock"] = json!(c.keep_lock);
                    }
                }
                if c.all {
                    // in tab order
                    a["docs"] = json!(
                        c.docs
                            .iter()
                            .filter(|d| c.picked.contains(d))
                            .map(|d| d.0)
                            .collect::<Vec<_>>()
                    );
                }
                self.pdm_commit_field();
                // a configuration's number just typed reaches the part
                // first, so the check and the file sent have it
                if let [doc] = c.docs[..]
                    && c.add.is_some()
                    && self.pdm_add_numbers_pending(doc)
                    && self.pdm_refuse_change(doc).is_none()
                {
                    if let Some(Dialog::Commit(cd)) = &mut self.pdm.view.dialog {
                        cd.waiting = true;
                    }
                    return Ok(());
                }
                // a sketch or a tool open accepted first: Go again once it
                // is kept
                self.pdm_commit_again(&a, "pdm.dialog", json!({ "what": "go" }))
            }
            (Some(Dialog::Reject { release }), "go") => {
                let release = *release;
                let comment = self.pdm.view.text("reject.comment").to_owned();
                self.pdm_commit_field();
                self.run_result(
                    "pdm.reject",
                    json!({ "release": release, "comment": comment }),
                )
            }
            (Some(Dialog::LeaveMerge { doc, leaving }), "go") => {
                let (doc, leaving) = (*doc, *leaving);
                self.merge_leave(doc, leaving)
            }
            (Some(Dialog::Release(_)), _) => self.pdm_release_dialog(args),
            (Some(Dialog::Admin(_)), _) => self.pdm_admin_dialog(args),
            (
                Some(Dialog::DeleteBranch {
                    item, branch, work, ..
                }),
                "go",
            ) => {
                let a = json!({ "item": item, "branch": branch, "go": true, "discard": work });
                self.run_result("pdm.delete_branch", a)
            }
            (Some(Dialog::Bookmark(d)), "go") => {
                let d = d.clone();
                self.pdm_bookmark_dialog(d)
            }
            // Save as Smart Bookmark's project
            (
                Some(Dialog::Bookmark(crate::pdm_browse::BookmarkDialog::SaveSearch { project })),
                "project",
            ) => {
                if let Some(p) = args
                    .get("project")
                    .and_then(Value::as_str)
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                {
                    *project = ProjectId(p);
                }
                Ok(())
            }
            (Some(Dialog::Insert { doc, import }), "go") => {
                let (doc, import) = (*doc, *import);
                let item = self.pdm.view.insert_selected.ok_or(if import {
                    words::PICK_A_PART_FIRST
                } else {
                    words::PICK_A_PART_OR_AN_ASSEMBLY
                })?;
                let r = if import {
                    self.run_result("pdm.import", json!({ "item": item, "doc": doc.0 }))
                } else {
                    self.run_result("pdm.insert", json!({ "item": item, "place": true }))
                };
                if r.is_ok() {
                    self.pdm.view.dialog = None;
                    self.pdm.view.field = None;
                }
                r
            }
            (Some(Dialog::MovedOn { doc, branch, .. }), "go") => {
                let (doc, branch) = (*doc, *branch);
                self.pdm.view.dialog = None;
                self.run_result("pdm.lock", json!({ "doc": doc.0, "branch": branch }))
            }
            (Some(Dialog::Outputs), "go") => {
                self.pdm_quit_anyway();
                Ok(())
            }
            (
                Some(Dialog::Obsolete {
                    item,
                    level,
                    revision,
                }),
                "go",
            ) => {
                let (item, level, revision) = (*item, *level, revision.clone());
                self.pdm_commit_field();
                let a = json!({
                    "item": item,
                    "level": level.as_str(),
                    "revision": revision,
                    "reason": self.pdm.view.text("obsolete.reason"),
                });
                self.pdm.view.dialog = None;
                self.run_result("pdm.make_obsolete", a)
            }
            _ => Err(words::pdm_dialog_nothing_to_what(&what)),
        }
    }

    /// Esc: the popover, the dialog, then the PDM tab's selection.
    pub(crate) fn pdm_dismiss(&mut self) {
        self.pdm.queue.popover = false;
        // the popover only as it shows: Esc on another tab leaves it for
        // its own document's
        if self.pdm_transfers_visible() {
            self.pdm.transfers_open = false;
            self.pdm.transfers_by_itself = false;
        }
        // the ways in and out
        if self.pdm.sign_out_asking {
            self.pdm.sign_out_asking = false;
            return;
        }
        if self.pdm.cache_clear.is_some() {
            self.run("pdm.clear_cache", json!({ "cancel": true }));
            return;
        }
        if self.pdm.disconnect.is_some() {
            self.run("pdm.disconnect", json!({ "what": "cancel" }));
            return;
        }
        // Stop Server… or Delete Server…, unless the deleting is under way
        if self.pdm.local_ask.is_some() {
            self.run("pdm.delete_local", json!({ "what": "cancel" }));
            return;
        }
        if self.pdm.join.dialog.is_some() {
            self.pdm_join_close();
            return;
        }
        // Update Server's, over Settings: closed, the update carries on
        if self.pdm.server_job.open {
            self.run("pdm.server_job", json!({ "what": "close" }));
            return;
        }
        if self.pdm.cloud_delete.as_ref().is_some_and(|d| d.open) {
            self.run("pdm.cloud_delete", json!({ "what": "close" }));
            return;
        }
        if self.pdm.cloud.open {
            if !self.cloud_undecided() {
                self.run("pdm.cloud", json!({ "what": "close" }));
            }
            return;
        }
        if self.pdm.here.open {
            self.run("pdm.set_up", json!({ "what": "close" }));
            return;
        }
        if self.pdm.own.open {
            self.run("pdm.own", json!({ "what": "close" }));
            return;
        }
        let v = &mut self.pdm.view;
        if v.popover.take().is_some() {
            v.field = None;
            return;
        }
        if let Some(was) = v.dialog.take() {
            v.field = None;
            // the Add's tree closed with nothing gone, before it went or
            // stopped on a refusal: gone with it, read anew the next time,
            // with what the user fixed in between. Going, it goes on, and
            // says when it is done; stopped once some went, it is kept, and
            // Add shows it again as it was: read anew, its assemblies half
            // on their parts' new files, a part would be two items
            if matches!(was, Dialog::Tree)
                && self.pdm.tree.as_ref().is_some_and(|t| {
                    !t.running
                        && !t
                            .items
                            .iter()
                            .any(|it| it.state == crate::pdm_tree::State::Added)
                })
            {
                // what was typed on its rows comes back with the next Add
                self.pdm_tree_keep_typed();
                self.pdm_tree_drop();
            }
            // a Commit's message comes back with its next Commit
            if let Dialog::Commit(c) = &was
                && c.add.is_none()
                && !c.waiting
            {
                let doc = c.docs.first().copied().filter(|_| !c.all);
                self.pdm_keep_message(doc);
            }
        }
    }

    /// A way in or out is asking (Join, Sign In, a server being set up,
    /// Sign Out…, Disconnect…, Stop or Delete Server…): over everything,
    /// Settings too. Its keys are its own, a field typed in or not: with
    /// Set Up in the Cloud left out, Tab closed its field and what was
    /// typed next ran the commands of the part behind it.
    pub(crate) fn pdm_way_asking(&self) -> bool {
        self.pdm.sign_out_asking
            || self.pdm.cache_clear.is_some()
            || self.pdm.disconnect.is_some()
            || self.pdm.local_ask.is_some()
            || self.pdm.join.dialog.is_some()
            || self.pdm.cloud.open
            || self.pdm.cloud_delete.as_ref().is_some_and(|d| d.open)
            || self.pdm.here.open
            || self.pdm.own.open
            || self.pdm.server_job.open
    }

    /// Esc and Enter while a dialog or popover is up: `None` when none is.
    pub(crate) fn pdm_dialog_key(&mut self, key: &str, chord: &str) -> Option<bool> {
        // a way in or out asking: Esc closes it, Enter does its main thing
        if self.pdm_way_asking() && self.pdm.view.field.is_none() {
            match key {
                "escape" => self.pdm_dismiss(),
                "enter" => self.pdm_way_enter(),
                "tab" => self.pdm_tab(chord.contains("shift")),
                _ if chord.starts_with("cmd-") => return Some(false),
                _ => {}
            }
            return Some(true);
        }
        let v = &self.pdm.view;
        if v.dialog.is_none() && v.popover.is_none() {
            return None;
        }
        match key {
            "escape" => self.pdm_dismiss(),
            "enter" if chord == "cmd-enter" || v.popover.is_some() => self.pdm_enter(),
            "enter" => self.pdm_enter(),
            // no field typed: into the dialog's first (Shift: last)
            "tab" => self.pdm_tab(chord.contains("shift")),
            _ if chord.starts_with("cmd-") => return Some(false),
            _ => {}
        }
        Some(true)
    }

    /// The fields Tab goes through from the one typed (`key`), as they
    /// are drawn, and whether it goes round (in a dialog, as macOS's do;
    /// on a page it stops at the last).
    pub(crate) fn pdm_field_order(&self, key: &str) -> (Vec<&'static str>, bool) {
        use crate::pdm_admin::{AdminDialog, scheme_fields, scheme_key};
        use pdm_protocol::Level;
        // Join's and Sign In's dialog, over everything
        if let Some(order) = self.pdm_join_order() {
            return (order, true);
        }
        // a material changed on the Library's page
        if key.starts_with("look.") {
            let edit = self.library_view.edit.as_ref();
            return (edit.map(|e| e.fields()).unwrap_or_default(), false);
        }
        // Delete Server…'s, for one in the cloud
        if let Some(d) = self.pdm.cloud_delete.as_ref().filter(|d| d.open) {
            return (d.fields(), true);
        }
        // Set Up in the Cloud's page showing
        if self.pdm.cloud.open {
            return (self.pdm.cloud.fields().to_vec(), true);
        }
        // Set Up on This Computer's form
        if self.pdm.here.open && self.pdm.here.build.is_none() {
            return (self.here_fields(), true);
        }
        // Set Up on Your Own Server's page
        if self.pdm.own.open && self.pdm.own.ready.is_none() {
            return (self.pdm.own.fields().to_vec(), true);
        }
        // the Imbrex tab's signed-out page: its email, then its password
        if key.starts_with("signin.") && self.pdm.join.dialog.is_none() {
            return (
                vec![crate::pdm_join::EMAIL, crate::pdm_join::SIGN_IN_PASSWORD],
                false,
            );
        }
        if matches!(
            self.pdm.local_ask,
            Some(crate::pdm_ways::LocalAsk::Delete { .. })
        ) {
            return (vec![crate::pdm_ways::DELETE_ORG], true);
        }
        // New Sheet Template…'s, and Save as Sheet Template…'s
        if self.new_template.is_some() {
            use crate::template_docs::{DESCRIPTION_KEY, NAME_KEY};
            return (vec![NAME_KEY, DESCRIPTION_KEY], true);
        }
        match &self.pdm.view.dialog {
            Some(Dialog::Commit(c)) if c.add.is_some() => (
                if c.docs.first().is_some_and(|d| self.pdm_scripted(*d)) {
                    vec!["add.title"]
                } else {
                    vec!["add.title", "add.part_number"]
                },
                true,
            ),
            Some(Dialog::Commit(c)) if !c.all => (
                if c.docs.first().is_some_and(|d| self.pdm_scripted(*d)) {
                    vec!["commit.message"]
                } else {
                    vec![crate::pdm_docs::COMMIT_NUMBER, "commit.message"]
                },
                true,
            ),
            Some(Dialog::Admin(AdminDialog::Invite { made: None, .. })) => {
                (vec!["admin.invite_name", "admin.invite_email"], true)
            }
            Some(Dialog::Bookmark(_)) => (vec![crate::pdm_browse::NAME], true),
            Some(Dialog::Insert { .. }) => (vec![crate::pdm_pane::INSERT_SEARCH], true),
            Some(_) => (vec![], true),
            None if key.starts_with("admin.level.") => {
                let a = &self.pdm.admin;
                let kind = a.kind();
                let order = a
                    .shown()
                    .map(|lc| {
                        [Level::Prototype, Level::Production]
                            .into_iter()
                            .flat_map(|l| {
                                scheme_fields(l, lc.schemes.get(l).get(kind))
                                    .into_iter()
                                    .map(move |w| scheme_key(l, w))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                (order, false)
            }
            None => (vec![], false),
        }
    }

    /// Tab (`back`: Shift-Tab): the field typed is confirmed and the next
    /// opens, its text selected to type over; with none typed, a dialog's
    /// first (last) opens. A field with no next just closes.
    pub(crate) fn pdm_tab(&mut self, back: bool) {
        let from = self.pdm.view.field.as_ref().map(|f| f.key.clone());
        // the Add's tree: each new row's title, then its part number
        let (order, wrap): (Vec<String>, bool) =
            match (&self.pdm.view.dialog, self.pdm.tree.as_ref()) {
                (Some(Dialog::Tree), Some(t)) if !t.running => (self.pdm_tree_fields(), true),
                // a single part's Add: its title, its number, then each
                // configuration's that can have one
                (Some(Dialog::Commit(c)), _) if c.add.is_some() && c.docs.len() == 1 => (
                    // (an algorithmic part's number is its script's)
                    std::iter::once("add.title".to_owned())
                        .chain(
                            (!self.pdm_scripted(c.docs[0])).then(|| "add.part_number".to_owned()),
                        )
                        .chain(
                            self.pdm_add_configurations(c.docs[0])
                                .into_iter()
                                .filter(|x| !x.display_only)
                                .map(|x| {
                                    format!("{}{}", crate::pdm_docs::ADD_CONFIGURATION, x.id.0)
                                }),
                        )
                        .collect(),
                    true,
                ),
                // the release's message, then the picked item's own
                (Some(Dialog::Release(r)), _) => (
                    std::iter::once(crate::pdm_release::MESSAGE.to_owned())
                        .chain(r.picked.map(crate::pdm_release::note_key))
                        .collect(),
                    true,
                ),
                _ => {
                    let (o, w) = self.pdm_field_order(from.as_deref().unwrap_or_default());
                    (o.into_iter().map(str::to_owned).collect(), w)
                }
            };
        self.pdm_commit_field();
        let last = order.len().checked_sub(1);
        let at = from
            .as_deref()
            .and_then(|k| order.iter().position(|o| *o == k));
        let next = match (at, from.is_some()) {
            (Some(i), _) if back => i.checked_sub(1).or(last.filter(|_| wrap)),
            (Some(i), _) => (i + 1 < order.len())
                .then_some(i + 1)
                .or((wrap && !order.is_empty()).then_some(0)),
            // into a dialog from none typed
            (None, false) if back => last,
            (None, false) => (!order.is_empty()).then_some(0),
            (None, true) => None,
        };
        if let Some(k) = next.map(|i| order[i].clone()) {
            self.pdm_focus(&k);
            if let Some(f) = self.pdm.view.field.as_mut() {
                f.buf.select_all();
            }
            self.field_presses.show_opened();
        }
    }

    /// Enter in a dialog or popover: its main button.
    pub(crate) fn pdm_enter(&mut self) {
        if let Some(p) = self.pdm.view.popover.clone() {
            match p {
                Popover::StartBranch {
                    doc,
                    item,
                    from,
                    keep_lock,
                    ..
                } => self.run(
                    "pdm.branch",
                    json!({ "doc": doc.map(|d| d.0), "item": item, "from": from, "keep_lock": keep_lock }),
                ),
                // its main choice: carrying on where the document shows the
                // branch's latest, else a branch from what it shows
                Popover::StartEditing { doc, .. } => {
                    let (cmd, args) = self.pdm_start_editing_main(doc);
                    self.run(cmd, args)
                }
                Popover::OtherLock {
                    doc, item, version, ..
                } => self.run(
                    "pdm.branch",
                    json!({ "doc": doc.0, "item": item, "from": version }),
                ),
                Popover::Unlock { doc, .. } => {
                    self.pdm.view.popover = None;
                    self.run("pdm.commit", json!({ "doc": doc.0 }));
                }
                Popover::Reference { .. } | Popover::Bookmarks { .. } | Popover::Merge { .. } => {
                    self.pdm.view.popover = None
                }
            }
            return;
        }
        match &self.pdm.view.dialog {
            Some(Dialog::Commit(_)) | Some(Dialog::Reject { .. }) | Some(Dialog::Tree) => {
                self.run("pdm.dialog", json!({ "what": "go" }))
            }
            Some(Dialog::Release(_)) => self.run("pdm.dialog", json!({ "what": "go" })),
            Some(Dialog::Admin(_))
            | Some(Dialog::Outputs)
            | Some(Dialog::Obsolete { .. })
            | Some(Dialog::DeleteBranch { .. })
            | Some(Dialog::MovedOn { .. })
            | Some(Dialog::LeaveMerge { .. })
            | Some(Dialog::Insert { .. })
            | Some(Dialog::Bookmark(_)) => self.run("pdm.dialog", json!({ "what": "go" })),
            None => {}
        }
    }

    /// A field typed in a dialog or popover: Enter in a one-line field
    /// does the main thing.
    pub(crate) fn pdm_dialog_field_done(&mut self, key: &str, enter: bool) {
        if !enter {
            return;
        }
        match key {
            // Add has no message: Enter in its title or part number adds
            "branch.name" | "add.title" | "add.part_number" | crate::pdm_browse::NAME => {
                let was = self.status.take();
                self.pdm_enter();
                // refused, with what to change said: it is still being typed,
                // or the next letters went to the view as shortcuts
                if self.status.as_ref().is_some_and(|(_, error)| *error) {
                    if self.pdm.view.field.is_none() {
                        self.pdm_focus(key);
                    }
                } else if self.status.is_none() {
                    self.status = was;
                }
            }
            k if crate::pdm_tree::key_item(k).is_some() => self.pdm_tree_enter(k),
            // a message is several lines: Enter is a new one, ⌘↵ commits
            "commit.message" | "reject.comment" | "obsolete.reason" => {}
            k if k.starts_with("admin.") => self.pdm_enter(),
            k if k.starts_with("cloud.delete_") => {
                self.run("pdm.cloud_delete", json!({ "what": "go" }));
            }
            k if k.starts_with("cloud.") => self.pdm_cloud_enter(),
            // Set Up on This Computer: on to the next field, the last Set Up
            k if k.starts_with("here.") => {
                let order = self.here_fields();
                match order
                    .iter()
                    .position(|o| *o == k)
                    .and_then(|i| order.get(i + 1))
                {
                    Some(n) => self.run("pdm.edit", json!({ "key": n })),
                    None => self.run("pdm.set_up", json!({ "what": "go" })),
                }
            }
            k if k.starts_with("own.") => self.pdm_own_enter(k),
            crate::pdm_join::LINK => self.run("pdm.join", json!({})),
            crate::pdm_ways::DELETE_ORG => self.run("pdm.delete_local", json!({ "what": "go" })),
            // Enter goes on to the next field, the last one's Join or Sign In
            // the tab's signed-out page: the email on to the password, the
            // password signs in
            k if k.starts_with("signin.") && self.pdm.join.dialog.is_none() => {
                if k == crate::pdm_join::EMAIL {
                    self.run(
                        "pdm.edit",
                        json!({ "key": crate::pdm_join::SIGN_IN_PASSWORD }),
                    );
                } else {
                    self.run("pdm.sign_in", json!({ "from": "tab" }));
                }
            }
            k if k.starts_with("join.") || k.starts_with("signin.") => {
                let order = self.pdm_join_order().unwrap_or_default();
                let next = order
                    .iter()
                    .position(|o| *o == k)
                    .and_then(|i| order.get(i + 1));
                match next {
                    Some(n) => self.run("pdm.edit", json!({ "key": n })),
                    None if k.starts_with("signin.") => {
                        self.run("pdm.sign_in", json!({ "from": "dialog" }))
                    }
                    None => self.run("pdm.join_go", json!({})),
                }
            }
            "search" | "pane.search" => {}
            _ => {}
        }
    }

    /// Runs a command, giving its error back rather than saying it.
    pub(crate) fn run_result(&mut self, id: &str, args: Value) -> Result<(), cad_words::Text> {
        use cad_commands::CommandHandler;
        let id = self
            .commands
            .get(id)
            .map(|s| s.id)
            .ok_or_else(|| words::unknown_command_id(&id))?;
        self.execute(id, args)
    }

    /// A toast with buttons (an ask from someone), its time a notice's.
    pub(crate) fn pdm_toast_actions(
        &mut self,
        title: cad_words::Text,
        detail: cad_words::Text,
        actions: Vec<(cad_words::Msg, &'static str, Value)>,
    ) {
        self.toast(true, title, Some(detail), None);
        if let Some(t) = self.toasts.last_mut() {
            t.actions = actions
                .into_iter()
                .map(|(l, c, v)| (l.into(), c, v))
                .collect();
        }
    }

    /// A toast in the warning's colours (a file put back).
    pub(crate) fn pdm_toast_warning(
        &mut self,
        title: cad_words::Text,
        detail: cad_words::Text,
        file: Option<std::path::PathBuf>,
    ) {
        self.toast(false, title, Some(detail), file);
        if let Some(t) = self.toasts.last_mut() {
            t.warning = true;
        }
    }
}

impl AppState {
    /// The fields of Join's and Sign In's dialog as they are drawn, for Tab
    /// and Enter; `None` when it is not up.
    pub(crate) fn pdm_join_order(&self) -> Option<Vec<&'static str>> {
        use crate::pdm_join::{
            CONFIRM, DEVICE, EMAIL, JoinStep, LINK, PASSWORD, SERVER, SIGN_IN_PASSWORD,
        };
        let j = &self.pdm.join;
        Some(match j.dialog.as_ref()? {
            JoinStep::SignIn => vec![SERVER, EMAIL, SIGN_IN_PASSWORD],
            JoinStep::Join if j.invited.is_some() && j.refused.is_none() => {
                let mut o = vec![PASSWORD, CONFIRM];
                if j.renaming {
                    o.push(DEVICE);
                }
                o
            }
            JoinStep::Join => vec![LINK],
            JoinStep::Done { .. } => vec![],
        })
    }

    /// Enter in a way in or out with no field typed: its main button.
    fn pdm_way_enter(&mut self) {
        use crate::pdm_join::JoinStep;
        // Update Server's: Retry once it failed, Done once it is done
        if self.pdm.server_job.open {
            let u = &self.pdm.server_job;
            if u.asking {
                self.run("pdm.server_job", json!({ "what": "go" }));
            } else if u.failed().is_some() {
                self.run("pdm.server_job", json!({ "what": "retry" }));
            } else if u.finished() {
                self.run("pdm.server_job", json!({ "what": "close" }));
            }
        } else if let Some(d) = self.pdm.cloud_delete.as_ref().filter(|d| d.open) {
            let what = if d.over { "close" } else { "go" };
            self.run("pdm.cloud_delete", json!({ "what": what }));
        } else if self.pdm.cloud.open {
            if self.pdm.cloud.ready.is_some() {
                self.run("pdm.cloud", json!({ "what": "open_imbrex" }));
            } else if self.pdm.cloud.page != crate::pdm_cloud::Page::Build {
                self.pdm_cloud_enter();
            } else if self.cloud_undecided() {
                self.run("pdm.cloud", json!({ "what": "retry" }));
            }
        } else if self.pdm.own.open {
            self.pdm_own_main();
        } else if self.pdm.here.open {
            let h = &self.pdm.here;
            if h.ready.is_some() {
                self.run("pdm.set_up", json!({ "what": "open_imbrex" }));
            } else if h.build.is_none() {
                self.run("pdm.set_up", json!({ "what": "go" }));
            }
        } else if self.pdm.sign_out_asking {
            self.run("pdm.sign_out", json!({ "confirm": true }));
        } else if self.pdm.cache_clear.is_some() {
            self.run("pdm.clear_cache", json!({ "confirm": true }));
        } else if self.pdm.disconnect.is_some() {
            self.run("pdm.disconnect", json!({ "what": "go" }));
        } else if let Some(ask) = self.pdm.local_ask {
            match ask {
                crate::pdm_ways::LocalAsk::Stop => {
                    self.run("pdm.stop_local", json!({ "what": "go" }))
                }
                crate::pdm_ways::LocalAsk::Delete { .. } => {
                    self.run("pdm.delete_local", json!({ "what": "go" }))
                }
            }
        } else {
            match self.pdm.join.dialog.clone() {
                Some(JoinStep::SignIn) => self.run("pdm.sign_in", json!({ "from": "dialog" })),
                Some(JoinStep::Done { .. }) => self.run("pdm.join", json!({ "what": "browse" })),
                Some(JoinStep::Join) if self.pdm.join.invited.is_some() => {
                    self.run("pdm.join_go", json!({}))
                }
                Some(JoinStep::Join) => self.run("pdm.join", json!({})),
                None => {}
            }
        }
    }
}
