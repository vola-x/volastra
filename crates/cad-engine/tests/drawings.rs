//! Drawings on the app's engine: views projected with exact hidden lines,
//! sections and references from a drawing to model elements, on generated
//! parts, through the protocol as the app asks. FreeCAD's answers to the
//! same requests are held against the engine's by cad-kernel's
//! `tests/drawing_engines.rs`; these hold the engine to what a drawing is:
//! every curve lies where the element it names projects, outlines name the
//! curved face they outline, vertices are where they project, and
//! references find their elements through edits, splits, deletes, undo and
//! a save.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::methods::drawing::{
    self as pd, Curve2, EdgeClass, ElementGeometry, ProjectResult, RefState, ViewFrame,
};
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::TAU;

const S3: f64 = 0.577_350_269_189_625_8;

fn frame(t: [f64; 3], r: [f64; 3]) -> ViewFrame {
    ViewFrame {
        toward_viewer: t,
        right: r,
    }
}

fn front() -> ViewFrame {
    frame([0.0, -1.0, 0.0], [1.0, 0.0, 0.0])
}

fn top() -> ViewFrame {
    frame([0.0, 0.0, 1.0], [1.0, 0.0, 0.0])
}

/// The six standard views and the eight isometric corners.
fn frames() -> Vec<ViewFrame> {
    let mut out = vec![
        front(),
        frame([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
        top(),
        frame([0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
        frame([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        frame([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
    ];
    for sx in [1.0, -1.0] {
        for sy in [1.0, -1.0] {
            for sz in [1.0, -1.0] {
                let t = [sx * S3, sy * S3, sz * S3];
                let n = (t[0] * t[0] + t[1] * t[1]).sqrt();
                out.push(frame(t, [-t[1] / n, t[0] / n, 0.0]));
            }
        }
    }
    out
}

fn project_with(e: &mut Engine, doc: DocId, f: ViewFrame, more: Value) -> ProjectResult {
    let mut p = json!({"doc": doc, "object": "Part", "frame": f});
    if let (Some(p), Some(more)) = (p.as_object_mut(), more.as_object()) {
        for (k, v) in more {
            p.insert(k.clone(), v.clone());
        }
    }
    serde_json::from_value(call(e, "drawing.project", p)).unwrap()
}

fn project(e: &mut Engine, doc: DocId, f: ViewFrame) -> ProjectResult {
    project_with(e, doc, f, json!({}))
}

fn circle(x: f64, y: f64, r: f64) -> Geometry {
    Geometry::Circle {
        center: [x, y],
        radius: r,
    }
}

fn cut_through(e: &mut Engine, doc: DocId, plane: &str, geometry: Vec<Geometry>) -> String {
    let s = sketch_of(e, doc, plane, geometry);
    create(
        e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 10.0}, "options": {"end": "through_all", "operation": "cut"}}),
    )
}

/// A block 40 x 30 x 20 with a hole of radius 5 through it at (20, 15).
fn holed_block(e: &mut Engine) -> DocId {
    let doc = part(e, "Holed block");
    boss(e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    cut_through(e, doc, "XY", vec![circle(20.0, 15.0, 5.0)]);
    doc
}

/// The holed block with a corner rounded (smooth edges) and a round post
/// of its own beside it (outlines from the side, a seam): two bodies.
fn drawn_block(e: &mut Engine) -> DocId {
    let doc = holed_block(e);
    fillet(e, doc, 40.0, 30.0, 4.0);
    let s = sketch_of(e, doc, "XY", vec![circle(60.0, 15.0, 6.0)]);
    create(
        e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 25.0}, "options": {"end": "blind", "operation": "add", "merge": false}}),
    );
    doc
}

/// Each element's geometry as references give it.
fn geometry_of(e: &mut Engine, doc: DocId, names: &[String]) -> Vec<Option<ElementGeometry>> {
    let added = call(
        e,
        "drawing.reference.add",
        json!({"doc": doc, "object": "Part", "holder": "test", "elements": names}),
    );
    let refs = added["refs"].clone();
    let r: pd::ResolveResult = serde_json::from_value(call(
        e,
        "drawing.reference.resolve",
        json!({"doc": doc, "refs": refs}),
    ))
    .unwrap();
    r.results.into_iter().map(|x| x.geometry).collect()
}

fn samples(c: &Curve2) -> Vec<[f64; 2]> {
    let arc = |c: [f64; 2], a: f64, b: f64, t0: f64, t1: f64, rot: f64| -> Vec<[f64; 2]> {
        (0..=64)
            .map(|i| {
                let t = t0 + (t1 - t0) * i as f64 / 64.0;
                let (x, y) = (a * t.cos(), b * t.sin());
                let (s, k) = rot.sin_cos();
                [c[0] + x * k - y * s, c[1] + x * s + y * k]
            })
            .collect()
    };
    match c {
        Curve2::Line { start, end } => (0..=8)
            .map(|i| {
                let t = i as f64 / 8.0;
                [
                    start[0] + (end[0] - start[0]) * t,
                    start[1] + (end[1] - start[1]) * t,
                ]
            })
            .collect(),
        Curve2::Circle { center, radius } => arc(*center, *radius, *radius, 0.0, TAU, 0.0),
        Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => arc(*center, *radius, *radius, *start, *end, 0.0),
        Curve2::Ellipse {
            center,
            major,
            minor,
            rotation,
        } => arc(*center, *major, *minor, 0.0, TAU, *rotation),
        Curve2::EllipticArc {
            center,
            major,
            minor,
            rotation,
            start,
            end,
        } => arc(*center, *major, *minor, *start, *end, *rotation),
        Curve2::Polyline { points } => points.clone(),
    }
}

fn to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx * dx + dy * dy;
    let t = if l < 1e-24 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l).clamp(0.0, 1.0)
    };
    ((p[0] - a[0] - t * dx).powi(2) + (p[1] - a[1] - t * dy).powi(2)).sqrt()
}

fn to_polyline(p: [f64; 2], q: &[[f64; 2]]) -> f64 {
    if q.len() == 1 {
        return ((p[0] - q[0][0]).powi(2) + (p[1] - q[0][1]).powi(2)).sqrt();
    }
    q.windows(2)
        .map(|w| to_segment(p, w[0], w[1]))
        .fold(f64::INFINITY, f64::min)
}

