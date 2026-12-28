//! Solid features as the app drives them: each tool's session replayed
//! through the protocol as `app_state` plays it: a transaction, the
//! feature made, updated at every pick, drag step or typed value, its
//! shapes asked again after each (`shape.tessellate`'s `tool`, `before`,
//! `result`, and `removed` where it cuts), then OK or Cancel, then Undo
//! and Redo. Every answer is the build just made, never an earlier one.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_occt::Kind;
use cad_protocol::sketch::Geometry;
use common::*;
use serde_json::{Value, json};

fn shape(e: &mut Engine, doc: DocId, object: &str, part: &str) -> Value {
    call(
        e,
        "shape.tessellate",
        json!({"doc": doc, "object": object, "part": part,
               "linear_deflection": 0.05, "angular_deflection": 15.0}),
    )
}

/// `[min, max]` of a mesh's bounds.
fn bounds(v: &Value) -> [[f64; 3]; 2] {
    serde_json::from_value(v["bbox"].clone()).unwrap()
}

fn faces(v: &Value) -> usize {
    v["faces"].as_array().map_or(0, Vec::len)
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn begin(e: &mut Engine, doc: DocId, name: &str) {
    call(
        e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": name}),
    );
}

fn commit(e: &mut Engine, doc: DocId) {
    call(e, "doc.transaction_commit", json!({"doc": doc}));
}

/// The feature made, built.
fn create(e: &mut Engine, doc: DocId, spec: Value) -> String {
    let r = call(e, "feature.create", json!({"doc": doc, "call": spec}));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    r["feature"].as_str().unwrap().to_owned()
}

/// The feature updated, built.
fn update(e: &mut Engine, doc: DocId, f: &str, spec: Value) -> Value {
    let r = call(
        e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": spec}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    r
}

/// The bodies at the bar, as the tree lists them: (name, id).
fn bodies(e: &mut Engine, doc: DocId) -> Vec<(String, String)> {
    tree(e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap().to_owned(),
                b["id"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// The part's face holding `p`, by its number on the part at the bar.
fn face_at(e: &Engine, doc: DocId, p: [f64; 3]) -> String {
    let all = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut n = 0;
    for b in all.iter() {
        for i in 1..=b.shape.faces.len() as u32 {
            let f = b.shape.topology.faces[i as usize - 1];
            if (0..3).any(|k| p[k] < f.low[k] - 1e-6 || p[k] > f.high[k] + 1e-6) {
                continue;
            }
            let face = b.shape.shape.sub_shape(Kind::Face, i).unwrap();
            if face.distances_of(&[p]).unwrap()[0] < 1e-6 {
                return format!("Face{}", n + i);
            }
        }
        n += b.shape.faces.len() as u32;
    }
    panic!("no face at {p:?}")
}

/// A sketch on `plane` of `geometry`, nothing to solve.
fn sketch_of(e: &mut Engine, doc: DocId, plane: &str, geometry: Vec<Geometry>) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": plane}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let ops: Vec<Value> = geometry
        .into_iter()
        .map(|g| json!({"op": "add_geometry", "geometry": g}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": ops}),
    );
    sketch
}

fn line(a: [f64; 2], b: [f64; 2]) -> Geometry {
    Geometry::Line { start: a, end: b }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<Geometry> {
    let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect()
}

fn undo_redo(e: &mut Engine, doc: DocId, before: &[(String, String)], after: &[(String, String)]) {
    call(e, "doc.undo", json!({"doc": doc}));
    assert_eq!(bodies(e, doc), before, "undone");
    call(e, "doc.redo", json!({"doc": doc}));
    assert_eq!(bodies(e, doc), after, "done again");
}

// ---- profiles: some of a sketch's regions, a body's flat face

/// The Extrude tool on some of a sketch's regions: a rectangle halved by a
/// line, the right half clicked, then the left too (one solid across
/// both, the line between them gone), the handle dragged, OK; Undo, Redo.
#[test]
fn an_extrude_of_regions_follows_each_region_picked_and_every_drag_step() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Regions");
    let mut g = rect(0.0, 0.0, 20.0, 10.0);
    g.push(line([10.0, 0.0], [10.0, 10.0]));
    let sketch = sketch_of(&mut e, doc, "XY", g);
    let spec = |regions: Value, length: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": profile_picks(&json!({"from": "sketch", "sketch": sketch, "regions": regions}))}, "params": {"distance": length}, "options": {"end": "blind"}});
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, spec(json!([[15.0, 5.0]]), 5.0));
    let tool = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(
        near(tool[0][0], 10.0, 1e-6) && near(tool[1][0], 20.0, 1e-6),
        "the right half: {tool:?}"
    );
    // the left half clicked too: one solid of both, six faces
    update(&mut e, doc, &f, spec(json!([[15.0, 5.0], [5.0, 5.0]]), 5.0));
    let tool = shape(&mut e, doc, &f, "tool");
    let b = bounds(&tool);
    assert!(
        near(b[0][0], 0.0, 1e-6) && near(b[1][0], 20.0, 1e-6),
        "{b:?}"
    );
    assert_eq!(faces(&tool), 6, "one box: the halves joined");
    for length in [8.0, 3.5, 12.25] {
        update(
            &mut e,
            doc,
            &f,
            spec(json!([[15.0, 5.0], [5.0, 5.0]]), length),
        );
        assert!(near(
            bounds(&shape(&mut e, doc, &f, "tool"))[1][2],
            length,
            1e-6
        ));
        assert!(near(
            bounds(&shape(&mut e, doc, &f, "result"))[1][2],
            length,
            1e-6
        ));
        assert_eq!(faces(&shape(&mut e, doc, &f, "before")), 0);
    }
    commit(&mut e, doc);
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 1);
    undo_redo(&mut e, doc, &[], &after);
    assert!(near(
        bounds(&shape(&mut e, doc, "Part", "result"))[1][2],
        12.25,
        1e-6
    ));
}

/// The Extrude tool on a body's flat face: a block's top clicked, the
/// handle dragged up and down (merged into the block at every step), a
/// cut back into it, Cancel; then OK on a boss; Undo, Redo.
#[test]
fn an_extrude_of_a_face_follows_every_drag_step_and_a_cut() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Face");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let top = face_at(&e, doc, [10.0, 5.0, 5.0]);
    let spec = |operation: &str, length: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": "Part", "element": top}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": operation}});
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, spec("add", 3.0));
    for length in [3.0, 7.5, 1.25, 4.0] {
        update(&mut e, doc, &f, spec("add", length));
        let tool = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(
            near(tool[0][2], 5.0, 1e-6) && near(tool[1][2], 5.0 + length, 1e-6),
            "{length}: {tool:?}"
        );
        let result = shape(&mut e, doc, &f, "result");
        assert!(near(bounds(&result)[1][2], 5.0 + length, 1e-6));
        assert_eq!(faces(&result), 6, "merged into the block: one box");
        assert!(near(
            bounds(&shape(&mut e, doc, &f, "before"))[1][2],
            5.0,
            1e-6
        ));
    }
    // a cut back into the block from its top
    update(&mut e, doc, &f, spec("cut", -2.0));
    let removed = bounds(&shape(&mut e, doc, &f, "removed"));
    assert!(
        near(removed[0][2], 3.0, 1e-6) && near(removed[1][2], 5.0, 1e-6),
        "{removed:?}"
    );
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    assert_eq!(bodies(&mut e, doc), before);
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, spec("add", 2.0));
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert!(
        got["call"]["inputs"]["profile"][0]["element"]
            .as_str()
            .is_some_and(|e| e.starts_with("Face")),
        "a face: {got}"
    );
    let after = bodies(&mut e, doc);
    undo_redo(&mut e, doc, &before, &after);
    assert!(near(
        bounds(&shape(&mut e, doc, "Part", "result"))[1][2],
        7.0,
        1e-6
    ));
}

