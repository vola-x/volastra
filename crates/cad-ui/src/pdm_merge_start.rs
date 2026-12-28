//! How a merge starts: from This Part on any branch, or from the versions
//! graph, the other branches offered with what each would bring. The
//! branch merged into need not be open or locked: it is locked and opened
//! first, as Lock does, and the merge starts once it is ([`Wanted`]).
//! GPUI-free.

use crate::app_state::AppState;
use crate::pdm_docs::Access;
use crate::pdm_merge::{Files, Head, Merging, Which};
use crate::pdm_merge_models::Look;
use crate::pdm_releases::history;
use crate::pdm_worker::Apply;
use cad_core::ids::DocId;
use cad_protocol::merge::{Answer, Side};
use cad_words::ui::pdm_merge as words;
use futures::FutureExt as _;
use pdm_protocol::{Branch, BranchId, ItemId, ItemKind, Version, VersionId};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long a merge waits for its branch to be locked and opened: a big part
/// takes a while to read, and past this something went wrong unsaid.
const WAITS: Duration = Duration::from_secs(300);

/// A merge asked for into a branch that is not open and locked here yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub item: ItemId,
    pub into: BranchId,
    pub from: VersionId,
    /// It is locked for the merge: Cancel lets it go again.
    pub took: bool,
    since: Instant,
}

/// A branch that could be merged into another.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub head: Head,
    /// The version of the other branch that merged it, where one has already.
    pub merged_in: Option<u32>,
}

/// The version two come from: the latest both have in their history.
pub fn base_of(versions: &[Version], a: VersionId, b: VersionId) -> Option<&Version> {
    let (x, y) = (history(versions, a), history(versions, b));
    versions
        .iter()
        .filter(|v| x.contains(&v.id) && y.contains(&v.id))
        .max_by_key(|v| v.number)
}

/// The versions merged on the way from `base` to `at`, the oldest first,
/// going by parents where they lead there: along them a feature keeps its id.
fn through(versions: &[Version], base: VersionId, at: VersionId) -> Vec<String> {
    let mut out = vec![];
    let mut at = at;
    while at != base {
        let Some(v) = versions.iter().find(|v| v.id == at) else {
            break;
        };
        let leads = |x: Option<VersionId>| x.filter(|x| history(versions, *x).contains(&base));
        if let Some(p) = leads(v.parent) {
            at = p;
        } else if let Some(m) = leads(v.merged) {
            out.push(m.0.to_string());
            at = m;
        } else {
            break;
        }
    }
    out.reverse();
    out
}

impl AppState {
    fn merge_branches(&self, item: ItemId) -> &[Branch] {
        self.pdm
            .details
            .get(&item)
            .and_then(|d| d.item.as_ref())
            .map_or(&[], |i| i.branches.as_slice())
    }

    pub(crate) fn merge_branch(&self, item: ItemId, branch: BranchId) -> Option<&Branch> {
        self.merge_branches(item).iter().find(|b| b.id == branch)
    }

    /// The branch `doc` shows a version of, and its item.
    pub(crate) fn merge_branch_of(&self, doc: DocId) -> Option<(ItemId, BranchId)> {
        let l = self.pdm_link(doc)?;
        Some((l.item, self.pdm_branch_of(l)?))
    }

    /// `branch` at version `v`, as the view names it.
    fn merge_head(&self, item: ItemId, branch: BranchId, v: VersionId) -> Option<Head> {
        let d = self.pdm.details.get(&item)?;
        let (it, v) = (d.item.as_ref()?, d.version(v)?);
        let me = self.pdm.me_id();
        Some(Head {
            version: v.id,
            number: v.number,
            branch_id: branch,
            branch: self.merge_branch(item, branch)?.name.clone(),
            who: if Some(v.created_by.id) == me {
                words::YOU.text().to_owned()
            } else {
                first_name(&v.created_by.name).to_owned()
            },
            lane: crate::pdm_graph::lane_of(
                &it.branches,
                &d.versions,
                &self.pdm_working_of(item),
                me,
                branch,
            ),
        })
    }