/// A model element's points as the view shows them: dense enough to hold
/// a projected curve to a ten-thousandth.
fn projected(g: &ElementGeometry, f: &ViewFrame) -> Option<Vec<[f64; 2]>> {
    Some(match g {
        ElementGeometry::Point { at } => vec![f.map(*at)],
        ElementGeometry::Line { start, end } => vec![f.map(*start), f.map(*end)],
        ElementGeometry::Circle {
            center,
            axis,
            radius,
            ..
        } => {
            // the whole circle: an arc's projection lies on it
            let a = *axis;
            let any = if a[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let cross = |u: [f64; 3], v: [f64; 3]| {
                [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ]
            };
            let unit = |v: [f64; 3]| {
                let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                [v[0] / n, v[1] / n, v[2] / n]
            };
            let u = unit(cross(a, any));
            let w = cross(a, u);
            (0..=2048)
                .map(|i| {
                    let t = TAU * i as f64 / 2048.0;
                    let (s, c) = t.sin_cos();
                    f.map([
                        center[0] + radius * (c * u[0] + s * w[0]),
                        center[1] + radius * (c * u[1] + s * w[1]),
                        center[2] + radius * (c * u[2] + s * w[2]),
                    ])
                })
                .collect()
        }
        ElementGeometry::Curve { points } => points.iter().map(|p| f.map(*p)).collect(),
        _ => return None,
    })
}

/// What every projection must be: each sharp or smooth curve lies on the
/// projection of the edge it names; each outline names a curved face (a
/// cylinder's lies at its radius from its axis as the view shows it);
/// each vertex is where its vertex projects, and one that shows ends a
/// visible curve; the bounds hold everything sent.
fn holds(e: &mut Engine, doc: DocId, f: &ViewFrame, r: &ProjectResult, what: &str) {
    let mut names: Vec<String> = r
        .curves
        .iter()
        .filter_map(|c| c.source.as_ref().map(|s| s.as_str().to_owned()))
        .chain(r.points.iter().map(|p| p.source.as_str().to_owned()))
        .collect();
    names.sort();
    names.dedup();
    let geometries: std::collections::HashMap<String, Option<ElementGeometry>> = names
        .iter()
        .cloned()
        .zip(geometry_of(e, doc, &names))
        .collect();
    for c in &r.curves {
        let Some(source) = &c.source else {
            panic!("{what}: a curve of the model names nothing: {c:?}");
        };
        let g = geometries[source.as_str()]
            .clone()
            .unwrap_or_else(|| panic!("{what}: {} has no geometry", source.as_str()));
        let s = samples(&c.curve);
        match c.class {
            EdgeClass::Trail => panic!("{what}: no exploded view: {c:?}"),
            EdgeClass::Sharp | EdgeClass::Tangent => {
                assert!(source.as_str().starts_with("Edge"), "{what}: {c:?}");
                let on = projected(&g, f).unwrap_or_else(|| panic!("{what}: {g:?}"));
                let tol = if matches!(g, ElementGeometry::Curve { .. }) {
                    0.02
                } else {
                    1e-4
                };
                for p in &s {
                    let d = to_polyline(*p, &on);
                    assert!(
                        d < tol,
                        "{what}: {c:?} is {d} off {} ({g:?})",
                        source.as_str()
                    );
                }
            }
            EdgeClass::Silhouette => {
                assert!(source.as_str().starts_with("Face"), "{what}: {c:?}");
                assert!(
                    !matches!(g, ElementGeometry::Plane { .. }),
                    "{what}: a plane has no outline: {c:?}"
                );
                if let ElementGeometry::Cylinder {
                    origin,
                    axis,
                    radius,
                } = g
                {
                    let t = f.toward_viewer;
                    let along = axis[0] * t[0] + axis[1] * t[1] + axis[2] * t[2];
                    if along.abs() < 1e-9 {
                        let o = f.map(origin);
                        let a = f.map_dir(axis);
                        let n = (a[0] * a[0] + a[1] * a[1]).sqrt();
                        for p in &s {
                            let d = ((p[0] - o[0]) * a[1] - (p[1] - o[1]) * a[0]).abs() / n;
                            assert!(
                                (d - radius).abs() < 1e-5,
                                "{what}: {c:?} is {d} from its cylinder's axis, radius {radius}"
                            );
                        }
                    }
                }
            }
        }
    }
    let visible: Vec<Vec<[f64; 2]>> = r
        .curves
        .iter()
        .filter(|c| c.visible)
        .map(|c| samples(&c.curve))
        .collect();
    for p in &r.points {
        let Some(ElementGeometry::Point { at }) = geometries[p.source.as_str()].clone() else {
            panic!("{what}: {} is no vertex", p.source.as_str());
        };
        let q = f.map(at);
        assert!(
            (q[0] - p.at[0]).abs() < 1e-6 && (q[1] - p.at[1]).abs() < 1e-6,
            "{what}: {} drawn at {:?}, it projects to {q:?}",
            p.source.as_str(),
            p.at
        );
        if p.visible {
            // on a visible curve: at its end, or a circle's seam
            assert!(
                visible.iter().any(|v| to_polyline(p.at, v) < 1e-3),
                "{what}: {} shows, but no visible curve passes it",
                p.source.as_str()
            );
        }
    }
    let [lo, hi] = r.bounds;
    for c in &r.curves {
        for p in samples(&c.curve) {
            assert!(
                p[0] >= lo[0] - 1e-6
                    && p[0] <= hi[0] + 1e-6
                    && p[1] >= lo[1] - 1e-6
                    && p[1] <= hi[1] + 1e-6,
                "{what}: {p:?} outside the bounds {:?}",
                r.bounds
            );
        }
    }
}

// -- what a view draws -------------------------------------------------------------

/// The holed block from the front: its outline visible, its back edges
/// and the hole hidden, the hole's walls drawn as its cylinder's outline.
#[test]
fn a_block_from_the_front_shows_its_outline_and_hides_what_is_behind() {
    let mut e = Engine::new(0);
    let doc = holed_block(&mut e);
    let r = project(&mut e, doc, front());
    assert_eq!(r.bounds, [[0.0, 0.0], [40.0, 20.0]]);
    let visible: Vec<&pd::ProjectedCurve> = r.curves.iter().filter(|c| c.visible).collect();
    assert_eq!(visible.len(), 4, "the outline: {visible:?}");
    assert!(
        visible
            .iter()
            .all(|c| c.class == EdgeClass::Sharp && matches!(c.curve, Curve2::Line { .. }))
    );
    // the hole's walls, behind the front face: hidden outlines of one face
    let walls: Vec<&pd::ProjectedCurve> = r
        .curves
        .iter()
        .filter(|c| c.class == EdgeClass::Silhouette)
        .collect();
    assert_eq!(walls.len(), 2, "{walls:?}");
    assert!(walls.iter().all(|c| !c.visible));
    assert_eq!(walls[0].source, walls[1].source, "one cylinder");
    let xs: Vec<f64> = walls
        .iter()
        .map(|c| match &c.curve {
            Curve2::Line { start, .. } => start[0],
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(xs.contains(&15.0) && xs.contains(&25.0), "{xs:?}");
    // the eight corners, the four in front showing
    let corners = r.points.iter().filter(|p| p.visible).count();
    assert_eq!(corners, 4, "{:?}", r.points);
    holds(&mut e, doc, &front(), &r, "front");
    // from the top the hole is a circle, the edge it is
    let r = project(&mut e, doc, top());
    assert!(
        r.curves.iter().any(|c| c.visible
            && c.class == EdgeClass::Sharp
            && matches!(c.curve, Curve2::Circle { center, radius } if center == [20.0, 15.0] && radius == 5.0)),
        "{:?}",
        r.curves
    );
    holds(&mut e, doc, &top(), &r, "top");
}

/// Every standard and isometric view of a part with smooth edges, holes,
/// a round post and two bodies holds to what a drawing is.
#[test]
fn every_view_draws_what_it_names() {
    let mut e = Engine::new(0);
    let doc = drawn_block(&mut e);
    for (i, f) in frames().into_iter().enumerate() {
        let r = project(&mut e, doc, f);
        assert!(!r.curves.is_empty(), "view {i}");
        holds(&mut e, doc, &f, &r, &format!("view {i}"));
        // the rounded corner's edges are smooth, drawn wherever they are
        // not seen end-on (they stand upright: from above they are points)
        assert_eq!(
            r.curves.iter().any(|c| c.class == EdgeClass::Tangent),
            f.toward_viewer[2].abs() < 1.0,
            "view {i}: the fillet's edges"
        );
    }
}

/// The post from the side: two outlines of its cylinder, its radius from
/// its axis; and from above, a circle and no outline.
#[test]
fn a_round_post_from_the_side_is_its_outline() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Post");
    let s = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 6.0)]);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 25.0}, "options": {"end": "blind", "operation": "add"}}),
    );
    for f in [front(), frames()[4], frames()[6]] {
        let r = project(&mut e, doc, f);
        let outline: Vec<&pd::ProjectedCurve> = r
            .curves
            .iter()
            .filter(|c| c.visible && c.class == EdgeClass::Silhouette)
            .collect();
        assert!(!outline.is_empty(), "{:?}", r.curves);
        // the seam is never sent but where it is the outline
        holds(&mut e, doc, &f, &r, "post");
    }
    let r = project(&mut e, doc, top());
    assert!(
        r.curves.iter().all(|c| c.class != EdgeClass::Silhouette),
        "{:?}",
        r.curves
    );
    assert!(
        r.curves
            .iter()
            .any(|c| matches!(c.curve, Curve2::Circle { radius, .. } if radius == 6.0))
    );
}

/// `hidden: false` leaves out what is hidden, curves and vertices;
/// `tangent: false` the smooth edges; the bounds are of what is sent.
#[test]
fn hidden_and_tangent_leave_out_what_they_say() {
    let mut e = Engine::new(0);
    let doc = drawn_block(&mut e);
    let iso = frames()[6];
    let all = project(&mut e, doc, iso);
    assert!(all.curves.iter().any(|c| !c.visible));
    assert!(all.points.iter().any(|p| !p.visible));
    let shown = project_with(&mut e, doc, iso, json!({"hidden": false}));
    assert!(shown.curves.iter().all(|c| c.visible));
    assert!(shown.points.iter().all(|p| p.visible));
    assert_eq!(
        shown.curves.len(),
        all.curves.iter().filter(|c| c.visible).count()
    );
    let sharp = project_with(&mut e, doc, iso, json!({"tangent": false}));
    assert!(sharp.curves.iter().all(|c| c.class != EdgeClass::Tangent));
    assert!(sharp.curves.len() < all.curves.len());
    assert_eq!(shown.revision, all.revision, "one shape");
    holds(&mut e, doc, &iso, &shown, "visible only");
}

/// The revision is the shape's: a Rebuild that makes the same shape keeps
/// it, a change changes it, an undo brings it back; a view asked again is
/// the same view.
#[test]
fn the_revision_follows_the_shape_not_the_rebuild() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Resized");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 40.0, 30.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 20.0}, "options": {"end": "blind", "operation": "add"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true);
    let first = project(&mut e, doc, front());
    let again = project(&mut e, doc, front());
    assert_eq!(first, again, "asked again");
    call(&mut e, "doc.recompute", json!({"doc": doc}));
    assert_eq!(
        project(&mut e, doc, front()).revision,
        first.revision,
        "rebuilt the same"
    );
    resize(&mut e, doc, &sketch, 0.0, 0.0, 50.0, 30.0);
    let wider = project(&mut e, doc, front());
    assert_ne!(wider.revision, first.revision);
    assert_eq!(wider.bounds, [[0.0, 0.0], [50.0, 20.0]]);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let back = project(&mut e, doc, front());
    assert_eq!(back.revision, first.revision, "undone");
    assert_eq!(back.curves, first.curves);
}