// ---- an extrude's draft

/// The Extrude tool with a draft typed: out at 5°, 10°, 2.5° (the top
/// grows by the length times the angle's tangent each side), in at 5°
/// (its volume a frustum's), OK; Undo, Redo.
#[test]
fn a_drafted_extrudes_preview_follows_its_angle() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Draft");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 10.0, 10.0);
    let spec = |angle: f64, outward: bool| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 6.0, "draft": angle}, "options": {"end": "blind", "draft": true, "draft_outward": outward}});
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, spec(5.0, true));
    for angle in [5.0f64, 10.0, 2.5] {
        update(&mut e, doc, &f, spec(angle, true));
        let grow = 6.0 * angle.to_radians().tan();
        let tool = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(
            near(tool[0][0], -grow, 1e-6) && near(tool[1][0], 10.0 + grow, 1e-6),
            "{angle}°: {tool:?}"
        );
        assert!(near(
            bounds(&shape(&mut e, doc, &f, "result"))[1][0],
            10.0 + grow,
            1e-6
        ));
    }
    update(&mut e, doc, &f, spec(5.0, false));
    commit(&mut e, doc);
    let masses = call(&mut e, "part.mass_properties", json!({"doc": doc}));
    let top = 10.0 - 2.0 * 6.0 * 5.0f64.to_radians().tan();
    let frustum = 6.0 / 3.0 * (100.0 + top * top + 10.0 * top);
    let v = masses["bodies"][0]["volume"].as_f64().unwrap();
    assert!(near(v, frustum, 1e-6), "{v} {frustum}");
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["params"]["draft"], 5.0, "{got}");
    let after = bodies(&mut e, doc);
    undo_redo(&mut e, doc, &[], &after);
}

// ---- Offset From Surface on a curved face

/// The Extrude tool ending Offset From Surface at a cylinder's side: the
/// offset typed 2, 4, then past it by 1; each build's tool ends where the
/// cylinder offset by so much meets the profile's far corners.
#[test]
fn an_extrude_ending_offset_from_a_curved_face_follows_each_offset() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Offset");
    // a cylinder of radius 10 about the line x = 0, y = -30
    let disc = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::Circle {
            center: [0.0, -30.0],
            radius: 10.0,
        }],
    );
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": disc}]}, "params": {"distance": 20.0}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let side = face_at(&e, doc, [0.0, -20.0, 10.0]);
    // a 4 x 4 square on the front plane (y = 0), facing -y: toward it
    let square = sketch_of(&mut e, doc, "XZ", rect(-2.0, 6.0, 4.0, 4.0));
    let spec = |offset: f64, past: bool| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": square}], "end_face": [{"object": "Part", "element": side}]}, "params": {"offset": offset}, "options": {"end": "offset_from_surface", "offset_past": past, "operation": "add", "merge": false}});
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, spec(2.0, false));
    for (offset, past) in [(2.0, false), (4.0, false), (1.0, true)] {
        update(&mut e, doc, &f, spec(offset, past));
        let radius: f64 = 10.0 + if past { -offset } else { offset };
        // the far end: the offset cylinder where x = ±2
        let far = -30.0 + (radius * radius - 4.0).sqrt();
        let tool = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(
            near(tool[0][1], far, 1e-6) && near(tool[1][1], 0.0, 1e-6),
            "offset {offset} past {past}: {tool:?}"
        );
    }
    commit(&mut e, doc);
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 2);
    undo_redo(&mut e, doc, &after[..1], &after);
}

// ---- a mirror of several bodies apart

