//! `merge.set`: one branch of a part or an assembly merged into
//! the one open, against the version both come from (`cad_protocol::merge`).
//!
//! Three documents of one item, each an object at a time: what is the same in
//! two of them is no question, and what both branches changed is a conflict,
//! answered with one, the other or both. The merge is made in a copy of the
//! part and the part turned into it in the app's open step (`Model::
//! turn_into`), built as after any change, so nothing here builds, shows or
//! undoes in a way of its own.
//!
//! - `align`: the three in one set of ids. Two branches give their new
//!   features the same ids, one after the other from where they parted, and a
//!   feature's faces and edges are named after it: the other branch's are
//!   given new ones, every reference to them with them.
//! - `objects`: a feature compared setting by setting, and made of both.
//! - `assembly`: what an assembly's components, mates and patterns are to each
//!   other, and to the user.
//! - `values`: variables, configurations, properties, bodies: names with
//!   values.
//! - `splice`: the two timelines as one.
//! - `script`: an algorithmic part's, whose script is merged line by line
//!   instead of all of the above.

mod align;
mod assembly;
mod objects;
mod script;
mod splice;
mod values;

use crate::doc::Doc;
use crate::{Answer, Engine, plain, refuse};
use align::Aligned;
use assembly::Known;
use cad_core::ids::{ConfigurationId, DocId, ObjectName};
use cad_features::Feature;
use cad_model::{Data as _, Document, Model, ObjectId};
use cad_occt::Cancel;
use cad_protocol::envelope::RpcError;
use cad_protocol::merge::{self as pm, Answer as Pick, Change, Conflict, Row, Side, Values, What};
use cad_words::engine::merge as words;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// The document attribute that lists the versions merged into the part
/// ([`Note`]), the oldest first.
pub(crate) const MERGES: &str = "merges";

/// A version merged into the part, and the ids its objects were given here
/// where they are not the ones they have there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Note {
    #[serde(flatten)]
    merged: pm::Merged,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    ids: BTreeMap<u64, u64>,
    /// The labels given to what it added, where another object had theirs,
    /// by the ids here: no change of the user's, for the next merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    labels: BTreeMap<u64, String>,
}

fn notes(doc: &Document<Feature>) -> Vec<Note> {
    doc.attr(MERGES)
        .and_then(|v| Vec::<Note>::deserialize(v).ok())
        .unwrap_or_default()
}

/// The versions merged into the part, for its tree.
pub(crate) fn merged(doc: &Document<Feature>) -> Vec<cad_core::document::MergedVersion> {
    notes(doc)
        .into_iter()
        .map(|n| cad_core::document::MergedVersion {
            version: n.merged.version,
            branch: n.merged.branch,
        })
        .collect()
}

/// A merge under way, kept with its document until the app's transaction
/// ends: the versions read and put in one set of ids once, whatever is
/// answered after.
pub(crate) struct Open {
    files: (PathBuf, PathBuf),
    version: pm::Merged,
    three: Aligned,
    /// What an assembly's objects are together.
    known: Known,
    /// The two versions as read, for what they built.
    base: Doc,
    theirs: Doc,
    /// The part's features that failed before the merge.
    failing: BTreeSet<ObjectId>,
    /// The configuration the part showed then.
    showed: ConfigurationId,
    /// What fails in either branch by itself, by the configuration (none: the
    /// part has one), once a feature fails in the merge there.
    failing_in: BTreeMap<Option<ConfigurationId>, BTreeSet<ObjectId>>,
    /// What each changed feature's settings are to the user.
    said: objects::Said,
    /// How the part's configurations stood, put back if the merge is not kept.
    built: BTreeMap<ConfigurationId, crate::configurations::Kept>,
}

impl Open {
    /// The merge is not kept: the part's configurations stand as they did,
    /// the results of the one showing found again.
    pub(crate) fn given_up(self, d: &mut Doc) {
        d.built = self.built;
        let showing = d.model.configurations().showing;
        crate::configurations::warm(d, showing);
    }
}

/// Two branches' version of one object, in the merge.
#[derive(Default)]
struct Decided {
    from: Option<Side>,
    change: Option<Change>,
    conflict: Option<Conflict>,
    units: Vec<pm::Unit>,
    follows: Vec<pm::Follows>,
    gone_in: Option<Side>,
    dropped: bool,
}

/// What is round the document merged: an assembly's parts are found among them.
struct Around<'a> {
    docs: &'a BTreeMap<DocId, Doc>,
    reads: &'a crate::algo::Reads,
    cancel: &'a Cancel,
}

