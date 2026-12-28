//! Cut and the surface tools on bodies on the engine (Split Surface):
//! their specs read into the library's features (`feature_from`), and what
//! the app is told of them (`result`, `get`): a Cut's bodies and pieces,
//! the surface tools' faces and edges, each tool's handle; the names a
//! feature's own preview gives found again on the part before it. Kept
//! apart from `features.rs`, which dispatches to it.

use crate::doc::{Doc, PART};
use crate::features::{bodies_of, body_named, found, kind_of, pick_of, ref_of, target_of};
use crate::part::{PartBodies, Upto};
use crate::refuse;
use cad_core::ids::{ElementKind, ElementName, ObjectName};
use cad_features::{
    Cut, CutMode, DeleteFace, DeleteFaceOption, ExtendSurface, Feature, OffsetSurface, Pick,
    RepairSurface, SplitSurface, SurfaceExtension, Target, Thicken, ThickenResult, ThickenSide,
    made_body, maker_of,
};
use cad_model::ObjectId;
use cad_protocol::RpcError;
use cad_protocol::methods::feature as pf;
use cad_protocol::methods::feature::{PickRef, ToolCall};
use cad_topo::{Kind, Reference};
use cad_words::engine::surfaceops as words;

/// The object name a new one takes, the name before its label's number,
/// and its undo step's (the kernel's `LABELS`, `UNDO`).
pub(crate) fn object_word(f: &Feature) -> Option<&'static str> {
    Some(match f {
        Feature::Cut(_) => "Cut",
        Feature::Thicken(_) => "Thicken",
        Feature::OffsetSurface(_) => "SurfaceOffset",
        Feature::DeleteFace(_) => "DeleteFace",
        Feature::ExtendSurface(_) => "SurfaceExtend",
        Feature::RepairSurface(_) => "RepairSurface",
        Feature::SplitSurface(_) => "SplitSurface",
        _ => return None,
    })
}

pub(crate) fn label_word(f: &Feature, cut: bool) -> Option<&'static str> {
    Some(match f {
        Feature::Cut(_) => "Cut",
        Feature::Thicken(_) if cut => "Cut-Thicken",
        Feature::Thicken(_) => "Thicken",
        Feature::OffsetSurface(_) => "Surface-Offset",
        Feature::DeleteFace(_) => "Delete Face",
        Feature::ExtendSurface(_) => "Surface-Extend",
        Feature::RepairSurface(_) => "Repair Surface",
        Feature::SplitSurface(_) => "Split Surface",
        _ => return None,
    })
}

pub(crate) fn undo_word(f: &Feature) -> Option<&'static str> {
    Some(match f {
        Feature::Cut(_) => "Cut",
        Feature::Thicken(_) => "Thicken",
        Feature::OffsetSurface(_) => "Offset Surface",
        Feature::DeleteFace(_) => "Delete Face",
        Feature::ExtendSurface(_) => "Extend Surface",
        Feature::RepairSurface(_) => "Repair Surface",
        Feature::SplitSurface(_) => "Split Surface",
        _ => return None,
    })
}

/// A body a request names: as the part before the feature names it, or,
/// picked on the feature's own preview while it is edited, the body it
/// came from (a Cut's piece its body, a thickened solid its surface: the
/// kernel's `_source`).
fn body_before(d: &Doc, name: &ObjectName, before: Option<ObjectId>) -> Result<ObjectId, RpcError> {
    let all = bodies_of(d, &ObjectName(PART.into()), before)?;
    let err = match body_named(d, &all, name) {
        Ok(id) => return Ok(id),
        Err(e) => e,
    };
    let Some(me) = before else {
        return Err(err);
    };
    let own = d.bodies(Upto::Through(me));
    let Ok(id) = body_named(d, &own, name) else {
        return Err(err);
    };
    if all.get(id).is_some() {
        return Ok(id);
    }
    if let Some(p) = d.results.ok(me).and_then(|b| b.pieces())
        && let Some(x) = p.list.iter().find(|x| x.id == id)
    {
        return Ok(x.source);
    }
    all.iter()
        .find(|b| made_body(me.0, b.id, 0) == id)
        .map(|b| b.id)
        .ok_or(err)
}

/// A body box's entry by name: a pattern standing for every body it made
/// (`features::body_or_pattern`), else [`body_before`].
fn pattern_or_body(
    d: &Doc,
    name: &ObjectName,
    before: Option<ObjectId>,
) -> Result<ObjectId, RpcError> {
    let all = bodies_of(d, &ObjectName(PART.into()), before)?;
    match crate::features::body_or_pattern(d, &all, name) {
        Ok(id) if cad_features::made_by_of(id).is_some() => Ok(id),
        _ => body_before(d, name, before),
    }
}

