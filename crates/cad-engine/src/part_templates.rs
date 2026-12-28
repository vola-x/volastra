//! The sketch entity templates a part keeps itself: each a [`TemplateCopy`] with a lasting identity, in the
//! document's own attributes, so it is saved, undone, discarded and recovered
//! with the part and needs no file. A sketch that has copies of one keeps the
//! template as it was put down, as it keeps a file's; changing one
//! ([`take`], [`rename`]) changes every copy in the part, in one step.
//!
//! A copy pasted from another part brings a template this part has not saved:
//! it is one of the part's too, listed from the sketch that holds it.

use crate::doc::Doc;
use crate::{Answer, Engine, plain, refuse};
use cad_core::ids::DocId;
use cad_features::Feature;
use cad_model::{Model, ObjectId};
use cad_protocol::RpcError;
use cad_protocol::methods::sketch as ps;
use cad_protocol::sketch::{EntitySource, SketchOp, SketchState, TemplateCopy};
use cad_words::engine::part_templates as words;

/// The document attribute that keeps them, a list in the order made.
const TEMPLATES: &str = "templates";

/// Those the part has saved.
fn saved(d: &Doc) -> Vec<TemplateCopy> {
    d.model
        .doc
        .attr(TEMPLATES)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

fn keep(m: &mut Model<Feature>, list: &[TemplateCopy]) {
    let v = (!list.is_empty()).then(|| serde_json::json!(list));
    m.set_attr(TEMPLATES, v);
}

/// Every sketch of the part, by id.
fn sketches(d: &Doc) -> impl Iterator<Item = (ObjectId, &SketchState)> {
    d.model.doc.objects().filter_map(|o| match &o.data {
        Feature::Sketch(s) => Some((o.id, &s.state)),
        _ => None,
    })
}

/// The template an entity of `state` with `source` is a copy of, as the
/// sketch keeps it.
fn copy_of<'a>(state: &'a SketchState, source: &EntitySource) -> Option<&'a TemplateCopy> {
    match source {
        EntitySource::Template { key, .. } => state.templates.get(key),
        EntitySource::Text { .. } => None,
    }
}

/// Every template of the part: those saved in it, then any only a sketch
/// holds.
fn all(d: &Doc) -> Vec<TemplateCopy> {
    let mut out = saved(d);
    for (_, state) in sketches(d) {
        for t in state.templates.values().filter(|t| t.in_part) {
            if !out.iter().any(|o| o.uid == t.uid) {
                out.push(t.clone());
            }
        }
    }
    out
}

/// What the app lists of them, with how many copies each has in the part.
pub(crate) fn listing(d: &Doc) -> Vec<cad_core::document::PartTemplate> {
    if d.model.doc.attr(TEMPLATES).is_none()
        && !sketches(d).any(|(_, s)| s.templates.values().any(|t| t.in_part))
    {
        return vec![];
    }
    all(d)
        .into_iter()
        .map(|t| cad_core::document::PartTemplate {
            uses: sketches(d)
                .flat_map(|(_, s)| s.entities.iter().filter_map(|e| copy_of(s, &e.source)))
                .filter(|c| c.in_part && c.uid == t.uid)
                .count() as u32,
            uid: t.uid,
            name: t.name,
            stamp: t.stamp,
        })
        .collect()
}

/// The copies the part has of templates kept elsewhere.
pub(crate) fn copies(d: &Doc) -> Vec<cad_core::document::TemplateCopies> {
    let mut out: Vec<cad_core::document::TemplateCopies> = vec![];
    for (_, s) in sketches(d) {
        for t in s.entities.iter().filter_map(|e| copy_of(s, &e.source)) {
            if t.in_part {
                continue;
            }
            let shared = t.shared.as_ref().map(|x| (x.entry.clone(), x.revision));
            let same = |o: &cad_core::document::TemplateCopies| match &shared {
                Some(_) => o.shared == shared,
                None => o.shared.is_none() && o.uid == t.uid && o.stamp == t.stamp,
            };
            match out.iter_mut().find(|o| same(o)) {
                Some(o) => o.uses += 1,
                None => out.push(cad_core::document::TemplateCopies {
                    shared: shared.clone(),
                    uid: t.uid.clone(),
                    stamp: t.stamp.clone(),
                    uses: 1,
                }),
            }
        }
    }
    out
}

fn found(d: &Doc, uid: &str) -> Result<TemplateCopy, RpcError> {
    all(d)
        .into_iter()
        .find(|t| t.uid == uid)
        .ok_or_else(|| refuse(words::THIS_PART_HAS_NO_SUCH_TEMPLATE))
}

