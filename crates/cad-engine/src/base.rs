//! The Base and Collapse:
//! what the engine answers about a body the Base keeps (its name, its label,
//! its mesh's key), the names its rows reserve, the store's blobs freed once
//! nothing names them, and `part.collapse`, which folds every feature of a
//! part into the Base as the part stands at the end of its timeline.

use crate::doc::{Doc, FINISH_FIRST};
use crate::part::Upto;
use crate::{Answer, Engine, fail, plain, refuse};
use cad_core::ids::ObjectName;
use cad_features::base::{Base, BaseRow};
use cad_features::{Body, Datum, Feature};
use cad_model::{Change, Document, ObjectId};
use cad_protocol::envelope::ErrorCode;
use cad_protocol::methods::part as pp;
use cad_words::engine::base as words;
use std::collections::HashSet;

/// The Base's object's name, and its row's label.
pub(crate) const NAME: &str = "Base";

/// The Base of a document and its id: the first object of its timeline.
pub(crate) fn base_of(doc: &Document<Feature>) -> Option<(ObjectId, &Base)> {
    cad_features::base::base_of(doc)
}

/// The Base's row of body `body`.
pub(crate) fn row_of(doc: &Document<Feature>, body: ObjectId) -> Option<&BaseRow> {
    base_of(doc)?.1.row_of(body)
}

/// The row of a body as the Base left it (the Base the last to change it):
/// what its label, its mesh and its version come from.
pub(crate) fn kept_row<'a>(doc: &'a Document<Feature>, b: &Body) -> Option<&'a BaseRow> {
    let (id, base) = base_of(doc)?;
    (b.changed_by == id).then(|| base.row_of(b.id)).flatten()
}

/// What a body's state is built as, for its mesh's key and its version: a
/// body as the Base keeps it by its blob's hash (every body of the Base
/// shares the Base's fingerprint, and a fold changes one), else
/// `fingerprint`, its feature's build.
pub(crate) fn built_key(doc: &Document<Feature>, b: &Body, fingerprint: u128) -> u128 {
    match kept_row(doc, b) {
        Some(r) => {
            u128::from_str_radix(r.shape.get(..32).unwrap_or(&r.shape), 16).unwrap_or(fingerprint)
                ^ 0xba5e
        }
        None => fingerprint,
    }
}

/// A name no object has and no row of the Base holds: `base`, else
/// `base001`, ... (a name a row holds is a body's, never given again).
pub(crate) fn free_name(doc: &Document<Feature>, base: &str) -> String {
    let kept = base_of(doc);
    doc.free_name_but(base, |n| kept.is_some_and(|(_, b)| b.holds_name(n)))
}

/// Every blob and file copy something names: the document now and every
/// object version a step of its history holds, done, undone or open.
fn named(d: &Doc) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut take = |f: &Feature| match f {
        Feature::Base(b) => out.extend(b.hashes().map(str::to_owned)),
        Feature::Import(x) => {
            out.insert(x.file.hash.clone());
        }
        _ => {}
    };
    for o in d.model.doc.objects() {
        take(&o.data);
    }
    let h = &d.model.history;
    for step in h.done.iter().chain(&h.undone).chain(&h.open) {
        for c in &step.changes {
            if let Change::Put { before, after, .. } = c {
                for o in before.iter().chain(after) {
                    take(&o.data);
                }
            }
        }
    }
    out
}

/// Frees the blobs and copies nothing names any longer, where the document
/// has had a Base (one that never had keeps its Import copies as it always
/// did). Cheap to call after every request: it looks again only when the
/// history has moved since it last looked.
pub(crate) fn forget_unnamed(d: &mut Doc) {
    if base_of(&d.model.doc).is_none() && !d.imports.has_shapes() {
        return;
    }
    let h = &d.model.history;
    let mark = (
        h.done.len(),
        h.undone.len(),
        h.open.is_some(),
        d.model.doc.version(),
    );
    if d.store_mark == Some(mark) {
        return;
    }
    d.store_mark = Some(mark);
    d.imports.retain(&named(d));
}

