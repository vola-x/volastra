//! A Hole's points clicked on a face, kept in a sketch of its own: they are kept in a sketch `Positions` attached to the face (FlatFace) and absorbed under the hole (`holes.py`), so
//! the user can open it and dimension them. The engine does the same: a hole made or edited with
//! places on a face gets its own sketch on that face (the attacher's FlatFace, followed as the face
//! moves), its points the clicks; an edit keeps the points still wanted (and what holds them) and
//! takes the rest away, as the kernel's `_sync_points`; places changed to a sketch of the user's
//! take the hole's own away. The hole builds from its sketch's points; `feature.get` gives them
//! back as clicks on the face, where the sketch has them now.

use crate::doc::Doc;
use crate::part::Upto;
use crate::refuse;
use cad_features::placed::OnFace;
use cad_features::{Feature, Hole, HoleAt, Plane, Sketch, Target};
use cad_model::{Model, ObjectId};
use cad_protocol::RpcError;
use cad_protocol::sketch::{GeoId, Geometry, SketchOp};
use cad_words::engine::hole_positions as words;

/// What a hole with places on a face needs of its own sketch, worked out
/// before its step: the face (as the hole keeps it), the body's state it
/// reads it on, the face's frame (the sketch's plane), the support as the
/// protocol names it, and the points in that frame.
pub(crate) struct Plan {
    face: Target,
    base: ObjectId,
    plane: Plane,
    support: serde_json::Value,
    points: Vec<[f64; 2]>,
}

/// The plan for a hole `f` would be (none unless it has places on a
/// face), on the part at `upto`.
pub(crate) fn plan(
    d: &Doc,
    f: &Feature,
    upto: Upto,
    face_named: Option<&cad_protocol::methods::feature::ElementRef>,
) -> Result<Option<Plan>, RpcError> {
    let Feature::Hole(Hole {
        at: HoleAt::Face { face, points },
        ..
    }) = f
    else {
        return Ok(None);
    };
    let bodies = d.bodies(upto);
    let body = bodies
        .get(face.body)
        .ok_or_else(|| refuse(words::THE_FACE_THE_HOLES_GO_ON))?;
    let i = cad_topo::resolve(&face.reference, &body.shape)
        .one()
        .ok_or_else(|| refuse(words::THE_FACE_THE_HOLES_GO_ON))?;
    let info = body.shape.topology.faces[i as usize - 1];
    let world = cad_features::flat_face_frame(info.location, info.direction)
        .ok_or_else(|| refuse(words::HOLES_GO_ON_A_FLAT_FACE))?;
    // the kernel's sketch is placed by FlatFace on the body's own placement
    // (a moved body's: `datum::body_placement`); the places, kept in the
    // world's frame of the face, are put in its
    let plane = cad_features::placed::face_frame(&body.shape, i).map_err(refuse)?;
    let points = points
        .iter()
        .map(|p| in_plane(&plane, cad_features::on_frame(&world, *p)))
        .collect();
    let support = match face_named {
        Some(r) => serde_json::json!({"on": "face", "object": r.object, "element": r.element}),
        None => serde_json::Value::Null,
    };
    Ok(Some(Plan {
        face: face.clone(),
        base: body.changed_by,
        plane,
        support,
        points,
    }))
}

/// A point of the model in a sketch plane's coordinates (on the plane).
fn in_plane(plane: &Plane, p: [f64; 3]) -> [f64; 2] {
    let d = [
        p[0] - plane.origin[0],
        p[1] - plane.origin[1],
        p[2] - plane.origin[2],
    ];
    let dot = |a: [f64; 3]| d[0] * a[0] + d[1] * a[1] + d[2] * a[2];
    [dot(plane.x_axis), dot(plane.y_axis)]
}

/// A point's ops: added where it was clicked.
fn add_point(p: [f64; 2]) -> SketchOp {
    SketchOp::AddGeometry {
        geometry: Geometry::Point { at: p },
        construction: false,
    }
}

/// The places of a positions sketch: its points not for construction, in
/// its order.
fn points_of(s: &Sketch) -> Vec<(usize, [f64; 2])> {
    s.state
        .geometry
        .iter()
        .enumerate()
        .filter(|(_, g)| !g.construction)
        .filter_map(|(i, g)| match g.geometry {
            Geometry::Point { at } => Some((i, at)),
            _ => None,
        })
        .collect()
}

