//! Releasing and reviewing in the app: the Release dialog (the level,
//! what the release would hold and each item's next revision as the
//! server plans it, what stands in the way and its fix), Submit for
//! Review or Release; the reviewer's review of one exact set of versions,
//! Approve and Reject; Make Obsolete. No GPUI; the views are
//! `pdm_release_views`.
//!
//! The dialog draws the plan as the tree of what uses what: one release message at the top for
//! everything, and a click on an item being released picks it for a message of its own, optional,
//! under the tree, beside the versions that go into its revision. Hide unchanged hides what is
//! released already and stays as it is.

use crate::app_state::AppState;
use crate::pdm_dialogs::Dialog;
use crate::pdm_link::Error as ClientError;
use crate::pdm_worker::Apply;
use cad_core::ids::DocId;
use cad_words::ui::pdm_interfaces as interfaces;
use cad_words::ui::pdm_release as words;
use futures::FutureExt as _;
use pdm_protocol::methods::{
    ApproveRelease, GetRelease, GetVersion, MakeObsolete, OnVersion, PlanRelease as PlanMethod,
    RejectRelease, SubmitRelease as SubmitMethod,
};
use pdm_protocol::{
    At, BranchId, ItemId, Level, Line, Obsolete, OnRelease, Plan, PlanRelease, Problem, ProjectId,
    Reject, Release, ReleaseId, ReleaseState, SubmitRelease, VersionId,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The Release dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseDialog {
    pub project: ProjectId,
    /// What was picked: the item and version released, with what it uses.
    pub top: At,
    pub level: Level,
    /// The server's plan, once it came.
    pub plan: Option<Plan>,
    pub planning: bool,
    pub error: Option<cad_words::Text>,
    /// Items released at Production with this though only prototypes
    /// before ("Release Revision 'A'").
    pub confirmed: BTreeSet<ItemId>,
    /// Labels typed where the scheme is free text.
    pub labels: BTreeMap<ItemId, String>,
    /// The composition: each line's item, by depth, in the order shown
    /// (assemblies, then what they use, drawings under their models).
    pub tree: Vec<TreeRow>,
    pub submitting: bool,
    /// The item picked for a message of its own: one released anew,
    /// never one that stays.
    pub picked: Option<ItemId>,
    /// Items whose rows under them are folded away.
    pub folded: BTreeSet<ItemId>,
    /// Hide unchanged: what stays as it is, hidden.
    pub hide_kept: bool,
    /// What goes into each item's revision: the versions since its last
    /// release on its line, newest first, as number and message; `true` at
    /// the end where more went before them than were read.
    pub history: HashMap<ItemId, (Vec<(u32, String)>, bool)>,
    /// The drawings whose message was filled in from the drawing.
    pub filled: BTreeSet<ItemId>,
}

/// One row of the release's tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub item: ItemId,
    pub depth: usize,
    /// How many times what it sits under uses it (×n).
    pub count: u32,
    /// Listed above already, under another: "As above", nothing under it.
    pub again: bool,
    /// Here only because this item has copies of items of it, which the row says.
    pub interface: Option<ItemId>,
}

/// A line's own message's text, by item: a re-plan reorders the rows,
/// never the items.
pub fn note_key(item: ItemId) -> String {
    format!("release.note.{}", item.0)
}

/// The release's message for everything in it.
pub const MESSAGE: &str = "release.message";

/// Versions read back along a line for what goes into its revision, at most.
const HISTORY: usize = 40;

/// How many of a release plan's lines are read from the server at once.
const LINES_AT_ONCE: usize = 8;

/// What a release plan's line `l` needs read: its version's references
/// (what it uses, how many of each), and, where it is revised, what goes
/// into its revision, back along its parents to its last release, never by
/// numbers, which run across branches (`HISTORY` at most, and whether
/// there were more).
async fn line_read(
    c: std::sync::Arc<crate::pdm_link::Link>,
    l: pdm_protocol::PlanLine,
) -> Result<
    (
        VersionId,
        Vec<(ItemId, u32)>,
        Option<(ItemId, (Vec<(u32, String)>, bool))>,
        // what a drawing says its next revision changes
        Option<(ItemId, String)>,
    ),
    ClientError,
> {
    let v = c
        .call::<GetVersion>(&OnVersion { version: l.version })
        .await?;
    let uses = v
        .manifest
        .references
        .iter()
        .map(|r| (r.item, r.listed().max(1)))
        .collect();
    let kept = l.becomes.is_none() && l.now.is_some();
    if kept {
        return Ok((l.version, uses, None, None));
    }
    let since = l.now.as_ref().map(|n| n.version);
    let mut went = vec![(v.number, v.message.clone())];
    let mut parent = v.parent;
    let mut more = false;
    while let Some(p) = parent {
        if Some(p) == since {
            break;
        }
        if went.len() >= HISTORY {
            more = true;
            break;
        }
        let pv = c.call::<GetVersion>(&OnVersion { version: p }).await?;
        if !pv.revisions.is_empty() {
            break;
        }
        went.push((pv.number, pv.message.clone()));
        parent = pv.parent;
    }
    let next = v.manifest.next_revision.map(|n| (l.item, n));
    Ok((l.version, uses, Some((l.item, (went, more))), next))
}

impl ReleaseDialog {
    /// What still stops the release: problems not fixed.
    pub fn blocking(&self) -> Vec<(ItemId, Problem)> {
        let Some(plan) = &self.plan else {
            return vec![];
        };
        let mut out = Vec::new();
        for l in &plan.lines {
            for p in &l.problems {
                let fixed = match p {
                    // what was picked is released at this level: asked for
                    Problem::OnlyPrototype { .. } if l.item == self.top.item => true,
                    Problem::OnlyPrototype { .. } => self.confirmed.contains(&l.item),
                    Problem::NeedsLabel => self
                        .labels
                        .get(&l.item)
                        .is_some_and(|t| !t.trim().is_empty()),
                    Problem::Editing { .. } | Problem::InterfaceUsers { .. } => true,
                    _ => false,
                };
                if !fixed {
                    out.push((l.item, p.clone()));
                }
            }
        }
        out
    }