/// An element a request names (a face or an edge): on the part before the
/// feature, or picked on the feature's own result while the view shows it,
/// found on the body before it as the element it was or came from (the
/// kernel's `resolve_before`); and the feature that left that body so.
pub(crate) fn element_before(
    d: &Doc,
    r: &pf::ElementRef,
    before: Option<ObjectId>,
    want: &[Kind],
    what: cad_words::Msg,
) -> Result<(Target, ObjectId), RpcError> {
    let (kind, index) = r
        .element
        .parse()
        .map(|(k, i)| (kind_of(k), i))
        .ok_or_else(|| refuse(words::pick_what(what)))?;
    if !want.contains(&kind) {
        return Err(refuse(words::pick_what(what)));
    }
    let gone = || refuse(words::THAT_IS_NOT_ON_THE_PART);
    if let Some(me) = before
        && r.object == d.name_of(me)
    {
        let own = d.bodies(Upto::Through(me));
        let (body, local) = own.locate(kind, index).ok_or_else(gone)?;
        let base = d.bodies(Upto::Before(me));
        base.get(body.id)
            .ok_or_else(|| refuse(words::THAT_IS_ON_WHAT_IT_MAKES))?;
        let (was, at) = crate::features::was_before(&base, body, kind, local)
            .ok_or_else(|| refuse(words::THAT_IS_ONE_IT_MADE_PICK))?;
        return Ok((
            Target {
                body: was.id,
                reference: Reference::to(&was.shape, kind, at).ok_or_else(gone)?,
            },
            was.changed_by,
        ));
    }
    let t = target_of(d, r, before, kind, what)?;
    let bodies = bodies_of(d, &r.object, before)?;
    let changed_by = bodies.get(t.body).map(|b| b.changed_by).ok_or_else(gone)?;
    Ok((t, changed_by))
}