/// Keeps a body's shape as a blob of the store, beside the journal too (so
/// an engine that stops recovers it): its hash and size.
pub(crate) fn keep_blob(d: &Doc, n: &cad_topo::NamedShape) -> Result<(String, u64), String> {
    let (hash, size) = d.imports.keep_shape(n)?;
    if let (Some(j), Some(b)) = (d.journal_file(), d.imports.bytes(&hash)) {
        let dir = crate::import::files_beside(j);
        let path = dir.join(&hash);
        if !path.is_file() && std::fs::create_dir_all(&dir).is_ok() {
            let _ = cad_files::write_bytes(&path, &b);
        }
    }
    Ok((hash, size))
}

/// Why the part cannot collapse now, in the app's voice; none: it can.
pub(crate) fn why_not(d: &Doc) -> Option<cad_words::Text> {
    if d.assembly.is_some() {
        return Some(words::COLLAPSE_WORKS_ON_A_PART_NOT.into());
    }
    if d.app_open {
        return Some(FINISH_FIRST.into());
    }
    if d.model.configurations().many() {
        return Some(words::COLLAPSE_KEEPS_ONE_CONFIGURATION_DELETE_THE.into());
    }
    let doc = &d.model.doc;
    if doc.rollback_index() < doc.order().len() {
        return Some(words::MOVE_THE_ROLLBACK_BAR_TO_THE.into());
    }
    // the Curves are the Base's, never folded
    let curves = crate::free::curves_of(doc);
    let features = doc.order().iter().any(|id| {
        Some(*id) != curves
            && doc
                .get(*id)
                .is_some_and(|o| !matches!(o.data, Feature::Base(_) | Feature::Datum(_)))
    });
    if !features {
        return Some(words::THERE_IS_NOTHING_TO_COLLAPSE_THE.into());
    }
    None
}

/// `part.collapse`: every feature folded into the Base, one undo step.
pub fn collapse(e: &mut Engine, p: pp::CollapseParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    if let Some(why) = why_not(d) {
        return Err(refuse(why));
    }
    let shown = p.shown.map(|v| v.into_iter().collect::<HashSet<_>>());
    // the store's own words, in English
    let plan = plan(d, false, shown.as_ref())
        .map_err(|why| fail(ErrorCode::Internal, cad_words::Text::verbatim(why)))?;
    d.step_built(
        "Collapse",
        &cancel,
        |m| {
            apply(m, plan);
            Ok(())
        },
        |_, _| {},
    )?;
    forget_unnamed(d);
    plain(crate::tree::tree(d))
}

/// What a collapse does, worked out before its step opens: the Base's new
/// table, each datum's frame, the looks each body takes over, and what goes.
pub(crate) struct Plan {
    /// The Base's object if it has one, and its new value.
    base: Option<ObjectId>,
    table: Base,
    /// Each datum kept, fixed where it is now; those that are nowhere go.
    datums: Vec<(ObjectId, Datum)>,
    /// Bodies whose material or finish they show was another's (a copy's
    /// original's, a piece's body's): theirs now.
    looks: Vec<(ObjectId, Option<String>, Option<String>)>,
    /// Every object that goes.
    gone: Vec<ObjectId>,
    /// The Curves with the curves of what shows put into them, their object
    /// where they are made already; none where
    /// nothing that shows has curves.
    curves: Option<(Option<ObjectId>, cad_features::Sketch)>,
}