/// The Mirror tool on two bodies whose images stay apart: a new body each,
/// each with a name and an id of its own; the plane changed to the first
/// block's end face (its image merges into it, the other stays apart);
/// OK; a later feature picks an image by its id; Undo, Redo.
#[test]
fn a_mirror_of_bodies_apart_makes_a_body_each_with_a_name_of_its_own() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Mirror");
    let a = boss(&mut e, doc, 5.0, 0.0, 20.0, 10.0, 5.0);
    let b = boss(&mut e, doc, 30.0, 0.0, 10.0, 10.0, 8.0);
    let spec = |plane: Value| json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": a}, {"object": b}], "plane": [plane]}, "options": {"of": "bodies"}});
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Mirror");
    let f = create(
        &mut e,
        doc,
        spec(json!({"object": "YZ_Plane", "element": ""})),
    );
    let now = bodies(&mut e, doc);
    assert_eq!(now.len(), 4, "{now:?}");
    let mut names: Vec<&String> = now.iter().map(|(n, _)| n).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 4, "a name each: {now:?}");
    let result = bounds(&shape(&mut e, doc, &f, "result"));
    assert!(near(result[0][0], -40.0, 1e-6) && near(result[1][0], 40.0, 1e-6));
    // about the first block's end face, x = 5: its image merges into it
    let end = face_at(&e, doc, [5.0, 5.0, 2.5]);
    update(
        &mut e,
        doc,
        &f,
        spec(json!({"object": "Part", "element": end})),
    );
    assert_eq!(bodies(&mut e, doc).len(), 3);
    let result = bounds(&shape(&mut e, doc, &f, "result"));
    assert!(near(result[0][0], -30.0, 1e-6), "{result:?}");
    update(
        &mut e,
        doc,
        &f,
        spec(json!({"object": "YZ_Plane", "element": ""})),
    );
    commit(&mut e, doc);
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 4);
    // an image picked by its id in a later feature: a combine of the two
    // images, the first the main body
    let images: Vec<String> = after.iter().skip(2).map(|(_, id)| id.clone()).collect();
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.combine", "version": 1, "inputs": {"main": [{"object": images[0]}], "bodies": [{"object": images[1]}]}, "options": {"combine": "add"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    // the two images stand apart: added, they are still two solids, a body
    // each
    assert_eq!(bodies(&mut e, doc).len(), 4);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    undo_redo(&mut e, doc, &before, &after);
}

// ---- a chamfer's two distances, and its distance and angle

/// The volume of the part's one body.
fn volume(e: &mut Engine, doc: DocId) -> f64 {
    let m = call(e, "part.mass_properties", json!({"doc": doc}));
    m["bodies"][0]["volume"].as_f64().unwrap()
}

/// The Fillet tool as a chamfer on a block's top front edge: equal, then
/// two distances, then a distance and an angle, each typed; the size
/// dragged; OK; the spec read back as it was given; Undo, Redo.
#[test]
fn a_chamfers_preview_follows_its_type_and_sizes() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Chamfer");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let all = e.docs[&doc].bodies_at_bar().unwrap();
    let b = &all.0[0];
    let i = (1..=b.shape.edges.len())
        .find(|&i| {
            let x = b.shape.topology.edges[i - 1];
            (x.middle[0] - 10.0).abs() < 1e-9
                && x.middle[1].abs() < 1e-9
                && (x.middle[2] - 5.0).abs() < 1e-9
        })
        .unwrap();
    let edge = json!([{"object": "Part", "element": format!("Edge{i}")}]);
    let spec = |kind: &str, extra: Value, size: f64| {
        let mut s = json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": edge},
                           "params": {"size": size},
                           "options": {"type": "chamfer", "chamfer_type": kind}});
        for (k, v) in extra.as_object().unwrap() {
            s["params"][k] = v.clone();
        }
        s
    };
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Chamfer");
    let f = create(&mut e, doc, spec("equal", json!({}), 1.0));
    assert!(near(volume(&mut e, doc), 1000.0 - 0.5 * 20.0, 1e-9));
    update(
        &mut e,
        doc,
        &f,
        spec("two_distances", json!({"second": 2.0}), 1.0),
    );
    assert!(near(volume(&mut e, doc), 1000.0 - 0.5 * 2.0 * 20.0, 1e-9));
    // the other leg is the size times the angle's tangent
    for (size, angle) in [(2.0f64, 30.0f64), (1.5, 45.0), (1.0, 60.0)] {
        update(
            &mut e,
            doc,
            &f,
            spec("angle", json!({"angle": angle}), size),
        );
        let leg = size * angle.to_radians().tan();
        let v = volume(&mut e, doc);
        assert!(
            near(v, 1000.0 - 0.5 * size * leg * 20.0, 1e-9),
            "{size} {angle}: {v}"
        );
        assert!(near(
            bounds(&shape(&mut e, doc, &f, "before"))[1][2],
            5.0,
            1e-9
        ));
    }
    // the type says which other value it reads: a second distance kept
    // with an angle is not read (it was refused while a spec could send both)
    update(
        &mut e,
        doc,
        &f,
        spec("angle", json!({"second": 1.0, "angle": 60.0}), 1.0),
    );
    assert!(near(
        volume(&mut e, doc),
        1000.0 - 0.5 * 3.0f64.sqrt() * 20.0,
        1e-9
    ));
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["params"]["angle"], 60.0, "{got}");
    assert!(got["call"]["params"].get("second").is_none(), "{got}");
    let after = bodies(&mut e, doc);
    undo_redo(&mut e, doc, &before, &after);
    assert!(near(
        volume(&mut e, doc),
        1000.0 - 0.5 * 3.0f64.sqrt() * 20.0,
        1e-9
    ));
}

// ---- Shell and Draft