/// What a spec of Cut or a surface tool makes, for a feature at its place
/// (`before`: the feature it replaces); `join` gives a join's bases there.
/// None for another spec.
/// The surface tools on bodies (Cut, Thicken, Offset Surface, Delete
/// Face, Extend Surface, Split Surface) as their calls make them; none for another tool.
pub(crate) fn feature_of_call(
    d: &Doc,
    call: &pf::ToolCall,
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Option<Result<Feature, RpcError>> {
    let refs = |id: &str| -> Vec<pf::ElementRef> {
        call.input(id)
            .iter()
            .map(|p| pf::ElementRef {
                object: p.object.clone(),
                element: p.element.clone(),
            })
            .collect()
    };
    let number = |id: &str| {
        call.param(id)
            .ok_or_else(|| refuse(words::it_needs_its_id_type_one(id)))
    };
    let made = match call.tool.as_str() {
        "feature.cut_bodies" => {
            let tool = &cad_tools::CUT;
            let mode = match call.chosen(tool, "mode") {
                Some("mutual") => CutMode::Mutual,
                _ => CutMode::Standard,
            };
            let bodies: Vec<ObjectName> = call
                .input("bodies")
                .iter()
                .map(|p| p.object.clone())
                .collect();
            // each piece deleted by where it was clicked
            let delete: Vec<[f64; 3]> = call.input("pieces").iter().filter_map(|p| p.at).collect();
            cut_from(
                d,
                mode,
                refs("tool").first(),
                call.view,
                &bodies,
                &delete,
                before,
                has_bodies,
                join,
            )
        }
        "feature.thicken" => (|| {
            if !has_bodies {
                return Err(refuse(words::THERE_IS_NO_SURFACE_TO_THICKEN));
            }
            let tool = &cad_tools::THICKEN;
            let mut ids: Vec<ObjectId> = vec![];
            for b in call.input("bodies") {
                let id = pattern_or_body(d, &b.object, before)?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            Ok(Feature::Thicken(Thicken {
                bases: join(),
                bodies: ids,
                thickness: number("thickness")?.abs(),
                side: match call.chosen(tool, "side") {
                    Some("side2") => ThickenSide::Side2,
                    Some("both") => ThickenSide::Both,
                    _ => ThickenSide::Side1,
                },
                // added and merged, cut, or each surface a body of its own
                result: match call.chosen(tool, "thicken_op") {
                    Some("cut") => ThickenResult::Cut,
                    _ if call.is_on(tool, "thicken_merge") => ThickenResult::Add,
                    _ => ThickenResult::NewBody,
                },
                only: crate::calls::only(d, call, before)?,
            }))
        })(),
        "feature.offset_surface" => (|| {
            if !has_bodies {
                return Err(refuse(words::THERE_ARE_NO_FACES_TO_OFFSET));
            }
            let faces = refs("faces");
            if faces.is_empty() {
                return Err(refuse(words::PICK_THE_FACES_TO_OFFSET));
            }
            let mut targets: Vec<Target> = vec![];
            for (k, f) in faces.iter().enumerate() {
                let (t, _) = element_before(d, f, before, &[Kind::Face], words::FACES_TO_OFFSET)
                    .map_err(|e| crate::of_pick(e, "faces", k))?;
                if !targets.contains(&t) {
                    targets.push(t);
                }
            }
            Ok(Feature::OffsetSurface(OffsetSurface {
                bases: join(),
                faces: targets,
                // its sign the way (Reverse)
                distance: number("distance")?,
            }))
        })(),
        "feature.delete_face" => (|| {
            if !has_bodies {
                return Err(refuse(words::THERE_ARE_NO_FACES_TO_DELETE));
            }
            let tool = &cad_tools::DELETE_FACE;
            let faces = refs("faces");
            if faces.is_empty() {
                return Err(refuse(words::PICK_THE_FACES_TO_DELETE));
            }
            let mut picked: Vec<(Target, ObjectId)> = vec![];
            for (k, f) in faces.iter().enumerate() {
                picked.push(
                    element_before(d, f, before, &[Kind::Face], words::THE_FACES_TO_DELETE)
                        .map_err(|e| crate::of_pick(e, "faces", k))?,
                );
            }
            if picked.iter().any(|(t, _)| t.body != picked[0].0.body) {
                return Err(refuse(words::PICK_FACES_OF_ONE_BODY));
            }
            let base = picked[0].1;
            let mut targets: Vec<Target> = vec![];
            for (t, _) in picked {
                if !targets.contains(&t) {
                    targets.push(t);
                }
            }
            let option = match call.chosen(tool, "delete_option") {
                Some("patch") => DeleteFaceOption::Patch,
                Some("fill") => DeleteFaceOption::Fill,
                _ => DeleteFaceOption::Delete,
            };
            Ok(Feature::DeleteFace(DeleteFace {
                base,
                faces: targets,
                option,
                tangent: call.is_on(tool, "tangent") && option == DeleteFaceOption::Fill,
            }))
        })(),
        "feature.extend_surface" => (|| {
            if !has_bodies {
                return Err(refuse(words::THERE_IS_NO_SURFACE_TO_EXTEND));
            }
            let edges = refs("edges");
            if edges.is_empty() {
                return Err(refuse(words::PICK_THE_EDGES_TO_EXTEND));
            }
            let mut picked: Vec<(Target, ObjectId)> = vec![];
            for (k, e) in edges.iter().enumerate() {
                let placed = element_before(
                    d,
                    e,
                    before,
                    &[Kind::Edge, Kind::Face],
                    words::OPEN_EDGES_TO_EXTEND,
                );
                picked.push(placed.map_err(|err| crate::of_pick(err, "edges", k))?);
            }
            // edges of several surfaces: each grown on its own, the feature
            // a join built on the whole part before it, as Repair Surface
            // across surfaces
            let (base, bases) = match picked.iter().any(|(t, _)| t.body != picked[0].0.body) {
                false => (picked[0].1, vec![]),
                true => {
                    let bases = join();
                    let Some(&last) = bases.last() else {
                        return Err(refuse(words::THERE_IS_NO_SURFACE_TO_EXTEND));
                    };
                    (last, bases)
                }
            };
            let mut targets: Vec<Target> = vec![];
            for (t, _) in picked {
                if !targets.contains(&t) {
                    targets.push(t);
                }
            }
            Ok(Feature::ExtendSurface(ExtendSurface {
                base,
                bases,
                edges: targets,
                distance: number("distance")?,
                extension: match call.chosen(&cad_tools::EXTEND_SURFACE, "extension") {
                    Some("linear") => SurfaceExtension::Linear,
                    _ => SurfaceExtension::SameSurface,
                },
            }))
        })(),
        "feature.repair_surface" => (|| {
            if !has_bodies {
                return Err(refuse(words::THERE_IS_NO_SURFACE_TO_REPAIR));
            }
            let edges = refs("edges");
            if edges.is_empty() {
                return Err(refuse(words::PICK_AN_EDGE_OF_EACH_CUT));
            }
            let mut picked: Vec<(Target, ObjectId)> = vec![];
            for (k, e) in edges.iter().enumerate() {
                picked.push(
                    element_before(d, e, before, &[Kind::Edge], words::THE_EDGES_OF_THE_CUTS_TO)
                        .map_err(|e| crate::of_pick(e, "edges", k))?,
                );
            }
            // cuts in several surfaces: each repaired on its own, the
            // feature a join built on the whole part before it, as a fillet
            // across bodies
            let (base, bases) = match picked.iter().any(|(t, _)| t.body != picked[0].0.body) {
                false => (picked[0].1, vec![]),
                true => {
                    let bases = join();
                    let Some(&last) = bases.last() else {
                        return Err(refuse(words::THERE_IS_NO_SURFACE_TO_REPAIR));
                    };
                    (last, bases)
                }
            };
            let mut targets: Vec<Target> = vec![];
            for (t, _) in picked {
                if !targets.contains(&t) {
                    targets.push(t);
                }
            }
            Ok(Feature::RepairSurface(RepairSurface {
                base,
                edges: targets,
                bases,
            }))
        })(),
        "feature.split_surface" => (|| {
            if !has_bodies {
                return Err(refuse(words::THERE_ARE_NO_FACES_TO_SPLIT));
            }
            let sketch = call
                .input("sketch")
                .first()
                .ok_or_else(|| refuse(words::PICK_THE_SKETCH_WHOSE_CURVES_SPLIT))?;
            let (sketch, _) = crate::features::sketch_of(d, &sketch.object)?;
            // an edit cannot take a sketch made after it
            if let Some(me) = before {
                let order = d.model.doc.order();
                if let (Some(at), Some(k)) = (
                    order.iter().position(|x| *x == me),
                    order.iter().position(|x| *x == sketch),
                ) && k > at
                {
                    return Err(refuse(words::sketch_comes_after_it(d.label_of(sketch))));
                }
            }
            let faces = refs("faces");
            if faces.is_empty() {
                return Err(refuse(words::PICK_THE_FACES_TO_SPLIT));
            }
            let mut picked: Vec<(Target, ObjectId)> = vec![];
            for (k, f) in faces.iter().enumerate() {
                picked.push(
                    element_before(d, f, before, &[Kind::Face], words::THE_FACES_TO_SPLIT)
                        .map_err(|e| crate::of_pick(e, "faces", k))?,
                );
            }
            if picked.iter().any(|(t, _)| t.body != picked[0].0.body) {
                return Err(refuse(words::PICK_FACES_OF_ONE_BODY));
            }
            let base = picked[0].1;
            let mut targets: Vec<Target> = vec![];
            for (t, _) in picked {
                if !targets.contains(&t) {
                    targets.push(t);
                }
            }
            Ok(Feature::SplitSurface(SplitSurface {
                base,
                sketch,
                faces: targets,
                extend: call.is_on(&cad_tools::SPLIT_SURFACE, "extend"),
            }))
        })(),
        _ => return None,
    };
    Some(made)
}

#[allow(clippy::too_many_arguments)]
fn cut_from(
    d: &Doc,
    mode: CutMode,
    tool: Option<&pf::ElementRef>,
    view: Option<[f64; 3]>,
    bodies: &[ObjectName],
    delete: &[[f64; 3]],
    before: Option<ObjectId>,
    has_bodies: bool,
    join: &dyn Fn() -> Vec<ObjectId>,
) -> Result<Feature, RpcError> {
    if !has_bodies {
        return Err(refuse(words::THERE_ARE_NO_BODIES_TO_CUT));
    }
    let mut ids: Vec<ObjectId> = vec![];
    for b in bodies {
        let id = pattern_or_body(d, b, before)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let tool = match (mode, tool) {
        (CutMode::Mutual, _) => None,
        (CutMode::Standard, None) => None,
        (CutMode::Standard, Some(r)) => Some(cut_tool(d, r, before)?),
    };
    // a curve is swept the way the view looked as Cut began
    let along = match &tool {
        Some(Pick::Curve { .. } | Pick::Curve3d { .. }) => view,
        Some(Pick::Element { target }) if target.kind() == Kind::Edge => view,
        _ => None,
    };
    // the piece each point is on, as the Cut being edited built them
    let deleted = before
        .and_then(|id| match d.model.doc.get(id).map(|o| &o.data) {
            Some(Feature::Cut(was)) => {
                let made = d.results.last_good(id).and_then(|b| b.pieces())?;
                Some(made.marks(was, delete))
            }
            _ => None,
        })
        .unwrap_or_default();
    Ok(Feature::Cut(Cut {
        bases: join(),
        mode,
        tool,
        bodies: ids,
        delete: delete.to_vec(),
        deleted,
        along,
    }))
}

/// What Cut is refused with where the tool is none of what cuts.
const CUT_BY: cad_words::Msg = words::CUT_BY_A_SKETCH_A_PLANE;

/// A Cut's tool as a request names it (the kernel's `_tool_link`): a
/// sketch, a plane or a reference plane by its object; a body by its row;
/// a face (on the part before it, or on the Cut's own preview); one curve,
/// a 3D sketch's or a body's edge.
fn cut_tool(d: &Doc, r: &pf::ElementRef, before: Option<ObjectId>) -> Result<Pick, RpcError> {
    if r.element.as_str().is_empty() {
        // a body by its name: one picked on the Cut's own preview is the
        // body it came from
        let p = match pick_of(d, r, before) {
            Ok(p) => p,
            Err(e) => match body_before(d, &r.object, before) {
                Ok(body) => Pick::Body { body },
                Err(_) => return Err(e),
            },
        };
        return match p {
            Pick::Sketch { .. } | Pick::Plane { .. } | Pick::Datum { .. } | Pick::Body { .. } => {
                Ok(p)
            }
            _ => Err(refuse(CUT_BY)),
        };
    }
    // one curve: a 3D sketch's, the Curves' in Freeform
    if r.element.as_str().starts_with("Geo") {
        return match pick_of(d, r, before)? {
            p @ Pick::Curve { .. } => Ok(p),
            _ => Err(refuse(CUT_BY)),
        };
    }
    match r.element.parse() {
        Some((ElementKind::Face, _)) => {
            let (target, _) =
                element_before(d, r, before, &[Kind::Face], words::A_SKETCH_A_PLANE_A_FACE)?;
            Ok(Pick::Element { target })
        }
        // a body's edge, swept as a curve is
        Some((ElementKind::Edge, _)) => {
            let (target, _) =
                element_before(d, r, before, &[Kind::Edge], words::A_SKETCH_A_PLANE_A_FACE)?;
            Ok(Pick::Element { target })
        }
        _ => Err(refuse(CUT_BY)),
    }
}

/// A Thicken's operation as built: Cut where it cut; Add where it merged
/// into a solid; none where its solids are new bodies.
pub(crate) fn thicken_did(d: &Doc, id: ObjectId, t: &Thicken) -> Option<pf::Operation> {
    match t.result {
        ThickenResult::NewBody => None,
        ThickenResult::Cut => Some(pf::Operation::Cut),
        ThickenResult::Add => {
            let after = d.bodies(Upto::Through(id));
            let before = d.bodies(Upto::Before(id));
            after
                .iter()
                .any(|b| b.changed_by == id && before.get(b.id).is_some())
                .then_some(pf::Operation::Add)
        }
    }
}

/// A body as the app names it by its lasting id (a body element of
/// `refs`), its name as the part before the feature shows it, and what its
/// faces say there.
pub(crate) fn body_ref(d: &Doc, before: &PartBodies<'_>, id: ObjectId) -> pf::PlacedRef {
    let b = before.get(id);
    pf::PlacedRef {
        element: pf::ElementRef {
            object: crate::part::body_id_name(&d.model.doc, id),
            element: ElementName(String::new()),
        },
        points: vec![],
        problem: None,
        label: Some(match b {
            Some(b) => crate::bodies::label(d, b),
            None => crate::bodies::label_of(d, id),
        }),
        body: b.map(|b| crate::part::body_name(&d.model.doc, before.iter(), b)),
        met: None,
        joined: false,
        section: None,
        tension: None,
    }
}

/// A Cut's bodies and pieces as the app is told of them
/// (`FeatureResult::refs`, `pieces`), from its last good build.
fn cut_told(d: &Doc, id: ObjectId) -> (Vec<pf::PlacedRef>, Vec<pf::CutPiece>) {
    let Some(p) = d.results.last_good(id).and_then(|b| b.pieces()) else {
        return (vec![], vec![]);
    };
    let before = d.bodies(Upto::Before(id));
    let after = d.bodies(Upto::Through(id));
    let refs = p
        .sources
        .iter()
        .map(|s| {
            let mut r = body_ref(d, &before, *s);
            r.body = None;
            r
        })
        .collect();
    let delete = match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Cut(c)) => c.delete.clone(),
        _ => vec![],
    };
    let mut pieces: Vec<pf::CutPiece> = vec![];
    for x in &p.list {
        let object = match x.body.and_then(|b| after.get(b)) {
            Some(b) => crate::part::body_name(&d.model.doc, after.iter(), b),
            None => crate::part::body_id_name(&d.model.doc, x.id),
        };
        pieces.push(pf::CutPiece {
            object: Some(object),
            body: Some(crate::part::body_id_name(&d.model.doc, x.source)),
            points: x
                .points
                .iter()
                .filter_map(|k| delete.get(*k).copied())
                .collect(),
        });
    }
    for k in &p.lost {
        if let Some(pt) = delete.get(*k) {
            pieces.push(pf::CutPiece {
                object: None,
                body: None,
                points: vec![*pt],
            });
        }
    }
    (refs, pieces)
}

/// The middle of a Cut's own shape (all its pieces): where the kernel's
/// `centre_of` puts a feature with no handle.
fn cut_centre(d: &Doc, id: ObjectId) -> Option<[f64; 3]> {
    let p = d.results.last_good(id).and_then(|b| b.pieces())?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for x in &p.list {
        for f in &x.shape.topology.faces {
            for k in 0..3 {
                lo[k] = lo[k].min(f.low[k]);
                hi[k] = hi[k].max(f.high[k]);
            }
        }
    }
    lo.iter().all(|x| x.is_finite()).then(|| {
        [
            0.5 * (lo[0] + hi[0]),
            0.5 * (lo[1] + hi[1]),
            0.5 * (lo[2] + hi[2]),
        ]
    })
}

/// Faces or edges of a feature as the app shows them: named on the part
/// before it (`Part`, numbered over the bodies there), as the kernel's
/// `placed_offset_faces`; where `outlines`, with a face's outline (Delete
/// Face's, `placed_deleted_faces`) or an edge's points (Repair Surface's).
pub(crate) fn placed_elements(
    d: &Doc,
    id: ObjectId,
    targets: &[Target],
    upto: Upto,
    outlines: bool,
) -> (Vec<pf::PlacedRef>, Option<(ObjectId, u32, Kind)>) {
    let bodies = d.bodies(upto);
    let mut refs = vec![];
    let mut first = None;
    for t in targets {
        let t = found(d, id, t);
        let Some(body) = bodies.get(t.body) else {
            continue;
        };
        let kind = t.reference.kind;
        for local in cad_topo::resolve(&t.reference, &body.shape).all() {
            let Some(all) = bodies.index_in_all(body.id, kind, local) else {
                continue;
            };
            first.get_or_insert((body.id, local, kind));
            // a face's outer wire round in order (the kernel's
            // `_outline`): each edge where the face lists it drew lines
            // across the face between their ends
            let points = match kind {
                Kind::Face if outlines => {
                    cad_occt::surfaces::face_outline(&body.shape.shape, local, 12)
                        .unwrap_or_default()
                }
                // a Repair Surface's edge, gone in its preview: drawn where
                // it was
                Kind::Edge if outlines => {
                    body.shape.shape.edge_points(local, 48).unwrap_or_default()
                }
                _ => vec![],
            };
            refs.push(pf::PlacedRef {
                element: pf::ElementRef {
                    object: ObjectName(PART.into()),
                    element: ElementName::new(
                        match kind {
                            Kind::Face => ElementKind::Face,
                            Kind::Edge => ElementKind::Edge,
                            Kind::Vertex => ElementKind::Vertex,
                        },
                        all,
                    ),
                },
                points,
                problem: None,
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            });
        }
    }
    (refs, first)
}

/// What a Thicken says of a surface it builds from that curves more tightly
/// than it is thick, so that a side of the solid folds over itself.
fn folded(surface: &cad_occt::Shape, t: &Thicken) -> Option<cad_words::Text> {
    let sides: &[f64] = match t.side {
        ThickenSide::Side1 => &[1.0],
        ThickenSide::Side2 => &[-1.0],
        ThickenSide::Both => &[0.5, -0.5],
    };
    let tightest = (sides.iter())
        .filter_map(|s| cad_occt::surfaces::folds(surface, t.thickness * s))
        .min_by(f64::total_cmp)?;
    Some(words::it_folds_over_itself_where_it(
        length_said(tightest),
        length_said((t.thickness * sides[0]).abs()),
    ))
}

/// A length as a sentence says it: to a hundredth, a tiny one to a thousandth.
fn length_said(x: f64) -> String {
    let s = match x < 0.1 {
        true => format!("{:.3}", x.max(0.001)),
        false => format!("{x:.2}"),
    };
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Where a feature of this module shows its handle (its anchor and axis)
/// and what it was given as the app shows it.
pub(crate) fn handle(
    d: &Doc,
    id: ObjectId,
    f: &Feature,
) -> (Option<[f64; 3]>, Option<[f64; 3]>, Vec<pf::PlacedRef>) {
    let before = d.bodies(Upto::Before(id));
    let arrow = |body: ObjectId, local: u32, kind: Kind, upto: Upto| {
        let bodies = d.bodies(upto);
        let b = bodies.get(body)?;
        match kind {
            Kind::Face => cad_features::face_arrow(&b.shape, local),
            Kind::Edge => cad_features::edge_handle(&b.shape, local),
            Kind::Vertex => None,
        }
    };
    match f {
        Feature::Cut(_) => {
            let (refs, _) = cut_told(d, id);
            (cut_centre(d, id), Some([0.0, 0.0, 1.0]), refs)
        }
        Feature::Thicken(t) => {
            let refs: Vec<pf::PlacedRef> = (t.bodies.iter())
                .map(|b| pf::PlacedRef {
                    problem: before.get(*b).and_then(|body| folded(&body.shape.shape, t)),
                    ..body_ref(d, &before, *b)
                })
                .collect();
            let at = t
                .bodies
                .first()
                .and_then(|b| before.get(*b))
                .and_then(|b| cad_features::face_arrow(&b.shape, 1));
            match at {
                Some((p, n)) => (Some(p), Some(n), refs),
                None => (None, Some([0.0, 0.0, 1.0]), refs),
            }
        }
        Feature::OffsetSurface(o) => {
            let (refs, first) = placed_elements(d, id, &o.faces, Upto::Before(id), false);
            match first.and_then(|(b, l, k)| arrow(b, l, k, Upto::Before(id))) {
                Some((p, n)) => (Some(p), Some(n), refs),
                None => (None, Some([0.0, 0.0, 1.0]), refs),
            }
        }
        Feature::DeleteFace(x) => {
            let (refs, first) = placed_elements(d, id, &x.faces, Upto::Through(x.base), true);
            match first.and_then(|(b, l, k)| arrow(b, l, k, Upto::Through(x.base))) {
                Some((p, n)) => (Some(p), Some(n), refs),
                None => (None, Some([0.0, 0.0, 1.0]), refs),
            }
        }
        Feature::RepairSurface(x) => {
            let (refs, first) = placed_elements(d, id, &x.edges, Upto::Through(x.base), true);
            match first.and_then(|(b, l, k)| arrow(b, l, k, Upto::Through(x.base))) {
                Some((p, n)) => (Some(p), Some(n), refs),
                None => (None, Some([0.0, 0.0, 1.0]), refs),
            }
        }
        Feature::SplitSurface(x) => {
            let (refs, first) = placed_elements(d, id, &x.faces, Upto::Through(x.base), false);
            match first.and_then(|(b, l, k)| arrow(b, l, k, Upto::Through(x.base))) {
                Some((p, n)) => (Some(p), Some(n), refs),
                None => (None, Some([0.0, 0.0, 1.0]), refs),
            }
        }
        Feature::ExtendSurface(x) => {
            let (refs, first) = placed_elements(d, id, &x.edges, Upto::Through(x.base), false);
            // its first open edge: an edge picked, or a face's first open one
            let at = first.and_then(|(b, l, k)| match k {
                Kind::Edge => arrow(b, l, k, Upto::Through(x.base)),
                _ => {
                    let bodies = d.bodies(Upto::Through(x.base));
                    let body = bodies.get(b)?;
                    let open = cad_occt::surfaces::open_edges(&body.shape.shape).ok()?;
                    body.shape
                        .topology
                        .edges_of_face(l)
                        .iter()
                        .find(|e| open.contains(e))
                        .and_then(|e| cad_features::edge_handle(&body.shape, *e))
                }
            });
            match at {
                Some((p, n)) => (Some(p), Some(n), refs),
                None => (None, Some([0.0, 0.0, 1.0]), refs),
            }
        }
        _ => (None, None, vec![]),
    }
}

/// What a result of this module says beside the shared fields: a Cut's
/// pieces, a Thicken's operation.
pub(crate) fn result_extra(d: &Doc, id: ObjectId, f: &Feature, out: &mut pf::FeatureResult) {
    match f {
        Feature::Cut(_) => {
            let (_, pieces) = cut_told(d, id);
            out.pieces = pieces;
            // the kernel's Cut gives no handle with its build
            out.anchor = None;
            out.axis = None;
        }
        Feature::Thicken(t) => out.operation = thicken_did(d, id, t),
        _ => {}
    }
}

/// A feature of this module as its call (`feature.get`), its references
/// named as the part before it has them.
pub(crate) fn call_from(
    d: &Doc,
    id: ObjectId,
    f: &Feature,
    refs: &[pf::PlacedRef],
) -> Option<pf::ToolCall> {
    let base = f.base();
    let picked = || refs.iter().map(|r| PickRef::from(&r.element));
    let body = |b: &ObjectId| PickRef::whole(crate::part::body_id_name(&d.model.doc, *b));
    Some(match f {
        Feature::Cut(c) => {
            let (told, _) = cut_told(d, id);
            let bodies: Vec<PickRef> = if told.is_empty() {
                c.bodies.iter().map(body).collect()
            } else {
                told.iter()
                    .map(|r| PickRef::whole(r.element.object.clone()))
                    .collect()
            };
            let call = ToolCall::of(&cad_tools::CUT)
                .with_picks("bodies", bodies)
                .with_picks(
                    "pieces",
                    c.delete.iter().map(|p| PickRef {
                        at: Some(*p),
                        ..PickRef::of(ObjectName(String::new()), "Piece")
                    }),
                );
            let mut call = match c.mode {
                CutMode::Standard => call.with_choice("mode", "standard").with_picks(
                    "tool",
                    c.tool
                        .iter()
                        .map(|t| PickRef::from(&ref_of(d, id, base, t))),
                ),
                CutMode::Mutual => call.with_choice("mode", "mutual"),
            };
            // the way a curve was swept, kept as the edit opens
            call.view = c.along;
            call
        }
        Feature::Thicken(t) => ToolCall::of(&cad_tools::THICKEN)
            .with_picks("bodies", t.bodies.iter().map(body))
            .with_param("thickness", t.thickness)
            .with_choice(
                "side",
                match t.side {
                    ThickenSide::Side1 => "side1",
                    ThickenSide::Side2 => "side2",
                    ThickenSide::Both => "both",
                },
            )
            .with_choice(
                "thicken_op",
                if t.result == ThickenResult::Cut {
                    "cut"
                } else {
                    "add"
                },
            )
            .with_switch("thicken_merge", t.result == ThickenResult::Add),
        Feature::OffsetSurface(o) => ToolCall::of(&cad_tools::OFFSET_SURFACE)
            .with_picks("faces", picked())
            .with_param("distance", o.distance),
        Feature::DeleteFace(x) => ToolCall::of(&cad_tools::DELETE_FACE)
            .with_picks("faces", picked())
            .with_choice(
                "delete_option",
                match x.option {
                    DeleteFaceOption::Delete => "delete",
                    DeleteFaceOption::Patch => "patch",
                    DeleteFaceOption::Fill => "fill",
                },
            )
            .with_switch("tangent", x.tangent),
        Feature::ExtendSurface(x) => ToolCall::of(&cad_tools::EXTEND_SURFACE)
            .with_picks("edges", picked())
            .with_param("distance", x.distance)
            .with_choice(
                "extension",
                match x.extension {
                    SurfaceExtension::SameSurface => "same_surface",
                    SurfaceExtension::Linear => "linear",
                },
            ),
        Feature::RepairSurface(_) => {
            ToolCall::of(&cad_tools::REPAIR_SURFACE).with_picks("edges", picked())
        }
        Feature::SplitSurface(x) => ToolCall::of(&cad_tools::SPLIT_SURFACE)
            .with_picks("sketch", [PickRef::whole(d.name_of(x.sketch))])
            .with_picks("faces", picked())
            .with_switch("extend", x.extend),
        _ => return None,
    })
}

/// A Cut's pieces for `feature.get` (`GetResult::pieces`).
pub(crate) fn pieces_of(d: &Doc, id: ObjectId) -> Vec<pf::CutPiece> {
    match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Cut(_)) => cut_told(d, id).1,
        _ => vec![],
    }
}