/// What a collapse, or a fold at OK (`fold`: every curve a tool made goes
/// into the Curves, shown or not, and a body a Knit made takes over the first
/// row it knitted), does to the part as it is built now.
pub(crate) fn plan(
    d: &Doc,
    fold: bool,
    shown: Option<&HashSet<ObjectName>>,
) -> Result<Plan, String> {
    let doc = &d.model.doc;
    let existing = base_of(doc);
    let base_id = existing.map_or_else(|| doc.next_id(), |(id, _)| id);
    let was = existing.map(|(_, b)| b.clone()).unwrap_or_default();
    let at_end = d.bodies(Upto::Bar);
    let mut next = was.next.max(1);
    let mut rows = Vec::with_capacity(at_end.len());
    let mut looks = vec![];
    let before: HashSet<&str> = was.hashes().collect();
    let mut added = 0u64;
    let stays = |m: u64| m == base_id.0;
    let ids_at_end: HashSet<ObjectId> = at_end.iter().map(|b| b.id).collect();
    let mut heirs: HashSet<ObjectId> = HashSet::new();
    // what a note is written for: the bodies one tool made
    // new, where it changed and took away none the Base kept
    let noted = if fold {
        note_for(d, existing, &at_end)
    } else {
        None
    };
    let namer = crate::bodies::Namer::new(d);
    for b in at_end.iter() {
        let own = crate::bodies::record(doc, b.id);
        // what it shows from those it was made from, never the part's
        // material, which stays the part's
        let shown = crate::bodies::chain_looks(doc, &d.results.built, b.id);
        if (own.material.is_none() && shown.0.is_some())
            || (own.finish.is_none() && shown.1.is_some())
        {
            looks.push((b.id, shown.0.clone(), shown.1.clone()));
        }
        // a body the Base keeps, no feature since changing it, keeps its row
        if let Some(r) = existing
            .and_then(|(id, base)| (b.changed_by == id).then(|| base.row_of(b.id)).flatten())
        {
            let mut r = r.clone();
            // a row kept before rows said what their body was made from:
            // from its note while that holds, which this fold may drop
            r.from = r
                .from
                .or_else(|| crate::bodies::from_of(doc, &d.results.built, b.id));
            rows.push(r);
            continue;
        }
        let shape = cad_features::base::made_by_base(&b.shape, base_id.0, &stays);
        let (hash, size) = keep_blob(d, &shape)?;
        if !before.contains(hash.as_str()) {
            added += size;
        }
        // two rows knitted become one, the first's
        if let Some(heir) = fold
            .then(|| knit_heir(doc, &was, b.id, &ids_at_end))
            .flatten()
            .filter(|r| heirs.insert(r.body))
        {
            rows.push(BaseRow {
                shape: hash,
                size,
                kind: kind_of(b),
                note: None,
                ..heir.clone()
            });
            continue;
        }
        let row = was.row_of(b.id);
        let serial = row.map_or_else(
            || {
                next += 1;
                next - 1
            },
            |r| r.serial,
        );
        rows.push(BaseRow {
            serial,
            body: b.id,
            name: crate::part::body_id_name(doc, b.id).0,
            label: namer.label_given(b, &Default::default()),
            kind: kind_of(b),
            // what it was made from, so it looks as that body with its
            // maker gone
            from: b
                .from
                .or_else(|| crate::bodies::from_of(doc, &d.results.built, b.id)),
            note: noted
                .as_ref()
                .filter(|(_, made)| row.is_none() && made.contains(&b.id))
                .map(|(feature, made)| cad_features::base::Note {
                    feature: Box::new(feature.clone()),
                    shape: hash.clone(),
                    bodies: made.clone(),
                }),
            shape: hash,
            size,
        });
    }
    hold_notes_together(&mut rows);
    let mut datums = vec![];
    let mut gone = vec![];
    let curves_id = crate::free::curves_of(doc);
    for id in doc.order() {
        let Some(o) = doc.get(*id) else { continue };
        match &o.data {
            Feature::Base(_) => {}
            _ if Some(*id) == curves_id => {}
            Feature::Datum(x) => {
                let frame = d
                    .results
                    .ok(*id)
                    .or_else(|| d.results.last_good(*id))
                    .and_then(|b| b.datum().map(|p| p.frame));
                match frame {
                    Some(frame) => datums.push((*id, x.fixed_at(frame))),
                    None => gone.push(*id),
                }
            }
            _ => gone.push(*id),
        }
    }
    // what is not in the timeline goes too (a hole's places' sketch)
    for o in doc.objects() {
        if !doc.order().contains(&o.id) && !gone.contains(&o.id) {
            gone.push(o.id);
        }
    }
    Ok(Plan {
        base: existing.map(|(id, _)| id),
        table: Base { rows, next, added },
        datums,
        looks,
        gone,
        curves: curves_with_shown(d, curves_id, fold, shown)?,
    })
}