/// The Shell tool on a block: its top clicked, the walls dragged to 2,
/// 0.5, 1.5 (the cavity follows), the front face clicked on the shell's
/// own preview (found on the block as the face it was), outward on and
/// off; OK; the spec read back; Undo, Redo.
#[test]
fn a_shells_preview_follows_its_thickness_and_faces_picked_on_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Shell");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let top = face_at(&e, doc, [10.0, 5.0, 5.0]);
    let before = bodies(&mut e, doc);
    let spec = |faces: Value, t: f64, outward: bool| json!({"tool": "feature.shell", "version": 1, "inputs": {"faces": faces}, "params": {"thickness": t}, "options": {"walls": if outward { "outward" } else { "inward" }}});
    begin(&mut e, doc, "Shell");
    let one = json!([{"object": "Part", "element": top}]);
    let f = create(&mut e, doc, spec(one.clone(), 1.0, false));
    for t in [2.0f64, 0.5, 1.5] {
        update(&mut e, doc, &f, spec(one.clone(), t, false));
        let cavity = (20.0 - 2.0 * t) * (10.0 - 2.0 * t) * (5.0 - t);
        let v = volume(&mut e, doc);
        assert!(near(v, 1000.0 - cavity, 1e-6), "{t}: {v}");
        assert!(near(
            bounds(&shape(&mut e, doc, &f, "before"))[1][2],
            5.0,
            1e-9
        ));
        assert!(near(
            bounds(&shape(&mut e, doc, &f, "result"))[1][2],
            5.0,
            1e-9
        ));
    }
    // the front face clicked on the preview: named on the shell itself
    let all = e.docs[&doc].bodies_at_bar().unwrap();
    let front = (1..=all.0[0].shape.faces.len())
        .find(|&i| {
            let x = all.0[0].shape.topology.faces[i - 1];
            x.direction[1] < -0.5 && x.centre[1].abs() < 1e-9
        })
        .unwrap();
    let picked = json!([{"object": "Part", "element": top}, {"object": f, "element": format!("Face{front}")}]);
    let r = update(&mut e, doc, &f, spec(picked, 1.5, false));
    let open_two = (20.0 - 3.0) * (10.0 - 1.5) * (5.0 - 1.5);
    assert!(near(volume(&mut e, doc), 1000.0 - open_two, 1e-6));
    // the app keeps its picks as the answer names them: on the block,
    // the feature it builds on, which no later build renumbers
    let two: Value = r["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["element"].clone())
        .collect();
    assert_eq!(two.as_array().unwrap().len(), 2, "{r}");
    assert!(
        two.as_array()
            .unwrap()
            .iter()
            .all(|p| p["object"] != f.as_str()),
        "named on the block: {two}"
    );
    // outward: the block grows walls round it
    update(&mut e, doc, &f, spec(two.clone(), 1.0, true));
    let out = bounds(&shape(&mut e, doc, &f, "result"));
    assert!(near(out[1][0], 21.0, 1e-6), "{out:?}");
    update(&mut e, doc, &f, spec(two, 1.5, false));
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(
        got["call"]["inputs"]["faces"].as_array().unwrap().len(),
        2,
        "{got}"
    );
    assert_eq!(got["call"]["params"]["thickness"], 1.5);
    let after = bodies(&mut e, doc);
    undo_redo(&mut e, doc, &before, &after);
    assert!(near(volume(&mut e, doc), 1000.0 - open_two, 1e-6));
}

/// The Draft tool on a block's four sides about the top plane: the angle
/// typed 3, 7 (the bottom grows by the height times the tangent each way:
/// the sides lean out below the neutral plane), Reverse, the neutral plane
/// changed to the bottom face; OK; Undo, Redo.
#[test]
fn a_drafts_preview_follows_its_angle_direction_and_neutral_plane() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Draft");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let sides: Vec<Value> = [
        [10.0, 0.0, 2.5],
        [20.0, 5.0, 2.5],
        [10.0, 10.0, 2.5],
        [0.0, 5.0, 2.5],
    ]
    .iter()
    .map(|p| json!({"object": "Part", "element": face_at(&e, doc, *p)}))
    .collect();
    let bottom = json!({"object": "Part", "element": face_at(&e, doc, [10.0, 5.0, 0.0])});
    let top = json!({"object": "Part", "element": face_at(&e, doc, [10.0, 5.0, 5.0])});
    let before = bodies(&mut e, doc);
    let spec = |neutral: &Value, angle: f64, reversed: bool| json!({"tool": "feature.draft", "version": 1, "inputs": {"neutral": [neutral], "faces": sides}, "params": {"angle": if reversed { -angle } else { angle }}});
    begin(&mut e, doc, "Draft");
    let f = create(&mut e, doc, spec(&top, 3.0, false));
    for angle in [3.0f64, 7.0] {
        let r = update(&mut e, doc, &f, spec(&top, angle, false));
        assert!(r["pivot"].is_array(), "the hinge's point: {r}");
        // about the top: the bottom moves out by 5 tan a each way
        let grow = 5.0 * angle.to_radians().tan();
        let b = bounds(&shape(&mut e, doc, &f, "result"));
        assert!(
            near(b[0][0], -grow, 1e-6) && near(b[1][0], 20.0 + grow, 1e-6),
            "{angle}: {b:?}"
        );
    }
    // reversed: the bottom comes in, the box no wider than the top
    update(&mut e, doc, &f, spec(&top, 7.0, true));
    let b = bounds(&shape(&mut e, doc, &f, "result"));
    assert!(
        near(b[0][0], 0.0, 1e-6) && near(b[1][0], 20.0, 1e-6),
        "{b:?}"
    );
    // about the bottom face: its surface's normal pulls up, as FreeCAD's
    update(&mut e, doc, &f, spec(&bottom, 7.0, false));
    let v = volume(&mut e, doc);
    let a = 7.0f64.to_radians().tan();
    let want = 1000.0 - 60.0 * a * 12.5 + 4.0 * a * a * 125.0 / 3.0;
    assert!(near(v, want, 1e-6), "{v} {want}");
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["params"]["angle"], 7.0, "{got}");
    assert_eq!(got["call"]["inputs"]["faces"].as_array().unwrap().len(), 4);
    let after = bodies(&mut e, doc);
    undo_redo(&mut e, doc, &before, &after);
    assert!(near(volume(&mut e, doc), want, 1e-6));
}

// ---- Hole

/// The bores of holes `r` in radius and `depth` deep to the drill point's
/// shoulder (FreeCAD's 118° point beyond), each.
fn bore(r: f64, depth: f64) -> f64 {
    let tip = r * (31f64).to_radians().tan();
    std::f64::consts::PI * r * r * (depth + tip / 3.0)
}