/// What a Cut takes away for its preview (`shape.tessellate`'s
/// `removed`): its deleted pieces, each named as the app is told it
/// (`CutPiece::object`), as its last good build made them.
pub(crate) fn deleted_pieces(
    d: &Doc,
    id: ObjectId,
) -> Option<Vec<(ObjectName, ObjectId, &cad_topo::NamedShape)>> {
    match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Cut(_)) => {}
        _ => return None,
    }
    let p = d.results.ok(id).and_then(|b| b.pieces())?;
    Some(
        p.list
            .iter()
            .filter(|x| x.body.is_none())
            .map(|x| {
                (
                    crate::part::body_id_name(&d.model.doc, x.id),
                    x.id,
                    &x.shape,
                )
            })
            .collect(),
    )
}

/// What a feature of this module reads besides the bodies at its place,
/// as rows of the tree (`part::uses`): a Cut's sketch or reference plane,
/// and the rows that made what it was given.
pub(crate) fn uses(f: &Feature, row: &dyn Fn(ObjectId) -> ObjectId) -> Vec<ObjectId> {
    let mut out = vec![];
    match f {
        Feature::Cut(c) => {
            match &c.tool {
                Some(Pick::Body { body }) => out.push(row(*body)),
                Some(Pick::Element { target }) => out.push(row(target.body)),
                Some(p) => {
                    if let Some(s) = p.links() {
                        out.push(row(s));
                    }
                }
                None => {}
            }
            out.extend(c.bodies.iter().map(|b| row(*b)));
        }
        Feature::Thicken(t) => out.extend(t.bodies.iter().map(|b| row(*b))),
        Feature::OffsetSurface(o) => out.extend(o.faces.iter().map(|t| row(t.body))),
        Feature::DeleteFace(x) => out.extend(x.faces.first().map(|t| row(t.body))),
        // each surface its edges are on
        Feature::ExtendSurface(x) => {
            for r in x.edges.iter().map(|t| row(t.body)) {
                if !out.contains(&r) {
                    out.push(r);
                }
            }
        }
        // each surface its edges are on
        Feature::RepairSurface(x) => {
            for r in x.edges.iter().map(|t| row(t.body)) {
                if !out.contains(&r) {
                    out.push(r);
                }
            }
        }
        Feature::SplitSurface(x) => {
            out.push(row(x.sketch));
            out.extend(x.faces.first().map(|t| row(t.body)));
        }
        _ => {}
    }
    out
}