pub fn set(e: &mut Engine, p: pm::SetParams) -> Answer {
    let (cancel, reads) = (e.cancel.clone(), crate::algo::Reads::of(e));
    e.doc(p.doc)?;
    let mut d = e.docs.remove(&p.doc).expect("just found");
    let around = Around {
        docs: &e.docs,
        reads: &reads,
        cancel: &cancel,
    };
    // the document goes back whatever happens: a request that panics is
    // answered with an error and the engine goes on (`server`), and the user's
    // assembly would be gone from it
    let set =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| set_in(&around, &mut d, &p)));
    e.docs.insert(p.doc, d);
    let set = set.unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
    if let Some(d) = e.docs.get(&p.doc) {
        e.meshes.settle(d);
    }
    plain(set)
}

fn set_in(around: &Around, d: &mut Doc, p: &pm::SetParams) -> Result<pm::SetResult, RpcError> {
    let cancel = around.cancel;
    if !d.app_open {
        return Err(refuse(cad_words::engine::lib::NO_TRANSACTION_IS_OPEN));
    }
    if d.template {
        return Err(refuse(words::ONLY_A_PART_CAN_BE_MERGED));
    }
    if d.algo {
        return script::set(cancel, d, p);
    }
    // each answer from the part as it was
    d.model.restart();
    let files = (p.base.clone(), p.theirs.clone());
    if d.merge.as_ref().is_none_or(|m| m.files != files) {
        d.merge = None;
        d.merge = Some(Box::new(open(around, d, p)?));
    }
    let mut open = d.merge.take().expect("just opened");
    let merge = open.answered(&p.answers, p.show);
    let (doc, mut rows, others) = match merge {
        Ok(m) => m,
        Err(err) => {
            d.merge = Some(open);
            return Err(err);
        }
    };
    // the files its Imports read, kept by their hash
    for (hash, bytes) in open.theirs.imports.files() {
        if d.imports.bytes(&hash).is_none() {
            d.imports.insert(hash, bytes);
        }
    }
    d.model.turn_into(&doc);
    if d.assembly.is_some() {
        let settled =
            crate::assembly::merged::settle(around.docs, around.reads, d, &open.three.ours);
        if let Err(err) = settled {
            d.model.restart();
            d.merge = Some(open);
            return Err(err);
        }
    } else {
        // one looked at before is built already
        crate::configurations::warm(d, doc.variables().configurations.showing);
    }
    d.rebuild(cancel);
    if cancel.is_cancelled() {
        d.model.restart();
        d.merge = Some(open);
        return Err(crate::fail(
            cad_protocol::envelope::ErrorCode::Stopped,
            cad_words::engine::lib::STOPPED,
        ));
    }
    say_failures(around, d, &mut open, &mut rows);
    let left = rows
        .iter()
        .map(|(_, r)| r)
        .chain(&others)
        .filter(|r| r.conflict.as_ref().is_some_and(|c| !c.answered))
        .count();
    let looks = |of: &Doc| {
        let there = |k: &str| Some((k.to_owned(), of.data.get(k)?.clone()));
        pm::LOOK_SECTIONS.into_iter().filter_map(there).collect()
    };
    let looks = pm::Looks {
        base: looks(&open.base),
        theirs: looks(&open.theirs),
    };
    let kept = |of: &Doc, k: &str| of.data.get(k).filter(|v| !v.is_null()).cloned();
    let not_merged = pm::NOT_MERGED
        .into_iter()
        .filter(|k| {
            let theirs = kept(&open.theirs, k);
            theirs != kept(&open.base, k) && theirs != kept(d, k)
        })
        .map(str::to_owned)
        .collect();
    let tree = crate::tree::tree(d);
    // what a feature is, as it was built: one that cuts is a cut
    if let Some(part) = &tree.part {
        for (_, r) in &mut rows {
            if let What::Feature { name, kind, .. } = &mut r.what
                && let Some(f) = part.features.iter().find(|f| f.name == *name)
            {
                *kind = f.kind.clone();
            }
        }
    }
    // the number a component got here
    if let Some(a) = &tree.assembly {
        for (_, r) in &mut rows {
            if let What::Component { name, instance, .. } = &mut r.what
                && let Some(c) = a.components.iter().find(|c| c.name == *name)
            {
                *instance = c.instance;
                let now = format!("{}<{}>", r.label, c.instance);
                let same = |v: &Values| {
                    [&v.base, &v.ours, &v.theirs]
                        .into_iter()
                        .flatten()
                        .all(|x| *x == now)
                };
                if r.called.as_ref().is_some_and(same) {
                    r.called = None;
                }
            }
        }
    }
    let all = &doc.variables().configurations;
    let showing = all.many().then_some(all.showing);
    let mut configurations = open.configurations(&doc);
    if d.assembly.is_some() && left == 0 {
        for c in configurations.iter_mut().filter(|c| Some(c.id) != showing) {
            c.fails = open.fails_as(around, d, &doc, c.id);
        }
    }
    d.merge = Some(open);
    Ok(pm::SetResult {
        rows: rows.into_iter().map(|(_, r)| r).collect::<Vec<_>>(),
        others,
        left,
        looks,
        not_merged,
        configurations,
        showing,
        scripts: None,
        tree,
    })
}

