//! A branch merged from the command line: what can be merged, a merge
//! started, its conflicts read and resolved, and finished or cancelled. Each
//! goes the way the merge view's does (`pdm.merge…`), so the user sees it
//! there as it goes and can take over at any point. Nothing here commits:
//! that stays the user's.
//!
//! A program says the two branches as `into` and `from`, or by their names.

use super::*;
use crate::pdm_compare::Described;
use crate::pdm_merge::{Merging, Which, taken};
use crate::pdm_merge_configurations::own_to;
use crate::pdm_merge_rows::{Setting, change_of, suppressed_by, taken_from, unchanged};
use cad_protocol::merge::{Change, Row, Side, What};
use cad_words::in_english;
use pdm_protocol::ItemId;

const NONE_RUNS: &str = "Nothing is being merged: merge.branches says what can be, and \
                         merge.begin starts one";

fn change_said(c: Change) -> &'static str {
    match c {
        Change::Added => "added",
        Change::Changed => "changed",
        Change::Deleted => "deleted",
        Change::Moved => "moved",
        Change::Used => "used by a feature it added",
    }
}

fn side_said(s: Side) -> &'static str {
    match s {
        Side::Ours => "into",
        Side::Theirs => "from",
    }
}

fn kind_said(r: &Row) -> &'static str {
    match &r.what {
        What::Feature { .. } => "feature",
        What::Component { .. } => "component",
        What::Mate { .. } => "mate",
        What::ComponentPattern { .. } => "component pattern",
        What::Variable => "variable",
        What::Property => "property",
        What::Configuration { .. } => "configuration",
        What::Body { .. } => "body",
        What::Lines { .. } => "lines",
        What::Sheet { .. } => "sheet",
        What::View { .. } => "view",
        What::DrawnModel => "model",
        What::DrawingSettings => "drawing",
        What::DrawingStyle => "style",
        What::DrawingRevisions => "revisions",
        What::Order => "order",
        What::Other { .. } => "part",
    }
}

impl AppState {
    /// [`Self::script_do`] for a merge's own actions; none for any other.
    pub(super) fn script_merge_do(
        &mut self,
        action: &str,
        args: &Value,
    ) -> Option<Result<Did, super::Refusal>> {
        Some(match action {
            "merge.branches" => self.merge_branches_said().map(Did::Done),
            "merge.begin" => self.merge_begin(args),
            "merge.state" => self.merge_doc().map(|doc| self.merge_then(doc)),
            "merge.configuration" => self.merge_configuration_shown(args),
            "merge.answer" => self.merge_answered(args),
            "merge.finish" => self.merge_finished(),
            "merge.cancel" => self.merge_doc().and_then(|_| {
                self.script_run("pdm.merge_cancel", json!({ "force": true }))?;
                Ok(Did::Done(json!({ "cancelled": true })))
            }),
            _ => return None,
        })
    }

    /// The document a merge's action is of: the one merging, where the one
    /// asked of is another branch of the same part.
    pub(super) fn script_merge_of(&self, action: &str, doc: DocId) -> DocId {
        if !action.starts_with("merge.") || matches!(action, "merge.begin" | "merge.branches") {
            return doc;
        }
        self.merge_item(doc)
            .and_then(|item| self.merging_of(item))
            .map_or(doc, |(d, _)| d)
    }

    fn merge_item(&self, doc: DocId) -> Option<ItemId> {
        self.pdm_link(doc).map(|l| l.item)
    }

    fn merging_of(&self, item: ItemId) -> Option<(DocId, &Merging)> {
        self.merge_docs().into_iter().find_map(|d| {
            let m = self.merge_of(d)?;
            (m.item == item).then_some((d, m))
        })
    }

