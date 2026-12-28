//! What the view does every frame and on every pointer move, held to a
//! frame's share of the budget on generated parts:
//! a big part of hundreds of bodies with all of them selected or picked
//! by a tool, and a part of a hundred sketches. GPUI-free: what the
//! viewport runs before it renders (`viewport_scene::sync_frame`), and
//! the left pane's rows. Through the mock kernel, which builds no
//! solids: the part's mesh is generated and put in the scene as a
//! kernel's would be.

use crate::app_state::{AppState, OpenDocument};
use crate::feature_edit::{FeatureTool, Target};
use crate::feature_ops::{Op, OpKind};
use crate::files::tests::state;
use cad_core::document::{
    Body, BodyKind, Feature, FeatureBody, FeatureKind, ObjectStatus, ObjectSummary,
};
use cad_core::ids::{ElementName, ObjectName};
use cad_core::selection::SelectionItem;
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::methods::shape::{BodyElements, EdgeRange, FaceRange, MeshPiece};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, PointPos,
    SketchState,
};
use glam::DVec3;
use std::time::{Duration, Instant};

/// A generated part: bodies, faces a body, triangles a face.
#[derive(Clone, Copy)]
struct Size {
    bodies: usize,
    faces: usize,
    tris: usize,
}

/// The big part (as `make big-part`'s: ~290 bodies, ~2,900 faces,
/// ~780k triangles).
const BIG: Size = Size {
    bodies: 300,
    faces: 10,
    tris: 250,
};
/// A part of many small bodies.
const MANY: Size = Size {
    bodies: 2000,
    faces: 2,
    tris: 4,
};
/// Features, each making as many of the bodies.
const FEATURES: usize = 30;

/// A frame's share of the budget: a frame at 60 Hz is 16 ms, and the
/// view renders the scene after this, so the work before it gets a few.
const FRAME: Duration = Duration::from_millis(8 * crate::perf::TEST_ROOM);

fn body(i: usize) -> ObjectName {
    ObjectName(format!("Body{i:03}"))
}

fn feature(k: usize) -> ObjectName {
    ObjectName(format!("Feature{k:02}"))
}

/// `size`: its bodies of so many faces, each a strip of triangles,
/// two edges a face and eight vertices a body; each body a piece of its
/// own, as the kernel sends them, each face saying its body and feature.
fn big_shape(size: Size) -> TessellatedShape {
    let Size {
        bodies,
        faces,
        tris,
    } = size;
    let mut s = TessellatedShape::default();
    for b in 0..bodies {
        let (f0, e0, v0) = (
            s.result.faces.len() as u32,
            s.result.edges.len() as u32,
            s.vertex_positions.len() as u32,
        );
        let x = b as f32 * 12.0;
        for f in 0..faces {
            let first = s.positions.len() as u32;
            let z = f as f32;
            for k in 0..tris + 2 {
                s.positions
                    .push([x + (k / 2) as f32 * 0.04, (k % 2) as f32, z]);
                s.normals.push([0.0, 0.0, 1.0]);
            }
            let start = s.indices.len() as u32;
            for k in 0..tris as u32 {
                s.indices.extend([first + k, first + k + 1, first + k + 2]);
            }
            s.result.faces.push(FaceRange {
                element: ElementName(format!("Face{}", s.result.faces.len() + 1)),
                start,
                count: tris as u32 * 3,
                made_by: Some(feature(b * FEATURES / bodies)),
                opens: None,
                body: Some(body(b)),
                kind: None,
            });
            for e in 0..2 {
                let start = s.edge_positions.len() as u32;
                for k in 0..20 {
                    s.edge_positions.push([x + k as f32 * 0.25, e as f32, z]);
                }
                s.result.edges.push(EdgeRange {
                    element: ElementName(format!("Edge{}", s.result.edges.len() + 1)),
                    start,
                    count: 20,
                    made_by: None,
                    kind: None,
                });
            }
        }
        for v in 0..8 {
            s.vertex_positions.push([x + v as f32, 0.0, 0.0]);
        }
        let counts = [
            s.result.faces.len() as u32 - f0,
            s.result.edges.len() as u32 - e0,
            s.vertex_positions.len() as u32 - v0,
        ];
        s.result.bodies.push(BodyElements {
            body: Some(body(b)),
            faces: counts[0],
            edges: counts[1],
            vertices: counts[2],
        });
        s.result.pieces.push(MeshPiece {
            key: format!("{}:1", body(b)),
            counts,
            points: 0,
            faces: None,
            edges: None,
            bbox: None,
            at: None,
            body: None,
        });
    }
    s.result.vertex_count = s.vertex_positions.len() as u32;
    s.result.bbox = [[0.0; 3], [bodies as f64 * 12.0, 1.0, faces as f64]];
    s
}

