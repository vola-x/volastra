//! Deleting a branch: as git deletes one,
//! any branch nothing was started from, its versions with it, when none
//! of them was released or waits for review and nobody else has it locked
//! (`pdm_graph::deletable`; the server also refuses one another item
//! uses). Asked first, naming what goes; work not committed in its
//! working copy here goes too, and the question says so. The documents
//! showing its working copy close, and the version it began at opens
//! read-only in their place. No GPUI; the question is
//! `pdm_doc_views::delete_branch_dialog`.

use crate::app_state::AppState;
use crate::pdm_dialogs::Dialog;
use crate::pdm_docs::Line;
use crate::pdm_link::Error as ClientError;
use crate::pdm_worker::Apply;
use cad_core::ids::DocId;
use cad_words::ui::pdm_branches as words;
use futures::FutureExt as _;
use pdm_protocol::{BranchId, ItemId, VersionId};
use serde_json::{Value, json};

impl AppState {
    /// `pdm.delete_branch {item?, branch?, doc?}`: asks first; with
    /// `go` (the question's button) deletes it, `discard` letting work
    /// not committed go with it. Without a branch named: the one the
    /// document (else the one in front) is on. A branch by its id, or by
    /// its name (scripts).
    pub(crate) fn pdm_delete_branch(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let (item, branch) = self.pdm_branch_arg(args)?;
        let d = self
            .pdm
            .details
            .get(&item)
            .ok_or(cad_words::Text::from(words::LOADING))?;
        let it = d
            .item
            .as_ref()
            .ok_or(cad_words::Text::from(words::LOADING))?;
        let versions =
            crate::pdm_graph::deletable(&d.versions, &it.branches, branch, self.pdm.me_id())?;
        let b = it
            .branches
            .iter()
            .find(|b| b.id == branch)
            .ok_or(cad_words::Text::from(words::THAT_BRANCH_IS_GONE))?;
        let (name, from) = (b.name.clone(), b.from);
        let docs = self.pdm_docs_on_branch(item, branch);
        if args.get("go").and_then(Value::as_bool) != Some(true) {
            let work = docs.iter().any(|d| self.pdm_has_changes(*d));
            self.pdm.view.popover = None;
            self.pdm.view.dialog = Some(Dialog::DeleteBranch {
                item,
                branch,
                versions,
                work,
            });
            return Ok(());
        }
        let discard = args.get("discard").and_then(Value::as_bool) == Some(true);
        if self.pdm.worker.is_none() {
            return Err(crate::pdm_state::TURN_ON.into());
        }
        self.pdm.view.dialog = None;
        self.say_status(words::deleting_name(&name), false);
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client_kept(
            move |c| {
                async move {
                    let r = c.delete_branch(item, branch, discard).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(()) => s.pdm_branch_deleted(item, branch, &name, versions, &docs, from),
                        // work turned up since it was asked: asked again
                        Err(ClientError::Uncommitted(_)) => {
                            s.pdm.view.dialog = Some(Dialog::DeleteBranch {
                                item,
                                branch,
                                versions,
                                work: true,
                            });
                        }
                        Err(e) => s.pdm_action_failed(words::THE_BRANCH_WAS_NOT_DELETED, e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    /// The item and branch a command names: `branch` (an id, or a name
    /// with `item`), else the document's (or the one in front's) branch.
    pub(crate) fn pdm_branch_arg(
        &self,
        args: &Value,
    ) -> Result<(ItemId, BranchId), cad_words::Text> {
        if let Some(s) = args.get("branch").and_then(Value::as_str) {
            if let Ok(id) = uuid::Uuid::parse_str(s) {
                let id = BranchId(id);
                let item = self
                    .pdm_item_arg(args)
                    .or_else(|| {
                        self.pdm.details.iter().find_map(|(i, d)| {
                            d.item
                                .as_ref()?
                                .branches
                                .iter()
                                .any(|b| b.id == id)
                                .then_some(*i)
                        })
                    })
                    .ok_or(words::WHICH_ITEM)?;
                return Ok((item, id));
            }
            let item = self.pdm_item_arg(args).ok_or(words::WHICH_ITEM)?;
            let id = self
                .pdm
                .details
                .get(&item)
                .and_then(|d| d.item.as_ref())
                .and_then(|i| i.branches.iter().find(|b| b.name == s))
                .map(|b| b.id)
                .ok_or_else(|| words::it_has_no_branch_s(&s))?;
            return Ok((item, id));
        }
        let doc = self.pdm_doc_arg(args)?;
        let l = self.pdm_link(doc).ok_or(words::IT_IS_NOT_IN_IMBREX_IT)?;
        let branch = self.pdm_branch_of(l).ok_or(words::LOADING)?;
        Ok((l.item, branch))
    }

    /// The branch the item page's graph narrows to: the one named, else
    /// the selected version's, else the item's latest version's.
    pub(crate) fn pdm_current_branch(&self, args: &Value) -> Result<BranchId, cad_words::Text> {
        if args.get("branch").is_some() {
            return self.pdm_branch_arg(args).map(|(_, b)| b);
        }
        let item = match &self.pdm.view.page {
            crate::pdm_view::Page::Item { item } => Some(*item),
            _ => None,
        }
        .or_else(|| self.pdm_item_arg(args))
        .ok_or(words::WHICH_ITEM)?;
        let d = self.pdm.details.get(&item).ok_or(words::LOADING)?;
        // a row of work picked: its branch
        if let Some(crate::pdm_view::Pick::Work(b)) = self.pdm_picked(item) {
            return Ok(b);
        }
        let v = self
            .pdm
            .view
            .version
            .or_else(|| self.pdm.summary(item).map(|s| s.latest))
            .ok_or(words::PICK_A_VERSION)?;
        d.version(v)
            .map(|v| v.branch)
            .ok_or_else(|| words::LOADING.into())
    }

    /// The documents open here on `branch`'s working copy or head.
    pub(crate) fn pdm_docs_on_branch(&self, item: ItemId, branch: BranchId) -> Vec<DocId> {
        let mut docs: Vec<DocId> = self
            .pdm
            .docs
            .links
            .iter()
            .filter(|(_, l)| l.item == item && l.line == Line::Branch(branch))
            .map(|(d, _)| *d)
            .collect();
        docs.sort();
        docs
    }

    /// Deleted: what showed it goes. Its documents close (their file is
    /// gone with the branch), the version it began at opening read-only
    /// in their place; nothing stays selected or compared of it.
    fn pdm_branch_deleted(
        &mut self,
        item: ItemId,
        branch: BranchId,
        name: &str,
        versions: usize,
        docs: &[DocId],
        from: Option<VersionId>,
    ) {
        let gone: Vec<VersionId> = self
            .pdm
            .details
            .get(&item)
            .map(|d| {
                d.versions
                    .iter()
                    .filter(|v| v.branch == branch)
                    .map(|v| v.id)
                    .collect()
            })
            .unwrap_or_default();
        let v = &mut self.pdm.view;
        if v.version.is_some_and(|x| gone.contains(&x)) {
            v.version = None;
        }
        if v.work == Some(branch) {
            v.work = None;
        }
        if let Some((_, a, b)) = self.pdm_compared()
            && (gone.contains(&a) || gone.contains(&b))
        {
            self.pdm.view.compare = None;
        }
        let mut closed = false;
        for d in docs {
            if self.documents.iter().any(|x| x.id == *d) {
                self.run("file.close", json!({ "doc": d.0, "force": true }));
                closed = true;
            }
        }
        // a notice, not the status bar: the version opening says its own
        let mut said = match versions {
            0 => None,
            n => Some(words::its_n_versions_went_with_it(&n)),
        };
        if closed && let Some(f) = from {
            self.run("pdm.open_version", json!({ "item": item, "version": f }));
            if let Some(n) = self
                .pdm
                .details
                .get(&item)
                .and_then(|d| d.version(f))
                .map(|v| v.number)
            {
                let began = words::v_n_where_it_began_is(&n);
                said = Some(match said {
                    Some(first) => cad_words::app::sentences(first, began),
                    None => began,
                });
            }
        }
        self.pdm_load_item(item);
        self.notice(words::deleted_name(&name), said);
    }
}
