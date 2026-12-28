//! Free mode: the part's mode, what Free mode
//! allows, and the Curves.
//!
//! The mode is a document attribute (`mode`), so it saves, journals and is a
//! step of the part's undo; a part in Features mode says nothing of it, so
//! every file from before opens as it was. The Curves are one 3D sketch right
//! after the Base, named by the attribute `free_curves` (its object's id):
//! never opened, changed by the app with `sketch.apply` and
//! `sketch.move_point` in a short transaction of its own a gesture, which the
//! engine takes as it takes any sketch's; never folded, and kept, empty, when
//! its last curve goes. In Features mode it is an ordinary 3D sketch.

use crate::doc::Doc;
use crate::{Answer, Engine, fail, plain, refuse};
use cad_core::document::PartMode;
use cad_core::ids::{DocId, ObjectName};
use cad_features::{Feature, Sketch};
use cad_model::{Document, Model, ObjectId};
use cad_protocol::RpcError;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::methods::{configuration, feature as pf, object, part as pp, sketch as ps};
use cad_protocol::sketch::{SketchState, SpaceShape};
use cad_words::engine::free as words;
use serde_json::{Value, json};
use std::collections::HashSet;

/// The document attribute saying the part is in Free mode.
const MODE: &str = "mode";
/// What [`MODE`] holds in Free mode.
const FREE: &str = "free";
/// The document attribute naming the Curves by their object's id.
const CURVES: &str = "free_curves";
/// The Curves' name and label.
pub(crate) const CURVES_LABEL: &str = "Curves";
/// The steps' names, as the app's commands are titled (the mode is Freeform in the UI).
pub(crate) const CONVERT_FREE: &str = "Convert to Freeform";
pub(crate) const CONVERT_FEATURES: &str = "Convert to Features";

/// The part's mode.
pub(crate) fn mode_of(doc: &Document<Feature>) -> PartMode {
    match doc.attr(MODE).and_then(Value::as_str) {
        Some(FREE) => PartMode::Free,
        _ => PartMode::Features,
    }
}

/// Whether the part is in Free mode.
pub(crate) fn is_free(doc: &Document<Feature>) -> bool {
    mode_of(doc) == PartMode::Free
}

/// The Curves' object: none until made, or once deleted in Features mode.
pub(crate) fn curves_of(doc: &Document<Feature>) -> Option<ObjectId> {
    let id = ObjectId(doc.attr(CURVES)?.as_u64()?);
    match doc.get(id).map(|o| &o.data) {
        Some(Feature::Sketch(s)) if s.state.space.is_some() => Some(id),
        _ => None,
    }
}

/// Why the part cannot go to Free mode, saying what to do; none: it can.
/// Only the Base, the Curves and reference geometry may be in it.
pub(crate) fn why_not_free(d: &Doc) -> Option<cad_words::Msg> {
    if d.assembly.is_some() {
        return Some(words::FREEFORM_WORKS_ON_A_PART_NOT);
    }
    if d.model.configurations().many() {
        return Some(words::FREEFORM_KEEPS_ONE_CONFIGURATION_DELETE_THE);
    }
    if features_left(d) {
        return Some(words::FREEFORM_WORKS_ON_A_PART_WITH);
    }
    None
}

/// Whether the timeline holds anything but the Base, the Curves and
/// reference geometry: what a Convert to Freeform folds in.
pub(crate) fn features_left(d: &Doc) -> bool {
    let doc = &d.model.doc;
    let curves = curves_of(doc);
    doc.objects()
        .any(|o| Some(o.id) != curves && !matches!(o.data, Feature::Base(_) | Feature::Datum(_)))
}

/// Why a Convert to Freeform that folds the features in is refused, in
/// the words the app's dialog uses; none: it is not.
fn convert_refused(d: &Doc) -> Option<cad_words::Msg> {
    if d.assembly.is_some() {
        return Some(words::FREEFORM_WORKS_ON_A_PART_NOT);
    }
    if d.model.configurations().many() {
        return Some(words::FREEFORM_KEEPS_ONE_CONFIGURATION_DELETE_THE);
    }
    let doc = &d.model.doc;
    if doc.rollback_index() < doc.order().len() {
        return Some(words::MOVE_THE_ROLLBACK_BAR_TO_THE);
    }
    None
}

/// Makes the Curves right after the Base (first, where there is none), in the
/// open step, holding `sketch` (none: empty): their object.
pub(crate) fn make_curves(m: &mut Model<Feature>, sketch: Option<Sketch>) -> ObjectId {
    let at = crate::base::base_of(&m.doc)
        .and_then(|(b, _)| m.doc.order().iter().position(|x| *x == b))
        .map_or(0, |k| k + 1);
    let sketch = sketch.unwrap_or_else(empty_curves);
    let name = crate::base::free_name(&m.doc, CURVES_LABEL);
    let id = m.add(&name, CURVES_LABEL, Feature::Sketch(sketch), Some(at));
    m.set_attr(CURVES, Some(json!(id.0)));
    id
}