/// A sketch of `n` lines end to end (a closed polygon), each fixed
/// horizontal or vertical and to the next by a coincidence.
fn polygon(n: usize) -> SketchState {
    let geometry = (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            let b = (i + 1) as f64 / n as f64 * std::f64::consts::TAU;
            GeometryItem {
                id: GeoId(i as i32),
                geometry: Geometry::Line {
                    start: [10.0 * a.cos(), 10.0 * a.sin()],
                    end: [10.0 * b.cos(), 10.0 * b.sin()],
                },
                construction: false,
            }
        })
        .collect();
    let c = |id: usize, kind, first: GeoRef, second: Option<GeoRef>| Constraint {
        id: ConstraintId(id as u32),
        kind,
        first,
        second,
        third: None,
        value: None,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    };
    let at = |i: usize, pos| GeoRef {
        geo: GeoId((i % n) as i32),
        pos,
    };
    let mut constraints = Vec::new();
    for i in 0..n {
        constraints.push(c(
            constraints.len() + 1,
            ConstraintKind::Coincident,
            at(i, PointPos::End),
            Some(at(i + 1, PointPos::Start)),
        ));
        constraints.push(c(
            constraints.len() + 1,
            if i % 2 == 0 {
                ConstraintKind::Horizontal
            } else {
                ConstraintKind::Vertical
            },
            at(i, PointPos::None),
            None,
        ));
    }
    SketchState {
        geometry,
        constraints,
        ..Default::default()
    }
}

/// The big part on the active document: its bodies, the features that
/// made them (each with `sketches / FEATURES` sketches of 20 lines under
/// it), the mesh in the scene and what each face is of.
fn big_part(s: &mut AppState, size: Size, sketches: usize) {
    let bodies = size.bodies;
    let d = s.active_mut().unwrap();
    let name = d.state.part.as_ref().unwrap().name.clone();
    let shape = big_shape(size);
    let mut features: Vec<Feature> = (0..FEATURES)
        .map(|k| Feature {
            uses: vec![],
            name: feature(k),
            label: format!("Boss-Extrude{}", k + 1),
            kind: FeatureKind::Extrude,
            status: ObjectStatus::Ok,
            suppressed: false,
            visible: true,
            children: vec![],
            bodies: vec![],
        })
        .collect();
    for k in 0..sketches {
        let sketch = ObjectName(format!("Sketch{}", k + 1));
        features[k % FEATURES].children.push(sketch.clone());
        d.state.objects.insert(
            sketch.clone(),
            ObjectSummary {
                name: sketch.clone(),
                label: sketch.to_string(),
                kind: FeatureKind::Sketch,
                visible: false,
                status: ObjectStatus::Ok,
                feature: Some(feature(k % FEATURES)),
                shape: false,
            },
        );
        let frame = [DVec3::new(0.0, 0.0, k as f64), DVec3::X, DVec3::Y, DVec3::Z];
        d.sketches.insert(sketch, (polygon(20), frame));
    }
    let part = d.state.part.as_mut().unwrap();
    part.tip = features.last().map(|f| f.name.clone());
    part.features = features;
    part.bodies = (0..bodies)
        .map(|b| Body {
            role: Default::default(),
            name: body(b),
            id: body(b),
            label: format!("Body {}", b + 1),
            kind: BodyKind::Solid,
            visible: true,
            material: None,
            finish: None,
            mass: None,
            sheet: None,
            from: None,
            made: None,
        })
        .collect();
    d.scene.upsert(&name, &shape);
    d.body_elements
        .insert(name.clone(), shape.result.bodies.clone());
    for f in &shape.result.faces {
        let key = (name.clone(), f.element.clone());
        d.face_makers
            .insert(key.clone(), f.made_by.clone().unwrap());
        d.face_bodies.insert(key, f.body.clone().unwrap());
    }
}

/// Every face of the part selected (every body's row in the Outliner).
fn select_all(d: &mut OpenDocument) {
    d.selection.items = d
        .face_bodies
        .keys()
        .map(|(o, e)| SelectionItem {
            object: o.clone(),
            element: Some(e.clone()),
        })
        .collect();
}