/// A check (a drawing's views saved in its file) projects
/// nothing and answers with the revision the shape has now, whatever
/// revision it was asked about: the same while the shape is, another once
/// it changed.
#[test]
fn a_check_answers_with_the_revision_alone() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Checked");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 40.0, 30.0);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1,
               "inputs": {"profile": [{"object": sketch}]},
               "params": {"distance": 20.0},
               "options": {"end": "blind", "operation": "add"}}),
    );
    let first = project(&mut e, doc, front());
    let check =
        |e: &mut Engine, revision: &str| project_with(e, doc, front(), json!({"check": revision}));
    let same = check(&mut e, &first.revision);
    assert_eq!(same.revision, first.revision);
    assert!(same.curves.is_empty() && same.points.is_empty() && same.regions.is_empty());
    assert_eq!(check(&mut e, "another").revision, first.revision);
    resize(&mut e, doc, &sketch, 0.0, 0.0, 50.0, 30.0);
    let changed = check(&mut e, &first.revision);
    assert_ne!(changed.revision, first.revision);
    assert!(changed.curves.is_empty());
    assert_eq!(changed.revision, project(&mut e, doc, front()).revision);
}

/// Each region of a section says which body it cuts, so a part's bodies
/// hatch apart; they were all named by the part.
#[test]
fn a_sections_regions_say_which_body_they_cut() {
    let mut e = Engine::new(0);
    let doc = drawn_block(&mut e);
    let cut = |e: &mut Engine, axis: [f64; 3], at: [f64; 3]| {
        project_with(
            e,
            doc,
            front(),
            json!({"section": {"origin": at, "normal": axis}}),
        )
    };
    let r = cut(&mut e, [0.0, -1.0, 0.0], [0.0, 15.0, 0.0]);
    let of = |n: u32| -> Vec<_> {
        let of = r.regions.iter().filter(|g| g.nth == Some(n));
        of.map(|g| g.body.clone().unwrap()).collect()
    };
    let (block, post) = (of(0), of(1));
    assert_eq!((block.len(), post.len()), (2, 1), "{:?}", r.regions);
    assert_eq!(block[0], block[1]);
    assert_ne!(block[0], post[0]);
}

/// A section from the front through the hole: what is toward the viewer
/// is cut away, the faces the plane cut are the regions (a rectangle each
/// side of the hole), an edge the plane trims still names its edge, and
/// the cut's own edges name nothing.
#[test]
fn a_section_cuts_away_toward_the_viewer_and_hatches_what_it_cut() {
    let mut e = Engine::new(0);
    let doc = holed_block(&mut e);
    let r = project_with(
        &mut e,
        doc,
        front(),
        json!({"section": {"origin": [0.0, 15.0, 0.0], "normal": [0.0, -1.0, 0.0]}}),
    );
    assert_eq!(r.regions.len(), 2, "{:?}", r.regions);
    for g in &r.regions {
        assert_eq!(g.loops.len(), 1);
        assert_eq!(g.loops[0].len(), 4);
        // the part's one body, both of them
        assert_eq!((&g.body, g.nth), (&r.regions[0].body, Some(0)));
        assert!(g.body.is_some());
        // each line starts where the one before ends
        let l = &g.loops[0];
        for k in 0..l.len() {
            let (Curve2::Line { end, .. }, Curve2::Line { start, .. }) =
                (&l[k], &l[(k + 1) % l.len()])
            else {
                panic!("{l:?}");
            };
            assert_eq!(end, start, "{l:?}");
        }
    }
    let xs: Vec<[f64; 2]> = r
        .regions
        .iter()
        .map(|g| {
            let pts: Vec<f64> = g.loops[0]
                .iter()
                .flat_map(|c| match c {
                    Curve2::Line { start, end } => vec![start[0], end[0]],
                    _ => vec![],
                })
                .collect();
            [
                pts.iter().cloned().fold(f64::INFINITY, f64::min),
                pts.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
            ]
        })
        .collect();
    assert!(
        xs.contains(&[0.0, 15.0]) && xs.contains(&[25.0, 40.0]),
        "{xs:?}"
    );
    // nothing in front of the plane is drawn: the hole's near half is gone
    let cut: Vec<&pd::ProjectedCurve> = r.curves.iter().filter(|c| c.source.is_none()).collect();
    assert!(!cut.is_empty(), "the plane's own edges");
    let named: Vec<&pd::ProjectedCurve> = r.curves.iter().filter(|c| c.source.is_some()).collect();
    let mut kept = ProjectResult {
        curves: named.into_iter().cloned().collect(),
        ..r.clone()
    };
    kept.points.clear();
    holds(&mut e, doc, &front(), &kept, "section");
    // the block's top edges along x, cut in half, still name their edges
    assert!(
        r.curves.iter().any(|c| c.visible
            && c.source.as_ref().is_some_and(|s| s.as_str().starts_with("Edge"))
            && matches!(c.curve, Curve2::Line { start, end } if start[1] == 20.0 && end[1] == 20.0)),
        "{:?}",
        r.curves
    );
}

/// A section of a section keeps only what its parent kept: the right
/// half of the block's back half, its regions this plane's alone.
#[test]
fn a_section_of_a_section_keeps_only_what_its_parent_kept() {
    let mut e = Engine::new(0);
    let doc = holed_block(&mut e);
    let r = project_with(
        &mut e,
        doc,
        front(),
        json!({"section": {"origin": [0.0, 15.0, 0.0], "normal": [0.0, -1.0, 0.0],
               "parents": [{"origin": [30.0, 0.0, 0.0], "normal": [1.0, 0.0, 0.0]}]}}),
    );
    assert_eq!(
        r.bounds[1][0], 30.0,
        "the parent took away x > 30: {:?}",
        r.bounds
    );
    assert_eq!(r.regions.len(), 2);
    let widest = r
        .regions
        .iter()
        .flat_map(|g| g.loops[0].iter())
        .flat_map(|c| match c {
            Curve2::Line { start, end } => vec![start[0], end[0]],
            _ => vec![],
        })
        .fold(f64::NEG_INFINITY, f64::max);
    assert_eq!(widest, 30.0);
}

/// A section plane past the model leaves nothing to draw: no curves, no
/// regions; and one with no normal is refused.
#[test]
fn a_section_past_the_model_projects_nothing() {
    let mut e = Engine::new(0);
    let doc = holed_block(&mut e);
    let r = project_with(
        &mut e,
        doc,
        front(),
        json!({"section": {"origin": [0.0, 40.0, 0.0], "normal": [0.0, -1.0, 0.0]}}),
    );
    assert!(
        r.curves.is_empty() && r.regions.is_empty() && r.points.is_empty(),
        "{r:?}"
    );
    let why = refused(
        &mut e,
        "drawing.project",
        json!({"doc": doc, "object": "Part", "frame": front(),
               "section": {"origin": [0.0, 0.0, 0.0], "normal": [0.0, 0.0, 0.0]}}),
    );
    assert!(why.contains("normal"), "{why}");
}

/// Two bodies are numbered as one, as the part names its elements: the
/// post's edges come after the block's.
#[test]
fn two_bodies_are_numbered_as_one() {
    let mut e = Engine::new(0);
    let doc = drawn_block(&mut e);
    let r = project(&mut e, doc, front());
    let post: Vec<String> = r
        .curves
        .iter()
        .filter(
            |c| matches!(&c.curve, Curve2::Line { start, end } if start[0] > 50.0 && end[0] > 50.0),
        )
        .filter_map(|c| c.source.as_ref().map(|s| s.as_str().to_owned()))
        .collect();
    assert!(!post.is_empty());
    let block_edges = e.docs[&doc]
        .bodies_at_bar()
        .unwrap()
        .iter()
        .next()
        .unwrap()
        .shape
        .edges
        .len();
    for name in &post {
        if let Some(n) = name.strip_prefix("Edge") {
            assert!(
                n.parse::<usize>().unwrap() > block_edges,
                "{name} is the post's"
            );
        }
    }
    holds(&mut e, doc, &front(), &r, "two bodies");
}

/// A surface body's free edge is drawn as the edge it is, never as its
/// face's outline.
#[test]
fn a_surface_bodys_free_edges_are_its_edges() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            line([0.0, 0.0], [30.0, 0.0]),
            line([30.0, 0.0], [30.0, 20.0]),
        ],
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 15.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
    );
    for f in frames() {
        let r = project(&mut e, doc, f);
        assert!(!r.curves.is_empty());
        assert!(
            r.curves.iter().all(|c| c.class != EdgeClass::Silhouette),
            "flat faces have no outline: {:?}",
            r.curves
        );
        holds(&mut e, doc, &f, &r, "a surface");
    }
}