/// An empty 3D sketch, as `sketch.create` on no plane makes one.
pub(crate) fn empty_curves() -> Sketch {
    let support = serde_json::to_value(ps::SketchSupport::Space).unwrap_or_default();
    Sketch {
        state: SketchState {
            space: Some(Default::default()),
            ..SketchState::default()
        },
        ..Sketch::new(crate::sketches::base_plane(ps::BasePlane::Xy), support)
    }
}

/// `part.set_mode`: Free only while the rule holds, making the Curves where
/// there are none; Features always, nothing converted. One undo step each;
/// the mode the part is in already, nothing.
pub fn set_mode(e: &mut Engine, p: pp::SetModeParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    d.no_session()?;
    if mode_of(&d.model.doc) == p.mode {
        return plain(crate::tree::tree(d));
    }
    match p.mode {
        PartMode::Free => {
            // Convert to Freeform…: the features folded in first, in the
            // same step
            let plan = if p.collapse && features_left(d) {
                if let Some(why) = convert_refused(d) {
                    return Err(refuse(why));
                }
                let shown = p.shown.map(|v| v.into_iter().collect());
                let plan = crate::base::plan(d, false, shown.as_ref())
                    // the store's own words, in English
                    .map_err(|why| fail(ErrorCode::Internal, cad_words::Text::verbatim(why)))?;
                Some(plan)
            } else {
                if let Some(why) = why_not_free(d) {
                    return Err(refuse(why));
                }
                None
            };
            d.step_built(
                CONVERT_FREE,
                &cancel,
                |m| {
                    if let Some(plan) = plan {
                        crate::base::apply(m, plan);
                    }
                    m.set_attr(MODE, Some(json!(FREE)));
                    if curves_of(&m.doc).is_none() {
                        make_curves(m, None);
                    }
                    // no rollback bar: everything built
                    let last = m.doc.order().last().copied();
                    m.set_tip(last);
                    Ok(())
                },
                |_, _| {},
            )?;
            crate::base::forget_unnamed(d);
        }
        PartMode::Features => {
            d.step(CONVERT_FEATURES, |m| {
                m.set_attr(MODE, None);
                Ok(())
            })?;
            d.rebuild(&cancel);
        }
    }
    plain(crate::tree::tree(d))
}

/// Why Free mode refuses `method`, before it is answered: each by name,
/// nothing changed. None where the document is not a part in Free mode, or
/// the request is one it takes.
pub(crate) fn refused(e: &Engine, method: &str, p: &Value) -> Option<RpcError> {
    let doc: DocId = serde_json::from_value(p.get("doc")?.clone()).ok()?;
    let d = e.docs.get(&doc)?;
    if !is_free(&d.model.doc) {
        return None;
    }
    let why = match method {
        ps::CREATE => words::IN_FREEFORM_CURVES_ARE_DRAWN_IN,
        pf::SET_TIP => words::FREEFORM_HAS_NO_ROLLBACK_BAR_ITS,
        pf::MOVE => words::FREEFORM_HAS_NO_TIMELINE_TO_REORDER,
        pf::SUPPRESS => words::FREEFORM_HAS_NO_FEATURES_TO_SUPPRESS,
        configuration::ADD
        | configuration::VARY
        | configuration::SET_VALUE
        | configuration::LEAVE_OUT
        | configuration::VARY_MATERIAL
        | configuration::SET_MATERIAL
        | configuration::SET_PROPERTY => words::FREEFORM_HAS_NO_CONFIGURATIONS_CONVERT_TO,
        pf::CREATE | pf::UPDATE if sheet_metal(p) => words::SHEET_METAL_WORKS_IN_FEATURES_MODE,
        // what takes sketches on planes, which Free mode has none of
        pf::CREATE | pf::UPDATE if tool_is(p, &cad_tools::SPLIT_SURFACE) => {
            words::SPLIT_SURFACE_NEEDS_A_SKETCH_ON
        }
        pf::CREATE | pf::UPDATE if tool_is(p, &cad_tools::PROJECTED_CURVE) => {
            words::PROJECTED_CURVE_NEEDS_TWO_SKETCHES_ON
        }
        object::DELETE | pp::DELETE_FEATURES if deletes_curves(d, p) => {
            words::THE_CURVES_HOLD_THE_PARTS_CURVES
        }
        _ => return None,
    };
    Some(refuse(why))
}

/// Whether a `feature.create` or `feature.update` calls `tool`.
fn tool_is(p: &Value, tool: &cad_tools::Tool) -> bool {
    p["call"]["tool"].as_str() == Some(tool.id)
}