/// How long `f` takes the first time, and at best over `n` more: the
/// best of a few, as the machine may be busy with other work.
fn time(n: usize, mut f: impl FnMut()) -> (Duration, Duration) {
    let t = Instant::now();
    f();
    let first = t.elapsed();
    let mut best = Duration::MAX;
    for _ in 0..n {
        let t = Instant::now();
        f();
        best = best.min(t.elapsed());
    }
    (first, best)
}

/// What the viewport does to the scene before it renders a frame.
fn frame(s: &mut AppState) {
    let theme = s.theme.clone();
    let d = s.active_mut().unwrap();
    crate::viewport_scene::sync_frame(d, &theme, 1600.0, 1000.0);
}

/// A frame with every face of the big part selected (every body's row
/// in the Outliner) and a hundred sketches on it, and one with a feature
/// selected, its sketches shown faded: each sketch asked whether it
/// shows faded read the whole selection, 58 ms a frame here.
#[test]
fn a_frame_with_every_face_selected_and_a_hundred_sketches() {
    let mut s = state();
    big_part(&mut s, BIG, 100);
    let (_, idle) = time(3, || frame(&mut s));
    select_all(s.active_mut().unwrap());
    let (_, all) = time(3, || frame(&mut s));
    assert!(
        all < FRAME,
        "every face selected: {all:?} (nothing selected {idle:?})"
    );
    let d = s.active_mut().unwrap();
    d.selection.items = vec![SelectionItem {
        object: feature(3),
        element: None,
    }];
    let faded = d.faded_sketches().len();
    assert_eq!(faded, 100 / FEATURES + usize::from(3 < 100 % FEATURES));
    let (_, one) = time(3, || frame(&mut s));
    assert!(one < FRAME, "a feature selected: {one:?}");
}

/// The big part with a hundred sketches shown, nothing selected and then
/// every face: each sketch, each of its regions, curves and points asked
/// the whole selection whether it was in it, every frame (11-18 ms a
/// frame here with every face selected).
#[test]
fn a_frame_with_a_hundred_sketches_shown() {
    let mut s = state();
    big_part(&mut s, BIG, 100);
    let d = s.active_mut().unwrap();
    for o in d.state.objects.values_mut() {
        if o.kind == FeatureKind::Sketch {
            o.visible = true;
        }
    }
    let (_, idle) = time(3, || frame(&mut s));
    select_all(s.active_mut().unwrap());
    let (_, all) = time(3, || frame(&mut s));
    assert!(
        idle < FRAME / 2 && all < FRAME / 2,
        "nothing selected {idle:?}, every face {all:?}"
    );
}

/// A part of 2,000 bodies made by an Import whose row is open in the
/// tree: the tree's and the Outliner's rows, and a frame with every face
/// selected, in time with the bodies, not their square (each body's look
/// and whether it is a solid were found by a search of the bodies for
/// each, every frame, as was each of the Import's rows every render: 3
/// ms each here).
#[test]
fn a_frame_and_the_rows_of_two_thousand_bodies() {
    let mut s = state();
    big_part(&mut s, MANY, 0);
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_mut().unwrap();
    let import = &mut part.features[0];
    import.kind = FeatureKind::Import;
    import.bodies = part
        .bodies
        .iter()
        .map(|b| FeatureBody {
            id: b.id.clone(),
            label: b.label.clone(),
            kind: b.kind,
            ticked: true,
            shape: None,
        })
        .collect();
    let name = import.name.clone();
    d.expanded.insert(name);
    let mut rows = (0, 0);
    let (_, tree) = time(3, || rows.0 = crate::feature_tree::rows(&s).len());
    let (_, outliner) = time(3, || rows.1 = crate::feature_tree::outliner_rows(&s).len());
    // (the tree's three more: the part's own axes)
    assert_eq!(rows, (2038, 2001), "every body a row in each");
    let rows_budget = Duration::from_millis(2);
    assert!(
        tree < rows_budget && outliner < rows_budget,
        "the tree's rows {tree:?}, the Outliner's {outliner:?}"
    );
    select_all(s.active_mut().unwrap());
    let (_, all) = time(3, || frame(&mut s));
    // (5.8 ms before, the looks and solids alone)
    assert!(all < FRAME / 2, "a frame, every face selected: {all:?}");
}