/// `merge.look`: a version's file as the part it is, for the views beside the
/// merge's own.
pub fn look(e: &mut Engine, p: pm::LookParams) -> Answer {
    let (cancel, reads) = (e.cancel.clone(), crate::algo::Reads::of(e));
    let around = Around {
        docs: &e.docs,
        reads: &reads,
        cancel: &cancel,
    };
    if e.doc(p.doc)?.algo {
        return script::look(e, p);
    }
    let mut version = read(&around, e.doc(p.doc)?, &p.file)?;
    let all = version.model.configurations();
    if let Some(id) = p.configuration
        && all.many()
    {
        if all.get(id).is_none() {
            return Err(refuse(
                cad_words::engine::configurations::THAT_CONFIGURATION_IS_NO_LONGER_IN,
            ));
        }
        if version.assembly.is_some() {
            crate::assembly::merged::show(&e.docs, &reads, &mut version, Some(id));
        } else {
            crate::configurations::warm(&mut version, id);
            version.model.outside(|m| {
                let _ = m.show_configuration(id);
                crate::configurations::apply_materials(m);
            });
        }
    }
    // what the file keeps is taken as it is; only what it has not is built,
    // and kept as an open's is
    let started = std::time::Instant::now();
    let report = version.rebuild(&cancel);
    let (cache, budget) = (reads.cache.as_deref(), reads.budget);
    crate::results_cache::keep(cache, budget, &version, &report, started.elapsed());
    crate::configurations::mesh_apart(e, &version, p.linear_deflection, p.fineness)
}

/// Reads the two versions and puts the three in one set of ids.
fn open(around: &Around, d: &mut Doc, p: &pm::SetParams) -> Result<Open, RpcError> {
    let cancel = around.cancel;
    let mut base = read(around, d, &p.base)?;
    let mut theirs = read(around, d, &p.theirs)?;
    for x in [&*d, &base, &theirs] {
        if crate::free::is_free(&x.model.doc) {
            return Err(refuse(words::A_FREEFORM_PART_CANNOT_BE_MERGED));
        }
    }
    let failing = failed_in(d).into_keys().collect();
    if d.assembly.is_some() {
        crate::assembly::merged::one_folder(d, [&mut base, &mut theirs])?;
    }
    let through = [&p.through_ours[..], &p.through_theirs[..]];
    let three = align::align(&d.model.doc, &mut base, &mut theirs, through, cancel)?;
    let docs = [&three.base, &three.ours, &three.theirs];
    let mut known = Known::of(docs, [&base, d, &theirs]);
    known.note_subs(d, |id| id);
    known.note_subs(&theirs, |id| three.given.get(&id).copied().unwrap_or(id));
    // under the part's ids too: a setting's name is read off its call
    if three.base_moved {
        base.model = Model::of(three.base.clone());
        base.rebuild(cancel);
    }
    if cancel.is_cancelled() {
        return Err(crate::fail(
            cad_protocol::envelope::ErrorCode::Stopped,
            cad_words::engine::lib::STOPPED,
        ));
    }
    Ok(Open {
        files: (p.base.clone(), p.theirs.clone()),
        version: p.version.clone(),
        three,
        known,
        base,
        theirs,
        failing,
        showed: d.model.configurations().showing,
        failing_in: BTreeMap::new(),
        said: Default::default(),
        built: d.built.clone(),
    })
}

/// A version's file as a document of its own, no tab's; an assembly with its
/// parts found and solved.
fn read(around: &Around, d: &Doc, path: &Path) -> Result<Doc, RpcError> {
    let unread = |why| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        refuse(cad_words::engine::files::name_could_not_be_read_why(
            &name, why,
        ))
    };
    let file = cad_files::read(path).map_err(|e| unread(e.text()))?;
    let kind = match d.assembly {
        Some(_) => "assembly",
        None => "part",
    };
    if file.meta.kind != kind {
        return Err(refuse(words::ONLY_A_PART_CAN_BE_MERGED));
    }
    let mut out = crate::files::from_file(d.id, file, path).map_err(unread)?;
    out.pool = d.pool.clone();
    crate::assembly::merged::read_apart(around.docs, around.reads, &mut out, d);
    // saved by an older geometry engine, it was built again as a tab opened it:
    // taken from there, or a big part waited a minute for each version
    crate::results_cache::warm(around.reads.cache.as_deref(), &mut out);
    Ok(out)
}