/// A Velarium fill is drawn on the part, its outline where the view sees it
/// turn away: a lid over a slot, tangent to its walls. OCCT's
/// outliner fitted the outlines it walked up the lid, where the views see it
/// nearly edge-on, with curves swinging metres off the part, the views' bounds
/// blown up by them (the app's OCCT, patch 0007; a fill of many more spans
/// one way than the other drew no outline at all, patch 0006, held by OCCT's
/// own tests).
#[test]
fn a_velarium_lid_is_drawn_on_the_part_with_its_outline() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Lid");
    let s = sketch_of(&mut e, doc, "XY", rect(0.0, 0.0, 120.0, 30.0));
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1,
               "inputs": {"profile": [{"object": s}]},
               "params": {"distance": 10.0},
               "options": {"end": "blind", "result": "surface"}}),
    );
    let rim: Vec<Value> = [
        [60.0, 0.0, 10.0],
        [120.0, 15.0, 10.0],
        [60.0, 30.0, 10.0],
        [0.0, 15.0, 10.0],
    ]
    .iter()
    .map(|p| json!({"object": "Part", "element": edge_holding(&e, doc, *p), "choice": "tangent"}))
    .collect();
    begin(&mut e, doc, "Velar");
    let fill = create(
        &mut e,
        doc,
        json!({"tool": "feature.velar", "version": 1, "inputs": {"edges": rim}}),
    );
    commit(&mut e, doc);
    // the part's box: the walls', and the lid's as its mesh has it (a
    // B-spline's own box takes in its poles, which a Velarium surface's reach
    // well past its face; the lid Velarium makes of this rim is no dome, but
    // what is drawn is held to what it is)
    let walls: [[f64; 3]; 2] = [[0.0, 0.0, 0.0], [120.0, 30.0, 10.0]];
    let [l, h] = bounds(&shape(&mut e, doc, &fill, "tool"));
    let lo: Vec<f64> = (0..3).map(|k| walls[0][k].min(l[k])).collect();
    let hi: Vec<f64> = (0..3).map(|k| walls[1][k].max(h[k])).collect();
    let faces: usize = e.docs[&doc]
        .bodies_at_bar()
        .unwrap()
        .iter()
        .map(|b| b.shape.topology.faces.len())
        .sum();
    let lid = format!("Face{faces}");
    // (each view of this lid is seconds of hidden-line removal: the front,
    // which drew its strays, and the top)
    for (what, f) in [("front", front()), ("top", top())] {
        let r = project_with(&mut e, doc, f, json!({"hidden": true, "tangent": true}));
        holds(&mut e, doc, &f, &r, what);
        // on the part as the view sees it: within its box's corners, mapped
        let corners: Vec<[f64; 2]> = (0..8)
            .map(|i| {
                f.map([
                    if i & 1 == 0 { lo[0] } else { hi[0] },
                    if i & 2 == 0 { lo[1] } else { hi[1] },
                    if i & 4 == 0 { lo[2] } else { hi[2] },
                ])
            })
            .collect();
        // the mesh is within 0.05 of the surface, an outline on it
        let near = 0.1;
        for c in &r.curves {
            for p in samples(&c.curve) {
                for k in 0..2 {
                    let from = corners.iter().map(|q| q[k]).fold(f64::MAX, f64::min);
                    let to = corners.iter().map(|q| q[k]).fold(f64::MIN, f64::max);
                    assert!(
                        p[k] >= from - near && p[k] <= to + near,
                        "{what}: {:?} of {:?} lies off the part ({from} to {to})",
                        p,
                        c.source
                    );
                }
            }
        }
        // the lid's crown, turning away from the front
        if what == "front" {
            assert!(
                r.curves.iter().any(|c| c.visible
                    && c.class == EdgeClass::Silhouette
                    && c.source.as_ref().is_some_and(|s| s.as_str() == lid)),
                "{what}: the lid ({lid}) draws no outline: {:?}",
                r.curves
            );
        }
    }
}

/// A frame that is not two perpendicular directions is refused, and a part
/// with nothing built has nothing to draw.
#[test]
fn what_cannot_be_drawn_is_refused_by_name() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Empty");
    let why = refused(
        &mut e,
        "drawing.project",
        json!({"doc": doc, "object": "Part", "frame": front()}),
    );
    assert!(why.contains("nothing to draw"), "{why}");
    let doc = holed_block(&mut e);
    for f in [
        json!({"toward_viewer": [0.0, -1.0, 0.0], "right": [0.0, -1.0, 0.0]}),
        json!({"toward_viewer": [0.0, 0.0, 0.0], "right": [1.0, 0.0, 0.0]}),
    ] {
        let why = refused(
            &mut e,
            "drawing.project",
            json!({"doc": doc, "object": "Part", "frame": f}),
        );
        assert!(why.contains("perpendicular"), "{why}");
    }
    // a frame not of unit length is made so
    let r = project(&mut e, doc, frame([0.0, -3.0, 0.0], [2.0, 0.0, 0.0]));
    assert_eq!(r.bounds, [[0.0, 0.0], [40.0, 20.0]]);
}

// -- references ----------------------------------------------------------------------

fn add(e: &mut Engine, doc: DocId, elements: &[&str]) -> (Vec<String>, bool) {
    let r = call(
        e,
        "drawing.reference.add",
        json!({"doc": doc, "object": "Part", "holder": "D1", "elements": elements}),
    );
    let refs = r["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect();
    (refs, r["written"].as_bool().unwrap())
}

fn resolve(e: &mut Engine, doc: DocId, refs: &[String]) -> Vec<pd::Resolved> {
    let r: pd::ResolveResult = serde_json::from_value(call(
        e,
        "drawing.reference.resolve",
        json!({"doc": doc, "refs": refs}),
    ))
    .unwrap();
    assert_eq!(r.results.len(), refs.len());
    r.results
}

/// A reference is the element's lasting id: nothing is written into the
/// part, no undo step is made, and it resolves to the element with its
/// geometry.
#[test]
fn a_reference_is_the_elements_lasting_id_and_writes_nothing() {
    let mut e = Engine::new(0);
    let doc = holed_block(&mut e);
    let edge = edge_holding(&e, doc, [0.0, 0.0, 10.0]);
    let face = face_at(&e, doc, [0.0, 15.0, 10.0]);
    let wall = face_at(&e, doc, [15.0, 15.0, 10.0]);
    let vertex = vertex_at(&e, doc, [40.0, 30.0, 20.0]);
    let before = tree(&mut e, doc);
    let (refs, written) = add(&mut e, doc, &[&edge, &face, &wall, &vertex]);
    assert!(!written);
    assert!(refs.iter().all(|r| r.starts_with("id:")), "{refs:?}");
    assert_eq!(tree(&mut e, doc), before, "nothing changed");
    let r = resolve(&mut e, doc, &refs);
    assert!(r.iter().all(|x| x.state == RefState::Ok), "{r:?}");
    assert_eq!(r[0].element.as_ref().unwrap().as_str(), edge);
    assert_eq!(
        r[0].geometry,
        Some(ElementGeometry::Line {
            start: [0.0, 0.0, 0.0],
            end: [0.0, 0.0, 20.0]
        })
    );
    assert!(
        matches!(r[1].geometry, Some(ElementGeometry::Plane { origin, normal })
        if normal == [-1.0, 0.0, 0.0] && (origin[1] - 15.0).abs() < 1e-9 && (origin[2] - 10.0).abs() < 1e-9)
    );
    assert!(
        matches!(r[2].geometry, Some(ElementGeometry::Cylinder { origin, radius, .. })
        if radius == 5.0 && (origin[0] - 20.0).abs() < 1e-9 && (origin[2] - 10.0).abs() < 1e-9)
    );
    assert_eq!(
        r[3].geometry,
        Some(ElementGeometry::Point {
            at: [40.0, 30.0, 20.0]
        })
    );
    // the hole's rim: a circle
    let rim = edge_holding(&e, doc, [25.0, 15.0, 20.0]);
    let (refs, _) = add(&mut e, doc, &[&rim]);
    let r = resolve(&mut e, doc, &refs);
    assert!(
        matches!(r[0].geometry, Some(ElementGeometry::Circle { radius, center, .. })
        if radius == 5.0 && center == [20.0, 15.0, 20.0]),
        "{:?}",
        r[0].geometry
    );
    // an element the part lacks is refused, an id it never gave is lost
    let why = refused(
        &mut e,
        "drawing.reference.add",
        json!({"doc": doc, "object": "Part", "holder": "D1", "elements": ["Edge999"]}),
    );
    assert!(why.contains("Select it again"), "{why}");
    let r = resolve(
        &mut e,
        doc,
        &["id:00000000000000000000000000000001".into(), "D1:3".into()],
    );
    assert!(r.iter().all(|x| x.state == RefState::Lost), "{r:?}");
}

/// A reference follows its element through an edit: the block made wider,
/// its front face's corner edge is where it now is.
#[test]
fn a_reference_follows_its_element_through_an_edit() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Wider");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 40.0, 30.0);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 20.0}, "options": {"end": "blind", "operation": "add"}}),
    );
    let edge = edge_holding(&e, doc, [40.0, 0.0, 10.0]);
    let (refs, _) = add(&mut e, doc, &[&edge]);
    resize(&mut e, doc, &sketch, 0.0, 0.0, 55.0, 30.0);
    let r = resolve(&mut e, doc, &refs);
    assert_eq!(r[0].state, RefState::Ok, "{r:?}");
    assert_eq!(
        r[0].geometry,
        Some(ElementGeometry::Line {
            start: [55.0, 0.0, 0.0],
            end: [55.0, 0.0, 20.0]
        })
    );
    // the new name is what the view draws now
    let view = project(&mut e, doc, front());
    assert!(view.curves.iter().any(|c| c.source == r[0].element));
}