/// The Hole tool on a block's top: two places clicked on it, the depth
/// dragged, the size and kind changed (its name following its size), a
/// third place clicked on the hole's own preview (found on the block),
/// through all; OK; the spec read back at the places given; Undo, Redo.
#[test]
fn a_holes_preview_follows_its_places_size_kind_and_depth() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Hole");
    boss(&mut e, doc, 0.0, 0.0, 60.0, 30.0, 10.0);
    let top = face_at(&e, doc, [30.0, 15.0, 10.0]);
    let block = 18000.0;
    let before = bodies(&mut e, doc);
    let spec = |face: Value, points: Value, kind: &str, size: &str, end: Value| {
        hole_call(
            &face,
            &points,
            json!({"hole": kind, "size": size, "fit": "normal"}),
            &end,
        )
    };
    let blind = |d: f64| json!({"end": "blind", "depth": d});
    let face = json!({"object": "Part", "element": top});
    let two = json!([[10.0, 15.0, 10.0], [50.0, 15.0, 10.0]]);
    begin(&mut e, doc, "Hole");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": spec(face.clone(), two.clone(), "simple", "M6", blind(5.0))}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    let f = made["feature"].as_str().unwrap().to_owned();
    // its handle at the first place, pointing down into the block
    assert_eq!(made["anchor"], json!([10.0, 15.0, 10.0]), "{made}");
    assert!(
        near(made["axis"][2].as_f64().unwrap(), -1.0, 1e-12),
        "{made}"
    );
    assert!(near(
        volume(&mut e, doc),
        block - 2.0 * bore(3.3, 5.0),
        1e-6
    ));
    for depth in [2.0, 7.5, 4.0] {
        update(
            &mut e,
            doc,
            &f,
            spec(face.clone(), two.clone(), "simple", "M6", blind(depth)),
        );
        let v = volume(&mut e, doc);
        assert!(
            near(v, block - 2.0 * bore(3.3, depth), 1e-6),
            "{depth}: {v}"
        );
        // what it takes: the two bores, down from the top
        let removed = bounds(&shape(&mut e, doc, &f, "removed"));
        let tip = 3.3 * (31f64).to_radians().tan();
        assert!(
            near(removed[0][2], 10.0 - depth - tip, 1e-6),
            "{depth}: {removed:?}"
        );
        assert!(near(removed[0][0], 10.0 - 3.3, 1e-6), "{removed:?}");
        assert!(near(removed[1][0], 50.0 + 3.3, 1e-6), "{removed:?}");
        assert!(near(
            bounds(&shape(&mut e, doc, &f, "before"))[1][2],
            10.0,
            1e-9
        ));
        assert!(faces(&shape(&mut e, doc, &f, "tool")) > 0);
    }
    // M8: 9 mm, its name following
    update(
        &mut e,
        doc,
        &f,
        spec(face.clone(), two.clone(), "simple", "M8", blind(4.0)),
    );
    assert!(near(
        volume(&mut e, doc),
        block - 2.0 * bore(4.5, 4.0),
        1e-6
    ));
    let t = tree(&mut e, doc);
    assert_eq!(
        t["objects"][f.as_str()]["label"],
        "M8 Clearance Hole1",
        "{t}"
    );
    // a third place clicked on the hole's own preview
    let preview_top = {
        let all = e.docs[&doc].bodies_at_bar().unwrap();
        let b = &all.0[0];
        (1..=b.shape.faces.len())
            .find(|&i| {
                let x = b.shape.topology.faces[i - 1];
                x.surface == 0 && x.direction[2] > 0.5 && (x.centre[2] - 10.0).abs() < 1e-9
            })
            .unwrap()
    };
    let three = json!([[10.0, 15.0, 10.0], [50.0, 15.0, 10.0], [30.0, 15.0, 10.0]]);
    let on_preview = json!({"object": f, "element": format!("Face{preview_top}")});
    update(
        &mut e,
        doc,
        &f,
        spec(
            on_preview,
            three.clone(),
            "counterbore",
            "M6",
            json!({"end": "through_all"}),
        ),
    );
    // ISO 4762's counterbore for M6: 11 across, 6.4 deep, over the 6.6 hole
    let cb = std::f64::consts::PI * (5.5f64 * 5.5 * 6.4 + 3.3 * 3.3 * 3.6);
    let v = volume(&mut e, doc);
    assert!(near(v, block - 3.0 * cb, 1e-6), "{v}");
    let t = tree(&mut e, doc);
    assert_eq!(t["objects"][f.as_str()]["label"], "M6 Counterbore1", "{t}");
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    let positions = got["call"]["inputs"]["positions"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        positions.iter().all(|p| p["object"] == "Extrude"
            && p["element"].as_str().is_some_and(|e| e.starts_with("Face"))),
        "each place on a face of the part: {got}"
    );
    let back: Vec<[f64; 3]> = positions
        .iter()
        .map(|p| serde_json::from_value(p["at"].clone()).unwrap())
        .collect();
    let given: Vec<[f64; 3]> = serde_json::from_value(three).unwrap();
    assert_eq!(back.len(), 3);
    for (a, b) in back.iter().zip(&given) {
        assert!((0..3).all(|k| near(a[k], b[k], 1e-9)), "{back:?}");
    }
    assert_eq!(got["call"]["options"]["hole"], "counterbore");
    assert_eq!(got["call"]["options"]["end"], "through_all");
    let after = bodies(&mut e, doc);
    undo_redo(&mut e, doc, &before, &after);
    assert!(near(volume(&mut e, doc), block - 3.0 * cb, 1e-6));
}