/// Whether a `feature.create` or `feature.update` calls a sheet metal tool.
fn sheet_metal(p: &Value) -> bool {
    let tool = p["call"]["tool"].as_str().unwrap_or_default();
    cad_tools::SHEET_METAL.iter().any(|t| t.id == tool)
}

/// Whether a delete names the Curves.
fn deletes_curves(d: &Doc, p: &Value) -> bool {
    let Some(curves) = curves_of(&d.model.doc) else {
        return false;
    };
    let name = d.name_of(curves);
    let named = |v: &Value| v.as_str() == Some(name.as_str());
    named(&p["object"]) || p["objects"].as_array().is_some_and(|a| a.iter().any(named))
}

/// The curves of what shows, where they are in space, for a Collapse to put
/// into the Curves: every shown sketch's curves, on a
/// plane, on a face or in space, and every shown Projected and Bridge Curve's
/// edges. Construction geometry (a control point's handle with it), the points
/// that are only a relation's helpers, relations, dimensions and references to
/// the model are not brought; a sketch that does not show brings nothing.
/// What shows is `shown` where the app says (its Hide and Show), else the
/// engine's visibility.
pub(crate) fn shown_curves(
    d: &Doc,
    every_curve: bool,
    shown: Option<&HashSet<ObjectName>>,
) -> Vec<(SpaceShape, Option<cad_protocol::sketch::Point3>)> {
    let doc = &d.model.doc;
    let curves = curves_of(doc);
    let mut out = vec![];
    for id in doc.order() {
        let Some(o) = doc.get(*id) else { continue };
        if Some(*id) == curves || d.suppressed(*id).is_some() {
            continue;
        }
        let visible = match shown {
            Some(names) => names.contains(&d.name_of(*id)),
            None => o.visible,
        };
        let shows = visible || (every_curve && crate::surfaces::is_curve(d, *id));
        if !shows {
            continue;
        }
        if o.data.is_sketch() {
            if let Some(s) = crate::sketch_model::current(d, *id) {
                out.extend(sketch_shapes(&s));
            }
        } else if let Some(shape) = crate::surfaces::curve_shape(d, *id) {
            for k in 1..=shape.edges.len() as u32 {
                out.extend(cad_features::placed::space_of_edge(&shape.shape, k).map(|s| (s, None)));
            }
        }
    }
    out
}

/// A sketch's curves where they are in space (`cad_sketch::brought`),
/// what has no shape of its own in a 3D sketch as OCCT's exact rational
/// B-spline of it, clamped; each with the plane it was drawn on (its sketch's,
/// or as a 3D sketch kept it).
fn sketch_shapes(s: &Sketch) -> Vec<(SpaceShape, Option<cad_protocol::sketch::Point3>)> {
    use cad_sketch::brought::{self, Bring, On};
    let on = On {
        origin: s.plane.origin,
        x: s.plane.x_axis,
        y: s.plane.y_axis,
    };
    brought::curves_drawn(&s.state, &on)
        .into_iter()
        .filter_map(|(b, drawn)| {
            let shape = match b {
                Bring::Shape(shape) => Some(shape),
                Bring::Exact(i) => cad_features::placed::space_of_curve(s, i),
            }?;
            Some((shape, drawn))
        })
        .collect()
}

/// Whether the open transaction's commit folds: the part
/// is in Free mode and its timeline holds something besides the Base, the
/// Curves and reference geometry fixed where it built (a tool's feature, a
/// plane it made). A gesture on the Curves folds nothing.
pub(crate) fn folds(d: &Doc) -> bool {
    let doc = &d.model.doc;
    if d.assembly.is_some() || !is_free(doc) {
        return false;
    }
    let curves = curves_of(doc);
    doc.objects().any(|o| match &o.data {
        Feature::Base(_) => false,
        Feature::Datum(x) => x.fixed.is_none(),
        _ => Some(o.id) != curves,
    })
}

/// The fold at OK, in the open step, before it
/// is committed: the part built in full, then what the tool made folded into
/// the Base by the plan a Collapse follows (bodies changed get new blobs and
/// keep their rows, bodies gone lose theirs, bodies made get rows of their
/// own; a curve made goes into the Curves; planes, axes and points fixed
/// where they built), its feature deleted, and the Curves' relations to
/// faces and edges that are no longer there dropped. Refused, nothing
/// folded and the transaction still open, while what the tool made does not
/// build: a failed feature is never folded nor left in a free part.
pub(crate) fn fold(d: &mut Doc, cancel: &cad_occt::Cancel) -> Result<(), RpcError> {
    d.rebuild(cancel);
    let doc = &d.model.doc;
    let curves = curves_of(doc);
    let failing = doc.order().iter().find_map(|id| {
        let o = doc.get(*id)?;
        if Some(*id) == curves || matches!(o.data, Feature::Base(_)) {
            return None;
        }
        d.results
            .failed()
            .find(|(f, _)| f == id)
            .map(|(_, e)| (o.label.clone(), e.clone()))
    });
    if let Some((label, e)) = failing {
        let why = if e.message.is_empty() {
            e.summary.clone()
        } else {
            e.message.clone()
        };
        return Err(refuse(words::label_does_not_build_why(&label, why)));
    }
    // the store's own words, in English
    let plan =
        crate::base::plan(d, true, None).map_err(|why| refuse(cad_words::Text::verbatim(why)))?;
    crate::base::apply(&mut d.model, plan);
    d.rebuild(cancel);
    drop_lost_links(d, cancel);
    Ok(())
}