/// The sketch a Cut absorbs in the tree (its tool), or a Split Surface (its
/// curves), as a feature absorbs its profile (the kernel's `_sketches_of`:
/// a sketch it links).
pub(crate) fn absorbs(f: &Feature) -> Option<ObjectId> {
    match f {
        Feature::Cut(Cut {
            tool: Some(Pick::Sketch { sketch }),
            ..
        }) => Some(*sketch),
        Feature::SplitSurface(x) => Some(x.sketch),
        _ => None,
    }
}

/// Sets a join's bases or a dress-up's base (`part::rechain`).
pub(crate) fn set_bases(f: &mut Feature, bases: &[ObjectId]) -> bool {
    match f {
        Feature::Cut(x) => x.bases = bases.to_vec(),
        Feature::Thicken(x) => x.bases = bases.to_vec(),
        Feature::OffsetSurface(x) => x.bases = bases.to_vec(),
        // a join of several surfaces' cuts
        Feature::RepairSurface(x) if !x.bases.is_empty() => {
            if let Some(&last) = bases.last() {
                x.bases = bases.to_vec();
                x.base = last;
            }
        }
        // a join of several surfaces' edges
        Feature::ExtendSurface(x) if !x.bases.is_empty() => {
            if let Some(&last) = bases.last() {
                x.bases = bases.to_vec();
                x.base = last;
            }
        }
        Feature::DeleteFace(_)
        | Feature::ExtendSurface(_)
        | Feature::RepairSurface(_)
        | Feature::SplitSurface(_) => {
            if let Some(b) = bases.first() {
                f.set_base(*b);
            }
        }
        _ => return false,
    }
    true
}