/// `s` made to hold `points`: the ones still wanted stay where they are
/// (and the relations on them), the rest go, new ones come (the kernel's
/// `_sync_points`, 1e-6 mm apart the same point).
fn sync(s: &mut Sketch, points: &[[f64; 2]], vars: &cad_model::Variables) -> Result<(), RpcError> {
    let have = points_of(s);
    let mut kept: Vec<usize> = vec![];
    let mut new: Vec<[f64; 2]> = vec![];
    for p in points {
        let near = |q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-6;
        match have.iter().find(|(i, q)| !kept.contains(i) && near(*q)) {
            Some((i, _)) => kept.push(*i),
            None => new.push(*p),
        }
    }
    let mut ops: Vec<SketchOp> = have
        .iter()
        .rev()
        .filter(|(i, _)| !kept.contains(i))
        .map(|(i, _)| SketchOp::DeleteGeometry {
            geo: GeoId(*i as i32),
        })
        .collect();
    ops.extend(new.into_iter().map(add_point));
    if ops.is_empty() {
        return Ok(());
    }
    crate::sketches::apply_ops(
        s,
        ops,
        cad_sketch::ops::Refusal::Invalid(words::A_HOLES_PLACES_ARE_POINTS.into()),
        vars,
    )?;
    let tags = s.tags.clone();
    cad_gcs::solve_with(&mut cad_gcs::Solver::new(), &mut s.state, Some(&tags));
    Ok(())
}

/// A new sketch of the hole's places, on its face.
fn made(plan: &Plan, vars: &cad_model::Variables) -> Result<Sketch, RpcError> {
    let mut s = Sketch {
        on: Some(OnFace {
            face: plan.face.clone(),
            base: Some(plan.base),
        }),
        ..Sketch::new(plan.plane, plan.support.clone())
    };
    sync(&mut s, &plan.points, vars)?;
    Ok(s)
}

/// In the step that makes hole `feature` at timeline position `at`: its own
/// sketch made just before it when its places are on a face, the hole then
/// built from it. How many objects went in before it.
pub(crate) fn make(
    m: &mut Model<Feature>,
    plan: Option<Plan>,
    feature: &mut Feature,
    at: usize,
) -> Result<usize, RpcError> {
    let (Some(plan), Feature::Hole(h)) = (plan, feature) else {
        return Ok(0);
    };
    let vars = m.doc.variables().clone();
    let s = made(&plan, &vars)?;
    let name = crate::base::free_name(&m.doc, "Positions");
    let sketch = m.add(&name, "Positions", Feature::Sketch(s), Some(at));
    // used up, as the kernel hides it
    m.set(sketch, |o| o.visible = false)
        .map_err(|e| refuse(e.text()))?;
    h.at = HoleAt::Positions { sketch };
    Ok(1)
}

/// In the step that edits hole `id` into `feature`: places on a face kept
/// in its own sketch (made now if it had none, brought to the new face and
/// points if it had one); places in a sketch of the user's take its own
/// away.
pub(crate) fn keep(
    m: &mut Model<Feature>,
    id: ObjectId,
    plan: Option<Plan>,
    feature: &mut Feature,
) -> Result<(), RpcError> {
    let own = match m.doc.get(id).map(|o| &o.data) {
        Some(Feature::Hole(Hole {
            at: HoleAt::Positions { sketch },
            ..
        })) => Some(*sketch),
        _ => None,
    };
    let Feature::Hole(h) = feature else {
        return Ok(());
    };
    match (plan, own) {
        (Some(plan), Some(sketch)) => {
            let vars = m.doc.variables().clone();
            let mut s = match m.doc.get(sketch).map(|o| &o.data) {
                Some(Feature::Sketch(s)) => s.clone(),
                _ => made(&plan, &vars)?,
            };
            s.on = Some(OnFace {
                face: plan.face.clone(),
                base: Some(plan.base),
            });
            s.plane = plan.plane;
            if !plan.support.is_null() {
                s.support = plan.support.clone();
            }
            sync(&mut s, &plan.points, &vars)?;
            m.set(sketch, |o| o.data = Feature::Sketch(s))
                .map_err(|e| refuse(e.text()))?;
            h.at = HoleAt::Positions { sketch };
        }
        (Some(plan), None) => {
            let at = m
                .doc
                .order()
                .iter()
                .position(|o| *o == id)
                .unwrap_or(m.doc.order().len());
            make(m, Some(plan), feature, at)?;
        }
        (None, Some(sketch)) => {
            // its places now in another sketch: its own goes with them
            if h.at.sketch() != Some(sketch) {
                m.delete(sketch).map_err(|e| refuse(e.text()))?;
            }
        }
        (None, None) => {}
    }
    Ok(())
}

/// The sketches the holes among `ids` keep their places in: what goes
/// with them when they are deleted (the kernel's objects of a hole).
pub(crate) fn own_sketches(m: &Model<Feature>, ids: &[ObjectId]) -> Vec<ObjectId> {
    ids.iter()
        .filter_map(|id| match m.doc.get(*id).map(|o| &o.data) {
            Some(Feature::Hole(Hole {
                at: HoleAt::Positions { sketch },
                ..
            })) => Some(*sketch),
            _ => None,
        })
        .filter(|s| !ids.contains(s))
        .collect()
}

/// A hole's own sketch's points where they are now, as clicks on its face
/// (`feature.get`), and the face it is on.
pub(crate) fn clicks(d: &Doc, sketch: ObjectId) -> Option<(Target, Vec<[f64; 3]>)> {
    let s = crate::sketch_model::current(d, sketch)?;
    let face = s.on.as_ref()?.face.clone();
    let points = cad_features::hole_places(&s)
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    Some((face, points))
}