    /// The release can be submitted.
    pub fn ready(&self) -> bool {
        self.plan.is_some() && !self.planning && !self.submitting && self.blocking().is_empty()
    }

    /// The plan's line of `item`.
    pub fn line(&self, item: ItemId) -> Option<&pdm_protocol::PlanLine> {
        self.plan.as_ref()?.lines.iter().find(|l| l.item == item)
    }

    /// Whether `item` is released as it was already and nothing new is made
    /// of it ("kept"; Hide unchanged hides it).
    pub fn kept(&self, item: ItemId) -> bool {
        self.line(item)
            .is_some_and(|l| l.becomes.is_none() && l.now.is_some())
    }

    /// The release's one item, where it holds no other (a part alone): the
    /// release's message says all there is to say of it, so it takes no
    /// message of its own.
    pub fn alone(&self) -> Option<ItemId> {
        match self.plan.as_ref()?.lines.as_slice() {
            [l] => Some(l.item),
            _ => None,
        }
    }

    /// How many items the release makes a revision of: what stays as it is
    /// goes with it and is not counted ("Send 9 for Review").
    pub fn going(&self) -> usize {
        self.plan.as_ref().map_or(0, |p| {
            p.lines
                .iter()
                .filter(|l| !(l.becomes.is_none() && l.now.is_some()))
                .count()
        })
    }

    /// The rows shown, as index into `tree`: none under a folded row, and
    /// with Hide unchanged none that is kept or listed above.
    pub fn shown(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut under: Option<usize> = None;
        for (i, r) in self.tree.iter().enumerate() {
            if let Some(d) = under {
                if r.depth > d {
                    continue;
                }
                under = None;
            }
            if self.folded.contains(&r.item) && !r.again {
                under = Some(r.depth);
            }
            if self.hide_kept && (r.again || self.kept(r.item)) {
                continue;
            }
            out.push(i);
        }
        out
    }

    /// Whether the row at `i` has rows under it, to fold.
    pub fn has_under(&self, i: usize) -> bool {
        let d = self.tree[i].depth;
        self.tree.get(i + 1).is_some_and(|n| n.depth > d)
    }
}

/// A review open: the release and which of its lines is showing.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewOpen {
    pub release: Release,
    pub index: usize,
    /// Comparing with the revision before, in the right pane.
    pub compare: bool,
    /// The documents its lines opened as, by line.
    pub docs: BTreeMap<usize, DocId>,
}

/// The composition of a plan: each line under what uses it, from the
/// versions' manifests (`refs`: version → the items it references, with how
/// many times). An item used again under another is a row of its own there,
/// "As above", with nothing under it.
pub fn composition(
    top: ItemId,
    lines: &[pdm_protocol::PlanLine],
    refs: &HashMap<VersionId, Vec<(ItemId, u32)>>,
) -> Vec<TreeRow> {
    let in_plan: BTreeSet<ItemId> = lines.iter().map(|l| l.item).collect();
    let version_of: HashMap<ItemId, VersionId> =
        lines.iter().map(|l| (l.item, l.version)).collect();
    let copied: HashMap<ItemId, Vec<ItemId>> = lines
        .iter()
        .map(|l| (l.item, l.interfaces.clone()))
        .collect();
    let placed: BTreeSet<ItemId> = lines
        .iter()
        .filter_map(|l| refs.get(&l.version))
        .flatten()
        .map(|(i, _)| *i)
        .collect();
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    struct Walk<'a> {
        version_of: &'a HashMap<ItemId, VersionId>,
        refs: &'a HashMap<VersionId, Vec<(ItemId, u32)>>,
        in_plan: &'a BTreeSet<ItemId>,
        copied: &'a HashMap<ItemId, Vec<ItemId>>,
        placed: &'a BTreeSet<ItemId>,
    }
    fn walk(
        w: &Walk,
        item: ItemId,
        depth: usize,
        count: u32,
        seen: &mut BTreeSet<ItemId>,
        out: &mut Vec<TreeRow>,
    ) {
        if !seen.insert(item) {
            out.push(TreeRow {
                item,
                depth,
                count,
                again: true,
                interface: None,
            });
            return;
        }
        out.push(TreeRow {
            item,
            depth,
            count,
            again: false,
            interface: None,
        });
        let Some(v) = w.version_of.get(&item) else {
            return;
        };
        // each item once under its user, its uses summed
        let mut under: Vec<(ItemId, u32)> = Vec::new();
        for (child, n) in w.refs.get(v).into_iter().flatten() {
            if !w.in_plan.contains(child) {
                continue;
            }
            match under.iter_mut().find(|(c, _)| c == child) {
                Some((_, m)) => *m += n,
                None => under.push((*child, *n)),
            }
        }
        for (child, n) in under {
            walk(w, child, depth + 1, n, seen, out);
        }
        // the parts it has copies of items of, where
        // nothing here uses the part itself
        for child in w.copied.get(&item).into_iter().flatten() {
            if !w.placed.contains(child) && !seen.contains(child) {
                let at = out.len();
                walk(w, *child, depth + 1, 1, seen, out);
                out[at].interface = Some(item);
            }
        }
    }
    let w = Walk {
        version_of: &version_of,
        refs,
        in_plan: &in_plan,
        copied: &copied,
        placed: &placed,
    };
    walk(&w, top, 0, 1, &mut seen, &mut out);
    // what nothing here uses (a drawing of the top) after, at the top level
    for l in lines {
        if !seen.contains(&l.item) {
            walk(&w, l.item, 1, 1, &mut seen, &mut out);
        }
    }
    out
}