/// `name` where no other of the part's templates has it, else a refusal
/// that says so.
fn free(d: &Doc, name: &str, but: Option<&str>) -> Result<String, RpcError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(refuse(words::NAME_THE_TEMPLATE));
    }
    let taken = all(d)
        .iter()
        .any(|t| Some(t.uid.as_str()) != but && t.name.eq_ignore_ascii_case(name));
    if taken {
        return Err(refuse(words::this_part_has_a_template_called(name)));
    }
    Ok(name.to_owned())
}

/// `copy` saved in the part as a template of its own called `name`, inside
/// the step `m` has open.
fn add(m: &mut Model<Feature>, mut list: Vec<TemplateCopy>, copy: TemplateCopy) {
    list.push(copy);
    keep(m, &list);
}

/// A copy with an identity of its own in this part.
fn own(copy: TemplateCopy, name: String) -> TemplateCopy {
    TemplateCopy {
        name,
        uid: uuid::Uuid::now_v7().to_string(),
        stamp: uuid::Uuid::now_v7().to_string(),
        shared: None,
        in_part: true,
        ..copy
    }
}

/// `sketch.save_template` with no path: what it made, saved in the part.
pub(crate) fn save(d: &mut Doc, copy: TemplateCopy, name: &str) -> Result<TemplateCopy, RpcError> {
    let copy = own(copy, free(d, name, None)?);
    let list = saved(d);
    let kept = copy.clone();
    d.step("Save as Template", |m| {
        add(m, list, kept);
        Ok(())
    })?;
    Ok(copy)
}

/// `sketch.part_template`.
pub fn get(e: &mut Engine, p: ps::PartTemplateParams) -> Answer {
    plain(found(e.doc(p.doc)?, &p.uid)?)
}

/// `sketch.keep_template`: a copy (a file's, Imbrex's) saved in the part as
/// a template of its own, under its name or the first free after it.
pub fn keep_copy(e: &mut Engine, p: ps::KeepTemplateParams) -> Answer {
    let d = e.doc_mut(p.doc)?;
    let base = p.copy.name.clone();
    let name = (1..)
        .map(|k| match k {
            1 => base.clone(),
            k => format!("{base} {k}"),
        })
        .find(|n| free(d, n, None).is_ok())
        .unwrap_or(base);
    plain(save(d, p.copy, &name)?)
}

/// `sketch.rename_template`: its copies say the new name too.
pub fn rename(e: &mut Engine, p: ps::RenameTemplateParams) -> Answer {
    let d = e.doc_mut(p.doc)?;
    let was = found(d, &p.uid)?;
    let name = free(d, &p.name, Some(&p.uid))?;
    if name != was.name {
        let mut list = saved(d);
        match list.iter_mut().find(|t| t.uid == p.uid) {
            Some(t) => t.name = name.clone(),
            None => list.push(TemplateCopy {
                name: name.clone(),
                ..was
            }),
        }
        let ids: Vec<ObjectId> = sketches(d).map(|(id, _)| id).collect();
        d.step("Rename Template", |m| {
            keep(m, &list);
            for id in ids {
                rename_in(m, id, &p.uid, &name)?;
            }
            Ok(())
        })?;
    }
    plain(crate::tree::tree(d))
}

fn rename_in(m: &mut Model<Feature>, id: ObjectId, uid: &str, name: &str) -> Result<(), RpcError> {
    let has = |s: &SketchState| s.templates.values().any(|t| t.in_part && t.uid == uid);
    let Some(Feature::Sketch(s)) = m.doc.get(id).map(|o| &o.data) else {
        return Ok(());
    };
    if !has(&s.state) {
        return Ok(());
    }
    m.set(id, |o| {
        let Feature::Sketch(s) = &mut o.data else {
            return;
        };
        let mut keys = vec![];
        for (k, t) in &mut s.state.templates {
            if t.in_part && t.uid == uid {
                t.name = name.to_owned();
                keys.push(k.clone());
            }
        }
        for e in &mut s.state.entities {
            if let EntitySource::Template { key, name: n, .. } = &mut e.source
                && keys.contains(key)
            {
                *n = name.to_owned();
            }
        }
    })
    .map_err(|e| refuse(e.text()))
}

/// `sketch.delete_template`: refused while the part has a copy of it, which
/// would be left with nothing to change it by.
pub fn delete(e: &mut Engine, p: ps::PartTemplateParams) -> Answer {
    let d = e.doc_mut(p.doc)?;
    let t = found(d, &p.uid)?;
    let uses = listing(d)
        .iter()
        .find(|l| l.uid == p.uid)
        .map_or(0, |l| l.uses);
    if uses > 0 {
        return Err(refuse(words::name_is_used_n_times(&t.name, uses)));
    }
    let mut list = saved(d);
    list.retain(|t| t.uid != p.uid);
    d.step("Delete Template", |m| {
        keep(m, &list);
        Ok(())
    })?;
    plain(crate::tree::tree(d))
}