/// What does not build in `d` as it was last built, and the mates that do not
/// hold, each with why.
fn failed_in(d: &Doc) -> BTreeMap<ObjectId, cad_words::Text> {
    if d.assembly.is_some() {
        return crate::assembly::merged::problems(d);
    }
    d.results
        .failed()
        .filter_map(|(id, _)| match d.results.get(id).map(|b| &b.result) {
            Some(Err(e)) => Some((id, e.summary.clone())),
            _ => None,
        })
        .collect()
}

/// Each row whose feature does not build in the merge though it did in the
/// branch that has it, or in both, given its reason.
fn say_failures(around: &Around, d: &mut Doc, open: &mut Open, rows: &mut [(ObjectId, Row)]) {
    let mut failed = failed_in(d);
    failed.retain(|id, _| rows.iter().any(|(x, _)| x == id));
    if failed.is_empty() {
        return;
    }
    let all = d.model.configurations();
    let at = all.many().then_some(all.showing);
    if !open.failing_in.contains_key(&at) {
        let mut before = open.theirs_failing(around, at);
        before.extend(open.ours_failing(around, d, at));
        open.failing_in.insert(at, before);
    }
    let before = &open.failing_in[&at];
    for (id, row) in rows {
        row.fails = failed.get(id).filter(|_| !before.contains(id)).cloned();
    }
}

type Rows = Vec<(ObjectId, Row)>;

impl Open {
    /// What does not build in the other branch as configuration `at`, by the
    /// ids here.
    fn theirs_failing(
        &mut self,
        around: &Around,
        at: Option<ConfigurationId>,
    ) -> BTreeSet<ObjectId> {
        if self.theirs.assembly.is_some() {
            crate::assembly::merged::show(around.docs, around.reads, &mut self.theirs, at);
        } else if let Some(id) = at {
            let _ = self.theirs.model.outside(|m| m.show_configuration(id));
        }
        self.theirs.rebuild(around.cancel);
        let here = |id: ObjectId| self.three.given.get(&id).copied().unwrap_or(id);
        failed_in(&self.theirs).into_keys().map(here).collect()
    }

    /// Whether a mate of the assembly merged, `doc`, cannot be met in its
    /// configuration `id`, one not showing, that could in both branches.
    fn fails_as(
        &mut self,
        around: &Around,
        d: &mut Doc,
        doc: &Document<Feature>,
        id: ConfigurationId,
    ) -> bool {
        use crate::assembly::merged::problems_as;
        let now = problems_as(around.docs, around.reads, doc, d, id);
        if now.is_empty() {
            return false;
        }
        let at = Some(id);
        if !self.failing_in.contains_key(&at) {
            let mut before = self.theirs_failing(around, at);
            before.extend(self.ours_failing(around, d, at));
            self.failing_in.insert(at, before);
        }
        !now.is_subset(&self.failing_in[&at])
    }

    /// What did not build in the part as configuration `at` before the merge:
    /// known of the one it showed, any other built now, apart.
    fn ours_failing(
        &self,
        around: &Around,
        d: &mut Doc,
        at: Option<ConfigurationId>,
    ) -> BTreeSet<ObjectId> {
        let cancel = around.cancel;
        let Some(id) = at.filter(|id| *id != self.showed) else {
            return self.failing.clone();
        };
        if d.assembly.is_some() {
            let (docs, reads) = (around.docs, around.reads);
            return crate::assembly::merged::problems_as(docs, reads, &self.three.ours, d, id);
        }
        let Some(before) = Model::of(self.three.ours.clone()).configuration_fresh(at) else {
            return BTreeSet::new();
        };
        d.run_on(&before, cancel, false, None);
        let out = d.results.failed().map(|(id, _)| id).collect();
        // the merge as it shows again, each result kept
        d.rebuild(cancel);
        out
    }

    /// The configurations of the merge `doc`, and what each of the three has
    /// for them.
    fn configurations(&self, doc: &Document<Feature>) -> Vec<pm::Configured> {
        let all = &doc.variables().configurations;
        if !all.many() {
            return vec![];
        }
        let three = &self.three;
        let has = |d: &Document<Feature>, id| {
            (d.variables().configurations.get(id).is_some()).then_some(id)
        };
        all.list
            .iter()
            .map(|c| pm::Configured {
                id: c.id,
                name: c.name.clone(),
                ours: has(&three.ours, c.id).is_some(),
                base: has(&three.base, c.id),
                theirs: has(&three.theirs, c.id).map(|id| {
                    let there = three.configurations.iter().find(|(_, here)| *here == id);
                    there.map_or(id, |(there, _)| *there)
                }),
                fails: false,
            })
            .collect()
    }