/// Move/Copy on the big part: every body but one
/// picked, then the last; the frame that cuts them out of the part's
/// mesh, the one that cuts the one more, and the frames after, which
/// change nothing (each body was cut from the whole part on each pick, a
/// second and a half here, and every frame walked every body: 158 ms).
#[test]
fn move_on_the_big_part_cuts_each_body_once() {
    let mut s = state();
    big_part(&mut s, BIG, 0);
    frame(&mut s);
    let all: Vec<ObjectName> = (0..BIG.bodies).map(body).collect();
    let pick = |s: &mut AppState, bodies: &[ObjectName]| {
        let d = s.active_mut().unwrap();
        let t = d.feature_tool.as_mut().unwrap();
        if let Some(Op::Bodies(b)) = t.op.as_mut() {
            b.bodies = bodies.to_vec();
        }
    };
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    let mut t = FeatureTool::start_op(
        OpKind::MoveBodies,
        part,
        Target::Op,
        10.0,
        DVec3::ZERO,
        DVec3::Z,
    );
    if let Some(Op::Bodies(b)) = t.op.as_mut() {
        b.bodies = all[..BIG.bodies - 1].to_vec();
    }
    d.feature_tool = Some(t);
    let (first, steady) = time(3, || frame(&mut s));
    pick(&mut s, &all);
    let (more, _) = time(0, || frame(&mut s));
    let moved = |s: &AppState| {
        let d = s.active().unwrap();
        d.scene
            .objects
            .iter()
            .filter(|o| o.name.as_str().starts_with("cad-move:"))
            .count()
    };
    assert_eq!(moved(&s), BIG.bodies, "every body drawn moved");
    assert_eq!(
        crate::move_preview::hidden(s.active().unwrap()).len(),
        BIG.bodies
    );
    assert!(
        first < crate::perf::TEST_BUDGET,
        "the first pick's frame: {first:?}"
    );
    assert!(more < FRAME, "one more picked: {more:?}");
    assert!(steady < FRAME / 4, "a frame after: {steady:?}");
}

/// A Combine with every body of the big part picked lights them all: the triangles worked out once and kept, the same
/// fill frame after frame for the renderer to keep on the GPU, new when
/// the picks change (every triangle was copied and uploaded again each
/// frame: 44-57 ms a frame here before the upload).
#[test]
fn bodies_a_tool_lights_are_worked_out_once() {
    let mut s = state();
    big_part(&mut s, BIG, 0);
    frame(&mut s);
    let all: Vec<ObjectName> = (0..BIG.bodies).map(body).collect();
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    let mut t = FeatureTool::start_op(
        OpKind::Combine,
        part,
        Target::Op,
        0.0,
        DVec3::ZERO,
        DVec3::Z,
    );
    if let Some(Op::Bodies(b)) = t.op.as_mut() {
        b.bodies = all.clone();
    }
    // on its contract, as the app has it: its main body and the others
    crate::tool_bind::put_on(d, &mut t);
    d.feature_tool = Some(t);
    let kept = |s: &AppState| {
        // a fill for each input, in its own colour: the main body, the others
        let k = &s.active().unwrap().scene.kept_fills;
        assert_eq!(k.len(), 2, "the lit bodies, kept");
        (
            k.iter().map(|f| f.key).collect::<Vec<_>>(),
            k.iter().map(|f| f.fill.triangles.len()).sum::<usize>(),
        )
    };
    let (first, steady) = time(3, || frame(&mut s));
    let (key, triangles) = kept(&s);
    assert_eq!(triangles, BIG.bodies * BIG.faces * BIG.tris, "every body");
    assert!(
        first < crate::perf::TEST_BUDGET,
        "the frame that lights them: {first:?}"
    );
    assert!(steady < FRAME / 4, "a frame after: {steady:?}");
    frame(&mut s);
    assert_eq!(kept(&s).0, key, "the same fill while nothing changes");
    let d = s.active_mut().unwrap();
    let t = d.feature_tool.as_mut().unwrap();
    let n = t.contract.as_ref().unwrap().inputs.of("bodies").len();
    t.contract.as_mut().unwrap().remove("bodies", n - 1);
    frame(&mut s);
    let (again, fewer) = kept(&s);
    assert_ne!(again, key, "another fill once the picks change");
    assert_eq!(fewer, triangles - BIG.faces * BIG.tris);
    s.active_mut().unwrap().feature_tool = None;
    frame(&mut s);
    assert!(
        s.active().unwrap().scene.kept_fills.is_empty(),
        "the tool gone"
    );
}