/// The feature a fold writes a note of, and the bodies it made: one tool
/// that made bodies new and changed and took away none the Base kept. An
/// Import leaves none: its file is not kept.
fn note_for(
    d: &Doc,
    existing: Option<(ObjectId, &Base)>,
    at_end: &crate::part::PartBodies<'_>,
) -> Option<(cad_model::Object<Feature>, Vec<ObjectId>)> {
    let doc = &d.model.doc;
    let curves = crate::free::curves_of(doc);
    let mut loose = doc.order().iter().filter(|id| {
        Some(**id) != curves
            && doc
                .get(**id)
                .is_some_and(|o| !matches!(o.data, Feature::Base(_) | Feature::Datum(_)))
    });
    let (Some(&f), None) = (loose.next(), loose.next()) else {
        return None;
    };
    let o = doc.get(f)?;
    if matches!(o.data, Feature::Import(_)) {
        return None;
    }
    if let Some((base, b)) = existing {
        let untouched = b.rows.iter().all(|r| {
            at_end
                .iter()
                .any(|x| x.id == r.body && x.changed_by == base)
        });
        if !untouched {
            return None;
        }
    }
    let made: Vec<ObjectId> = at_end
        .iter()
        .filter(|x| x.changed_by == f && !existing.is_some_and(|(_, b)| b.row_of(x.id).is_some()))
        .map(|x| x.id)
        .collect();
    (!made.is_empty()).then(|| ((**o).clone(), made))
}

/// A note holds only while every body its tool made is as it left it: one
/// of them changed drops the note of each.
fn hold_notes_together(rows: &mut [BaseRow]) {
    let broken: HashSet<ObjectId> = rows
        .iter()
        .filter_map(|r| r.note.as_ref().map(|n| (r, n)))
        .filter(|(r, n)| {
            r.note().is_none()
                || n.bodies.iter().any(|b| {
                    !rows.iter().any(|x| {
                        x.body == *b && x.note().is_some_and(|m| m.feature.id == n.feature.id)
                    })
                })
        })
        .map(|(_, n)| n.feature.id)
        .collect();
    for r in rows.iter_mut() {
        if r.note
            .as_ref()
            .is_some_and(|n| broken.contains(&n.feature.id))
        {
            r.note = None;
        }
    }
}

fn kind_of(b: &Body) -> cad_core::document::BodyKind {
    if b.shape.topology.solids > 0 {
        cad_core::document::BodyKind::Solid
    } else {
        cad_core::document::BodyKind::Surface
    }
}

/// The row a body a Knit made takes over: the first of the bodies it knitted
/// that the Base keeps and that is gone now.
fn knit_heir<'a>(
    doc: &Document<Feature>,
    was: &'a Base,
    body: ObjectId,
    at_end: &HashSet<ObjectId>,
) -> Option<&'a BaseRow> {
    let Some(Feature::Knit(k)) = doc.get(cad_features::maker_of(body)).map(|o| &o.data) else {
        return None;
    };
    k.bodies
        .iter()
        .filter(|x| !at_end.contains(x))
        .find_map(|x| was.row_of(*x))
}