    /// Whether object `id` is suppressed in each, in the configuration the
    /// merge `doc` shows. A branch without that configuration changed nothing
    /// there.
    fn suppressed(&self, id: ObjectId, doc: &Document<Feature>) -> Option<pm::Suppressed> {
        let all = &doc.variables().configurations;
        if !all.many() {
            return None;
        }
        let of = |d: &Document<Feature>| {
            d.get(id)?;
            let c = d.variables().configurations.get(all.showing)?;
            Some(c.left_out.contains(&id))
        };
        let three = &self.three;
        let (base, ours, theirs) = (of(&three.base), of(&three.ours), of(&three.theirs));
        // made in both: suppressed by the one it is suppressed in
        let was = match (base, ours, theirs) {
            (Some(b), _, _) => b,
            (None, Some(_), Some(_)) => false,
            (None, one, other) => one.or(other)?,
        };
        let out = pm::Suppressed {
            base: was,
            ours: ours.unwrap_or(was),
            theirs: theirs.unwrap_or(was),
            merged: of(doc).unwrap_or(was),
        };
        (out != pm::Suppressed::default()).then_some(out)
    }

    /// The part as the answers so far make it, not built, with the rows of its
    /// timeline and those of what is no feature.
    fn answered(
        &mut self,
        answers: &BTreeMap<String, Pick>,
        show: Option<ConfigurationId>,
    ) -> Result<(Document<Feature>, Rows, Vec<Row>), RpcError> {
        let failed = |e: cad_model::HistoryError| refuse(e.text());
        let mut decided = self.decide(answers);
        let Aligned {
            base, ours, theirs, ..
        } = &self.three;

        // what goes, what is answered, and what each branch's own need of the
        // rest brings back
        let mut kept: BTreeMap<ObjectId, (Option<Side>, cad_model::Object<Feature>)> =
            BTreeMap::new();
        let mut gone: BTreeSet<ObjectId> = BTreeSet::new();
        for (id, (_, object)) in &decided {
            match object {
                Some((side, o)) => {
                    kept.insert(*id, (*side, o.clone()));
                }
                None => {
                    gone.insert(*id);
                }
            }
        }
        // deleted in one branch without a question, and used by a feature the
        // answers keep from the other: back with it
        loop {
            let missing: Vec<(ObjectId, Side)> = kept
                .values()
                .flat_map(|(_, o)| objects::needs(o, &self.known))
                .filter(|n| !kept.contains_key(n))
                .filter(|n| decided.get(n).is_some_and(|(r, _)| r.conflict.is_none()))
                .filter_map(|n| match (ours.get(n), theirs.get(n)) {
                    (Some(_), _) => Some((n, Side::Ours)),
                    (_, Some(_)) => Some((n, Side::Theirs)),
                    _ => None,
                })
                .collect();
            if missing.is_empty() {
                break;
            }
            for (n, side) in missing {
                let from = if side == Side::Ours { ours } else { theirs };
                let o = from.get(n).expect("found above");
                kept.insert(n, (Some(side), (**o).clone()));
                gone.remove(&n);
                if let Some((r, _)) = decided.get_mut(&n) {
                    r.from = None;
                    r.change = None;
                }
            }
        }

        let mut m = Model::of(ours.clone());
        m.begin("Merge").map_err(failed)?;
        let mut others = values::merge(&mut m, base, ours, theirs, answers, &self.known)?;
        for (id, (side, o)) in &kept {
            if m.doc.get(*id).is_none() {
                m.add_keyed(o.clone(), None).map_err(failed)?;
                continue;
            }
            if side.is_none() {
                continue;
            }
            m.set(*id, |x| {
                let (visible, left_out) = (x.visible, x.left_out);
                *x = o.clone();
                x.visible = visible;
                x.left_out = left_out;
            })
            .map_err(failed)?;
        }
        // a feature that holds regions of a sketch finds them where its curves
        // are in the merge, whichever branch it is from
        for id in kept.keys() {
            let Some(Feature::Sketch(now)) = m.doc.get(*id).map(|o| o.data.clone()) else {
                continue;
            };
            let before = [ours, theirs]
                .into_iter()
                .find_map(|d| match &d.get(*id)?.data {
                    Feature::Sketch(s) if s.state.geometry != now.state.geometry => Some(s.clone()),
                    _ => None,
                });
            if let Some(before) = before {
                crate::features::regions_follow(&mut m, *id, &before, &now)?;
            }
        }
        // what built on a feature deleted builds on what it built on
        for id in &gone {
            if m.doc.get(*id).is_some() {
                m.delete(*id).map_err(failed)?;
            } else if let Some(o) = theirs.get(*id) {
                let mut to = o.data.passes();
                while let Some(t) = to
                    && m.doc.get(t).is_none()
                {
                    to = theirs.get(t).and_then(|o| o.data.passes());
                }
                let users: Vec<ObjectId> = m.doc.users(*id).iter().map(|u| u.id).collect();
                for u in users {
                    let _ = m.set(u, |x| {
                        x.data.relink(*id, to);
                    });
                }
            }
        }
        // the timelines as one
        let lines = splice::Lines {
            base,
            ours,
            theirs,
            known: &self.known,
        };
        let (order, moved) = lines.splice(&kept, answers);
        if let Some(row) = moved {
            others.push(row);
        }
        let whole = ours.tip() == ours.order().last().copied();
        let tip = match ours.tip() {
            Some(t) if !whole && order.contains(&t) => Some(t),
            None if !whole => None,
            _ => order.last().copied(),
        };
        m.set_order(order.clone());
        m.set_tip(tip);
        crate::objects::forget_gone_bodies(&mut m);
        crate::part::rechain(&mut m);
        values::used_again(&mut m, ours, theirs);
        values::settle_suppressed(&mut m);
        m.adopt_bases(false);
        m.follow_variables();
        let known = |id: &ConfigurationId| m.configurations().get(*id).is_some();
        if let Some(showing) = show.or(self.three.showing).filter(known) {
            m.show_configuration(showing)
                .map_err(|e| refuse(e.0.clone()))?;
            crate::configurations::apply_materials(&mut m);
        }
        if self.known.assembly {
            values::settle_uses(&mut m, [base, ours, theirs], &self.known);
        }
        let note = Note {
            merged: self.version.clone(),
            ids: self.three.given.iter().map(|(a, b)| (a.0, b.0)).collect(),
            labels: (self.three.labels.iter())
                .map(|(id, l)| (id.0, l.clone()))
                .collect(),
        };
        let mut all = notes(ours);
        for n in notes(theirs) {
            if !all.iter().any(|x| x.merged.version == n.merged.version) {
                all.push(n);
            }
        }
        all.push(note);
        m.set_attr(MERGES, serde_json::to_value(all).ok());
        // a feature deleted here left its sketch showing; back, it hides it
        // again where it was hidden under it
        let back = m.doc.objects().filter(|o| ours.get(o.id).is_none());
        let under: Vec<ObjectId> = back
            .flat_map(|o| o.data.links())
            .filter(|id| {
                let is_sketch = |d: &Document<Feature>, shows: bool| {
                    d.get(*id)
                        .is_some_and(|o| matches!(o.data, Feature::Sketch(_)) && o.visible == shows)
                };
                is_sketch(ours, true) && is_sketch(base, false) && is_sketch(theirs, false)
            })
            .collect();
        for id in under {
            m.set(id, |o| o.visible = false).map_err(failed)?;
        }

        let doc = m.doc;
        let rows = lines
            .shown(&order, &gone, &decided)
            .into_iter()
            .map(|id| (id, self.row(id, &doc, &decided[&id].0)))
            .collect();
        Ok((doc, rows, others))
    }