/// A deleted hole's edges are lost, never put on another edge; undo
/// brings them back.
#[test]
fn a_deleted_holes_edges_are_lost_and_undo_brings_them_back() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Deleted hole");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    let hole = cut_through(&mut e, doc, "XY", vec![circle(20.0, 15.0, 5.0)]);
    let rim = edge_holding(&e, doc, [25.0, 15.0, 20.0]);
    let wall = face_at(&e, doc, [15.0, 15.0, 10.0]);
    let side = face_at(&e, doc, [0.0, 15.0, 10.0]);
    let (refs, _) = add(&mut e, doc, &[&rim, &wall, &side]);
    call(
        &mut e,
        "part.delete_features",
        json!({"doc": doc, "objects": [hole]}),
    );
    let r = resolve(&mut e, doc, &refs);
    assert_eq!(r[0].state, RefState::Lost, "{r:?}");
    assert_eq!(r[1].state, RefState::Lost, "{r:?}");
    assert_eq!(
        r[2].state,
        RefState::Ok,
        "the side has nothing to do with the hole"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let r = resolve(&mut e, doc, &refs);
    assert!(r.iter().all(|x| x.state == RefState::Ok), "{r:?}");
    assert!(
        matches!(r[1].geometry, Some(ElementGeometry::Cylinder { radius, .. }) if radius == 5.0)
    );
}

/// A face a slot splits in two is ambiguous, its pieces the candidates:
/// never one chosen silently.
#[test]
fn a_split_face_is_ambiguous_with_its_pieces() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Split top");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    let top_face = face_at(&e, doc, [20.0, 15.0, 20.0]);
    let (refs, _) = add(&mut e, doc, &[&top_face]);
    // a slot across the whole block, from the front, both ways
    let s = sketch_of(&mut e, doc, "XZ", rect(18.0, 10.0, 4.0, 15.0));
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 100.0}, "options": {"end": "mid_plane", "operation": "cut"}}),
    );
    let r = resolve(&mut e, doc, &refs);
    assert_eq!(r[0].state, RefState::Ambiguous, "{r:?}");
    assert_eq!(r[0].candidates.len(), 2, "{r:?}");
}

/// References made before a save find their elements in the part opened
/// again in another engine, by their ids alone.
#[test]
fn references_find_their_elements_after_a_save_and_an_open() {
    let mut e = Engine::new(0);
    let doc = holed_block(&mut e);
    let names = [
        edge_holding(&e, doc, [0.0, 0.0, 10.0]),
        face_at(&e, doc, [15.0, 15.0, 10.0]),
        vertex_at(&e, doc, [40.0, 30.0, 20.0]),
    ];
    let (refs, _) = add(&mut e, doc, &[&names[0], &names[1], &names[2]]);
    let here = resolve(&mut e, doc, &refs);
    let (mut again, opened) = saved_and_opened(&mut e, doc, "drawing-refs");
    let there = resolve(&mut again, opened, &refs);
    assert_eq!(here, there);
}

/// A selection's ids (`part.element_ids`) resolve as references do: what a
/// change split is ambiguous, found where it was.
#[test]
fn a_selections_ids_resolve_as_references_do() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Picked");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    let top_face = face_at(&e, doc, [20.0, 15.0, 20.0]);
    let ids = call(
        &mut e,
        "part.element_ids",
        json!({"doc": doc, "object": "Part", "elements": [top_face]}),
    );
    let refs: Vec<String> = vec![ids["ids"][0].as_str().unwrap().to_owned()];
    let r = resolve(&mut e, doc, &refs);
    assert_eq!(r[0].state, RefState::Ok);
    assert_eq!(r[0].element.as_ref().unwrap().as_str(), top_face);
}

/// Rebinding an id is refused with why (re-attaching adds a new
/// reference); removing forgets and writes nothing.
#[test]
fn an_id_is_never_rebound_and_removing_writes_nothing() {
    let mut e = Engine::new(0);
    let doc = holed_block(&mut e);
    let edge = edge_holding(&e, doc, [0.0, 0.0, 10.0]);
    let (refs, _) = add(&mut e, doc, &[&edge]);
    let why = refused(
        &mut e,
        "drawing.reference.rebind",
        json!({"doc": doc, "ref": refs[0], "element": "Edge2"}),
    );
    assert!(why.contains("adds a new reference"), "{why}");
    let before = tree(&mut e, doc);
    call(
        &mut e,
        "drawing.reference.remove",
        json!({"doc": doc, "refs": refs}),
    );
    assert_eq!(tree(&mut e, doc), before);
    // still the part's id: it resolves
    assert_eq!(resolve(&mut e, doc, &refs)[0].state, RefState::Ok);
}

// -- the hiding split across threads -----------------------------------------------

/// A plate with a grid of holes and its corners rounded, and beside it a
/// skin lofted from an ellipse to a circle (a B-spline face with outlines):
/// every kind of face the hiding treats apart, planes, cylinders and
/// curved faces with outlines.
fn busy_part(e: &mut Engine) -> DocId {
    let doc = part(e, "Busy");
    boss(e, doc, 0.0, 0.0, 120.0, 80.0, 10.0);
    let mut holes = vec![];
    for i in 0..6 {
        for j in 0..4 {
            holes.push(circle(12.0 + 19.0 * i as f64, 12.0 + 19.0 * j as f64, 4.0));
        }
    }
    cut_through(e, doc, "XY", holes);
    for (x, y) in [(0.0, 0.0), (120.0, 0.0), (120.0, 80.0), (0.0, 80.0)] {
        fillet(e, doc, x, y, 6.0);
    }
    let low = sketch_of(
        e,
        doc,
        "XY",
        vec![Geometry::Ellipse {
            center: [180.0, 40.0],
            major_radius: 30.0,
            minor_radius: 15.0,
            angle: 0.3,
        }],
    );
    let plane = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "XY_Plane", "element": ""}]}, "params": {"offset": 60.0}, "options": {"plane_method": "offset"}}}),
    )["feature"]
        .as_str()
        .unwrap()
        .to_owned();
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": plane, "element": ""}}),
    );
    let high = made["sketch"].as_str().unwrap().to_owned();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": high, "name": "Draw",
               "ops": [{"op": "add_geometry", "geometry": circle(190.0, 45.0, 12.0)}]}),
    );
    create(
        e,
        doc,
        json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!([{"from": "sketch", "sketch": low}, {"from": "sketch", "sketch": high}]))}, "options": {"merge": false}}),
    );
    doc
}