/// The Curves with the curves of every sketch, Projected and Bridge Curve
/// that shows added, each where it is; none where nothing that shows has
/// curves. Their relations stand as they were, and they are solved again.
fn curves_with_shown(
    d: &Doc,
    curves: Option<ObjectId>,
    every_curve: bool,
    shown: Option<&HashSet<ObjectName>>,
) -> Result<Option<(Option<ObjectId>, cad_features::Sketch)>, String> {
    let shown = crate::free::shown_curves(d, every_curve, shown);
    if shown.is_empty() {
        return Ok(None);
    }
    let mut s = curves
        .and_then(|id| crate::sketch_model::current(d, id))
        .unwrap_or_else(crate::free::empty_curves);
    use cad_protocol::sketch::SketchOp;
    let mut ops: Vec<SketchOp> = vec![];
    let mut drawn: Vec<SketchOp> = vec![];
    for (i, (shape, normal)) in shown.into_iter().enumerate() {
        ops.push(SketchOp::AddSpace {
            shape,
            construction: false,
        });
        // each where it was drawn: its sketch's plane
        if normal.is_some() {
            drawn.push(SketchOp::Drawn {
                geos: vec![cad_protocol::sketch::pending_geo(i)],
                normal,
            });
        }
    }
    ops.extend(drawn);
    crate::sketches::apply_ops(
        &mut s,
        ops,
        cad_sketch::ops::Refusal::Invalid(words::THE_CURVES_LINK_NOTHING_HERE.into()),
        d.model.doc.variables(),
    )
    .map_err(|e| e.message)?;
    let read = |o: ObjectId| d.results.ok(o).cloned();
    let faces = cad_features::placed::SpaceFaces::of(&s, &read);
    cad_gcs::solve_space(&mut s.state, &faces);
    Ok(Some((curves, s)))
}

pub(crate) fn apply(m: &mut cad_model::Model<Feature>, plan: Plan) {
    let Plan {
        base,
        table,
        datums,
        looks,
        gone,
        curves,
    } = plan;
    for (body, material, finish) in looks {
        crate::bodies::take_looks(m, body, material, finish);
    }
    let base = match base {
        Some(id) => {
            let _ = m.set(id, |o| o.data = Feature::Base(table));
            id
        }
        None => {
            let name = free_name(&m.doc, NAME);
            m.add(&name, NAME, Feature::Base(table), Some(0))
        }
    };
    for id in gone {
        let _ = m.remove(id);
    }
    match curves {
        Some((Some(id), sketch)) => {
            let _ = m.set(id, |o| o.data = Feature::Sketch(sketch));
        }
        Some((None, sketch)) => {
            crate::free::make_curves(m, Some(sketch));
        }
        None => {}
    }
    for (id, datum) in datums {
        let _ = m.set(id, |o| {
            o.data = Feature::Datum(datum);
            // fixed: no variable drives it any longer
            o.bindings = Default::default();
            o.suppressed = false;
        });
    }
    let last = m.doc.order().last().copied().unwrap_or(base);
    m.set_tip(Some(last));
}

/// The title of the tool that made body `body`, while the note of its row
/// holds (`Body.made`).
pub(crate) fn made(doc: &Document<Feature>, body: ObjectId) -> Option<String> {
    let n = row_of(doc, body)?.note()?;
    Some(crate::features::kind_word(&n.feature.data).to_owned())
}

/// The Base's row in the tree lists every body it keeps, as an Import's
/// does: each by its lasting id and its name as it shows.
pub(crate) fn rows(d: &Doc, id: ObjectId) -> Vec<cad_core::document::FeatureBody> {
    let Some(Feature::Base(b)) = d.model.doc.get(id).map(|o| &o.data) else {
        return vec![];
    };
    b.rows
        .iter()
        .map(|r| cad_core::document::FeatureBody {
            id: cad_core::ids::ObjectName(r.name.clone()),
            label: crate::bodies::record(&d.model.doc, r.body)
                .label
                .unwrap_or_else(|| r.label.clone()),
            kind: r.kind,
            ticked: true,
            shape: Some(r.shape.clone()),
        })
        .collect()
}