    /// Object `id`'s row.
    fn row(&self, id: ObjectId, doc: &Document<Feature>, r: &Decided) -> Row {
        let three = &self.three;
        // as the merge has it, else as the branch that still does
        let (of, from) = [doc, &three.ours, &three.theirs, &three.base]
            .into_iter()
            .find_map(|x| x.get(id).map(|o| (o, x)))
            .expect("a row is of an object of one of them");
        let under = crate::part::absorbed_in(from).get(&id).copied();
        let name = |id| ObjectName(from.get(id).map_or_else(String::new, |o| o.name.clone()));
        let [in_base, in_theirs] =
            (three.named.each_ref()).map(|n| n.get(&id).cloned().map(ObjectName));
        let assembly = (self.known).what(of, in_base.clone(), in_theirs.clone());
        Row {
            key: key(id),
            what: assembly.unwrap_or_else(|| What::Feature {
                name: name(id),
                kind: crate::tree::kind_of(&self.base, id, &of.data),
                under: under.map(name),
                in_base,
                in_theirs,
            }),
            label: of.label.clone(),
            from: r.from,
            change: r.change,
            conflict: r.conflict.clone(),
            values: None,
            units: r.units.clone(),
            follows: r.follows.clone(),
            suppressed: self.suppressed(id, doc),
            same: None,
            called: self.known.assembly.then(|| self.called(id, of)).flatten(),
            gone_in: r.gone_in,
            dropped: r.dropped,
            fails: None,
        }
    }