/// `sketch.write_template`: one of the part's written as a file, the part
/// unchanged. Never over another file.
pub fn write(e: &mut Engine, p: ps::WriteTemplateParams) -> Answer {
    let t = found(e.doc(p.doc)?, &p.uid)?;
    crate::templates::write(&t, &p.path)?;
    plain(serde_json::Value::Null)
}

/// `sketch.held_template`: what a template's document holds now.
pub fn held(e: &mut Engine, p: cad_protocol::methods::doc::DocParams) -> Answer {
    let d = e.doc(p.doc)?;
    if let Some(why) = crate::templates::holds_not(d) {
        return Err(refuse(why));
    }
    let copy = crate::templates::copy_of(d);
    plain(copy.ok_or_else(|| refuse(words::THIS_PART_HAS_NO_SUCH_TEMPLATE))?)
}

/// `sketch.take_template`: the part's template `uid` made what `copy` holds,
/// and every copy of it with it, one step.
pub fn take(e: &mut Engine, p: ps::TakeTemplateParams) -> Answer {
    let was = found(e.doc(p.doc)?, &p.uid)?;
    let to = TemplateCopy {
        stamp: uuid::Uuid::now_v7().to_string(),
        uid: was.uid,
        shared: None,
        in_part: true,
        name: was.name,
        ..p.copy
    };
    let step = format!("Edit {}", to.name);
    let which = |t: &TemplateCopy| t.in_part && t.uid == p.uid;
    update(e, p.doc, &step, Some(to.clone()), &to, which)
}

/// `sketch.update_copies`: every copy in the part of the template `copy` is
/// a later save or version of made that one, one step.
pub fn update_copies(e: &mut Engine, p: ps::KeepTemplateParams) -> Answer {
    let to = p.copy;
    let step = format!("Update {}", to.name);
    let which = |t: &TemplateCopy| {
        !t.in_part
            && match (&t.shared, &to.shared) {
                (Some(a), Some(b)) => a.entry == b.entry,
                (None, None) => t.uid == to.uid,
                _ => false,
            }
    };
    update(e, p.doc, &step, None, &to, which)
}

/// Every copy of what `which` picks made a copy of `to`, its values kept
/// where `to` has their variables, and what is related to its curves kept
/// where `to` has the curve (`cad_sketch::template::takes_place`); in
/// one step, the part's list given `listed` in it. All or nothing: a copy
/// whose values `to` does not solve with refuses it, saying which sketch.
fn update(
    e: &mut Engine,
    doc: DocId,
    step: &str,
    listed: Option<TemplateCopy>,
    to: &TemplateCopy,
    which: impl Fn(&TemplateCopy) -> bool,
) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(doc)?;
    let vars = d.model.doc.variables().clone();
    let ids: Vec<ObjectId> = sketches(d)
        .filter(|(_, s)| s.templates.values().any(&which))
        .map(|(id, _)| id)
        .collect();
    let mut changed = vec![];
    for id in ids {
        let Some(mut s) = crate::sketch_model::current(d, id) else {
            continue;
        };
        let before = s.clone();
        let label = d
            .model
            .doc
            .get(id)
            .map(|o| o.label.clone())
            .unwrap_or_default();
        let mut ops = vec![];
        for x in &s.state.entities {
            let Some(old) = copy_of(&s.state, &x.source).filter(|t| which(t)) else {
                continue;
            };
            let op = cad_sketch::template::update_op(x, old, to)
                .map_err(|why| refuse(words::a_copy_in_sketch_cannot_follow(&label, why)))?;
            ops.push(op);
        }
        if ops.is_empty() {
            continue;
        }
        crate::sketch_model::apply_ops(d, id, &mut s, ops as Vec<SketchOp>, &vars)?;
        let tags = s.tags.clone();
        cad_gcs::solve_with(&mut cad_gcs::Solver::new(), &mut s.state, Some(&tags));
        changed.push((id, before, s));
    }
    let mut list = saved(d);
    if let Some(t) = listed {
        match list.iter_mut().find(|l| l.uid == t.uid) {
            Some(l) => *l = t,
            None => list.push(t),
        }
    }
    d.step(step, |m| {
        keep(m, &list);
        for (id, before, now) in changed {
            m.set(id, |o| {
                crate::sketches::bind_dimensions(o, &now.state);
                o.data = Feature::Sketch(now.clone());
            })
            .map_err(|e| refuse(e.text()))?;
            crate::features::regions_follow(m, id, &before, &now)?;
        }
        Ok(())
    })?;
    d.rebuild(&cancel);
    plain(crate::tree::tree(d))
}