/// The hiding split across threads (by face, the curved faces that could
/// hide many edges by edge, what those hid whole told to all, the other
/// faces dealt by a plan, the shares' hidden parts merged) gives what one
/// thread gives on this part, curve for curve, in its order, with the
/// vertices and regions: in every view, and through sections.
#[test]
fn the_hiding_split_across_threads_is_one_threads() {
    let mut e = Engine::new(0);
    let doc = busy_part(&mut e);
    let bodies: Vec<cad_occt::Shape> = e.docs[&doc]
        .bodies_at_bar()
        .unwrap()
        .iter()
        .map(|b| b.shape.shape.clone())
        .collect();
    let shapes: Vec<&cad_occt::Shape> = bodies.iter().collect();
    let cut = [cad_occt::hlr::Plane {
        origin: [60.0, 40.0, 5.0],
        normal: [0.0, -1.0, 0.0],
    }];
    let deeper = [
        cad_occt::hlr::Plane {
            origin: [60.0, 40.0, 5.0],
            normal: [0.0, -1.0, 0.0],
        },
        cad_occt::hlr::Plane {
            origin: [150.0, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        },
    ];
    let mut asks: Vec<(ViewFrame, &[cad_occt::hlr::Plane])> =
        frames().into_iter().take(7).map(|f| (f, &[][..])).collect();
    asks.push((front(), &cut[..]));
    asks.push((front(), &deeper[..]));
    for (f, planes) in asks {
        let one = cad_occt::hlr::project_on(&shapes, f.toward_viewer, f.right, planes, 1).unwrap();
        assert!(!one.curves.is_empty());
        assert_eq!(one.timing.shares, 1);
        for threads in [2, 3, 7] {
            let many =
                cad_occt::hlr::project_on(&shapes, f.toward_viewer, f.right, planes, threads)
                    .unwrap();
            assert_eq!(many.timing.shares, threads);
            assert_eq!(
                many.curves.len(),
                one.curves.len(),
                "{threads} threads, {f:?}"
            );
            for (a, b) in one.curves.iter().zip(&many.curves) {
                assert_eq!(a, b, "{threads} threads, {f:?}");
            }
            assert_eq!(many.points, one.points, "{threads} threads, {f:?}");
            assert_eq!(many.regions, one.regions, "{threads} threads, {f:?}");
        }
    }
}

/// Two pins at an angle joined, two of their edges rounded: edges that graze
/// one another in a view, whose lines came out otherwise with other numbers of
/// threads, so on computers with other numbers of cores. A
/// pair of edges was intersected in whichever order a thread met it, a
/// crossing behind a face kept what the last one on a face had left, the
/// first thread's tests for a point inside a face were the outlines', and what
/// the threads hid was read back with the ends left out.
#[test]
fn a_view_of_edges_that_graze_is_the_same_on_any_number_of_threads() {
    use cad_occt::{Boolean, Cancel, Shape, boolean, fillet, solids};
    let go = Cancel::new();
    let pin = |r: f64, h: f64| -> Shape {
        let profile = [[0.0, 0.0], [r, 0.0], [r, h], [0.0, h]];
        solids::hole_proto(&profile, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]).unwrap()
    };
    let turn = cad_occt::rotation_matrix([0.0; 3], [0.0, 1.0, 0.0], 64.3f64.to_radians()).unwrap();
    let slanted = cad_occt::transform(&pin(14.6, 44.6), turn, false)
        .unwrap()
        .shape;
    let place = cad_occt::translation([8.9, 0.0, 13.7]);
    let slanted = cad_occt::transform(&slanted, place, false).unwrap().shape;
    let mut body = boolean(Boolean::Fuse, &[&pin(20.3, 30.0)], &[&slanted], &go)
        .unwrap()
        .shape;
    for edge in [4, 6] {
        body = fillet(&body, &[edge], &[3.9], &go).unwrap().shape;
    }
    for f in frames().into_iter().take(7) {
        let on = |threads: u32| {
            cad_occt::hlr::project_on(&[&body], f.toward_viewer, f.right, &[], threads).unwrap()
        };
        let one = on(1);
        assert!(!one.curves.is_empty());
        for threads in [2, 3, 5, 8] {
            assert_eq!(on(threads).curves, one.curves, "{threads} threads, {f:?}");
        }
    }
}

/// A post let into the middle of a wide slab is seen where it stands clear of
/// it: its outline goes through the slab's top, across none of the top's own
/// edges in the view, and was hidden from end to end. One that
/// stands on the slab, going through nothing, is drawn as it was.
#[test]
fn a_post_let_into_a_slab_is_seen_where_it_stands_clear() {
    use cad_occt::hlr::Class;
    use cad_occt::{Shape, solids};
    let pin = |r: f64, from: f64, to: f64| -> Shape {
        let profile = [[0.0, 0.0], [r, 0.0], [r, to - from], [0.0, to - from]];
        let made = solids::hole_proto(&profile, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]).unwrap();
        let place = cad_occt::translation([0.0, 0.0, from]);
        cad_occt::transform(&made, place, false).unwrap().shape
    };
    let slab = pin(500.0, -100.0, 0.0);
    // looking down at the corner, an upright length shows as this much of it
    let upright = (2.0f64 / 3.0).sqrt();
    let f = frame([S3, S3, S3], [-0.5f64.sqrt(), 0.5f64.sqrt(), 0.0]);
    for (from, clear) in [(-90.0, 20.0), (-90.0, 40.0), (0.0, 20.0)] {
        let post = pin(10.0, from, clear);
        for threads in [1, 2, 5] {
            let p =
                cad_occt::hlr::project_on(&[&slab, &post], f.toward_viewer, f.right, &[], threads)
                    .unwrap();
            let sides = |visible: bool| -> Vec<f64> {
                let of_post = |c: &&cad_occt::hlr::Curve| {
                    c.class == Class::Silhouette
                        && c.visible == visible
                        && c.source.as_ref().is_some_and(|s| s.body == 1)
                };
                let mut out: Vec<f64> = p
                    .curves
                    .iter()
                    .filter(of_post)
                    .map(|c| match &c.curve {
                        cad_occt::hlr::Curve2::Line { start, end } => {
                            (end[0] - start[0]).hypot(end[1] - start[1])
                        }
                        other => panic!("a post's side is a line: {other:?}"),
                    })
                    .collect();
                out.sort_by(f64::total_cmp);
                out
            };
            let what = format!("from {from} to {clear}, {threads} threads");
            let (seen, hidden) = (sides(true), sides(false));
            assert_eq!(seen.len(), 2, "{what}: {seen:?} seen, {hidden:?} hidden");
            for s in &seen {
                assert!(
                    (s - clear * upright).abs() < 1e-3,
                    "{what}: {s} of a side seen"
                );
            }
            for h in &hidden {
                assert!(
                    (h + from * upright).abs() < 1e-3,
                    "{what}: {h} of a side hidden"
                );
            }
        }
    }
}

/// Where a post goes into a slab a line is drawn, the edge of neither, and none
/// where it only stands on it: a ring round the post, near half
/// seen and far half behind the post. A post whose top is just under the slab's
/// is in it whole, and nothing of it is seen.
#[test]
fn where_two_bodies_meet_is_a_line() {
    use cad_occt::hlr::{Curve, Curve2};
    use cad_occt::{Shape, solids};
    let pin = |r: f64, from: f64, to: f64| -> Shape {
        let profile = [[0.0, 0.0], [r, 0.0], [r, to - from], [0.0, to - from]];
        let made = solids::hole_proto(&profile, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]).unwrap();
        let place = cad_occt::translation([0.0, 0.0, from]);
        cad_occt::transform(&made, place, false).unwrap().shape
    };
    let slab = pin(500.0, -100.0, 0.0);
    let f = frame([S3, S3, S3], [-0.5f64.sqrt(), 0.5f64.sqrt(), 0.0]);
    let on = |post: &Shape, threads| {
        cad_occt::hlr::project_on(&[&slab, post], f.toward_viewer, f.right, &[], threads).unwrap()
    };
    let long = |c: &Curve| -> f64 {
        let p: Vec<[f64; 2]> = match &c.curve {
            Curve2::Line { start, end } => vec![*start, *end],
            Curve2::Polyline { points } => points.clone(),
            Curve2::EllipticArc {
                major,
                minor,
                start,
                end,
                ..
            } => (0..=2000)
                .map(|i| start + (end - start) * f64::from(i) / 2000.0)
                .map(|a| [major * a.cos(), minor * a.sin()])
                .collect(),
            other => panic!("not as a tilted ring shows: {other:?}"),
        };
        p.windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum()
    };
    let met = |p: &cad_occt::hlr::Projection, visible: bool| -> f64 {
        let of = |c: &&Curve| c.source.is_none() && c.visible == visible;
        p.curves.iter().filter(of).map(long).sum()
    };
    let let_in = pin(10.0, -90.0, 20.0);
    // the ring in the view, an ellipse 10 by 10/sqrt 3: half its way round
    let half = {
        let n = 20_000;
        let at = |i: usize| {
            let a = std::f64::consts::PI * i as f64 / n as f64;
            [10.0 * a.cos(), 10.0 * S3 * a.sin()]
        };
        (0..n)
            .map(|i| (at(i + 1)[0] - at(i)[0]).hypot(at(i + 1)[1] - at(i)[1]))
            .sum::<f64>()
    };
    let one = on(&let_in, 1);
    for (visible, what) in [(true, "seen"), (false, "hidden")] {
        let is = met(&one, visible);
        // (turning out of sight, it is behind the post by less than a micron)
        assert!(
            (is - half).abs() < 0.1,
            "{is} of the ring {what}, not {half}"
        );
    }
    assert_eq!(on(&let_in, 5).curves, one.curves, "five threads");
    let stood = on(&pin(10.0, 0.0, 20.0), 2);
    assert_eq!(
        met(&stood, true) + met(&stood, false),
        0.0,
        "it only stands there"
    );
    let under = on(&pin(10.0, -90.0, -1.0), 2);
    let of_it = |c: &&Curve| c.visible && c.source.as_ref().is_none_or(|s| s.body == 1);
    assert_eq!(
        under.curves.iter().filter(of_it).count(),
        0,
        "it is in the slab"
    );
    // a slab lying on a copy of itself, as a skin does on the hull it was copied
    // from: one ring still, seen as far as it was, not hidden by the copy
    let copy = pin(500.0, -100.0, 0.0);
    let twice = [&slab, &copy, &let_in];
    let twice = cad_occt::hlr::project_on(&twice, f.toward_viewer, f.right, &[], 2).unwrap();
    for visible in [true, false] {
        let is = met(&twice, visible);
        assert!(
            (is - half).abs() < 0.1,
            "{is} of the ring, not {half}, visible {visible}"
        );
    }
}