/// The names of the bodies and features a build's message names (`{body:N}`,
/// `{feature:N}`): each body as the part before feature `id` shows it (its
/// label), a feature by its own.
pub(crate) fn said(d: &Doc, id: ObjectId, text: &str) -> String {
    if !text.contains("{body:") && !text.contains("{feature:") {
        return text.to_owned();
    }
    let before = d.bodies(Upto::Before(id));
    let body = |b: ObjectId| match before.get(b) {
        Some(body) => crate::bodies::label(d, body),
        None => crate::bodies::label_of(d, b),
    };
    let feature = |f: ObjectId| {
        d.model.doc.get(f).map_or_else(
            || words::A_FEATURE.english().to_owned(),
            |o| o.label.clone(),
        )
    };
    // a name's place in a sentence the engine words: the name, or (gone) a
    // word for it in English, as the names round it are
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let mark = tail.split_once('}').and_then(|(m, after)| {
            let (kind, n) = m.split_once(':')?;
            let id = n.parse::<u64>().ok().map(ObjectId);
            let name = match kind {
                "body" => id.map_or_else(|| words::A_BODY.english().to_owned(), body),
                "feature" => id.map_or_else(|| words::A_FEATURE.english().to_owned(), feature),
                _ => return None,
            };
            Some((name, after))
        });
        match mark {
            Some((name, after)) => {
                out.push_str(&name);
                rest = after;
            }
            None => {
                out.push('{');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Whether `id` is a body made by a feature of this module beside its own
/// (a Cut's piece, a thickened solid, an offset's second sheet).
#[allow(dead_code)]
pub(crate) fn made_here(d: &Doc, body: ObjectId) -> bool {
    matches!(
        d.model.doc.get(maker_of(body)).map(|o| &o.data),
        Some(Feature::Cut(_) | Feature::Thicken(_) | Feature::OffsetSurface(_))
    )
}