    /// What object `id`, `now` in the merge, is called in each of the three as
    /// its own file has it; none where all call it what the merge does.
    fn called(&self, id: ObjectId, now: &cad_model::Object<Feature>) -> Option<Values> {
        let three = &self.three;
        let there = (three.given.iter())
            .find(|(_, here)| **here == id)
            .map_or(id, |(there, _)| *there);
        let theirs = three.theirs.get(id).is_some();
        let out = Values {
            base: three.base.get(id).map(|o| assembly::name_of(o)),
            ours: three.ours.get(id).map(|o| assembly::name_of(o)),
            theirs: (self.theirs.model.doc.get(there))
                .filter(|_| theirs)
                .map(|o| assembly::name_of(o)),
        };
        // a component's number may change yet, as the merge is settled
        let now = assembly::name_of(now);
        let new = three.ours.get(id).is_none();
        let other = [&out.base, &out.ours, &out.theirs]
            .into_iter()
            .flatten()
            .any(|x| *x != now);
        (new || other).then_some(out)
    }

    /// What each object is in the merge, and why.
    #[allow(clippy::type_complexity)]
    fn decide(
        &mut self,
        answers: &BTreeMap<String, Pick>,
    ) -> BTreeMap<ObjectId, (Decided, Option<(Option<Side>, cad_model::Object<Feature>)>)> {
        let three = &self.three;
        let ids: BTreeSet<ObjectId> = [&three.base, &three.ours, &three.theirs]
            .into_iter()
            .flat_map(|d| d.objects().map(|o| o.id))
            .collect();
        let known = &self.known;
        let mut out = BTreeMap::new();
        // an assembly's: what goes and stays with what it stands on
        let mut stands: Vec<(ObjectId, Option<Side>)> = vec![];
        for id in ids {
            let (b, o, t) = (three.base.get(id), three.ours.get(id), three.theirs.get(id));
            if let Some(gone) = known.stands(three, id) {
                stands.push((id, gone));
                continue;
            }
            let answer = answers.get(&key(id));
            let plain = |from, change, object: Option<&std::sync::Arc<_>>, side| {
                (
                    Decided {
                        from,
                        change,
                        ..Default::default()
                    },
                    object.map(|x: &std::sync::Arc<cad_model::Object<Feature>>| {
                        (side, (**x).clone())
                    }),
                )
            };
            let one = |ours, theirs| {
                let side = match answer {
                    Some(Pick::One(s)) => Some(*s),
                    _ => None,
                };
                let object = match side.unwrap_or(Side::Ours) {
                    Side::Ours => o.map(|x| (None, (**x).clone())),
                    Side::Theirs => t.map(|x| (Some(Side::Theirs), (**x).clone())),
                };
                let conflict = Conflict {
                    ours,
                    theirs,
                    both: false,
                    units: vec![],
                    values: None,
                    answer: side.map(Pick::One),
                    answered: side.is_some(),
                };
                (
                    Decided {
                        conflict: Some(conflict),
                        ..Default::default()
                    },
                    object,
                )
            };
            let row = match (b, o, t) {
                (None, Some(_), Some(_)) => plain(None, None, o, None),
                (None, Some(_), None) => plain(Some(Side::Ours), Some(Change::Added), o, None),
                (None, None, Some(_)) => {
                    let side = Some(Side::Theirs);
                    plain(side, Some(Change::Added), t, side)
                }
                (Some(_), None, None) | (None, None, None) => continue,
                (Some(b), Some(_), None) => {
                    if objects::changed(b, o.expect("matched"), known).is_empty() {
                        plain(Some(Side::Theirs), Some(Change::Deleted), None, None)
                    } else {
                        one(Change::Changed, Change::Deleted)
                    }
                }
                (Some(b), None, Some(t)) => {
                    if objects::changed(b, t, known).is_empty() {
                        plain(Some(Side::Ours), Some(Change::Deleted), None, None)
                    } else {
                        one(Change::Deleted, Change::Changed)
                    }
                }
                (Some(b), Some(o), Some(t)) => {
                    let both = objects::Both::new(&mut self.base, &mut self.said, known, [b, o, t]);
                    let (mut decided, object) = match (both.ours.is_empty(), both.theirs.is_empty())
                    {
                        (true, true) => plain(None, None, Some(o), None),
                        (false, true) => {
                            plain(Some(Side::Ours), Some(Change::Changed), Some(o), None)
                        }
                        (true, false) => {
                            let side = Some(Side::Theirs);
                            let (r, _) = plain(side, Some(Change::Changed), None, None);
                            (r, Some((side, both.as_theirs())))
                        }
                        (false, false) => both.answered(answer),
                    };
                    if decided.from.is_some() && decided.units.is_empty() {
                        decided.units = both.units();
                    }
                    if decided.from.is_some() || decided.conflict.is_some() {
                        decided.follows = both.follows(&self.base);
                    }
                    (decided, object)
                }
            };
            out.insert(id, row);
        }
        // deleted in one branch, used by what the other added or changed: a
        // question too, unless what uses it is one already
        let mut used: HashMap<ObjectId, Side> = HashMap::new();
        for (r, object) in out.values() {
            let (Some(from), None, Some((_, o))) = (r.from, &r.conflict, object) else {
                continue;
            };
            for n in known.under(three, objects::needs(o, known)) {
                used.insert(n, from);
            }
        }
        // a mate changed in one branch, its component deleted in the other
        for (id, gone) in &stands {
            let Some(by) = gone.map(Side::other) else {
                continue;
            };
            let of = if by == Side::Ours {
                &three.ours
            } else {
                &three.theirs
            };
            if let (Some(b), Some(x)) = (three.base.get(*id), of.get(*id))
                && !objects::changed(b, x, known).is_empty()
            {
                for n in known.under(three, objects::needs(x, known)) {
                    used.insert(n, by);
                }
            }
        }
        for (id, by) in used {
            let Some((r, _)) = out.get(&id) else {
                continue;
            };
            if r.change != Some(Change::Deleted) || r.from == Some(by) {
                continue;
            }
            let (ours, theirs) = match by {
                Side::Ours => (Change::Used, Change::Deleted),
                Side::Theirs => (Change::Deleted, Change::Used),
            };
            let side = match answers.get(&key(id)) {
                Some(Pick::One(s)) => Some(*s),
                _ => None,
            };
            // until it is answered it is kept, so what uses it builds
            let keeps = side.unwrap_or(by) == by;
            let from = if by == Side::Ours {
                &three.ours
            } else {
                &three.theirs
            };
            let object = from
                .get(id)
                .filter(|_| keeps)
                .map(|o| (Some(by), (**o).clone()));
            let conflict = Conflict {
                ours,
                theirs,
                both: false,
                units: vec![],
                values: None,
                answer: side.map(Pick::One),
                answered: side.is_some(),
            };
            out.insert(
                id,
                (
                    Decided {
                        conflict: Some(conflict),
                        ..Default::default()
                    },
                    object,
                ),
            );
        }
        // what it stands on is in the merge: of a pattern's seeds, one
        let stays = |out: &BTreeMap<ObjectId, (Decided, Option<_>)>,
                     x: &cad_model::Object<Feature>| {
            let kept = |n: &ObjectId| out.get(n).is_some_and(|(_, object)| object.is_some());
            let on = objects::needs(x, known);
            match x.data {
                Feature::ComponentPattern(_) => on.is_empty() || on.iter().any(kept),
                _ => on.iter().all(kept),
            }
        };
        // patterns first, then their copies, then the mates on either
        stands.sort_by_key(|(id, _)| known.rank(three, *id));
        for (id, gone) in stands {
            let (o, t) = (three.ours.get(id), three.theirs.get(id));
            let side = match gone.map(Side::other) {
                Some(s) => s,
                None if o.is_some() => Side::Ours,
                None => Side::Theirs,
            };
            let Some(x) = (if side == Side::Ours { o } else { t }) else {
                continue;
            };
            let stays = stays(&out, x);
            let changed = |b: &std::sync::Arc<cad_model::Object<Feature>>| {
                !objects::changed(b, x, known).is_empty()
            };
            let mut r = match (stays, gone) {
                (true, Some(_)) if three.base.get(id).is_some_and(changed) => Decided {
                    from: Some(side),
                    change: Some(Change::Changed),
                    ..Default::default()
                },
                (false, Some(by)) => Decided {
                    from: Some(by),
                    change: Some(Change::Deleted),
                    ..Default::default()
                },
                _ => Decided::default(),
            };
            r.gone_in = gone.filter(|_| stays);
            out.insert(id, (r, stays.then(|| (Some(side), (**x).clone()))));
        }
        if !known.assembly {
            return out;
        }
        // and what stands on a component the answers delete goes with it
        let mut ids: Vec<ObjectId> = out.keys().copied().collect();
        ids.sort_by_key(|id| known.rank(three, *id));
        for id in ids {
            let goes = matches!(&out[&id], (_, Some((_, o))) if !stays(&out, o));
            if goes && let Some((r, object)) = out.get_mut(&id) {
                *object = None;
                r.conflict = None;
                r.dropped = true;
            }
        }
        out
    }
}

/// What an answer names object `id` by.
fn key(id: ObjectId) -> String {
    format!("feature/{}", id.0)
}

/// One value's text in each of the three.
fn texts(
    [base, ours, theirs]: [Option<&serde_json::Value>; 3],
    said: &dyn Fn(&serde_json::Value) -> String,
) -> Values {
    Values {
        base: base.map(said),
        ours: ours.map(said),
        theirs: theirs.map(said),
    }
}