/// Holes placed by a sketch under the block: its point and its circle's
/// centre (not its construction point) drilled up into it, the way the
/// only material is; a sketch whose holes miss the block refused, saying
/// so, the part as it was.
#[test]
fn a_holes_sketch_places_it_and_the_drill_goes_into_the_body() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Hole");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 10.0);
    let made = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": [
            {"op": "add_geometry", "geometry": {"type": "point", "at": [10.0, 10.0]}},
            {"op": "add_geometry", "geometry": {"type": "circle", "center": [30.0, 10.0], "radius": 2.0}},
            {"op": "add_geometry", "geometry": {"type": "point", "at": [20.0, 15.0]}, "construction": true}
        ]}),
    );
    let spec = |depth: f64| json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": sketch}]}, "params": {"depth": depth}, "options": {"hole": "tapped", "size": "M5", "end": "blind"}});
    begin(&mut e, doc, "Hole");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": spec(6.0)}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    let f = made["feature"].as_str().unwrap().to_owned();
    // up from under the block: the tap drill, 4.2
    assert!(
        near(made["axis"][2].as_f64().unwrap(), 1.0, 1e-12),
        "{made}"
    );
    assert!(near(
        volume(&mut e, doc),
        8000.0 - 2.0 * bore(2.1, 6.0),
        1e-6
    ));
    let removed = bounds(&shape(&mut e, doc, &f, "removed"));
    assert!(
        near(removed[0][2], 0.0, 1e-9) && removed[1][2] > 6.0,
        "{removed:?}"
    );
    commit(&mut e, doc);
    let t = tree(&mut e, doc);
    assert_eq!(
        t["objects"][f.as_str()]["label"],
        "M5x0.8 Tapped Hole1",
        "{t}"
    );
    // the sketch moved off the block: nothing under its first place
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Move", "ops": [
            {"op": "set_geometry", "geo": 0, "geometry": {"type": "point", "at": [60.0, 10.0]}}
        ]}),
    );
    let s = status_of(&tree(&mut e, doc), &f);
    assert!(
        text_of(&s["message"])
            .unwrap_or("")
            .contains("No solid body is under the holes"),
        "{s}"
    );
}

// ---- Linear Pattern and Circular Pattern

/// The Linear Pattern tool on a hole in a plate: the count and spacing
/// dragged (each step the plate less that many bores, what it takes and
/// its copies the build's own), a second direction, an instance skipped;
/// OK; the spec read back; Undo, Redo.
#[test]
fn a_linear_pattern_of_a_hole_follows_its_count_spacing_and_skips() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Pattern");
    boss(&mut e, doc, 0.0, 0.0, 80.0, 40.0, 10.0);
    let top = face_at(&e, doc, [40.0, 20.0, 10.0]);
    let hole = create(
        &mut e,
        doc,
        json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": "Part", "element": top, "at": [10.0, 10.0, 10.0]}]}, "options": {"size": "M6", "end": "through_all"}}),
    );
    let one = std::f64::consts::PI * 3.3 * 3.3 * 10.0;
    let block = 80.0 * 40.0 * 10.0;
    assert!(near(volume(&mut e, doc), block - one, 1e-6));
    let before = bodies(&mut e, doc);
    let spec = |n1: u32, s1: f64, second: Option<(u32, f64)>, skip: Value| {
        let mut s = json!({"tool": "feature.linear_pattern", "version": 1, "inputs": {"features": [{"object": hole}], "direction": [{"object": "X_Axis", "element": ""}], "skip": skips(&skip, false)}, "params": {"spacing": s1, "count": n1}, "options": {"of": "features"}});
        if let Some((n2, s2)) = second {
            s["options"]["second"] = json!(true);
            pattern_way(
                &mut s,
                &json!({"direction": {"object": "Y_Axis", "element": ""}, "spacing": s2, "count": n2}),
                ["direction2", "spacing2", "count2"],
            );
        }
        s
    };
    begin(&mut e, doc, "Linear Pattern");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": spec(2, 15.0, None, json!([]))}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    assert_eq!(made["operation"], "cut", "{made}");
    let f = made["feature"].as_str().unwrap().to_owned();
    for (n, s) in [(3u32, 15.0f64), (5, 12.0), (4, 20.0), (6, 11.5)] {
        update(&mut e, doc, &f, spec(n, s, None, json!([])));
        let v = volume(&mut e, doc);
        assert!(near(v, block - f64::from(n) * one, 1e-6), "{n} at {s}: {v}");
        let removed = bounds(&shape(&mut e, doc, &f, "removed"));
        let last = 10.0 + f64::from(n - 1) * s;
        assert!(
            near(removed[1][0], last + 3.3, 1e-6),
            "{n} at {s}: {removed:?}"
        );
        assert!(
            near(removed[0][0], 10.0 + s - 3.3, 1e-6),
            "the seed is not a copy: {removed:?}"
        );
        let tool = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(near(tool[1][0], last + 3.3, 1e-6), "{tool:?}");
    }
    // two rows, the middle of the second skipped
    let r = update(
        &mut e,
        doc,
        &f,
        spec(3, 20.0, Some((2, 15.0)), json!([[1, 1]])),
    );
    assert_eq!(
        r["refs"].as_array().map(Vec::len),
        Some(2),
        "a handle each way: {r}"
    );
    let v = volume(&mut e, doc);
    assert!(near(v, block - 5.0 * one, 1e-6), "{v}");
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["params"]["count"], 3.0, "{got}");
    assert_eq!(
        got["call"]["inputs"]["direction2"][0]["object"], "Y_Axis",
        "{got}"
    );
    assert_eq!(got["call"]["inputs"]["skip"][0]["element"], "1,1", "{got}");
    assert_eq!(
        got["call"]["inputs"]["features"],
        json!([{"object": hole}]),
        "{got}"
    );
    let after = bodies(&mut e, doc);
    undo_redo(&mut e, doc, &before, &after);
    assert!(near(volume(&mut e, doc), block - 5.0 * one, 1e-6));
}