    /// Whether request `i`, a merge's, waits: the branch is being locked and
    /// opened, the versions read, or the merge built as answered so far.
    pub(super) fn script_merge_waits(&self, i: usize) -> bool {
        let a = &self.script.asked[i];
        if a.stage != Stage::Working
            || a.then.is_none()
            || !a.request.action.starts_with("merge.")
            || matches!(
                self.kernel_status,
                KernelStatus::Lost(_) | KernelStatus::Down(_)
            )
        {
            return false;
        }
        let Some(item) = a.doc.and_then(|d| self.merge_item(d)) else {
            return false;
        };
        if self
            .pdm
            .docs
            .merge_wanted
            .as_ref()
            .is_some_and(|w| w.item == item)
        {
            return true;
        }
        self.merging_of(item).is_some_and(|(_, m)| {
            let reads = [m.base.0, m.ours.version, m.theirs.version]
                .iter()
                .any(|v| matches!(self.pdm.compared.versions.get(v), Some(Described::Reading)));
            m.working() || !m.read() || reads
        })
    }

    fn merge_doc(&self) -> Result<DocId, super::Refusal> {
        self.merge_showing()
            .filter(|d| self.merge_of(*d).is_some())
            .ok_or_else(|| NONE_RUNS.into())
    }

    /// What shows, that a merge can run in, and what it is called.
    fn merge_shows(&self) -> Result<(DocId, String), super::Refusal> {
        let doc = self.merge_showing();
        doc.and_then(|d| Some((d, self.merge_doc_name(d)?)))
            .ok_or_else(|| "No part, assembly or drawing shows".into())
    }

    fn merge_branches_said(&self) -> Result<Value, super::Refusal> {
        let (doc, label) = self.merge_shows()?;
        let not = || {
            super::Refusal::from(format!(
                "{label} is not in {}, or no branch of it shows",
                cad_brand::PDM
            ))
        };
        let (item, into) = self.merge_branch_of(doc).ok_or_else(not)?;
        let name = self.merge_branch(item, into).ok_or_else(not)?.name.clone();
        if !self.merge_offered(item, Some(doc)) {
            return Err(format!("{label} has no other branch to merge").into());
        }
        let list: Vec<Value> = in_english(|| self.merge_choices(item, into))
            .into_iter()
            .map(|c| {
                let mut out = json!({
                    "branch": c.head.branch,
                    "version": c.head.number,
                    "by": c.head.who,
                });
                if let Some(n) = c.merged_in {
                    out["merged_in"] = json!(n);
                }
                if self.merge_leaves_out(item, c.head.branch_id) {
                    out["uncommitted_changes_left_out"] = json!(true);
                }
                out
            })
            .collect();
        let mut out = json!({ "into": name, "branches": list });
        if let Some(why) = self.merge_into_refused(item, into) {
            out["cannot"] = json!(why.english());
        }
        Ok(out)
    }

    fn merge_begin(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let (doc, label) = self.merge_shows()?;
        let (item, own) = self
            .merge_branch_of(doc)
            .ok_or_else(|| super::Refusal::from(format!("{label} is not in {}", cad_brand::PDM)))?;
        let named = |key: &str| {
            let Some(name) = args.get(key).and_then(Value::as_str) else {
                return Ok(None);
            };
            match self.merge_named(item, name) {
                Some(b) => Ok(Some(b)),
                None => Err(super::Refusal::from(format!(
                    "{label} has no branch called {name}: merge.branches lists them"
                ))),
            }
        };
        let from = named("from")?.ok_or("Say which branch is merged: from=…")?;
        let into = named("into")?.unwrap_or(own);
        if from == into {
            return Err(
                "from and into are the same branch: into is the one the document \
                        shows where it is not given"
                    .into(),
            );
        }
        let args = json!({ "item": item, "into": into, "from": from, "doc": doc.0 });
        self.script_run("pdm.merge", args)?;
        Ok(Did::Then(Box::new(move |s, _| {
            if let Some((d, _)) = s.merging_of(item) {
                return Ok(s.merge_said(d));
            }
            let why = (s.pdm.docs.merge_stopped.as_ref())
                .map_or_else(|| "it was cancelled".to_owned(), |w| w.english());
            Err((format!("The merge did not start: {why}"), None))
        })))
    }