    /// Whether `from`'s latest version would bring `into` anything; the
    /// version that merged it, where it is in it already by a merge. None
    /// where it has nothing new: the branch `into` was started from, or one
    /// just begun.
    fn merge_choice(&self, item: ItemId, from: BranchId, into: BranchId) -> Option<Choice> {
        let d = self.pdm.details.get(&item)?;
        let (from, into) = (
            self.merge_branch(item, from)?,
            self.merge_branch(item, into)?,
        );
        let head = self.merge_head(item, from.id, from.head)?;
        let have = history(&d.versions, into.head);
        if !have.contains(&from.head) {
            return Some(Choice {
                head,
                merged_in: None,
            });
        }
        let merged_in = d
            .versions
            .iter()
            .filter(|v| have.contains(&v.id))
            // by a merge that brought it: the version before it had it not
            // (where two branches began is in both all along)
            .filter(|v| {
                let has = |x: Option<VersionId>| {
                    x.is_some_and(|x| history(&d.versions, x).contains(&from.head))
                };
                has(v.merged) && !has(v.parent)
            })
            .map(|v| v.number)
            .min()?;
        Some(Choice {
            head,
            merged_in: Some(merged_in),
        })
    }

    /// The branches of `item` that can be merged into `into`, and those that
    /// have been.
    pub(crate) fn merge_choices(&self, item: ItemId, into: BranchId) -> Vec<Choice> {
        self.merge_branches(item)
            .iter()
            .filter(|b| b.id != into)
            .filter_map(|b| self.merge_choice(item, b.id, into))
            .collect()
    }

    /// Whether the user has work on `branch` that is not committed: a merge
    /// takes a branch's versions, so that work is left out, and it is said.
    pub(crate) fn merge_leaves_out(&self, item: ItemId, branch: BranchId) -> bool {
        self.pdm_docs_on_branch(item, branch)
            .iter()
            .any(|d| self.pdm_has_changes(*d))
    }

    /// Whether `item` is something with another branch to merge.
    pub(crate) fn merge_offered(&self, item: ItemId, doc: Option<DocId>) -> bool {
        let part = match doc {
            Some(d) => merges(self.pdm_doc_kind(d)),
            None => self.pdm.summary(item).is_none_or(|s| merges(s.kind)),
        };
        part && self.merge_branches(item).len() > 1
    }

    /// Why nothing can be merged into `into` now.
    pub(crate) fn merge_into_refused(
        &self,
        item: ItemId,
        into: BranchId,
    ) -> Option<cad_words::Text> {
        let open = self.pdm_doc_on(into);
        if !self.merge_offered(item, open) {
            return Some(words::ONLY_PARTS_CAN_BE_MERGED.into());
        }
        self.pdm.details.get(&item)?;
        // one at a time in a part: its branches share the answers' ids
        if (self.merge_docs().into_iter()).any(|d| self.merge_of(d).is_some_and(|m| m.item == item))
            || self
                .pdm
                .docs
                .merge_wanted
                .as_ref()
                .is_some_and(|w| w.item == item)
        {
            return Some(words::FINISH_OR_CANCEL_THE_MERGE.into());
        }
        if let Some(doc) = open
            && self.pdm_access(doc).is_editing()
        {
            let changing = match self.pdm_drawing(doc) {
                Some(e) => e.tool.is_some() || e.editing.is_some() || e.dialog.is_some(),
                None => (self.doc(doc)).is_some_and(crate::app_state::OpenDocument::changing),
            };
            if changing {
                return Some(crate::app_state::FINISH_FIRST.into());
            }
            let changed = self.pdm_has_changes(doc);
            return changed.then(|| words::COMMIT_YOUR_CHANGES_FIRST.into());
        }
        let lock = self.pdm_lock_on(item, into)?;
        if Some(lock.user.id) != self.pdm.me_id() {
            return Some(words::locked_by_name(first_name(&lock.user.name)));
        }
        (!self.pdm_this_computer(lock.device.id))
            .then(|| words::you_have_it_locked_on_device(&lock.device.name))
    }