/// The Circular Pattern tool on a body: four copies of a pin round the Z
/// axis, each a body of its own named apart, a copy skipped and back, the
/// turn reversed; OK; Undo, Redo.
#[test]
fn a_circular_pattern_of_a_body_makes_a_body_of_each_copy() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Pattern");
    let pin = boss(&mut e, doc, 20.0, -2.0, 4.0, 4.0, 10.0);
    let before = bodies(&mut e, doc);
    let spec = |count: u32, skip: Value, reversed: bool| json!({"tool": "feature.circular_pattern", "version": 1, "inputs": {"bodies": [{"object": pin}], "axis": [{"object": "Z_Axis", "element": ""}], "skip": skips(&skip, true)}, "params": {"count": count, "angle": if reversed { -360.0 } else { 360.0 }}, "options": {"of": "bodies"}});
    begin(&mut e, doc, "Circular Pattern");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": spec(4, json!([]), false)}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    assert!(
        made.get("operation").is_none() || made["operation"].is_null(),
        "{made}"
    );
    let f = made["feature"].as_str().unwrap().to_owned();
    let names: Vec<String> = bodies(&mut e, doc).into_iter().map(|(_, id)| id).collect();
    assert_eq!(names.len(), 4, "{names:?}");
    let unique: std::collections::BTreeSet<&String> = names.iter().collect();
    assert_eq!(unique.len(), 4, "each body a name of its own: {names:?}");
    // the copy a quarter turn round sits over the y axis, the next past
    // the axis; the copies are bodies, no tool of the pattern's own
    let all = bounds(&shape(&mut e, doc, &f, "result"));
    assert!(
        near(all[1][1], 24.0, 1e-6) && near(all[0][0], -24.0, 1e-6),
        "{all:?}"
    );
    update(&mut e, doc, &f, spec(4, json!([2]), false));
    assert_eq!(bodies(&mut e, doc).len(), 3);
    update(&mut e, doc, &f, spec(4, json!([]), true));
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 4);
    // the copies keep their ids when one is skipped and back
    assert_eq!(
        after.iter().map(|(_, id)| id.clone()).collect::<Vec<_>>(),
        names,
        "the same bodies"
    );
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(
        got["call"]["inputs"]["axis"][0]["object"], "Z_Axis",
        "{got}"
    );
    assert!(
        got["call"]["params"]["angle"]
            .as_f64()
            .is_some_and(|a| a < 0.0),
        "reversed, its angle's sign: {got}"
    );
    undo_redo(&mut e, doc, &before, &after);
}

// ---- Delete Body and Move/Copy Bodies

/// The Delete Body tool: one of two bodies picked (the other's a body of
/// its own), what it takes shown faint, the part listing it as removed;
/// OK; the spec read back; Undo, Redo.
#[test]
fn a_delete_body_takes_its_body_out_and_lists_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Delete");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let sketch = rectangle(&mut e, doc, 30.0, 0.0, 6.0, 4.0);
    let other = create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 3.0}, "options": {"end": "blind", "operation": "add", "merge": false}}),
    );
    let before = bodies(&mut e, doc);
    assert_eq!(before.len(), 2, "{before:?}");
    begin(&mut e, doc, "Delete Body");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": tool_call("feature.delete_body", json!({"bodies": wholes(&[&other])}), json!({}), json!({}))}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    let f = made["feature"].as_str().unwrap().to_owned();
    assert_eq!(made["refs"][0]["label"], "Boss-Extrude2", "{made}");
    let removed = bounds(&shape(&mut e, doc, &f, "removed"));
    assert!(
        near(removed[0][0], 30.0, 1e-9) && near(removed[1][2], 3.0, 1e-9),
        "{removed:?}"
    );
    commit(&mut e, doc);
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 1, "{after:?}");
    let t = tree(&mut e, doc);
    assert_eq!(t["part"]["removed"][0]["by"], f.as_str(), "{t}");
    assert_eq!(t["part"]["removed"][0]["label"], "Boss-Extrude2", "{t}");
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(
        got["call"]["inputs"]["bodies"],
        json!([{"object": other}]),
        "{got}"
    );
    undo_redo(&mut e, doc, &before, &after);
}

/// The Move/Copy Bodies tool on a block: moved by ΔX, then along an edge,
/// turned about Z, from one vertex to another; then copied three times
/// (each copy a body, the block where it was); OK; Undo, Redo.
#[test]
fn a_move_follows_each_way_it_moves_and_its_copies_are_bodies() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Move");
    let block = boss(&mut e, doc, 0.0, 0.0, 10.0, 4.0, 2.0);
    let before = bodies(&mut e, doc);
    let x_edge = {
        let all = e.docs[&doc].bodies_at_bar().unwrap();
        let b = &all.0[0];
        let i = (1..=b.shape.edges.len())
            .find(|&i| b.shape.topology.edges[i - 1].middle == [5.0, 0.0, 0.0])
            .unwrap();
        format!("Edge{i}")
    };
    let corner = {
        let all = e.docs[&doc].bodies_at_bar().unwrap();
        let b = &all.0[0];
        (1..=b.shape.vertices.len())
            .find(|&i| b.shape.topology.vertices[i - 1] == [10.0, 4.0, 2.0])
            .unwrap()
    };
    let spec = |extra: Value| move_call(json!([{ "object": block }]), &extra);
    begin(&mut e, doc, "Move/Copy Bodies");
    let f = create(
        &mut e,
        doc,
        spec(json!({"how": "translate", "translate": [5.0, 0.0, 0.0]})),
    );
    let b = |e: &mut Engine| bounds(&shape(e, doc, "Part", "result"));
    assert!(near(b(&mut e)[0][0], 5.0, 1e-9), "{:?}", b(&mut e));
    for dx in [7.5, -3.0, 12.0] {
        update(
            &mut e,
            doc,
            &f,
            spec(json!({"how": "translate", "translate": [dx, 1.0, 0.0]})),
        );
        let got = b(&mut e);
        assert!(
            near(got[0][0], dx, 1e-9) && near(got[0][1], 1.0, 1e-9),
            "{dx}: {got:?}"
        );
    }
    let r = update(
        &mut e,
        doc,
        &f,
        spec(
            json!({"how": "along", "along": {"object": "Part", "element": x_edge}, "distance": 6.0}),
        ),
    );
    assert!(r["axis"].is_array(), "an arrow along it: {r}");
    assert!(near(b(&mut e)[0][0], 6.0, 1e-9), "{:?}", b(&mut e));
    // about Z through the block's middle (Pivot Bbox, the default now), then through the origin
    let r = update(
        &mut e,
        doc,
        &f,
        spec(json!({"how": "rotate", "about": "z", "angle": 90.0})),
    );
    assert!(r["pivot"].is_array(), "{r}");
    let got = b(&mut e);
    assert!(
        near(got[0][0], 3.0, 1e-9) && near(got[0][1], -3.0, 1e-9) && near(got[1][1], 7.0, 1e-9),
        "{got:?}"
    );
    update(
        &mut e,
        doc,
        &f,
        spec(json!({"how": "rotate", "about": "z", "angle": 90.0, "pivot": "origin"})),
    );
    let got = b(&mut e);
    assert!(
        near(got[0][0], -4.0, 1e-9) && near(got[1][1], 10.0, 1e-9),
        "{got:?}"
    );
    update(
        &mut e,
        doc,
        &f,
        spec(
            json!({"how": "point_to_point", "from": {"object": "Part", "element": format!("Vertex{corner}")},
                    "to": {"object": "Origin001", "element": ""}}),
        ),
    );
    let got = b(&mut e);
    assert!(
        near(got[1][0], 0.0, 1e-9) && near(got[1][2], 0.0, 1e-9),
        "{got:?}"
    );
    // copies: the block stays, three bodies beside it
    update(
        &mut e,
        doc,
        &f,
        spec(json!({"how": "translate", "translate": [0.0, 0.0, 5.0], "copy": true, "count": 3})),
    );
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 4, "{after:?}");
    assert!(near(b(&mut e)[1][2], 17.0, 1e-9), "{:?}", b(&mut e));
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["params"]["count"], 3.0, "{got}");
    assert_eq!(got["call"]["options"]["how"], "translate", "{got}");
    undo_redo(&mut e, doc, &before, &after);
}