    /// The answer once the merge is built as answered.
    fn merge_then(&self, doc: DocId) -> Did {
        let item = self.merge_item(doc);
        Did::Then(Box::new(move |s, _| {
            match item.and_then(|i| s.merging_of(i)).map(|(d, _)| d) {
                Some(d) => Ok(s.merge_said(d)),
                None => Err((
                    "The merge ended meanwhile: the user finished or cancelled it".into(),
                    None,
                )),
            }
        }))
    }

    /// The merge in `doc` as it stands.
    fn merge_said(&self, doc: DocId) -> Value {
        let Some(m) = self.merge_of(doc) else {
            return Value::Null;
        };
        in_english(|| {
            let setting = |s: &Setting, takes: Option<Side>| {
                json!({
                    "setting": setting_named(s),
                    "before": s.base,
                    "into": s.ours,
                    "from": s.theirs,
                    "takes": takes.map(side_said),
                })
            };
            let changed = |list: Vec<Setting>, side: Side| -> Vec<Value> {
                list.iter()
                    .map(|s| json!({ "setting": setting_named(s), "before": s.base, "now": s.of(side) }))
                    .collect()
            };
            // what only one configuration has says which
            let of_one = |r: &Row, out: &mut Value| {
                let Some(id) = own_to(r) else { return };
                let c = m.configurations.iter().find(|c| c.id == id);
                out["configuration"] = json!(c.map(|c| &c.name));
                let also = m.asked_in(r);
                if r.conflict.is_some() && !also.is_empty() {
                    let names: Vec<&str> = also.iter().map(|c| c.name.as_str()).collect();
                    out["also_in"] = json!(names);
                }
            };
            // a script's lines, as they were and as each branch has them
            let texts = |r: &Row, out: &mut Value| {
                let of = |which| crate::pdm_merge_script::text_in(m, r, which);
                let Some(before) = of(Which::Base) else {
                    return;
                };
                out["lines"] = json!({
                    "before": before,
                    "into": of(Which::Side(Side::Ours)),
                    "from": of(Which::Side(Side::Theirs)),
                });
            };
            let mut conflicts = vec![];
            let mut changes = vec![];
            for r in m.all() {
                let name = self.merge_label(r);
                if let Some(c) = &r.conflict {
                    let now = taken(c);
                    let settings = self.merge_settings(m, r);
                    let mut out = json!({
                        "name": name,
                        "kind": kind_said(r),
                        "into": change_said(change_of(c, Side::Ours)),
                        "from": change_said(change_of(c, Side::Theirs)),
                        "resolved": c.answered,
                        "both": c.both,
                    });
                    if settings.is_empty() {
                        out["takes"] = json!(now.first().copied().flatten().map(side_said));
                        // what the one that kept it changed of it
                        for side in [Side::Ours, Side::Theirs] {
                            let list = changed(self.merge_changed(m, r, side), side);
                            if change_of(c, side) == Change::Changed && !list.is_empty() {
                                out["changed"] = json!(list);
                            }
                        }
                    } else {
                        out["settings"] = settings
                            .iter()
                            .map(|s| setting(s, now.get(s.unit).copied().flatten()))
                            .collect();
                    }
                    of_one(r, &mut out);
                    texts(r, &mut out);
                    conflicts.push(out);
                } else if !unchanged(r) {
                    let both = [Side::Ours, Side::Theirs];
                    let by = both.into_iter().find(|s| suppressed_by(r, *s));
                    let by_both = both.into_iter().all(|s| taken_from(r, s));
                    let mut out = json!({
                        "name": name,
                        "kind": kind_said(r),
                        "by": r.from.or(by).map(side_said),
                        "change": change_said(r.change.unwrap_or(Change::Changed)),
                    });
                    if r.from.is_none() && by_both {
                        out["by"] = json!("both");
                    }
                    if r.change.is_none_or(|c| c == Change::Changed) {
                        // one may have suppressed what the other changed
                        let list: Vec<Value> = [Side::Ours, Side::Theirs]
                            .into_iter()
                            .flat_map(|side| changed(self.merge_changed(m, r, side), side))
                            .collect();
                        out["settings"] = json!(list);
                    }
                    if let Some(side) = r.gone_in {
                        out["by"] = json!(side_said(side));
                        out["change"] = json!(change_said(Change::Deleted));
                        out["kept"] = json!(m.of_kind(
                            "",
                            "the component it is on is kept",
                            "the sheet or the view it is made from is kept"
                        ));
                    }
                    if r.dropped {
                        out["left_out"] = json!(m.of_kind(
                            "",
                            "the component it is on is deleted",
                            "the sheet or the view it is made from is deleted"
                        ));
                    }
                    of_one(r, &mut out);
                    texts(r, &mut out);
                    changes.push(out);
                }
            }
            let failing: Vec<Value> = m
                .failing()
                .iter()
                .map(|r| {
                    json!({
                        "name": self.merge_label(r),
                        "why": r.fails.as_ref().map(|w| w.english()),
                    })
                })
                .collect();
            let mut out = json!({
                "into": { "branch": m.ours.branch, "version": m.ours.number },
                "from": { "branch": m.theirs.branch, "version": m.theirs.number },
                "before": m.base.1,
                "left": m.left,
                "conflicts": conflicts,
                "changes": changes,
                "failing": failing,
            });
            // the script's own reason where it is no line's
            if let Some((None, why)) = m.script_fails() {
                out["failing"] = json!([{ "name": "the script", "why": why.english() }]);
            }
            if !m.not_merged.is_empty() {
                let said = |s: &String| crate::pdm_merge_rows::not_merged_said(s).0;
                out["not_merged"] = json!(
                    m.not_merged
                        .iter()
                        .map(|s| said(s).text())
                        .collect::<Vec<_>>()
                );
            }
            if self.merge_leaves_out(m.item, m.theirs.branch_id) {
                out["from"]["uncommitted_changes_left_out"] = json!(true);
            }
            if !m.configurations.is_empty() {
                let list: Vec<Value> = m
                    .configurations
                    .iter()
                    .map(|c| {
                        let is = m.standing(c.id);
                        json!({
                            "name": c.name,
                            "left": is.left,
                            "does_not_build": is.fails,
                            "showing": m.tab == Some(c.id),
                        })
                    })
                    .collect();
                out[m.of_kind("configurations", "configurations", "sheets")] = json!(list);
            }
            out
        })
    }