/// Shift-click of a body's row adds its faces to the selection, or takes
/// them out when they all are in it, in time with the selection, not the
/// selection times the body (a search of the selection per face took 65
/// ms for a body of 500 faces onto 29,500).
#[test]
fn a_big_body_shift_clicked_onto_a_big_selection_is_quick() {
    let mut s = state();
    let d = s.active_mut().unwrap();
    let name = d.state.part.as_ref().unwrap().name.clone();
    let mut bodies = Vec::new();
    for b in 0..60 {
        bodies.push(Body {
            role: Default::default(),
            name: body(b),
            id: body(b),
            label: format!("Body {}", b + 1),
            kind: BodyKind::Solid,
            visible: true,
            material: None,
            finish: None,
            mass: None,
            sheet: None,
            from: None,
            made: None,
        });
        for f in 0..500 {
            d.face_bodies.insert(
                (
                    name.clone(),
                    ElementName(format!("Face{}", b * 500 + f + 1)),
                ),
                body(b),
            );
        }
    }
    d.state.part.as_mut().unwrap().bodies = bodies;
    d.selection.items = d
        .face_bodies
        .iter()
        .filter(|(_, b)| **b != body(59))
        .map(|((o, e), _)| SelectionItem {
            object: o.clone(),
            element: Some(e.clone()),
        })
        .collect();
    let click = |s: &mut AppState| {
        let t = Instant::now();
        s.run(
            "selection.body",
            serde_json::json!({ "body": body(59).to_string(), "extend": true }),
        );
        t.elapsed()
    };
    let on = click(&mut s);
    assert_eq!(s.active().unwrap().selection.items.len(), 30_000, "added");
    let off = click(&mut s);
    assert_eq!(
        s.active().unwrap().selection.items.len(),
        29_500,
        "taken out"
    );
    let budget = Duration::from_millis(20);
    assert!(on < budget && off < budget, "on {on:?}, off {off:?}");
}

/// Zoom to Selection on the big part, every face selected and then a
/// feature, at the first press after the part's mesh came (which makes its
/// boxes): a pass over the whole mesh for each face selected, each point's
/// face named anew to compare, held the window 143 s on `make big-part`'s
/// aircraft with every face selected, and 1.6 s with its Import feature
/// selected, every point against every face. It zooms to
/// the box round every point of what is selected.
#[test]
fn zoom_to_selection_on_the_big_part_is_quick() {
    let mut s = state();
    big_part(&mut s, BIG, 0);
    // the box round every point of the faces `of` takes, each looked at
    let every_point = |s: &AppState, of: &dyn Fn(&ElementName) -> bool| {
        let d = s.active().unwrap();
        let part = &d.state.part.as_ref().unwrap().name;
        let mesh = &d
            .scene
            .objects
            .iter()
            .find(|o| &o.name == part)
            .unwrap()
            .mesh;
        let points = mesh.positions.iter().zip(&mesh.pick_ids).filter(|(_, id)| {
            cad_render::PickId::decode(**id)
                .and_then(|p| p.element_name())
                .is_some_and(|e| of(&e))
        });
        let (lo, hi) = points.fold(
            (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)),
            |(lo, hi), (p, _)| {
                let p = DVec3::from_array(p.map(f64::from));
                (lo.min(p), hi.max(p))
            },
        );
        let mut want = d.camera_next();
        want.fit(lo, hi);
        want
    };
    let zoom = |s: &mut AppState| {
        let t = Instant::now();
        s.run("view.fit_selection", serde_json::json!({}));
        let took = t.elapsed();
        let d = s.active_mut().unwrap();
        let to = d.camera_next();
        d.anim = None;
        (took, to)
    };
    select_all(s.active_mut().unwrap());
    let faces = s.active().unwrap().selection.items.len();
    assert_eq!(faces, BIG.bodies * BIG.faces);
    let want = every_point(&s, &|_| true);
    let (all, to) = zoom(&mut s);
    assert!(
        to.target.distance(want.target) < 1e-3 && (to.distance - want.distance).abs() < 1e-3,
        "every face: {to:?}, not {want:?}"
    );
    let d = s.active_mut().unwrap();
    d.selection.items = vec![SelectionItem {
        object: feature(3),
        element: None,
    }];
    let made: std::collections::BTreeSet<ElementName> = d
        .faces_made_by(&feature(3))
        .map(|(_, f)| f.clone())
        .collect();
    assert_eq!(made.len(), BIG.bodies / FEATURES * BIG.faces);
    let want = every_point(&s, &|e| made.contains(e));
    let (one, to) = zoom(&mut s);
    assert!(
        to.target.distance(want.target) < 1e-3 && (to.distance - want.distance).abs() < 1e-3,
        "a feature: {to:?}, not {want:?}"
    );
    assert!(
        all < crate::perf::TEST_BUDGET && one < crate::perf::TEST_BUDGET,
        "{faces} faces selected: {all:?}; a feature: {one:?}"
    );
}