/// A thin pipe let into a thick one, seen along its end: the bend before that
/// hides the half of the line between the two that is under it. The line runs
/// just where the thin pipe's outline does, and the hiding took it for seen.
#[test]
fn a_pipes_bend_hides_where_its_end_goes_in() {
    use cad_occt::sweeps::{Transition, sweep};
    use cad_occt::{Cancel, Curve3, sketch_wires, solids};
    let thick = {
        let profile = [[0.0, 0.0], [50.0, 0.0], [50.0, 400.0], [0.0, 400.0]];
        let made = solids::hole_proto(&profile, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]).unwrap();
        let place = cad_occt::translation([0.0, -200.0, -50.0]);
        cad_occt::transform(&made, place, false).unwrap().shape
    };
    let wires = |curves: &[Curve3]| sketch_wires(curves).unwrap().0;
    let path = wires(&[
        Curve3 {
            kind: 0,
            start: [0.0, 0.0, -40.0],
            end: [0.0, 0.0, 30.0],
            ..Default::default()
        },
        Curve3 {
            kind: 2,
            centre: [0.0, 40.0, 30.0],
            normal: [-1.0, 0.0, 0.0],
            x_axis: [0.0, -1.0, 0.0],
            radius: 40.0,
            first: 0.0,
            last: std::f64::consts::FRAC_PI_2,
            ..Default::default()
        },
    ]);
    let round = wires(&[Curve3 {
        kind: 1,
        centre: [0.0, 0.0, -40.0],
        normal: [0.0, 0.0, 1.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: 16.0,
        ..Default::default()
    }]);
    let thin = sweep(
        &path,
        &[&round],
        false,
        Transition::RightCorner,
        true,
        None,
        &Cancel::new(),
    )
    .unwrap()
    .shape;
    assert!(thin.is_valid().unwrap());
    let f = frame([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    let p = cad_occt::hlr::project_on(&[&thick, &thin], f.toward_viewer, f.right, &[], 2).unwrap();
    let mut under = 0;
    for c in p.curves.iter().filter(|c| c.source.is_none()) {
        let cad_occt::hlr::Curve2::Polyline { points } = &c.curve else {
            panic!("not as this line shows: {:?}", c.curve);
        };
        let [_, y] = points[points.len() / 2];
        if y > 1.0 {
            under += 1;
            assert!(!c.visible, "seen through the bend: {points:?}");
        }
    }
    assert!(under > 0, "nothing met there");
}

/// A small pin's far rim, behind its own round side, is hidden beside a part
/// twenty metres away as it is alone: a face did not hide its
/// own edge where it was in front of it by less than a thousandth of all that
/// was drawn, so small parts in a large assembly showed edges behind them.
#[test]
fn a_part_is_drawn_the_same_alone_and_beside_one_far_away() {
    use cad_occt::{Kind, Shape, hlr::Curve2, solids};
    let pin = |r: f64, h: f64| -> Shape {
        let profile = [[0.0, 0.0], [r, 0.0], [r, h], [0.0, h]];
        solids::hole_proto(&profile, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]).unwrap()
    };
    let small = pin(5.0, 20.0);
    // to the side of it in every view below, before or behind it in none
    let far = cad_occt::translation([20_000.0, 7_000.0, 3_000.0]);
    let far = cad_occt::transform(&pin(40.0, 60.0), far, false)
        .unwrap()
        .shape;
    // how much of each of the pin's edges is seen: a length, or an angle
    let seen = |bodies: &[&Shape], f: &ViewFrame| -> std::collections::BTreeMap<u32, f64> {
        let p = cad_occt::hlr::project_on(bodies, f.toward_viewer, f.right, &[], 1).unwrap();
        let mut out = std::collections::BTreeMap::new();
        for c in &p.curves {
            let Some(e) = c.source.filter(|e| e.body == 0 && e.kind == Kind::Edge) else {
                continue;
            };
            let long = match &c.curve {
                Curve2::Line { start, end } => (end[0] - start[0]).hypot(end[1] - start[1]),
                Curve2::Arc { start, end, .. } | Curve2::EllipticArc { start, end, .. } => {
                    end - start
                }
                Curve2::Circle { .. } | Curve2::Ellipse { .. } => std::f64::consts::TAU,
                Curve2::Polyline { points } => points
                    .windows(2)
                    .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                    .sum(),
            };
            *out.entry(e.index).or_default() += if c.visible { long } else { 0.0 };
        }
        out
    };
    for f in frames() {
        let (alone, beside) = (seen(&[&small], &f), seen(&[&small, &far], &f));
        assert_eq!(
            alone.keys().collect::<Vec<_>>(),
            beside.keys().collect::<Vec<_>>()
        );
        for (edge, long) in &alone {
            let there = beside[edge];
            assert!(
                (long - there).abs() < 1e-3,
                "Edge{edge} from {:?}: {long} seen alone, {there} beside a part far away",
                f.toward_viewer
            );
        }
    }
}

/// A view hidden on several threads is the same every time:
/// the faces dealt whole go to the threads by a plan made before the hiding,
/// and what the split faces hid whole is told only where the threads meet.
/// Dealt to whichever thread came free and told as they went, the faces each
/// thread hid, and what it passed, changed from run to run, and a face's
/// hiding read what its thread hid before (until that changed, above): on a
/// real part a few lines lying along others came out split differently each
/// time.
#[test]
fn the_hiding_on_several_threads_is_the_same_every_time() {
    let mut e = Engine::new(0);
    let doc = busy_part(&mut e);
    let bodies: Vec<cad_occt::Shape> = e.docs[&doc]
        .bodies_at_bar()
        .unwrap()
        .iter()
        .map(|b| b.shape.shape.clone())
        .collect();
    let shapes: Vec<&cad_occt::Shape> = bodies.iter().collect();
    for f in frames().into_iter().take(7) {
        for threads in [2, 3, 8] {
            let first =
                cad_occt::hlr::project_on(&shapes, f.toward_viewer, f.right, &[], threads).unwrap();
            for _ in 0..3 {
                let again =
                    cad_occt::hlr::project_on(&shapes, f.toward_viewer, f.right, &[], threads)
                        .unwrap();
                assert_eq!(again.curves, first.curves, "{threads} threads, {f:?}");
                assert_eq!(again.points, first.points, "{threads} threads, {f:?}");
                assert_eq!(again.regions, first.regions, "{threads} threads, {f:?}");
            }
        }
    }
}

/// The same view asked from many threads at once (each projection itself
/// split) gives the same answer every time: nothing the projections share
/// is written while they run.
#[test]
fn projections_running_at_once_agree() {
    let mut e = Engine::new(0);
    let doc = busy_part(&mut e);
    let bodies: Vec<cad_occt::Shape> = e.docs[&doc]
        .bodies_at_bar()
        .unwrap()
        .iter()
        .map(|b| b.shape.shape.clone())
        .collect();
    let f = frames()[6];
    let alone = {
        let shapes: Vec<&cad_occt::Shape> = bodies.iter().collect();
        cad_occt::hlr::project_on(&shapes, f.toward_viewer, f.right, &[], 1).unwrap()
    };
    std::thread::scope(|s| {
        let runs: Vec<_> = (0..6)
            .map(|k| {
                let bodies = &bodies;
                s.spawn(move || {
                    let shapes: Vec<&cad_occt::Shape> = bodies.iter().collect();
                    cad_occt::hlr::project_on(&shapes, f.toward_viewer, f.right, &[], 1 + k % 3)
                        .unwrap()
                })
            })
            .collect();
        for r in runs {
            let p = r.join().unwrap();
            assert_eq!(p.curves, alone.curves);
            assert_eq!(p.points, alone.points);
        }
    });
}

// -- a drawing's own document (drawing.published) -------------

/// The part's result sent to a drawing's document as the app sends it
/// (`part.result` on the part's engine, only what the drawing lacks, then
/// `drawing.part_result`); how many bodies came with their bytes.
fn send_part(e: &mut Engine, part: DocId, drawing: DocId) -> usize {
    let held = call(
        e,
        "drawing.part_held",
        json!({"doc": drawing, "uid": e.docs[&part].uid}),
    );
    let (result, attachments) = e
        .handle(
            "part.result",
            json!({"doc": part, "have": held["versions"]}),
        )
        .unwrap();
    let sent = result["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["sent"] == true)
        .count();
    let bytes: Vec<Vec<u8>> = attachments.into_iter().map(|(_, b)| b).collect();
    e.handle_with(
        "drawing.part_result",
        json!({"doc": drawing, "result": result}),
        bytes,
    )
    .unwrap();
    sent
}

fn drawing_doc(e: &mut Engine) -> DocId {
    let info = call(e, "doc.new", json!({"label": "Drawing", "part": false}));
    serde_json::from_value(info["id"].clone()).unwrap()
}

fn held(e: &Engine, part: DocId) -> Value {
    json!({"uid": e.docs[&part].uid})
}

/// A drawing's own document holding the part projects what the part's own
/// document projects, every view and through a section, revision and all;
/// the part's engine is not asked.
#[test]
fn a_drawings_document_projects_the_part_it_holds_as_the_part_does() {
    let mut e = Engine::new(0);
    let part = drawn_block(&mut e);
    let drawing = drawing_doc(&mut e);
    let it = held(&e, part);
    let why = refused(
        &mut e,
        "drawing.project",
        json!({"doc": drawing, "object": "Part", "frame": front(), "part": it}),
    );
    assert!(why.contains("still loading into the drawing"), "{why}");
    assert_eq!(
        send_part(&mut e, part, drawing),
        2,
        "both bodies, the first time"
    );
    let section = json!({"origin": [0.0, 15.0, 0.0], "normal": [0.0, -1.0, 0.0]});
    for (f, more) in [
        (front(), json!({})),
        (top(), json!({})),
        (frames()[6], json!({})),
        (front(), json!({"section": section})),
    ] {
        let own = project_with(&mut e, part, f, more.clone());
        let mut asked = more.clone();
        asked["part"] = held(&e, part);
        let theirs = project_with(&mut e, drawing, f, asked);
        assert_eq!(own, theirs, "{f:?} {more}");
    }
}

/// References taken in a drawing's document on the part it holds resolve
/// there, follow an edit once the part's new result comes (only the body
/// that changed comes with its bytes), and a delete loses them.
#[test]
fn references_on_a_held_part_follow_its_edits() {
    let mut e = Engine::new(0);
    let part = part(&mut e, "Held");
    let sketch = rectangle(&mut e, part, 0.0, 0.0, 40.0, 30.0);
    create(
        &mut e,
        part,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 20.0}, "options": {"end": "blind", "operation": "add"}}),
    );
    boss(&mut e, part, 60.0, 0.0, 10.0, 10.0, 10.0);
    let hole = cut_through(&mut e, part, "XY", vec![circle(20.0, 15.0, 5.0)]);
    let drawing = drawing_doc(&mut e);
    send_part(&mut e, part, drawing);
    let edge = edge_holding(&e, part, [40.0, 0.0, 10.0]);
    let wall = face_at(&e, part, [15.0, 15.0, 10.0]);
    let it = held(&e, part);
    let added = call(
        &mut e,
        "drawing.reference.add",
        json!({"doc": drawing, "object": "Part", "holder": "D1", "elements": [edge, wall],
               "part": it}),
    );
    assert_eq!(added["written"], false);
    let refs: Vec<String> = serde_json::from_value(added["refs"].clone()).unwrap();
    let resolve = |e: &mut Engine| -> Vec<pd::Resolved> {
        let it = held(e, part);
        let r: pd::ResolveResult = serde_json::from_value(call(
            e,
            "drawing.reference.resolve",
            json!({"doc": drawing, "refs": refs, "part": it}),
        ))
        .unwrap();
        r.results
    };
    let r = resolve(&mut e);
    assert!(r.iter().all(|x| x.state == RefState::Ok), "{r:?}");
    resize(&mut e, part, &sketch, 0.0, 0.0, 55.0, 30.0);
    // the drawing still holds the part as it was
    let r = resolve(&mut e);
    assert_eq!(
        r[0].geometry,
        Some(ElementGeometry::Line {
            start: [40.0, 0.0, 0.0],
            end: [40.0, 0.0, 20.0]
        })
    );
    assert_eq!(
        send_part(&mut e, part, drawing),
        1,
        "only the block changed"
    );
    let r = resolve(&mut e);
    assert_eq!(r[0].state, RefState::Ok);
    assert_eq!(
        r[0].geometry,
        Some(ElementGeometry::Line {
            start: [55.0, 0.0, 0.0],
            end: [55.0, 0.0, 20.0]
        })
    );
    call(
        &mut e,
        "part.delete_features",
        json!({"doc": part, "objects": [hole]}),
    );
    send_part(&mut e, part, drawing);
    let r = resolve(&mut e);
    assert_eq!(r[0].state, RefState::Ok);
    assert_eq!(r[1].state, RefState::Lost, "the hole's wall went with it");
}