/// A part of every new feature (a hole on a face, its pattern, a shell, a
/// draft, a body moved and copied, one deleted) saves and opens as it was:
/// the same bodies and volumes, each feature's spec read back the same.
#[test]
fn a_part_of_the_new_features_saves_and_opens_as_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Every");
    boss(&mut e, doc, 0.0, 0.0, 60.0, 30.0, 10.0);
    let top = face_at(&e, doc, [30.0, 15.0, 10.0]);
    let hole = create(
        &mut e,
        doc,
        json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": "Part", "element": top, "at": [10.0, 15.0, 10.0]}]}, "options": {"hole": "countersink", "size": "M5", "end": "through_all"}}),
    );
    let pattern = create(
        &mut e,
        doc,
        json!({"tool": "feature.linear_pattern", "version": 1, "inputs": {"features": [{"object": hole}], "direction": [{"object": "X_Axis", "element": ""}]}, "params": {"spacing": 12.0, "count": 4}, "options": {"of": "features"}}),
    );
    let side = face_at(&e, doc, [30.0, 0.0, 5.0]);
    let draft = create(
        &mut e,
        doc,
        json!({"tool": "feature.draft", "version": 1, "inputs": {"neutral": [{"object": "XY_Plane", "element": ""}], "faces": [{"object": "Part", "element": side}]}, "params": {"angle": 3.0}}),
    );
    let sketch = rectangle(&mut e, doc, 80.0, 0.0, 6.0, 4.0);
    let other = create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 3.0}, "options": {"end": "blind", "operation": "add", "merge": false}}),
    );
    let mv = create(
        &mut e,
        doc,
        json!({"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": other}]}, "params": {"angle": 30.0, "count": 2}, "options": {"how": "rotate", "about": "z", "copy": true}}),
    );
    let delete = create(
        &mut e,
        doc,
        tool_call(
            "feature.delete_body",
            json!({"bodies": wholes(&[&other])}),
            json!({}),
            json!({}),
        ),
    );
    let made = volumes(&e, doc);
    assert_eq!(made.len(), 3, "the plate and two copies: {made:?}");
    let specs: Vec<Value> = [&hole, &pattern, &draft, &mv, &delete]
        .iter()
        .map(|f| call(&mut e, "feature.get", json!({"doc": doc, "feature": f}))["call"].clone())
        .collect();
    let dir = scratch("every-feature");
    let file = dir.join("Every.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut again = Engine::new(0);
    let info = call(&mut again, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    assert_eq!(volumes(&again, opened), made);
    for (f, want) in [&hole, &pattern, &draft, &mv, &delete].iter().zip(&specs) {
        let got = call(
            &mut again,
            "feature.get",
            json!({"doc": opened, "feature": f}),
        );
        assert_eq!(&got["call"], want, "{f}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A mirrored body's flat faces read out of it: its
/// top as an extrude's profile rises off it, not into it, and holes put on
/// its top drill down into it where they were clicked.
#[test]
fn a_mirrored_bodys_faces_face_out_of_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Mirrored");
    let a = boss(&mut e, doc, 5.0, 0.0, 10.0, 6.0, 4.0);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": a}], "plane": [{"object": "YZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
    );
    // the image's top: x -15..-5, z = 4
    let top = face_at(&e, doc, [-10.0, 3.0, 4.0]);
    let f = create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": "Part", "element": top}]}, "params": {"distance": 3.0}, "options": {"end": "blind", "operation": "add", "merge": false}}),
    );
    let tool = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(
        near(tool[0][2], 4.0, 1e-9) && near(tool[1][2], 7.0, 1e-9),
        "{tool:?}"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let top = face_at(&e, doc, [-10.0, 3.0, 4.0]);
    let h = create(
        &mut e,
        doc,
        json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": "Part", "element": top, "at": [-12.0, 3.0, 4.0]}]}, "params": {"depth": 2.0}, "options": {"size": "M3", "end": "blind"}}),
    );
    let removed = bounds(&shape(&mut e, doc, &h, "removed"));
    assert!(
        near(removed[1][2], 4.0, 1e-9) && removed[0][2] < 2.0,
        "{removed:?}"
    );
    assert!(
        near(0.5 * (removed[0][0] + removed[1][0]), -12.0, 1e-9),
        "{removed:?}"
    );
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": h}));
    let p: Vec<[f64; 3]> = got["call"]["inputs"]["positions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| serde_json::from_value(p["at"].clone()).unwrap())
        .collect();
    assert!(
        (0..3).all(|k| near(p[0][k], [-12.0, 3.0, 4.0][k], 1e-9)),
        "{p:?}"
    );
}