/// Zoom to Selection takes faces and whole things, never edges or vertices: with those alone it does not apply, so its
/// key does nothing and a picked edge's or vertex's menu leaves it out;
/// beside a face it zooms to the face alone. Move still measures an edge.
#[test]
fn zoom_to_selection_takes_no_edge_or_vertex() {
    let mut s = state();
    let small = Size {
        bodies: FEATURES,
        faces: 4,
        tris: 8,
    };
    big_part(&mut s, small, 1);
    let part = s
        .active()
        .unwrap()
        .state
        .part
        .as_ref()
        .unwrap()
        .name
        .clone();
    let item = |e: &str| SelectionItem {
        object: part.clone(),
        element: Some(ElementName(e.into())),
    };
    let applies = |s: &AppState| {
        let spec = s.commands.get("view.fit_selection").unwrap();
        spec.when.holds(&s.command_context())
    };
    let zoom = |s: &mut AppState| {
        let id = s.commands.get("view.fit_selection").unwrap().id;
        let done = s.execute_at(id, serde_json::Value::Null, Instant::now());
        let d = s.active_mut().unwrap();
        // where it is going, then back where it was for the next
        let to = d.anim.is_some().then(|| d.camera_next());
        d.anim = None;
        (done, to)
    };
    // the last body's, far from the first's Face1
    let (edge, vertex) = (
        format!("Edge{}", FEATURES * 4 * 2),
        format!("Vertex{}", FEATURES * 8),
    );
    let d = s.active_mut().unwrap();
    d.selection.items = vec![item(&edge), item(&vertex)];
    assert!(!applies(&s), "edges and vertices alone");
    let (done, to) = zoom(&mut s);
    assert_eq!(
        done,
        Err(cad_words::Text::verbatim(
            "Zoom to Selection is not available right now"
        ))
    );
    assert!(to.is_none(), "the view stays");
    // a picked edge's or vertex's menu: View has Normal To alone
    let view_in = |s: &AppState, object: &ObjectName, e: &str| -> Vec<String> {
        let pick = crate::app_state::ModelPick::Element(object.clone(), ElementName(e.into()));
        crate::menus::view_pick(s.active().unwrap(), &pick)
            .into_iter()
            .find_map(|m| match m {
                crate::menus::MenuEntry::Item(i) if i.label == "View" => Some(i.children),
                _ => None,
            })
            .unwrap()
            .into_iter()
            .filter_map(|m| match m {
                crate::menus::MenuEntry::Item(i) => Some(i.label),
                _ => None,
            })
            .collect()
    };
    let view_of = |s: &AppState, e: &str| view_in(s, &part, e);
    assert_eq!(view_of(&s, &edge), ["Normal To"]);
    assert_eq!(view_of(&s, &vertex), ["Normal To"]);
    assert_eq!(view_of(&s, "Face1"), ["Normal To", "Zoom to Selection"]);
    // a sketch's curve or region picked offers the sketch's menu, its View
    // as an edge's
    let sketch = ObjectName("Sketch1".into());
    assert_eq!(view_in(&s, &sketch, "Edge1"), ["Normal To"]);
    assert_eq!(view_in(&s, &sketch, "Region1"), ["Normal To"]);
    // beside a face: the face alone, though the edge is far outside it
    let d = s.active_mut().unwrap();
    let face_points = d.element_points(&part, &[ElementName("Face1".into())]);
    let edge_points = d.element_points(&part, &[ElementName(edge.clone())]);
    assert_eq!(
        (face_points.len(), edge_points.len()),
        (8, 8),
        "Move measures an edge too"
    );
    let far = face_points.iter().map(|p| p.x).fold(f64::MIN, f64::max);
    assert!(
        edge_points.iter().all(|p| p.x > far + 100.0),
        "{edge_points:?}"
    );
    d.selection.items = vec![item("Face1")];
    let (done, alone) = zoom(&mut s);
    assert_eq!(done, Ok(()));
    let d = s.active_mut().unwrap();
    d.selection.items = vec![item(&edge), item("Face1"), item(&vertex)];
    assert!(applies(&s), "a face among them");
    let (done, beside) = zoom(&mut s);
    assert_eq!(done, Ok(()));
    let (alone, beside) = (alone.unwrap(), beside.unwrap());
    assert!(
        alone.target.distance(beside.target) < 1e-9
            && (alone.distance - beside.distance).abs() < 1e-9,
        "{beside:?}, not {alone:?}"
    );
}