    /// The versions graph's row menu for `branch`: merged into each of the
    /// item's others; none where there is no other, or it has nothing new for
    /// any.
    pub(crate) fn merge_row(
        &self,
        item: ItemId,
        branch: BranchId,
    ) -> Option<crate::menus::MenuEntry> {
        use crate::menus::{MenuEntry, MenuItem};
        if !self.merge_offered(item, None) {
            return None;
        }
        let name = &self.merge_branch(item, branch)?.name;
        let rows: Vec<MenuEntry> = self
            .merge_branches(item)
            .iter()
            .filter(|b| b.id != branch)
            .filter_map(|b| {
                let c = self.merge_choice(item, branch, b.id)?;
                let mut row = MenuItem::new(
                    b.name.clone(),
                    "branch",
                    "pdm.merge",
                    json!({ "item": item, "into": b.id, "from": c.head.version }),
                );
                row.key_for = None;
                let why = match c.merged_in {
                    Some(n) => Some(words::merged_in_v_number(&n)),
                    None => self.merge_into_refused(item, b.id),
                };
                row.enabled = why.is_none();
                row.note = why.map(|w| w.to_string());
                Some(MenuEntry::Item(row))
            })
            .collect();
        (!rows.is_empty()).then(|| {
            MenuEntry::Item(MenuItem::submenu(
                words::merge_name_into(&name).to_string(),
                "branch",
                rows,
            ))
        })
    }

    /// A branch of `item` by its id, or (scripts) by its name.
    pub(crate) fn merge_named(&self, item: ItemId, s: &str) -> Option<BranchId> {
        let id = uuid::Uuid::parse_str(s).ok().map(BranchId);
        self.merge_branches(item)
            .iter()
            .find(|b| Some(b.id) == id || b.name == s)
            .map(|b| b.id)
    }

    /// `pdm.merge {doc?, item?, into?, from?}`: `from`, a version or a
    /// branch (by its name, for scripts), merged into branch `into`, the one
    /// the document shows where none is given. Without `from` it asks which.
    pub(crate) fn merge_ask(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let text = |k: &str| args.get(k).and_then(Value::as_str);
        let doc = self.pdm_doc_arg(args).ok();
        let of_doc = doc.and_then(|d| self.merge_branch_of(d));
        let item = self
            .pdm_item_arg(args)
            .or(of_doc.map(|(i, _)| i))
            .ok_or(cad_words::Text::from(words::ONLY_PARTS_CAN_BE_MERGED))?;
        let into = match text("into") {
            Some(s) => self.merge_named(item, s),
            None => of_doc.filter(|(i, _)| *i == item).map(|(_, b)| b),
        }
        .ok_or(cad_words::Text::from(words::THERE_IS_NO_SUCH_BRANCH))?;
        if let Some(why) = self.merge_into_refused(item, into) {
            return Err(why);
        }
        let Some(from) = text("from") else {
            if self.merge_choices(item, into).is_empty() {
                return Err(words::THE_OTHER_BRANCHES_HAVE_NOTHING_NEW.into());
            }
            let at = args.get("at").and_then(Value::as_array).and_then(|a| {
                let n = |i: usize| a.get(i).and_then(Value::as_f64).map(|v| v as f32);
                Some((n(0)?, n(1)?))
            });
            self.pdm.view.dialog = None;
            self.pdm.view.popover = Some(crate::pdm_dialogs::Popover::Merge { item, into, at });
            return Ok(());
        };
        let from = match self.merge_named(item, from) {
            Some(b) => self.merge_branch(item, b).map(|b| b.head),
            None => uuid::Uuid::parse_str(from).ok().map(VersionId),
        }
        .ok_or(cad_words::Text::from(words::THERE_IS_NO_SUCH_BRANCH))?;
        self.pdm.view.popover = None;
        self.merge_into(item, into, from, doc)
    }