impl AppState {
    /// `pdm.release`: the dialog for the active document's version
    /// (or `{"item", "version"}`), planned at once.
    fn pdm_open_release(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let uid = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
        };
        let (item, version) = match (self.pdm_item_arg(args), uid("version")) {
            (Some(i), Some(v)) => (i, VersionId(v)),
            _ => {
                let doc = self.pdm_doc_arg(args)?;
                let l = self
                    .pdm_link(doc)
                    .cloned()
                    .ok_or(cad_words::Text::from(words::NOT_IN_IMBREX_YET_ADD_TO))?;
                if l.editing && self.pdm_has_changes(doc) {
                    return Err(words::COMMIT_YOUR_CHANGES_FIRST_A_RELEASE.into());
                }
                // its part numbers clash, are shared or held by another
                // item: said before the server is asked, which refuses it
                // too
                if let Some((why, fix)) = self.pdm_numbers_refused(doc) {
                    return Err(numbers_refusal(why, fix));
                }
                (l.item, l.version)
            }
        };
        let summary = self
            .pdm
            .summary(item)
            .cloned()
            .ok_or(cad_words::Text::from(words::THAT_ITEM_IS_NOT_KNOWN_YET))?;
        let level = match args.get("level").and_then(Value::as_str) {
            Some("prototype") => Level::Prototype,
            Some("production") => Level::Production,
            // a first release is a prototype; once it has one, production
            _ if summary.revision.is_none() => Level::Prototype,
            _ => Level::Production,
        };
        self.pdm
            .view
            .texts
            .retain(|k, _| !k.starts_with("release.note."));
        self.pdm.view.texts.insert(MESSAGE.into(), String::new());
        self.pdm.view.dialog = Some(Dialog::Release(ReleaseDialog {
            project: summary.project,
            top: At { item, version },
            level,
            plan: None,
            planning: false,
            error: None,
            confirmed: BTreeSet::new(),
            labels: BTreeMap::new(),
            tree: vec![],
            submitting: false,
            picked: None,
            folded: BTreeSet::new(),
            hide_kept: false,
            history: HashMap::new(),
            filled: BTreeSet::new(),
        }));
        self.pdm_plan();
        self.pdm_focus(MESSAGE);
        Ok(())
    }

    /// Asks the server what the release would hold.
    fn pdm_plan(&mut self) {
        let Some(Dialog::Release(r)) = self.pdm.view.dialog.as_mut() else {
            return;
        };
        r.planning = true;
        r.error = None;
        let req = PlanRelease {
            project: r.project,
            level: r.level,
            items: vec![r.top],
        };
        let top = r.top.item;
        // the dialog this plan is for: another opened meanwhile (Esc, then
        // Release on another item), or its level changed, takes no answer
        // of this one's
        let asked = (r.top, r.level);
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let got = async {
                        use futures::{StreamExt as _, TryStreamExt as _};
                        let plan = c.call::<PlanMethod>(&req).await?;
                        // each line read beside the others, a few at a time: one after another, a release of
                        // many parts each with a long history waited on
                        // every version in turn
                        let each: Vec<_> = futures::stream::iter(plan.lines.clone())
                            .map(|l| line_read(c.clone(), l))
                            .buffer_unordered(LINES_AT_ONCE)
                            .try_collect()
                            .await?;
                        // the composition, from each version's references
                        let mut refs: HashMap<VersionId, Vec<(ItemId, u32)>> = HashMap::new();
                        let mut history = HashMap::new();
                        let mut said = Vec::new();
                        for (version, uses, went, next) in each {
                            refs.insert(version, uses);
                            said.extend(next);
                            if let Some((item, went)) = went {
                                history.insert(item, went);
                            }
                        }
                        Ok::<_, ClientError>((plan, refs, history, said))
                    }
                    .await;
                    Box::new(move |s: &mut AppState| {
                        let Some(Dialog::Release(r)) = s.pdm.view.dialog.as_mut() else {
                            return;
                        };
                        if (r.top, r.level) != asked {
                            return;
                        }
                        r.planning = false;
                        match got {
                            Ok((plan, refs, history, said)) if plan.level == r.level => {
                                r.tree = composition(top, &plan.lines, &refs);
                                r.history = history;
                                // one picked that stays as it is now
                                if let Some(p) = r.picked
                                    && plan.lines.iter().all(|l| {
                                        l.item != p || (l.becomes.is_none() && l.now.is_some())
                                    })
                                {
                                    r.picked = None;
                                }
                                // what each part revised changed since its
                                // revision now, for its row
                                let revised: Vec<_> = plan
                                    .lines
                                    .iter()
                                    .filter(|l| {
                                        l.kind == pdm_protocol::ItemKind::Part
                                            && l.becomes.is_some()
                                    })
                                    .filter_map(|l| {
                                        Some((l.item, l.now.as_ref()?.version, l.version))
                                    })
                                    .collect();
                                r.plan = Some(plan);
                                s.pdm_fill_messages(said);
                                for (item, from, to) in revised {
                                    s.pdm_want_changes(item, from, to);
                                }
                            }
                            Ok(_) => {}
                            Err(e) => r.error = Some(crate::pdm_state::say(&e)),
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                let away = s.pdm.away();
                if let Some(Dialog::Release(r)) = s.pdm.view.dialog.as_mut()
                    && (r.top, r.level) == asked
                {
                    r.planning = false;
                    r.error = Some(away.into());
                }
            },
        );
    }

    /// Each drawing's message filled in as what the drawing says its next
    /// revision changes, once: one typed over or cleared
    /// stays so.
    fn pdm_fill_messages(&mut self, said: Vec<(ItemId, String)>) {
        for (item, text) in said {
            let Some(Dialog::Release(r)) = self.pdm.view.dialog.as_mut() else {
                return;
            };
            if !r.filled.insert(item) {
                continue;
            }
            let key = if r.alone() == Some(item) {
                MESSAGE.to_owned()
            } else {
                note_key(item)
            };
            if !self.pdm.view.text(&key).trim().is_empty() {
                continue;
            }
            self.pdm.view.texts.insert(key.clone(), text);
            if self.pdm.view.field.as_ref().is_some_and(|f| f.key == key) {
                self.pdm_focus(&key);
            }
        }
    }

    /// The Release dialog's buttons (`pdm.dialog`).
    pub(crate) fn pdm_release_dialog(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let what = args.get("what").and_then(Value::as_str).unwrap_or_default();
        let Some(Dialog::Release(r)) = self.pdm.view.dialog.as_mut() else {
            return Ok(());
        };
        match what {
            "level" => {
                let level = match args.get("value").and_then(Value::as_str) {
                    Some("production") => Level::Production,
                    _ => Level::Prototype,
                };
                if level != r.level {
                    r.level = level;
                    r.plan = None;
                    r.confirmed.clear();
                    self.pdm_plan();
                }
                Ok(())
            }
            "undo_fix" => {
                if let Some(i) = self.pdm_item_arg(args)
                    && let Some(Dialog::Release(r)) = self.pdm.view.dialog.as_mut()
                {
                    r.confirmed.remove(&i);
                }
                Ok(())
            }
            "label" => {
                if let (Some(i), Some(t)) = (
                    self.pdm_item_arg(args),
                    args.get("text").and_then(Value::as_str),
                ) && let Some(Dialog::Release(r)) = self.pdm.view.dialog.as_mut()
                {
                    r.labels.insert(i, t.to_owned());
                }
                Ok(())
            }
            // an item released anew picked for a message of its own; again,
            // none
            "pick" => {
                let Some(i) = self.pdm_item_arg(args) else {
                    return Err(words::PDM_DIALOG_PICK_NEEDS_AN.into());
                };
                let Some(Dialog::Release(r)) = self.pdm.view.dialog.as_mut() else {
                    return Ok(());
                };
                if r.line(i).is_none() || r.kept(i) {
                    return Err(words::IT_STAYS_AS_IT_IS.into());
                }
                // alone, it has no message of its own to pick it for
                if r.alone().is_some() {
                    return Ok(());
                }
                r.picked = (r.picked != Some(i)).then_some(i);
                let picked = r.picked;
                self.pdm_commit_field();
                if let Some(p) = picked {
                    self.pdm_focus(&note_key(p));
                }
                Ok(())
            }
            "fold" => {
                if let Some(i) = self.pdm_item_arg(args)
                    && let Some(Dialog::Release(r)) = self.pdm.view.dialog.as_mut()
                    && !r.folded.remove(&i)
                {
                    r.folded.insert(i);
                }
                Ok(())
            }
            "hide_unchanged" => {
                r.hide_kept = !r.hide_kept;
                Ok(())
            }
            "go" => self.pdm_submit(),
            other => Err(words::pdm_dialog_no_other_in_release(&other)),
        }
    }

    /// Releases, or submits for review where the level asks for approval.
    fn pdm_submit(&mut self) -> Result<(), cad_words::Text> {
        self.pdm_commit_field();
        let message = self.pdm.view.text(MESSAGE).trim().to_owned();
        let notes: HashMap<ItemId, String> = self
            .pdm
            .view
            .texts
            .iter()
            .filter_map(|(k, v)| {
                let id = k.strip_prefix("release.note.")?;
                let id = ItemId(uuid::Uuid::parse_str(id).ok()?);
                let v = v.trim();
                (!v.is_empty()).then(|| (id, v.to_owned()))
            })
            .collect();
        let Some(Dialog::Release(r)) = self.pdm.view.dialog.as_mut() else {
            return Err(words::NOTHING_TO_RELEASE.into());
        };
        if !r.ready() {
            // the first part refused, with every reason it is
            let blocking = r.blocking();
            return Err(match blocking.first() {
                Some((item, _)) => {
                    let title = r
                        .plan
                        .as_ref()
                        .and_then(|p| p.lines.iter().find(|l| l.item == *item))
                        .map(|l| l.title.clone())
                        .unwrap_or_default();
                    let reasons: Vec<String> = blocking
                        .iter()
                        .filter(|(i, _)| i == item)
                        .map(|(_, p)| problem_words(p))
                        .collect();
                    words::part_cannot_be_released(
                        reasons.len(),
                        &title,
                        &reasons.join(cad_words::app::REASON_SEPARATOR.text()),
                    )
                }
                None => words::THE_PLAN_IS_NOT_READY_YET.into(),
            });
        }
        let plan = r.plan.clone().expect("ready");
        let req = SubmitRelease {
            id: ReleaseId::new(),
            project: r.project,
            level: r.level,
            lines: plan
                .lines
                .iter()
                .map(|l| Line {
                    item: l.item,
                    version: l.version,
                    revision: r
                        .labels
                        .get(&l.item)
                        .cloned()
                        .filter(|t| !t.trim().is_empty()),
                    raise: None,
                    // what stays as it is is released by nothing here
                    message: (r.alone().is_none() && (l.becomes.is_some() || l.now.is_none()))
                        .then(|| notes.get(&l.item).cloned())
                        .flatten(),
                })
                .collect(),
            message,
        };
        r.submitting = true;
        let needs = plan.approval.needed;
        // what it holds, but a working copy open here with work its file
        // lacks yet: that branch keeps its lock
        let unsaved: Vec<(ItemId, VersionId)> = self
            .pdm
            .docs
            .links
            .iter()
            .filter(|(d, l)| l.editing && self.pdm_unsaved(**d))
            .map(|(_, l)| (l.item, l.version))
            .collect();
        let released: Vec<(ItemId, VersionId)> = plan
            .lines
            .iter()
            .map(|l| (l.item, l.version))
            .filter(|x| !unsaved.contains(x))
            .collect();
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<SubmitMethod>(&req).await;
                    // a release never changes: the branches locked here
                    // standing on what it holds are let go
                    let mut let_go = Vec::new();
                    if r.is_ok() {
                        for (item, version) in released {
                            if let Ok(Some(b)) = c.unlock_released(item, version).await {
                                let_go.push((item, b));
                            }
                        }
                    }
                    Box::new(move |s: &mut AppState| match r {
                        Ok(rel) => {
                            s.pdm.view.dialog = None;
                            s.pdm.view.field = None;
                            s.pdm_released(&rel, needs, &let_go);
                        }
                        Err(e) => {
                            if let Some(Dialog::Release(d)) = s.pdm.view.dialog.as_mut() {
                                d.submitting = false;
                                d.error = Some(crate::pdm_state::say(&e));
                            }
                        }
                    }) as Apply
                }
                .boxed()
            },
            // said in the dialog, which stays to try again (the status bar
            // is under its scrim, and Release would stay Releasing…)
            |s| {
                let why = words::away_releases_wait(s.pdm.away());
                match s.pdm.view.dialog.as_mut() {
                    Some(Dialog::Release(d)) => {
                        d.submitting = false;
                        d.error = Some(why);
                    }
                    _ => s.pdm_say_failed(why),
                }
            },
        );
        Ok(())
    }

    /// A release went through: final, or waiting for its approvers; the
    /// branches it let go of read-only again.
    fn pdm_released(&mut self, rel: &Release, _needs: bool, let_go: &[(ItemId, BranchId)]) {
        let name = crate::pdm_tab::release_name(rel);
        let unlocked = match let_go.len() {
            0 => cad_words::Text::default(),
            n => words::their_branches_are_unlocked_lock_one(&n),
        };
        match rel.state {
            ReleaseState::Released => {
                self.notice(
                    words::released_name(&name),
                    Some(words::its_outputs_are_made_on_this(unlocked)),
                );
                self.pdm_queue_release(rel);
            }
            ReleaseState::InReview => self.notice(
                words::name_waits_for_review(&name),
                Some(words::its_approvers_needed_approvers_are_told(
                    &rel.approvers_needed,
                    unlocked,
                )),
            ),
            // approved, or needing no approval: every configuration's
            // geometry is baked first, here, and every set
            // of an algorithmic part's arguments it uses
            ReleaseState::Baking => {
                self.notice(
                    words::releasing_name(&name),
                    Some(words::the_geometry_of_each_configuration_and(unlocked)),
                );
                self.pdm_queue_release(rel);
            }
            ReleaseState::Rejected | ReleaseState::NotReleased => {}
        }
        for (item, branch) in let_go {
            self.pdm_let_go(*item, *branch);
        }
        self.pdm_load_reviews();
        let items: Vec<ItemId> = rel.lines.iter().map(|l| l.item).collect();
        self.pdm_items_changed(&items);
    }

    // ------------------------------------------------------------ review

    /// The release named, from the reviews heard (or asked for).
    fn pdm_release_of(&self, id: ReleaseId) -> Option<Release> {
        let r = &self.pdm.reviews;
        r.waiting
            .iter()
            .chain(r.submitted.iter())
            .chain(r.done.iter())
            .find(|x| x.id == id)
            .cloned()
    }

    /// `pdm.open_review {"release", "compare"?}`: its first line's
    /// exact version opens, with the review's header over it.
    fn pdm_open_review(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let id = args
            .get("release")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(ReleaseId)
            .or_else(|| self.pdm.reviews.waiting.first().map(|r| r.id))
            .ok_or(cad_words::Text::from(words::NOTHING_WAITS_FOR_YOUR_REVIEW))?;
        let compare = args.get("compare").and_then(Value::as_bool) == Some(true);
        match self.pdm_release_of(id) {
            Some(rel) => {
                self.pdm_review_show(rel, 0, compare);
                Ok(())
            }
            None => {
                let Some(w) = self.pdm.worker.as_mut() else {
                    return Err(crate::pdm_state::TURN_ON.into());
                };
                w.with_client(
                    move |c| {
                        async move {
                            let r = c.call::<GetRelease>(&OnRelease { release: id }).await;
                            Box::new(move |s: &mut AppState| match r {
                                Ok(rel) => s.pdm_review_show(rel, 0, compare),
                                Err(e) => s.pdm_failed(e),
                            }) as Apply
                        }
                        .boxed()
                    },
                    |s| s.pdm_say_failed(s.pdm.away()),
                );
                Ok(())
            }
        }
    }

    /// Shows a review's line `index`: its version, opened (or shown).
    fn pdm_review_show(&mut self, rel: Release, index: usize, compare: bool) {
        let Some(line) = rel.lines.get(index).cloned() else {
            return;
        };
        let docs = match &self.pdm.view.review {
            Some(r) if r.release.id == rel.id => r.docs.clone(),
            _ => BTreeMap::new(),
        };
        self.pdm.view.review = Some(ReviewOpen {
            release: rel,
            index,
            compare: compare || self.pdm.view.review.as_ref().is_some_and(|r| r.compare),
            docs,
        });
        // the item's history, for the revision before
        if !self.pdm.details.contains_key(&line.item) {
            self.pdm_load_item(line.item);
        }
        let shown = self.documents.iter().position(|d| {
            self.pdm_link(d.id)
                .is_some_and(|l| l.item == line.item && l.version == line.version)
        });
        match shown {
            // one the Add's tree opened out of sight takes a tab
            Some(i) => {
                self.unhide(i);
                self.show_part(i)
            }
            None => {
                let _ = self.run_result(
                    "pdm.open_version",
                    json!({ "item": line.item, "version": line.version }),
                );
            }
        }
        self.show_properties = true;
        self.pdm_review_changes();
    }

    /// The revision released before `rel`, at its level: what Review
    /// compares a line with.
    pub(crate) fn pdm_revision_before(
        &self,
        item: ItemId,
        rel: &Release,
    ) -> Option<pdm_protocol::Revision> {
        let d = self.pdm.details.get(&item)?;
        d.revisions
            .iter()
            .filter(|r| r.level == rel.level && r.release != rel.id && r.at <= rel.submitted_at)
            .max_by_key(|r| r.at)
            .cloned()
    }

    /// The review's line: what changed in its features since the revision
    /// before, read for its pane. Its item's history
    /// may come later: asked again when it does (`pdm_item_loaded`).
    pub(crate) fn pdm_review_changes(&mut self) {
        let Some(r) = self.pdm.view.review.as_ref() else {
            return;
        };
        let Some(line) = r.release.lines.get(r.index) else {
            return;
        };
        let (item, to) = (line.item, line.version);
        if let Some(before) = self.pdm_revision_before(item, &r.release) {
            self.pdm_want_changes(item, before.version, to);
        }
    }

    /// The review showing over the active document, if its version is one
    /// of the review's.
    pub fn pdm_review_here(&self) -> Option<&ReviewOpen> {
        let r = self.pdm.view.review.as_ref()?;
        let doc = self.active()?.id;
        let l = self.pdm_link(doc)?;
        r.release
            .lines
            .iter()
            .any(|x| x.item == l.item && x.version == l.version)
            .then_some(r)
    }

    /// A review's document's tab: "Review · Pump Housing C".
    pub fn pdm_review_label(&self, doc: DocId) -> Option<String> {
        let r = self.pdm.view.review.as_ref()?;
        let l = self.pdm_link(doc)?;
        let line = r
            .release
            .lines
            .iter()
            .find(|x| x.item == l.item && x.version == l.version)?;
        Some(words::review_title_revision(&line.revision, &line.title).to_string())
    }

    fn pdm_review_step(&mut self, by: i32) -> Result<(), cad_words::Text> {
        let r = self
            .pdm
            .view
            .review
            .clone()
            .ok_or(cad_words::Text::from(words::NO_REVIEW_IS_OPEN))?;
        let n = r.release.lines.len() as i32;
        let i = (r.index as i32 + by).rem_euclid(n.max(1)) as usize;
        self.pdm_review_show(r.release, i, r.compare);
        Ok(())
    }

    fn pdm_approve(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let id = args
            .get("release")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(ReleaseId)
            .or_else(|| self.pdm.view.review.as_ref().map(|r| r.release.id))
            .ok_or(cad_words::Text::from(words::WHICH_RELEASE))?;
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<ApproveRelease>(&OnRelease { release: id }).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(rel) => {
                            let name = crate::pdm_tab::release_name(&rel);
                            s.notice(
                                match rel.state {
                                    ReleaseState::Released => {
                                        words::approved_name_is_released(&name)
                                    }
                                    // the computer that submitted it bakes
                                    // each configuration and set of
                                    // arguments before it is made
                                    ReleaseState::Baking => {
                                        words::approved_name_is_released_once_its(&name)
                                    }
                                    _ => words::approved_name_waits_for_u32_more(
                                        &name,
                                        &(rel
                                            .approvers_needed
                                            .saturating_sub(rel.approvals.len() as u32)),
                                    ),
                                },
                                None,
                            );
                            if let Some(r) = &mut s.pdm.view.review
                                && r.release.id == rel.id
                            {
                                r.release = rel.clone();
                            }
                            s.pdm_load_reviews();
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    /// Reject: with a comment it is sent; without, its dialog asks for one.
    fn pdm_reject(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let id = args
            .get("release")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(ReleaseId)
            .or_else(|| self.pdm.view.review.as_ref().map(|r| r.release.id))
            .ok_or(cad_words::Text::from(words::WHICH_RELEASE))?;
        let comment = args
            .get("comment")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_owned();
        if comment.is_empty() {
            if args.get("comment").is_some() {
                return Err(words::SAY_WHY_WHOEVER_SUBMITTED_IT_READS.into());
            }
            self.pdm
                .view
                .texts
                .insert("reject.comment".into(), String::new());
            self.pdm.view.dialog = Some(Dialog::Reject { release: id });
            self.pdm_focus("reject.comment");
            return Ok(());
        }
        self.pdm.view.dialog = None;
        self.pdm.view.field = None;
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c
                        .call::<RejectRelease>(&Reject {
                            release: id,
                            comment,
                        })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(rel) => {
                            s.notice(
                                words::rejected_rel(&(crate::pdm_tab::release_name(&rel))),
                                Some(words::name_is_told_with_your_comment(
                                    &rel.submitted_by.name,
                                )),
                            );
                            s.pdm.view.review = None;
                            s.pdm_load_reviews();
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    /// Make Obsolete: `{"item", "level", "revision", "reason"}`.
    fn pdm_obsolete(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let item = self
            .pdm_item_arg(args)
            .ok_or(cad_words::Text::from(words::WHICH_ITEM))?;
        let label = args
            .get("revision")
            .and_then(Value::as_str)
            .ok_or(cad_words::Text::from(words::WHICH_REVISION))?
            .to_owned();
        let level = match args.get("level").and_then(Value::as_str) {
            Some("prototype") => Level::Prototype,
            _ => Level::Production,
        };
        // without a reason given: asked first (it is never undone)
        if args.get("reason").is_none() {
            self.pdm.view.texts.remove("obsolete.reason");
            self.pdm.view.dialog = Some(crate::pdm_dialogs::Dialog::Obsolete {
                item,
                level,
                revision: label,
            });
            self.pdm_focus("obsolete.reason");
            return Ok(());
        }
        let reason = args
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c
                        .call::<MakeObsolete>(&Obsolete {
                            item,
                            level,
                            revision: label,
                            reason,
                        })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(rev) => {
                            s.notice(
                                words::label_is_obsolete(&rev.label),
                                Some(words::THE_NEXT_REVISION_SUPERSEDES_IT.into()),
                            );
                            s.pdm_load_item(item);
                        }
                        Err(e) => s.pdm_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    /// `pdm.release` and the reviewer's commands; `None` when `id` is
    /// not one.
    pub(crate) fn pdm_release_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "pdm.release" => self.pdm_open_release(args),
            "pdm.submit_for_review" => self.pdm_submit(),
            "pdm.release_with" => {
                let item = self.pdm_item_arg(args);
                match (item, self.pdm.view.dialog.as_mut()) {
                    (Some(i), Some(Dialog::Release(r))) => {
                        r.confirmed.insert(i);
                        Ok(())
                    }
                    _ => Err(words::NOTHING_TO_RELEASE_IT_WITH.into()),
                }
            }
            "pdm.replace_component" => Err(words::REPLACE_IT_IN_THE_ASSEMBLY_COMMIT.into()),
            "pdm.open_review" => self.pdm_open_review(args),
            "pdm.review_next" => self.pdm_review_step(1),
            "pdm.review_previous" => self.pdm_review_step(-1),
            "pdm.compare_previous" => match self.pdm.view.review.as_mut() {
                Some(r) => {
                    r.compare = !r.compare;
                    Ok(())
                }
                None => Err(words::NO_REVIEW_IS_OPEN.into()),
            },
            "pdm.approve" => self.pdm_approve(args),
            "pdm.reject" => self.pdm_reject(args),
            "pdm.make_obsolete" => self.pdm_obsolete(args),
            _ => return None,
        };
        Some(r)
    }
}

/// A problem in a few words.
pub fn problem_words(p: &Problem) -> String {
    match p {
        Problem::Editing { by } => words::name_is_editing_it(&by.name).to_string(),
        Problem::OnlyPrototype { label } => {
            words::only_released_as_a_prototype_label(&label).to_string()
        }
        Problem::InReview { .. } => words::IN_ANOTHER_RELEASE_WAITING_FOR_REVIEW.text().into(),
        Problem::TwoVersions { .. } => words::TWO_VERSIONS_OF_IT_ARE_USED.text().into(),
        Problem::NeedsLabel => words::ITS_REVISION_IS_TYPED.text().into(),
        Problem::RequiredUnset { unset } => {
            let n: usize = unset.iter().map(|u| u.count()).sum();
            words::n_required_are_not_set(&n).to_string()
        }
        Problem::BodyNumbersClash { clashes } => {
            let n = clashes.len();
            words::n_part_are_given_to_bodies(&n).to_string()
        }
        Problem::InterfaceMoved { changed, gone, .. } => {
            let items: Vec<&String> = changed.iter().chain(gone).collect();
            interfaces::must_be_updated(cad_words::few_names_text(&items)).to_string()
        }
        Problem::InterfaceUsers { users } => {
            interfaces::n_released_parts_use_the_old(users.len()).to_string()
        }
        Problem::ScriptRefused { .. } => words::ITS_SCRIPT_MUST_BE_FIXED.text().into(),
        Problem::NumberHeld { holders } => held_said(
            &holders
                .iter()
                .map(|h| h.number.as_str())
                .collect::<Vec<_>>(),
        )
        .to_string(),
        Problem::ConfigurationsShareNumber { shared } => match shared.as_slice() {
            [one] => {
                words::names_share_the_part_number(names_said(&one.configurations), &one.number)
                    .to_string()
            }
            many => words::count_part_numbers_are_shared_by(many.len()).to_string(),
        },
    }
}

/// Why a release cannot be asked for, for its part numbers, and what to do first
/// (`fix`: "bodies" or "configurations", whose numbers to give): a number
/// another item holds is said alone (no `fix`) in words that say what to do
/// (`held_said`).
pub fn numbers_refusal(why: cad_words::Text, fix: &str) -> cad_words::Text {
    if fix.is_empty() {
        why
    } else {
        words::why_fix_commit_then_release(fix, why)
    }
}

/// The item holding a part number, as a sentence names it:
/// its title, then the configuration and body that give it.
pub fn holder_said(h: &pdm_protocol::NumberHolder) -> cad_words::Text {
    let mut out = cad_words::Text::verbatim(h.title.clone());
    for part in [&h.configuration, &h.body].into_iter().flatten() {
        out = words::item_configuration(part, out);
    }
    out
}

/// A configuration of an item, as a sentence names it: "Bracket › Long".
pub fn item_configuration(item: &str, configuration: &str) -> cad_words::Text {
    words::item_configuration(configuration, item)
}

/// What has no part number, each named: none
/// where every one has one.
pub fn numbers_needed_said(names: &[cad_words::Text]) -> Option<cad_words::Text> {
    let first = names.first()?;
    let second = names.get(1).cloned().unwrap_or_default();
    Some(words::first_needs_a_part_number(
        first.clone(),
        names.len() - 1,
        second,
    ))
}

/// The algorithmic parts whose scripts give no base number, each by its title: none where every one gives it.
pub fn base_numbers_needed_said(titles: &[&str]) -> Option<cad_words::Text> {
    let first = titles.first()?;
    Some(words::first_needs_a_base_number(first, titles.len() - 1))
}

/// An item's configurations that share a part number.
pub fn configurations_share_said(
    item: &str,
    configurations: &[String],
    number: &str,
) -> cad_words::Text {
    words::give_each_configuration_of_item(item, names_said(configurations), number)
}

/// An item's bodies of different shapes given one part number, `why`
/// saying which.
pub fn bodies_share_said(item: &str, why: cad_words::Text) -> cad_words::Text {
    words::give_each_body_of_item(item, why)
}

/// Why a version is not added or committed for its part numbers
/// (`Manifest::numbers_refusal`), `title` naming the item: the server's
/// check, in the user's language.
pub fn numbers_refusal_said(r: &pdm_protocol::NumbersRefusal, title: &str) -> cad_words::Text {
    use pdm_protocol::NumbersRefusal;
    match r {
        NumbersRefusal::Needed(blank) => {
            let names: Vec<cad_words::Text> = blank
                .iter()
                .map(|c| match c {
                    Some(c) => item_configuration(title, c),
                    None => cad_words::Text::verbatim(title.to_owned()),
                })
                .collect();
            numbers_needed_said(&names).unwrap_or_default()
        }
        NumbersRefusal::Shared(sh) => {
            configurations_share_said(title, &sh.configurations, &sh.number)
        }
        NumbersRefusal::Clashes(numbers) => {
            use cad_words::ui::app_body_numbers as bn;
            let why = match numbers.as_slice() {
                [one] => bn::number_is_given_to_bodies_of_2(one),
                many => bn::count_part_numbers_are_given_to(&many.len()),
            };
            bodies_share_said(title, why)
        }
    }
}

/// Configurations by name in a sentence: "Short and Long", "A, B, C and 2
/// more".
pub fn names_said(names: &[String]) -> cad_words::Text {
    cad_words::few_names_text(names)
}

/// What a card says of a number another item holds.
pub fn held_words(h: &pdm_protocol::NumberHolder) -> cad_words::Text {
    held_said(&[h.number.as_str()])
}

/// What is said of part numbers other items hold: the number, and that it
/// must be unique. Who holds it is not said: it was read as a riddle.
pub fn held_said(numbers: &[&str]) -> cad_words::Text {
    let mut seen = BTreeSet::new();
    let numbers: Vec<&str> = numbers
        .iter()
        .copied()
        .filter(|n| seen.insert(*n))
        .collect();
    match numbers.as_slice() {
        [] => cad_words::Text::default(),
        [first, rest @ ..] => words::part_number_already_exists_within(first, rest.len()),
    }
}

/// What a card says of configurations sharing a number.
pub fn shared_words(s: &pdm_protocol::SharedNumber) -> cad_words::Text {
    words::names_share_it_give_each(names_said(&s.configurations))
}

/// Why an algorithmic part's script stops its release, as its card says it: the manifest's sentence, then what to do.
pub fn script_words(why: &str) -> String {
    let mut first = why.chars();
    let why = match first.next() {
        Some(c) => c.to_uppercase().chain(first).collect::<String>(),
        None => String::new(),
    };
    words::trim_end_matches_fix_the_script(&why.trim_end_matches('.')).to_string()
}

/// Names in a sentence, the first three and how many more: "A", "A and B",
/// "A, B, C and 5 more".
fn some_names(names: &[String]) -> String {
    cad_words::few_names_text(names).to_string()
}

/// A part number given to bodies of different shapes, as the release dialog
/// says it: which bodies, where, and what to do.
pub fn clash_words(c: &pdm_protocol::BodyNumberClash) -> String {
    let within = if c.configurations.is_empty() {
        String::new()
    } else {
        words::in_configurations(&some_names(&c.configurations)).to_string()
    };
    match c.bodies.as_slice() {
        [one] => words::given_to_one_within_whose_shape(&one, &within).to_string(),
        bodies => words::given_to_bodies_within_which_are(&some_names(bodies), &within).to_string(),
    }
}

/// Where a required property is not set, as the release dialog says it:
/// "Not set in 8 of 36 configurations: M5 × 15, M5 × 20, M6 × 15 and 5
/// more"; with one configuration, "Not set".
pub fn unset_words(u: &pdm_protocol::UnsetProperty) -> String {
    if u.configurations.is_empty() {
        return words::NOT_SET.text().into();
    }
    let shown: Vec<&str> = u
        .configurations
        .iter()
        .take(3)
        .map(String::as_str)
        .collect();
    let more = u.configurations.len().saturating_sub(3);
    let names = if more > 0 {
        words::join_and_more_more(&shown.join(cad_words::app::LIST_SEPARATOR.text()), &more)
            .to_string()
    } else {
        match shown.as_slice() {
            [one] => (*one).to_owned(),
            [rest @ .., last] => {
                words::join_and_last(&rest.join(cad_words::app::LIST_SEPARATOR.text()), &last)
                    .to_string()
            }
            [] => String::new(),
        }
    };
    words::not_set_in_count_of_u32(
        &u.configurations.len(),
        &names,
        &(u.of.max(u.configurations.len() as u32)),
    )
    .to_string()
}

/// What Release offers on a version (This Part, the item page): nothing
/// once it is released at Production; at Production once it is a prototype
/// (the same version, released again, is main's next revision); else the
/// dialog's own choice. Obsolete revisions count for nothing.
pub fn release_offer(
    revisions: &[pdm_protocol::Revision],
) -> Option<(&'static str, Option<Level>)> {
    let live = || revisions.iter().filter(|r| !r.obsolete);
    if live().any(|r| r.level == Level::Production) {
        return None;
    }
    if live().any(|r| r.level == Level::Prototype) {
        return Some((words::RELEASE_TO_PRODUCTION.text(), Some(Level::Production)));
    }
    Some((words::RELEASE.text(), None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdm_protocol::*;

    #[test]
    fn a_prototype_offers_production_and_production_nothing() {
        let rev = |level, obsolete| Revision {
            item: ItemId::new(),
            level,
            label: "1.0.0".into(),
            version: VersionId::new(),
            release: ReleaseId::new(),
            at: 0,
            obsolete,
        };
        assert_eq!(release_offer(&[]), Some(("Release…", None)));
        assert_eq!(
            release_offer(&[rev(Level::Prototype, false)]),
            Some(("Release to Production…", Some(Level::Production)))
        );
        assert_eq!(
            release_offer(&[rev(Level::Prototype, false), rev(Level::Production, false)]),
            None
        );
        // a production revision made obsolete: released again as asked
        assert_eq!(
            release_offer(&[rev(Level::Production, true)]),
            Some(("Release…", None))
        );
    }

    fn line(item: ItemId, version: VersionId) -> PlanLine {
        PlanLine {
            item,
            kind: ItemKind::Part,
            title: "x".into(),
            version,
            number: 1,
            now: None,
            becomes: Some("A".into()),
            based_on: None,
            problems: vec![],
            uses: vec![],
            interfaces: vec![],
        }
    }

    #[test]
    fn a_plan_reads_as_its_composition() {
        let (asm, part, drawing, other) =
            (ItemId::new(), ItemId::new(), ItemId::new(), ItemId::new());
        let (va, vp, vd, vo) = (
            VersionId::new(),
            VersionId::new(),
            VersionId::new(),
            VersionId::new(),
        );
        let lines = vec![
            line(part, vp),
            line(asm, va),
            line(drawing, vd),
            line(other, vo),
        ];
        let mut refs = HashMap::new();
        refs.insert(va, vec![(part, 1), (other, 1)]);
        refs.insert(vd, vec![(asm, 1)]);
        let tree = composition(asm, &lines, &refs);
        let rows: Vec<_> = tree.iter().map(|r| (r.item, r.depth)).collect();
        // the drawing after, with what it draws under it, already shown
        assert_eq!(
            rows,
            vec![(asm, 0), (part, 1), (other, 1), (drawing, 1), (asm, 2)]
        );
        let again: Vec<_> = tree.iter().map(|r| r.again).collect();
        assert_eq!(again, [false, false, false, false, true]);
    }

    #[test]
    fn a_prototype_needs_confirming_before_production() {
        // a component only released as a prototype, under the item picked
        let (item, top) = (ItemId::new(), ItemId::new());
        let mut l = line(item, VersionId::new());
        l.problems = vec![Problem::OnlyPrototype { label: "P1".into() }];
        let mut d = ReleaseDialog {
            project: ProjectId::new(),
            top: At {
                item: top,
                version: VersionId::new(),
            },
            level: Level::Production,
            plan: Some(Plan {
                level: Level::Production,
                lines: vec![l],
                approval: Approval {
                    needed: false,
                    approvers: 1,
                    by: pdm_protocol::Role::Approver,
                },
            }),
            planning: false,
            error: None,
            confirmed: BTreeSet::new(),
            labels: BTreeMap::new(),
            tree: vec![],
            submitting: false,
            picked: None,
            folded: BTreeSet::new(),
            hide_kept: false,
            history: HashMap::new(),
            filled: BTreeSet::new(),
        };
        assert!(!d.ready());
        d.confirmed.insert(item);
        assert!(d.ready());
    }
}