/// A feature of the big part opened for editing, built from `sketches`.
fn edit(s: &mut AppState, sketches: &[ObjectName], tool: &str, input: &str) {
    let d = s.active_mut().unwrap();
    let doc = d.id;
    let rows: Vec<serde_json::Value> = sketches
        .iter()
        .map(|n| serde_json::json!({ "object": n }))
        .collect();
    let mut call = serde_json::json!({"tool": tool, "version": 1});
    call["inputs"][input] = rows.into();
    let got = serde_json::from_value(serde_json::json!({
        "feature": feature(0),
        "label": "Boss-Extrude1",
        "call": call,
        "anchor": [0.0, 0.0, 0.0],
        "axis": [0.0, 0.0, 1.0],
    }))
    .unwrap();
    s.apply_reply(crate::app_state::KernelReply::FeatureLoaded {
        doc,
        got: Box::new(got),
    });
    s.tick(Instant::now());
    let d = s.active().unwrap();
    assert_eq!(
        d.pane_sketches.len(),
        sketches.len(),
        "their dimensions show"
    );
}

/// A feature of the big part edited, its sketch of a thousand lines and a
/// hundred dimensions: the edit opened, a frame by
/// what the sketch alone costs one, a tick, whether the sketch is in the view
/// (asked every render), a dimension opened, what the sketch was solved to
/// taken; and forty sketches', the pointer moved over them.
#[test]
fn a_sketch_of_a_hundred_dimensions_in_a_features_pane() {
    let mut s = state();
    big_part(&mut s, BIG, 100);
    let sketch = ObjectName("Sketch1".into());
    let mut big = polygon(1000);
    for i in 0..100 {
        big.constraints.push(Constraint {
            id: ConstraintId(3000 + i),
            kind: ConstraintKind::Distance,
            first: GeoRef {
                geo: GeoId(i as i32 * 10),
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: Some(1.0),
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
    }
    let d = s.active_mut().unwrap();
    let regions = cad_sketch::regions::Regions::find(&big);
    d.regions.insert(sketch.clone(), regions);
    d.sketches.get_mut(&sketch).unwrap().0 = big.clone();
    let budget = crate::perf::TEST_BUDGET;
    let start = Instant::now();
    edit(
        &mut s,
        std::slice::from_ref(&sketch),
        "feature.extrude",
        "profile",
    );
    let opened = start.elapsed();
    assert!(opened < budget, "the edit opened: {opened:?}");
    let (first, steady) = time(3, || frame(&mut s));
    let panes = std::mem::take(&mut s.active_mut().unwrap().pane_sketches);
    let (_, bare) = time(3, || frame(&mut s));
    s.active_mut().unwrap().pane_sketches = panes;
    assert!(
        first < budget && steady < bare + FRAME / 2,
        "a frame: {first:?}, {steady:?} (its curves alone {bare:?})"
    );
    let (_, tick) = time(3, || {
        s.tick(Instant::now());
    });
    assert!(tick < FRAME, "a tick: {tick:?}");
    let (_, asked) = time(3, || {
        s.active().unwrap().pane_out_of_view(1600.0, 1000.0);
    });
    assert!(asked < FRAME / 2, "whether it is in the view: {asked:?}");
    let args = serde_json::json!({"sketch": sketch, "constraint": 3050});
    let start = Instant::now();
    s.run("feature.edit_dimension", args);
    let field = start.elapsed();
    assert!(s.active().unwrap().pane_typing().is_some());
    assert!(field < FRAME, "a dimension opened: {field:?}");
    s.text_input("escape", None, false);
    let at = Instant::now();
    let reply = crate::app_state::pane_sketches::PaneReply {
        sketch: sketch.clone(),
        name: cad_words::StepName::plain("Edit Dimension"),
        then: crate::sketch_edit::AfterApply::Step,
        result: Ok(Box::new((
            cad_protocol::methods::sketch::ApplyResult {
                state: big.clone(),
                new_geometry: vec![],
                new_constraints: vec![],
            },
            cad_sketch::regions::Regions::find(&big),
        ))),
    };
    let made = at.elapsed();
    let doc = s.active().unwrap().id;
    let at = Instant::now();
    s.apply_reply(crate::app_state::KernelReply::PaneSketch {
        doc,
        reply: Box::new(reply),
    });
    s.tick(Instant::now());
    frame(&mut s);
    let taken = at.elapsed();
    assert!(
        taken < budget,
        "what it was solved to: {taken:?} (its regions, off the UI thread: {made:?})"
    );

    // forty sketches, the pointer over the view
    let mut s = state();
    big_part(&mut s, BIG, 100);
    let all: Vec<ObjectName> = (1..=40).map(|k| ObjectName(format!("Sketch{k}"))).collect();
    let d = s.active_mut().unwrap();
    for n in &all {
        let regions = cad_sketch::regions::Regions::find(&d.sketches[n].0);
        d.regions.insert(n.clone(), regions);
    }
    edit(&mut s, &all, "feature.loft", "profiles");
    let (_, moved) = time(3, || {
        for x in 0..10 {
            s.pane_point_at(Some((100.0 * x as f64, 500.0, 1600.0, 1000.0)));
        }
    });
    assert!(moved / 10 < FRAME / 2, "a pointer move: {:?}", moved / 10);
    let (first, steady) = time(3, || frame(&mut s));
    assert!(
        first < budget && steady < FRAME,
        "forty: {first:?}, {steady:?}"
    );
}

/// Whether Zoom to Selection takes the selection is part of the commands'
/// context, which reads every item of a selection of edges
/// alone and is asked once a render of the command bar: with every edge of
/// the big part selected, a small share of a frame.
#[test]
fn the_commands_context_with_every_edge_selected_is_quick() {
    let mut s = state();
    big_part(&mut s, BIG, 0);
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_ref().unwrap().name.clone();
    let edges = BIG.bodies * BIG.faces * 2;
    d.selection.items = (1..=edges)
        .map(|i| SelectionItem {
            object: part.clone(),
            element: Some(ElementName(format!("Edge{i}"))),
        })
        .collect();
    let t = Instant::now();
    let ctx = (0..20).map(|_| s.command_context()).last().unwrap();
    let took = t.elapsed() / 20;
    assert!(!ctx.zoomable_selection, "edges alone");
    assert_eq!(ctx.selection_count, edges);
    assert!(
        took < FRAME / 16,
        "{edges} edges selected: {took:?} a context"
    );
}

/// A key held over the big part: ⌘ over a face lights its
/// body, worked out as the pointer moves onto it, and the frame that lights
/// it; Alt asks the engine off the UI thread and lights nothing until it
/// answers. Each within a frame's share of the budget.
#[test]
fn a_held_keys_hover_on_the_big_part_is_quick() {
    use cad_tools::gesture::Keys;
    let mut s = state();
    big_part(&mut s, BIG, 0);
    let d = s.active().unwrap();
    let name = d.state.part.as_ref().unwrap().name.clone();
    let faces: Vec<ElementName> = s
        .active()
        .unwrap()
        .face_bodies
        .keys()
        .map(|(_, e)| e.clone())
        .take(40)
        .collect();
    let mut k = 0;
    let (first, best) = time(10, || {
        let d = s.active_mut().unwrap();
        d.hover_element = Some((name.clone(), faces[k % faces.len()].clone()));
        k += 1;
        s.gesture_hover(Keys::PRIMARY, None);
    });
    let d = s.active().unwrap();
    assert_eq!(d.hover_set.len(), BIG.faces, "a body's faces lit");
    let budget = FRAME;
    assert!(
        first < budget && best < budget,
        "first {first:?}, best {best:?}"
    );
    let (first, best) = time(5, || frame(&mut s));
    assert!(
        !s.active().unwrap().scene.preselected_set.is_empty(),
        "lit in the scene"
    );
    assert!(
        first < budget && best < budget,
        "frame: first {first:?}, best {best:?}"
    );
    // Alt over a face: asked, nothing lit yet, the window not held
    let (first, _) = time(0, || {
        s.gesture_hover(Keys::ALT, None);
    });
    assert!(first < budget, "{first:?}");
}