    /// Version `from` merged into branch `into`: at once where it is open and
    /// locked here, else once it is. `doc` is where it was asked.
    pub(crate) fn merge_into(
        &mut self,
        item: ItemId,
        into: BranchId,
        from: VersionId,
        doc: Option<DocId>,
    ) -> Result<(), cad_words::Text> {
        if let Some(why) = self.merge_into_refused(item, into) {
            return Err(why);
        }
        self.merge_is_news(item, into, from)?;
        self.pdm.docs.merge_stopped = None;
        if let Some(doc) = self
            .pdm_doc_on(into)
            .filter(|d| self.pdm_access(*d).is_editing())
        {
            return self.merge_start(doc, from, BTreeMap::new());
        }
        let held = self.pdm_held_here(item, into);
        self.pdm.docs.merge_wanted = Some(Wanted {
            item,
            into,
            from,
            took: !held,
            since: Instant::now(),
        });
        if held {
            // locked here with its tab closed: opened as its row opens it
            let args = json!({ "item": item, "line": { "branch": into } });
            return self.pdm_open(&args).inspect_err(|why| {
                self.pdm.docs.merge_wanted = None;
                self.pdm.docs.merge_stopped = Some(why.clone());
            });
        }
        // the tab showing its latest version becomes its working copy, as
        // Lock has it; with none it opens
        let shows = |d: &DocId| {
            self.pdm_link(*d).is_some_and(|l| l.item == item)
                && matches!(self.pdm_access(*d), Access::Unlocked { branch } if branch == into)
        };
        let shown = doc
            .filter(shows)
            .or_else(|| self.merge_docs().into_iter().find(shows));
        self.pdm_take_lock(shown, item, into);
        Ok(())
    }

    /// `from` has something `into`'s latest version has not.
    fn merge_is_news(
        &self,
        item: ItemId,
        into: BranchId,
        from: VersionId,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .pdm
            .details
            .get(&item)
            .ok_or(cad_words::Text::from(words::THERE_IS_NO_SUCH_BRANCH))?;
        let head = self
            .merge_branch(item, into)
            .ok_or(cad_words::Text::from(words::THERE_IS_NO_SUCH_BRANCH))?
            .head;
        if history(&d.versions, head).contains(&from) {
            return Err(words::IT_HAS_NOTHING_NEW.into());
        }
        Ok(())
    }

    /// Moves a merge waiting for its branch on (every tick): started once the
    /// branch is locked, open and still. Whether anything changed.
    pub(crate) fn merge_wanted_tick(&mut self) -> bool {
        let Some(w) = self.pdm.docs.merge_wanted.clone() else {
            return false;
        };
        if w.since.elapsed() > WAITS {
            self.merge_not_started(words::THE_BRANCH_DID_NOT_OPEN.into());
            return true;
        }
        let Some(doc) = self
            .pdm_doc_on(w.into)
            .filter(|d| self.pdm_access(*d).is_editing())
        else {
            return false;
        };
        let read = match self.pdm_drawing(doc) {
            Some(e) => e.opening.is_none(),
            None => self.doc(doc).is_some_and(|d| {
                d.opening.is_none()
                    && !d.loading
                    && (d.state.part.is_some() || d.state.assembly.is_some())
            }),
        };
        if !read {
            return false;
        }
        if self.pdm_active_doc() != Some(doc) {
            return self.pdm_show_doc(doc);
        }
        // still building as it opened; or not known yet whether the working
        // copy has work of its own, which a merge would mix with
        let unknown = !w.took && !self.pdm.docs.saved_work.contains_key(&doc);
        if self.part_waits() || unknown {
            return false;
        }
        self.pdm.docs.merge_wanted = None;
        let started = match self.merge_into_refused(w.item, w.into) {
            Some(why) => Err(why),
            None => self
                .merge_is_news(w.item, w.into, w.from)
                .and_then(|()| self.merge_start(doc, w.from, BTreeMap::new())),
        };
        match started {
            Ok(()) => {
                if let Some(m) = self.merge_of_mut(doc) {
                    m.took = w.took;
                }
            }
            Err(why) => {
                self.merge_not_started(why);
                if w.took {
                    self.merge_unlock(doc);
                }
            }
        }
        true
    }

    /// The branch could not be locked or opened: the merge waiting for it
    /// goes. What went wrong is said where it did.
    pub(crate) fn merge_let_go(&mut self, why: &cad_words::Text) {
        if self.pdm.docs.merge_wanted.take().is_some() {
            self.pdm.docs.merge_stopped = Some(why.clone());
        }
    }

    fn merge_not_started(&mut self, why: cad_words::Text) {
        self.pdm.docs.merge_wanted = None;
        self.pdm.docs.merge_stopped = Some(why.clone());
        self.notice(words::THE_BRANCHES_WERE_NOT_MERGED, Some(why));
    }