/// The Curves' links to the model that the fold left finding nothing (a face
/// a Delete Face took, an edge a fillet rounded away) go, with the relations
/// to them, in the open step; each curve stays where it is, solved with
/// what is left, and the Curves never fail because a body changed.
fn drop_lost_links(d: &mut Doc, cancel: &cad_occt::Cancel) {
    let Some(id) = curves_of(&d.model.doc) else {
        return;
    };
    let missing: Vec<usize> = d
        .results
        .ok(id)
        .or_else(|| d.results.last_good(id))
        .and_then(|b| b.placed())
        .map(|p| {
            p.missing
                .iter()
                .enumerate()
                .filter(|(_, m)| **m)
                .map(|(k, _)| k)
                .collect()
        })
        .unwrap_or_default();
    if missing.is_empty() {
        return;
    }
    let Some(mut s) = crate::sketch_model::current(d, id) else {
        return;
    };
    for k in missing.into_iter().rev() {
        crate::sketch_model::unlink(&mut s, k);
    }
    let read = |o: ObjectId| d.results.ok(o).cloned();
    let faces = cad_features::placed::SpaceFaces::of(&s, &read);
    cad_gcs::solve_space(&mut s.state, &faces);
    let _ = d.model.set(id, |o| {
        // its dimensions bound to the variables, by place, as `sketch.apply`
        // keeps them
        o.bindings.exprs = s
            .state
            .constraints
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                c.expression
                    .clone()
                    .map(|t| (format!("constraints.{i}"), t))
            })
            .collect();
        o.data = Feature::Sketch(s);
    });
    d.rebuild(cancel);
}

/// `part.remake`, Free mode's Edit:
/// inside the app's transaction, the feature the body's note kept is put back
/// under its own id after the Base and the Curves, and the rows of every body
/// it made go from the Base, so it makes them again and nothing is there
/// twice; the app then edits it as any feature, and its commit folds it, each
/// body back under its own id, so its name, label and looks follow. Cancel is
/// the transaction's abort.
pub fn remake(e: &mut Engine, p: pp::RemakeParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    if !is_free(&d.model.doc) {
        return Err(refuse(words::EDIT_REMAKES_A_BODY_IN_FREEFORM));
    }
    if !d.app_open {
        return Err(refuse(words::EDIT_OPENS_IN_A_TRANSACTION_BEGIN));
    }
    let doc = &d.model.doc;
    let Some((base, table)) = crate::base::base_of(doc) else {
        return Err(refuse(words::THERE_IS_NO_SUCH_BODY));
    };
    let row = table
        .rows
        .iter()
        .find(|r| r.name == p.body.as_str())
        .or_else(|| {
            let id = d.object_id(&p.body).ok()?;
            table.row_of(id)
        })
        .ok_or_else(|| refuse(words::THERE_IS_NO_SUCH_BODY))?;
    let Some(note) = row.note().cloned() else {
        let label = crate::bodies::record(doc, row.body)
            .label
            .unwrap_or_else(|| row.label.clone());
        return Err(refuse(words::label_keeps_no_note_of_how(&label)));
    };
    let feature = note.feature.id;
    let at = curves_of(doc)
        .or(Some(base))
        .and_then(|after| doc.order().iter().position(|x| *x == after))
        .map_or(0, |k| k + 1);
    d.step("Edit", |m| {
        let _ = m.set(base, |o| {
            if let Feature::Base(b) = &mut o.data {
                b.rows.retain(|r| !note.bodies.contains(&r.body));
            }
        });
        m.restore_object((*note.feature).clone(), Some(at))
            .map_err(|e| refuse(e.text()))?;
        crate::part::rechain(m);
        crate::sketch_model::rebase(m);
        crate::refgeom::rebase(m);
        let last = m.doc.order().last().copied();
        m.set_tip(last);
        Ok(())
    })?;
    d.rebuild(&cancel);
    plain(pp::RemakeResult {
        feature: d.name_of(feature),
    })
}