/// The part's tab closed: the drawing's document reads it from its file
/// and projects it as before; a part never saved is no longer held.
#[test]
fn a_closed_part_is_read_from_its_file() {
    let mut e = Engine::new(0);
    let part = holed_block(&mut e);
    let drawing = drawing_doc(&mut e);
    send_part(&mut e, part, drawing);
    let asked = json!({"part": held(&e, part)});
    let before = project_with(&mut e, drawing, front(), asked.clone());
    let dir = scratch("drawing-closed-part");
    let file = dir.join("Holed.vola");
    call(&mut e, "doc.save", json!({"doc": part, "path": file}));
    let uid = e.docs[&part].uid.clone();
    call(&mut e, "doc.close", json!({"doc": part}));
    call(
        &mut e,
        "drawing.part_closed",
        json!({"doc": drawing, "path": file, "uid": uid}),
    );
    let asked = json!({"part": {"path": file, "uid": uid}});
    let after = project_with(&mut e, drawing, front(), asked);
    assert_eq!(before.curves, after.curves);
    assert_eq!(before.revision, after.revision);
    // one never saved: gone
    let other = holed_block(&mut e);
    send_part(&mut e, other, drawing);
    let uid = e.docs[&other].uid.clone();
    call(
        &mut e,
        "drawing.part_closed",
        json!({"doc": drawing, "uid": uid}),
    );
    let why = refused(
        &mut e,
        "drawing.project",
        json!({"doc": drawing, "object": "Part", "frame": front(), "part": {"uid": uid}}),
    );
    assert!(why.contains("still loading into the drawing"), "{why}");
    let _ = std::fs::remove_dir_all(dir);
}

// -- a view shows one of its part's configurations ------------------

/// The part sent to a drawing's document as one of its configurations, as
/// the app sends it for a view that shows that one.
fn send_part_as(e: &mut Engine, part: DocId, drawing: DocId, configuration: Option<u64>) {
    let uid = e.docs[&part].uid.clone();
    let held = call(
        e,
        "drawing.part_held",
        json!({"doc": drawing, "uid": uid, "configuration": configuration}),
    );
    let (result, attachments) = e
        .handle(
            "part.result",
            json!({"doc": part, "have": held["versions"], "flats": true,
                   "configuration": configuration}),
        )
        .unwrap();
    let bytes: Vec<Vec<u8>> = attachments.into_iter().map(|(_, b)| b).collect();
    e.handle_with(
        "drawing.part_result",
        json!({"doc": drawing, "result": result}),
        bytes,
    )
    .unwrap();
}

/// How tall a projection from the front is.
fn tall(p: &ProjectResult) -> f64 {
    let ys: Vec<f64> = p
        .curves
        .iter()
        .flat_map(|c| samples(&c.curve))
        .map(|q| q[1])
        .collect();
    let lo = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    hi - lo
}

/// A drawing's document holds a part as each configuration its views show,
/// each apart: a view of one is that one whichever the part shows, none
/// named is the part's default, and a part closed is read from its file as
/// each.
#[test]
fn a_view_shows_the_configuration_it_names() {
    let dir = scratch("drawing-configurations");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plate");
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "t", "expression": "5"}),
    );
    let b = boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": b}));
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": b, "expressions": {"distance": "=t"},
               "call": got["call"]}),
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Thick"}),
    );
    let thick = t["part"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Thick")
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": thick, "variable": "t", "expression": "8"}),
    );
    // Thick shows

    let drawing = drawing_doc(&mut e);
    let uid = e.docs[&doc].uid.clone();
    send_part_as(&mut e, doc, drawing, None);
    send_part_as(&mut e, doc, drawing, Some(thick));
    let view = |e: &mut Engine, configuration: Option<u64>| {
        project_with(
            e,
            drawing,
            front(),
            json!({"part": {"uid": uid, "configuration": configuration}}),
        )
    };
    // none named: the part's default, though the part shows the other
    assert!((tall(&view(&mut e, None)) - 5.0).abs() < 1e-6);
    assert!((tall(&view(&mut e, Some(thick))) - 8.0).abs() < 1e-6);
    // one the drawing does not hold yet is not another's
    let why = refused(
        &mut e,
        "drawing.project",
        json!({"doc": drawing, "object": "Part", "frame": front(),
               "part": {"uid": uid, "configuration": 987654}}),
    );
    assert!(why.contains("still loading into the drawing"), "{why}");

    // the part saved and closed: each read from its file as itself
    let file = dir.join("Plate.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    send_part_as(&mut e, doc, drawing, None);
    send_part_as(&mut e, doc, drawing, Some(thick));
    call(&mut e, "doc.close", json!({"doc": doc}));
    call(
        &mut e,
        "drawing.part_closed",
        json!({"doc": drawing, "path": file, "uid": uid}),
    );
    let view = |e: &mut Engine, configuration: Option<u64>| {
        project_with(
            e,
            drawing,
            front(),
            json!({"part": {"path": file, "uid": uid, "configuration": configuration}}),
        )
    };
    assert!((tall(&view(&mut e, None)) - 5.0).abs() < 1e-6);
    assert!((tall(&view(&mut e, Some(thick))) - 8.0).abs() < 1e-6);
}