    /// Version `from` merged into the branch locked and open in `doc`, with
    /// the sides already selected.
    pub(crate) fn merge_start(
        &mut self,
        doc: DocId,
        from: VersionId,
        answers: BTreeMap<String, Answer>,
    ) -> Result<(), cad_words::Text> {
        let l = self
            .pdm_link(doc)
            .cloned()
            .ok_or(words::ONLY_PARTS_CAN_BE_MERGED)?;
        let (item, into) = (l.item, l.version);
        let ours = self
            .pdm_branch_of(&l)
            .ok_or(words::THERE_IS_NO_SUCH_BRANCH)?;
        let d = self
            .pdm
            .details
            .get(&item)
            .ok_or(words::THERE_IS_NO_SUCH_BRANCH)?;
        // the branch it is the latest of; an older version, its own
        let theirs = self
            .merge_branches(item)
            .iter()
            .find(|b| b.head == from && b.id != ours)
            .map(|b| b.id)
            .or_else(|| d.version(from).map(|v| v.branch))
            .ok_or(words::THERE_IS_NO_SUCH_BRANCH)?;
        let base = base_of(&d.versions, into, from).ok_or(words::THEY_HAVE_NO_VERSION_IN_COMMON)?;
        let through = [
            through(&d.versions, base.id, into),
            through(&d.versions, base.id, from),
        ];
        let base = (base.id, base.number);
        let (Some(ours), Some(theirs)) = (
            self.merge_head(item, ours, into),
            self.merge_head(item, theirs, from),
        ) else {
            return Err(words::THERE_IS_NO_SUCH_BRANCH.into());
        };
        let clean = !self.pdm_has_changes(doc);
        // from the top, not where the last merge's rows were left
        if answers.is_empty() {
            crate::controls::scroll_top("merge-rows");
            crate::controls::scroll_top("merge-script");
        }
        // asked from the versions graph, or for a tab behind: in front
        if self.pdm_active_doc() != Some(doc) && !self.pdm_show_doc(doc) {
            return Err(words::ONLY_PARTS_CAN_BE_MERGED.into());
        }
        // what each changed, in words: read as Compare reads it
        // (an assembly's settings say themselves)
        let assembly = self.doc(doc).is_some_and(|d| d.state.assembly.is_some());
        // (as an algorithmic part's lines do)
        let script = self.doc(doc).is_some_and(|d| d.state.algo.is_some());
        let drawing = crate::pdm_docs::as_drawing(doc);
        let read = !assembly && !script && drawing.is_none();
        for v in [base.0, into, from].into_iter().filter(|_| read) {
            self.pdm_describe(item, v);
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let got = async {
                        Ok(Files {
                            base: c.open(item, base.0).await?,
                            ours: c.open(item, into).await?,
                            theirs: c.open(item, from).await?,
                        })
                    };
                    let got = got.await.map_err(|e| crate::pdm_state::say(&e));
                    Box::new(move |s: &mut AppState| s.merge_files(doc, from, got)) as Apply
                }
                .boxed()
            },
            move |s| {
                let away = s.pdm.away().into();
                s.merge_files(doc, from, Err(away))
            },
        );
        let mut m = Merging {
            item,
            assembly,
            script,
            code: None,
            drawing: drawing.map(|_| Default::default()),
            ours,
            theirs,
            base,
            through,
            files: None,
            answers,
            with: Default::default(),
            rows: vec![],
            others: vec![],
            left: 0,
            configurations: vec![],
            tab: None,
            shown_in: None,
            tab_seen: Default::default(),
            failed_before: Default::default(),
            fails_in: Default::default(),
            built: Default::default(),
            current: None,
            change: None,
            reveal: Default::default(),
            folded: self.settings.merge_only_changes,
            before: false,
            looks: Default::default(),
            looking: Default::default(),
            unseen: Default::default(),
            since: std::time::Instant::now(),
            asked: 0,
            answered: 0,
            began: false,
            clean,
            back: false,
            took: false,
            camera: Default::default(),
            not_merged: vec![],
            own_was: None,
            seen: None,
            painted: None,
            refused: None,
        };
        if let Some(e) = drawing.and_then(|id| self.drawing_by_id(id)) {
            e.selection.clear();
            e.hover = None;
            e.merging = Some(Box::new(m));
        } else if self.doc(doc).is_some() {
            // the versions open in tabs of their own, as they show there
            let others = [(Which::Side(Side::Theirs), from), (Which::Base, base.0)]
                .map(|(which, v)| Some((which, self.merge_look_of_tab(item, v, doc)?)));
            let d = self.doc_mut(doc).expect("just found");
            d.selection.clear();
            d.hover = None;
            // the branch as it is, before the merge takes its place in the view
            let look = Look::of_part(d);
            let all = d.configurations().iter();
            m.failed_before = (all.clone())
                .filter(|c| c.status == Some(cad_core::document::ConfigurationStatus::Fails))
                .map(|c| c.id)
                .collect();
            m.tab = (all.clone().count() > 1)
                .then(|| all.clone().find(|c| c.showing).map(|c| c.id))
                .flatten();
            m.shown_in = m.tab;
            m.looks = [((Which::Side(Side::Ours), m.tab), look)].into();
            for (which, look) in others.into_iter().flatten() {
                if look.of_tab == Some(m.tab) {
                    m.looks.insert((which, m.tab), look);
                }
            }
            m.camera = d.camera;
            d.merging = Some(Box::new(m));
        }
        // what to do is said there now, not that the branch was locked for it
        if self.status.as_ref().is_some_and(|(_, error)| !error) {
            self.status = None;
        }
        // the whole part, whatever of it was being looked at
        if drawing.is_none() {
            self.run("view.fit", Value::Null);
        }
        Ok(())
    }

    /// The model of version `v` as a tab other than `not` shows it, open there
    /// with nothing changed: nothing is read to show it beside a merge.
    fn merge_look_of_tab(&self, item: ItemId, v: VersionId, not: DocId) -> Option<Look> {
        let on = |l: &crate::pdm_docs::DocLink| l.item == item && l.version == v;
        let d = (self.pdm.docs.links.iter())
            .filter(|(d, l)| **d != not && on(l))
            .filter_map(|(d, _)| self.doc(*d))
            .find(|d| {
                let made = d.state.part.is_some() || d.state.assembly.is_some();
                let there = made && d.opening.is_none() && !d.loading;
                there && d.merging.is_none() && !self.pdm_has_changes(d.id)
            })?;
        let all = d.configurations().iter();
        let showing = (all.clone().count() > 1)
            .then(|| all.clone().find(|c| c.showing).map(|c| c.id))
            .flatten();
        let look = Look::of_part(d);
        (!look.scene.objects.is_empty()).then_some(Look {
            of_tab: Some(showing),
            ..look
        })
    }

    /// Why the merge showing cannot be done the other way round.
    pub(crate) fn merge_swap_refused(&self, m: &Merging) -> Option<cad_words::Text> {
        let into = m.theirs.branch_id;
        if let Err(why) = self.merge_is_news(m.item, into, m.ours.version) {
            return Some(why);
        }
        let lock = self.pdm_lock_on(m.item, into)?;
        if Some(lock.user.id) != self.pdm.me_id() {
            return Some(words::locked_by_name(first_name(&lock.user.name)));
        }
        if !self.pdm_this_computer(lock.device.id) {
            return Some(words::you_have_it_locked_on_device(&lock.device.name));
        }
        let open = self.pdm_doc_on(into)?;
        (self.pdm_access(open).is_editing() && self.pdm_has_changes(open))
            .then(|| words::COMMIT_YOUR_CHANGES_FIRST.into())
    }

    /// `pdm.merge_swap`: the other way round. This merge is cancelled,
    /// and the branch it was into goes into the other.
    pub(crate) fn merge_swap(&mut self) -> Result<(), cad_words::Text> {
        let m = self
            .merging()
            .ok_or(cad_words::Text::from(words::NOTHING_IS_BEING_MERGED))?;
        if let Some(why) = self.merge_swap_refused(m) {
            return Err(why);
        }
        let (item, into, from) = (m.item, m.theirs.branch_id, m.ours.version);
        self.merge_end(false)?;
        self.merge_into(item, into, from, None)
    }
}

/// What can be merged.
fn merges(kind: ItemKind) -> bool {
    matches!(
        kind,
        ItemKind::Part | ItemKind::Assembly | ItemKind::Drawing
    )
}

/// How a person is named where there is little room.
fn first_name(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}