    /// The configuration of the merge called `name`.
    fn merge_configuration_named(
        m: &Merging,
        name: &str,
    ) -> Result<cad_core::ids::ConfigurationId, super::Refusal> {
        let all = &m.configurations;
        match all.iter().find(|c| c.name.eq_ignore_ascii_case(name)) {
            Some(c) => Ok(c.id),
            None if all.is_empty() => Err("It has one configuration".into()),
            None => {
                let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
                Err(format!(
                    "There is no configuration called {name}: they are {}",
                    names.join(", ")
                )
                .into())
            }
        }
    }

    fn merge_configuration_shown(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let doc = self.merge_doc()?;
        let name = args.get("configuration").and_then(Value::as_str);
        let m = self.merging().ok_or(NONE_RUNS)?;
        let id = Self::merge_configuration_named(m, name.unwrap_or_default())?;
        self.script_run("pdm.merge_configuration", json!({ "id": id.0 }))?;
        Ok(self.merge_then(doc))
    }

    fn merge_answered(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let doc = self.merge_doc()?;
        let text = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        };
        let m = self.merging().ok_or(NONE_RUNS)?;
        let take = text("take").ok_or("Say which is kept: take=into, from, both or none")?;
        // by what it is, or by the branch's own name
        let take = match take {
            "into" => "ours",
            "from" => "theirs",
            "both" | "none" => take,
            t if t == m.ours.branch => "ours",
            t if t == m.theirs.branch => "theirs",
            t => {
                return Err(format!(
                    "take is into, from, both or none, or a branch's name ({} or {}), not {t}",
                    m.ours.branch, m.theirs.branch
                )
                .into());
            }
        };
        let Some(name) = text("conflict") else {
            if !matches!(take, "ours" | "theirs") {
                return Err("Say which conflict: conflict=… (merge.state lists them)".into());
            }
            self.script_run("pdm.merge_answer", json!({ "rest": take }))?;
            return Ok(self.merge_then(doc));
        };
        let args = in_english(|| {
            let asked_of = match text("configuration") {
                Some(name) => Some(Self::merge_configuration_named(m, name)?),
                None => None,
            };
            let mut called: Vec<&Row> = m
                .all()
                .filter(|r| r.conflict.is_some() && self.merge_label(r).eq_ignore_ascii_case(name))
                .collect();
            if let Some(id) = asked_of {
                called.retain(|r| own_to(r).is_none_or(|x| x == id));
            } else if called.len() > 1 {
                // one that asks the same in each is resolved in each with the
                // first; else it must be said which
                let same = called
                    .iter()
                    .all(|r| r.same.is_some() && r.same == called[0].same);
                let shared = called.iter().any(|r| own_to(r).is_none());
                if !same && !shared {
                    return Err(super::Refusal::from(format!(
                        "{name} is a conflict in several configurations, not the same in each: \
                         say which with configuration=…"
                    )));
                }
            }
            let Some(r) = called.first().copied() else {
                let names: Vec<String> = m
                    .all()
                    .filter(|r| r.conflict.is_some())
                    .map(|r| self.merge_label(r))
                    .collect();
                return Err(super::Refusal::from(match names.is_empty() {
                    true => "This merge has no conflicts: merge.finish".to_owned(),
                    false => format!(
                        "There is no conflict called {name}: they are {}",
                        names.join(", ")
                    ),
                }));
            };
            let Some(label) = text("setting") else {
                return Ok(json!({ "key": r.key, "answer": take }));
            };
            let mut settings = self.merge_settings(m, r);
            for s in settings.iter_mut().filter(|s| s.label.is_empty()) {
                s.label = "value".into();
            }
            let Some(s) = settings
                .iter()
                .find(|s| s.label.eq_ignore_ascii_case(label))
            else {
                let names: Vec<&str> = settings.iter().map(|s| s.label.as_str()).collect();
                return Err(format!(
                    "{name} has no setting called {label} to choose: {}",
                    if names.is_empty() {
                        "it is kept or not as a whole".to_owned()
                    } else {
                        format!("they are {}", names.join(", "))
                    }
                )
                .into());
            };
            if take == "both" {
                return Err("A setting is taken from one branch: take=into or take=from".into());
            }
            let unit = (r.conflict.as_ref())
                .filter(|c| c.both)
                .and_then(|c| c.units.get(s.unit));
            Ok(match unit {
                Some(u) => json!({ "key": r.key, "unit": u.key, "side": take }),
                // its one setting is all of it
                None => json!({ "key": r.key, "answer": take }),
            })
        })?;
        self.script_run("pdm.merge_answer", args)?;
        Ok(self.merge_then(doc))
    }

    fn merge_finished(&mut self) -> Result<Did, super::Refusal> {
        let doc = self.merge_doc()?;
        let (from, left, failing, elsewhere) = {
            let m = self.merging().ok_or(NONE_RUNS)?;
            let mut failing: Vec<String> =
                in_english(|| m.failing().iter().map(|r| self.merge_label(r)).collect());
            if matches!(m.script_fails(), Some((None, _))) {
                failing.push("the script".into());
            }
            let elsewhere: Vec<String> = (m.failing_elsewhere().iter())
                .map(|c| c.name.clone())
                .collect();
            (m.theirs.branch.clone(), m.left, failing, elsewhere)
        };
        self.script_run("pdm.merge_finish", Value::Null)?;
        Ok(Did::Then(Box::new(move |s, _| {
            let label = s.merge_doc_name(doc);
            let mut out = json!({
                "finished": label,
                "from": from,
                "not_resolved": left,
                "failing": failing,
                "next": "It shows the merge as one step of Undo. It is not committed: \
                         tell the user to look it over and commit it.",
            });
            if !elsewhere.is_empty() {
                out["does_not_build_in"] = json!(elsewhere);
            }
            Ok(out)
        })))
    }
}

/// What a setting is called; a variable has the one, its value.
fn setting_named(s: &Setting) -> &str {
    if s.label.is_empty() {
        "value"
    } else {
        &s.label
    }
}
