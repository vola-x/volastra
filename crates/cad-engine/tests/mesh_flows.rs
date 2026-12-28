//! The meshes the app is sent, as the app asks for them (family 7). The
//! engine's meshes were held to
//! FreeCAD's, shape by shape, while a feature's preview stood still in the app,
//! because the cache named a feature's own shape by its object and not by its
//! build. So here the app's own client is the test's: a
//! `MeshCache` that tells the engine which pieces it has (`have`) and puts the
//! reply together as `KernelClient::shape_tessellate` does, asking every kind
//! of piece (the part's bodies, a feature's bodies before and after it, its
//! own shape, what a cut takes away, a sketch's curves) across edits, drags,
//! undo and redo, tolerance changes, the rollback bar, two documents, a file
//! saved and opened, and 4,000 meshes more than the engine keeps. Every answer is
//! held to the shapes the engine holds at that moment, meshed directly; and a
//! key, wherever it is seen, always names the same mesh.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_engine::part::Upto;
use cad_features::{BodyMesh, Built, mesh_bodies};
use cad_kernel::meshes::MeshCache;
use cad_occt::Cancel;
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::methods::shape::TessellateResult;
use cad_topo::NamedShape;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// What the app holds after one request.
struct Shown {
    shape: TessellatedShape,
    /// Pieces that came with their data.
    sent: usize,
    /// Their keys, in order (none for a shape that comes whole).
    keys: Vec<String>,
}

/// The app's end of the protocol, over an engine in this process.
struct App {
    e: Engine,
    cache: MeshCache,
    /// Every key seen, with the mesh it named: a key names one mesh.
    seen: HashMap<String, u64>,
}

fn hash_of(m: &BodyMesh) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in [
        &m.positions,
        &m.normals,
        &m.edge_positions,
        &m.vertex_positions,
    ] {
        v.iter().for_each(|x| x.to_bits().hash(&mut h));
        v.len().hash(&mut h);
    }
    m.face_corners.hash(&mut h);
    m.edge_points.hash(&mut h);
    h.finish()
}

/// The triangles' corners in turn, as the engine sends them: `of` (the
/// positions or the normals) read through the shape's indices, where a
/// face's corners are shared.
fn corners(shape: &TessellatedShape, of: &[[f32; 3]]) -> Vec<[f32; 3]> {
    shape.indices.iter().map(|&i| of[i as usize]).collect()
}

impl App {
    fn new() -> App {
        App {
            e: Engine::new(0),
            cache: MeshCache::default(),
            seen: HashMap::new(),
        }
    }

    /// `shape.tessellate` as `KernelClient::shape_tessellate` asks it: with the
    /// keys the cache holds, the reply put together by the cache, asked again
    /// with none if it names a piece no longer kept.
    fn ask(&mut self, doc: DocId, object: &str, part: &str, d: f64) -> Shown {
        let mut params = json!({"doc": doc, "object": object, "part": part,
                                "linear_deflection": d, "angular_deflection": 5.7});
        params["have"] = json!(self.cache.keys());
        for _ in 0..2 {
            let (v, attachments) = self
                .e
                .handle("shape.tessellate", params.clone())
                .unwrap_or_else(|err| panic!("shape.tessellate {object} {part}: {err:?}"));
            let result: TessellateResult = serde_json::from_value(v).unwrap();
            let buffers: Vec<Vec<u8>> = attachments.iter().map(|a| a.1.clone()).collect();
            if result.pieces.is_empty() {
                let shape = TessellatedShape::decode(result, &buffers).unwrap();
                return Shown {
                    shape,
                    sent: 0,
                    keys: vec![],
                };
            }
            let sent = result.pieces.iter().filter(|p| p.faces.is_some()).count();
            let keys = result.pieces.iter().map(|p| p.key.clone()).collect();
            match self.cache.assemble(result, &buffers).unwrap() {
                Ok(shape) => return Shown { shape, sent, keys },
                Err(_) => params["have"] = json!([]),
            }
        }
        panic!("asked again with no keys and still told of a piece not sent");
    }

    /// The shapes the engine holds for `object`'s `part` right now, meshed
    /// directly, one per piece.
    fn truth(&self, doc: DocId, object: &str, part: &str, d: f64) -> Vec<BodyMesh> {
        let doc_ = &self.e.docs[&doc];
        // what a cut takes away, worked out as the engine works it out: the
        // tool where it meets the bodies before it
        let mut removed: Vec<NamedShape> = vec![];
        if part == "removed" {
            let id = doc_.object_id(&object.into()).unwrap();
            if let Some(Built::Solid { tool: Some(t), .. }) = doc_.results.ok(id).map(|b| &**b) {
                let before = doc_.bodies(Upto::Before(id));
                removed
                    .extend(cad_features::removed(id.0, t, before.iter(), &Cancel::new()).unwrap());
            }
        }
        let shapes: Vec<&NamedShape> = if object == "Part" {
            doc_.bodies(Upto::Bar).iter().map(|b| &b.shape).collect()
        } else if part == "removed" {
            removed.iter().collect()
        } else {
            let id = doc_.object_id(&object.into()).unwrap();
            let sketch = doc_.model.doc.get(id).is_some_and(|o| o.data.is_sketch());
            match (part, doc_.results.ok(id).map(|b| &**b)) {
                ("tool", Some(Built::Solid { tool: Some(t), .. })) => vec![t],
                ("before", _) => doc_
                    .bodies(Upto::Before(id))
                    .iter()
                    .map(|b| &b.shape)
                    .collect(),
                ("result", Some(Built::Solid { .. })) => doc_
                    .bodies(Upto::Through(id))
                    .iter()
                    .map(|b| &b.shape)
                    .collect(),
                // a feature that did not build (rolled back, or failed) is
                // skipped: the part after it is the part before it
                ("result", None) if !sketch => doc_
                    .bodies(Upto::Through(id))
                    .iter()
                    .map(|b| &b.shape)
                    .collect(),
                (_, Some(Built::Sketch { wires: Some(w), .. })) => vec![w],
                _ => vec![],
            }
        };
        mesh_bodies(&shapes, d, &Cancel::new())
            .into_iter()
            .map(|m| m.unwrap())
            .collect()
    }

    /// `ask`, and held to `truth`: the arrays, the pieces' counts, and every key
    /// still naming the one mesh.
    fn shows(&mut self, doc: DocId, object: &str, part: &str, d: f64) -> Shown {
        let shown = self.ask(doc, object, part, d);
        let truth = self.truth(doc, object, part, d);
        let what = format!("{object} {part} at {d}");
        let flat = |f: fn(&BodyMesh) -> &Vec<f32>| -> Vec<f32> {
            truth.iter().flat_map(|m| f(m).iter().copied()).collect()
        };
        let triples = |v: &[[f32; 3]]| -> Vec<f32> { v.iter().flatten().copied().collect() };
        assert_eq!(
            triples(&corners(&shown.shape, &shown.shape.positions)),
            flat(|m| &m.positions),
            "{what}: positions"
        );
        assert_eq!(
            triples(&corners(&shown.shape, &shown.shape.normals)),
            flat(|m| &m.normals),
            "{what}: normals"
        );
        assert_eq!(
            triples(&shown.shape.edge_positions),
            flat(|m| &m.edge_positions),
            "{what}: edge points"
        );
        assert_eq!(
            triples(&shown.shape.vertex_positions),
            flat(|m| &m.vertex_positions),
            "{what}: vertices"
        );
        let faces: usize = truth.iter().map(|m| m.face_corners.len()).sum();
        assert_eq!(shown.shape.result.faces.len(), faces, "{what}: faces");
        if !shown.keys.is_empty() {
            assert_eq!(shown.keys.len(), truth.len(), "{what}: a piece a body");
            for (key, m) in shown.keys.iter().zip(&truth) {
                let h = hash_of(m);
                let before = *self.seen.entry(key.clone()).or_insert(h);
                assert_eq!(
                    before, h,
                    "{what}: key {key} names another mesh than it did"
                );
            }
        }
        shown
    }
}

fn extrude_new_body(sketch: &str, length: f64) -> Value {
    json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "add", "merge": false}})
}

/// An extrude dragged out, typed over, dragged back and kept: its own shape
/// (`tool`), the part before it and after it, and the part, are the build just
/// made at every step, and a body is sent only when it is new. Back at a length
/// it had, the body comes by the key the app already has.
#[test]
fn an_extrudes_preview_is_the_build_just_made_at_every_drag_step() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Preview");
    boss(&mut app.e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let sketch = rectangle(&mut app.e, doc, 30.0, 0.0, 20.0, 10.0);
    begin(&mut app.e, doc, "Boss-Extrude");
    let f = create(&mut app.e, doc, extrude_new_body(&sketch, 8.0));
    let d = 0.05;
    let mut first_sent = None;
    let mut keys_by_length: Vec<(f64, String)> = vec![];
    for length in [8.0, 15.0, 22.5, 5.0, 8.0, 31.0, 8.0] {
        if length != 8.0 || first_sent.is_some() {
            update(&mut app.e, doc, &f, extrude_new_body(&sketch, length));
        }
        let tool = app.shows(doc, &f, "tool", d);
        assert!(
            tool.shape.result.bbox[1][2] >= length - 1e-6
                && tool.shape.result.bbox[1][2] <= length + 1e-6,
            "the tool at {length}"
        );
        let before = app.shows(doc, &f, "before", d);
        let result = app.shows(doc, &f, "result", d);
        let whole = app.shows(doc, "Part", "result", d);
        assert_eq!(
            result.keys, whole.keys,
            "the part is the result of the last feature"
        );
        // the first body is the same all through; only the new one is ever sent, and not when
        // the app has the length already
        assert_eq!(before.keys.len(), 1);
        assert_eq!(result.keys.len(), 2);
        assert_eq!(
            result.keys[0], before.keys[0],
            "the first body is the same mesh"
        );
        let key = result.keys[1].clone();
        match keys_by_length.iter().find(|(l, _)| *l == length) {
            Some((_, k)) => {
                assert_eq!(*k, key, "length {length} again is the mesh it was");
                assert_eq!(
                    (result.sent, whole.sent),
                    (0, 0),
                    "length {length} again: nothing is sent"
                );
            }
            None => {
                assert!(
                    keys_by_length.iter().all(|(_, k)| *k != key),
                    "length {length} has another's key"
                );
                keys_by_length.push((length, key));
                assert!(
                    result.sent <= 1,
                    "{} pieces sent for the new body",
                    result.sent
                );
            }
        }
        first_sent.get_or_insert(result.sent);
    }
    // kept, then undone and done again: the keys the app has, nothing sent
    commit(&mut app.e, doc);
    let kept = app.shows(doc, "Part", "result", d);
    assert_eq!(kept.sent, 0);
    call(&mut app.e, "doc.undo", json!({"doc": doc}));
    let undone = app.shows(doc, "Part", "result", d);
    assert_eq!((undone.keys.len(), undone.sent), (1, 0));
    call(&mut app.e, "doc.redo", json!({"doc": doc}));
    let redone = app.shows(doc, "Part", "result", d);
    assert_eq!((redone.keys, redone.sent), (kept.keys, 0));
    // cancelled: the part as it was
    call(&mut app.e, "doc.undo", json!({"doc": doc}));
    begin(&mut app.e, doc, "Boss-Extrude");
    let g = create(&mut app.e, doc, extrude_new_body(&sketch, 12.0));
    app.shows(doc, &g, "tool", d);
    abort(&mut app.e, doc);
    let after = app.shows(doc, "Part", "result", d);
    assert_eq!(
        (after.keys.len(), after.sent),
        (1, 0),
        "a cancelled tool leaves the part as it was"
    );
}

/// A cut dragged into a block: what it takes away (`removed`), the part
/// before it and the part after it follow the depth, the material removed is
/// the pocket's volume, and no more than the block has.
#[test]
fn what_a_cut_takes_away_follows_its_depth_and_is_no_more_than_the_block_has() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Cut");
    boss(&mut app.e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    let pocket = rectangle(&mut app.e, doc, 10.0, 5.0, 10.0, 8.0);
    begin(&mut app.e, doc, "Cut-Extrude");
    let cut = |depth: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": pocket}]}, "params": {"distance": depth}, "options": {"end": "blind", "operation": "cut"}});
    let f = create(&mut app.e, doc, cut(5.0));
    let d = 0.05;
    let volume = |s: &Shown| {
        // closed meshes of corners in turn: the volume under outward-wound triangles
        corners(&s.shape, &s.shape.positions)
            .chunks_exact(3)
            .map(|t| {
                let (a, b, c) = (
                    t[0].map(f64::from),
                    t[1].map(f64::from),
                    t[2].map(f64::from),
                );
                (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0
            })
            .sum::<f64>()
    };
    for depth in [5.0, 12.0, 21.5, 8.0, 5.0, 45.0, 30.0, 1.0] {
        update(&mut app.e, doc, &f, cut(depth));
        let removed = app.shows(doc, &f, "removed", d);
        let want = 80.0 * depth.min(30.0);
        assert!(
            (volume(&removed) - want).abs() < 1e-3,
            "depth {depth}: {} of {want}",
            volume(&removed)
        );
        let result = app.shows(doc, &f, "result", d);
        let before = app.shows(doc, &f, "before", d);
        assert_eq!(result.keys.len(), 1);
        assert_eq!(before.keys.len(), 1);
        assert_ne!(
            result.keys, before.keys,
            "the cut changed the block: another mesh"
        );
        // the part is the result; the tool is what the cut adds of its own
        assert_eq!(app.shows(doc, "Part", "result", d).keys, result.keys);
        app.shows(doc, &f, "tool", d);
    }
    abort(&mut app.e, doc);
    app.shows(doc, "Part", "result", d);
}

/// Three bodies (a box, a rounded one and a hole through a third) asked at
/// every tolerance the app uses and several it does not: each is the mesh at
/// that tolerance; one asked before comes by its key alone; a tolerance not
/// asked before brings every body.
#[test]
fn a_part_asked_at_many_tolerances_sends_each_mesh_once() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Tolerances");
    boss(&mut app.e, doc, 0.0, 0.0, 10.0, 10.0, 6.0);
    boss(&mut app.e, doc, 20.0, 0.0, 10.0, 10.0, 6.0);
    assert_eq!(
        fillet(&mut app.e, doc, 30.0, 10.0, 2.5)["recompute"]["ok"],
        true
    );
    boss(&mut app.e, doc, 40.0, 0.0, 10.0, 10.0, 6.0);
    let order = [0.1, 0.05, 0.01, 0.05, 0.1, 0.0123, 0.01, 0.05, 0.2, 0.0123];
    let mut asked: Vec<f64> = vec![];
    for d in order {
        let shown = app.shows(doc, "Part", "result", d);
        assert_eq!(shown.keys.len(), 3);
        if asked.contains(&d) {
            assert_eq!(shown.sent, 0, "{d} asked again");
        } else {
            assert_eq!(shown.sent, 3, "{d} asked the first time");
            asked.push(d);
        }
    }
    // an edit to one body: only it is sent, at each tolerance, and an undo sends nothing
    let second = rectangle(&mut app.e, doc, 60.0, 0.0, 6.0, 6.0);
    call(
        &mut app.e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Boss-Extrude"}),
    );
    create(&mut app.e, doc, extrude_new_body(&second, 3.0));
    call(&mut app.e, "doc.transaction_commit", json!({"doc": doc}));
    for (d, sent) in [(0.05, 1), (0.01, 1), (0.05, 0)] {
        let shown = app.shows(doc, "Part", "result", d);
        assert_eq!(shown.keys.len(), 4);
        assert_eq!(
            shown.sent, sent,
            "the new body alone, once at each tolerance (at {d})"
        );
    }
    call(&mut app.e, "doc.undo", json!({"doc": doc}));
    for d in [0.05, 0.01, 0.1] {
        let shown = app.shows(doc, "Part", "result", d);
        assert_eq!((shown.keys.len(), shown.sent), (3, 0), "undone, at {d}");
    }
    call(&mut app.e, "doc.redo", json!({"doc": doc}));
    for d in [0.05, 0.01] {
        assert_eq!(
            app.shows(doc, "Part", "result", d).sent,
            0,
            "redone, at {d}"
        );
    }
}

/// The rollback bar moved back and forward: the part is the bodies at the bar,
/// each state's mesh the one it had, the keys the app has not asked again.
#[test]
fn the_rollback_bar_moved_back_and_forth_shows_the_part_at_the_bar() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Bar");
    let a = boss(&mut app.e, doc, 0.0, 0.0, 12.0, 8.0, 5.0);
    let fillet_name = fillet(&mut app.e, doc, 12.0, 0.0, 2.0)["feature"]
        .as_str()
        .unwrap()
        .to_owned();
    let b = boss(&mut app.e, doc, 20.0, 0.0, 8.0, 8.0, 5.0);
    let d = 0.02;
    let full = app.shows(doc, "Part", "result", d);
    assert_eq!(full.keys.len(), 2);
    let mut counts = vec![];
    for tip in [&a, &fillet_name, &b, &a, &b, &fillet_name, &a] {
        call(
            &mut app.e,
            "feature.set_tip",
            json!({"doc": doc, "feature": tip}),
        );
        let shown = app.shows(doc, "Part", "result", d);
        counts.push((shown.keys.len(), shown.sent));
    }
    // the bodies at each tip: one, one, two, one, two, one, one; nothing new after the first
    assert_eq!(
        counts.iter().map(|c| c.0).collect::<Vec<_>>(),
        [1, 1, 2, 1, 2, 1, 1]
    );
    assert_eq!(counts[0].1, 1, "the unrounded box was never asked");
    assert!(counts.iter().skip(1).all(|c| c.1 == 0), "{counts:?}");
    // a feature the bar is below is not built: as one that failed, it is
    // skipped and the part through it is the part before it; one below
    // the bar shows the part through it
    call(
        &mut app.e,
        "feature.set_tip",
        json!({"doc": doc, "feature": a}),
    );
    let above = app.shows(doc, &fillet_name, "result", d);
    assert_eq!(
        (above.keys.len(), above.sent),
        (1, 0),
        "rolled back: the part before it, a mesh already sent"
    );
    let at = app.shows(doc, &a, "result", d);
    assert_eq!((at.keys.len(), at.sent), (1, 0));
    call(
        &mut app.e,
        "feature.set_tip",
        json!({"doc": doc, "feature": b}),
    );
    assert_eq!(app.shows(doc, &fillet_name, "result", d).keys.len(), 1);
    assert_eq!(app.shows(doc, &b, "result", d).keys.len(), 2);
}

/// A sketch's curves are the sketch as it is drawn: asked after every edit, and
/// while an edit is open and cancelled, each time the curves just made; a key
/// the sketch had comes back the same.
#[test]
fn a_sketchs_curves_follow_its_edits_cancels_and_undos() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Sketch");
    let s = rectangle(&mut app.e, doc, 0.0, 0.0, 20.0, 10.0);
    let d = 0.05;
    let first = app.shows(doc, &s, "result", d);
    let first_box = first.shape.result.bbox;
    for w in [35.0, 12.5, 20.0, 5.0] {
        resize(&mut app.e, doc, &s, 0.0, 0.0, w, 10.0);
        let shown = app.shows(doc, &s, "result", d);
        assert!(
            (shown.shape.result.bbox[1][0] - w).abs() < 1e-6,
            "{w}: {:?}",
            shown.shape.result.bbox
        );
    }
    // an edit in a transaction cancelled
    begin(&mut app.e, doc, "Edit Sketch");
    resize(&mut app.e, doc, &s, 0.0, 0.0, 99.0, 10.0);
    assert!((app.shows(doc, &s, "result", d).shape.result.bbox[1][0] - 99.0).abs() < 1e-6);
    abort(&mut app.e, doc);
    assert!(
        (app.shows(doc, &s, "result", d).shape.result.bbox[1][0] - 5.0).abs() < 1e-6,
        "the edit taken back"
    );
    // back to the width it first had: the same curves
    resize(&mut app.e, doc, &s, 0.0, 0.0, 20.0, 10.0);
    assert_eq!(app.shows(doc, &s, "result", d).shape.result.bbox, first_box);
    // a feature on the sketch follows it as well
    let f = create(&mut app.e, doc, extrude_new_body(&s, 4.0));
    for w in [20.0, 26.0, 20.0] {
        resize(&mut app.e, doc, &s, 0.0, 0.0, w, 10.0);
        let tool = app.shows(doc, &f, "tool", d);
        assert!(
            (tool.shape.result.bbox[1][0] - w).abs() < 1e-6,
            "the extrude's tool at {w}"
        );
        let curves = app.shows(doc, &s, "result", d);
        assert!((curves.shape.result.bbox[1][0] - w).abs() < 1e-6);
        app.shows(doc, "Part", "result", d);
    }
}

/// A change at the root of a chain of features reaches every body downstream
/// (a rounded block, a pattern of bodies, the mirror of a block), and none
/// that does not depend on it: the bodies sent are those that changed.
#[test]
fn an_edit_at_the_root_of_a_chain_reaches_every_body_downstream_and_no_other() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Chain");
    let root = rectangle(&mut app.e, doc, 0.0, 0.0, 12.0, 8.0);
    let block = {
        let r = call(
            &mut app.e,
            "feature.create",
            json!({"doc": doc, "call": extrude_new_body(&root, 6.0)}),
        );
        r["feature"].as_str().unwrap().to_owned()
    };
    let rounded = fillet(&mut app.e, doc, 12.0, 0.0, 1.5);
    assert_eq!(rounded["recompute"]["ok"], true, "{rounded}");
    let row = create(
        &mut app.e,
        doc,
        json!({"tool": "feature.linear_pattern", "version": 1, "inputs": {"bodies": [{"object": block}], "direction": [{"object": "X_Axis", "element": ""}]}, "params": {"spacing": 20.0, "count": 3}, "options": {"of": "bodies"}}),
    );
    let _ = row;
    let mirrored = create(
        &mut app.e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": block}], "plane": [{"object": "XZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
    );
    let _ = mirrored;
    boss(&mut app.e, doc, 100.0, 40.0, 5.0, 5.0, 5.0);
    let d = 0.02;
    let start = app.shows(doc, "Part", "result", d);
    let bodies = start.keys.len();
    assert!(bodies >= 4, "{bodies} bodies");
    let sent_start = start.sent;
    assert_eq!(sent_start, bodies);
    for w in [16.0, 10.0, 12.0] {
        call(
            &mut app.e,
            "doc.transaction_begin",
            json!({"doc": doc, "name": "Edit"}),
        );
        resize(&mut app.e, doc, &root, 0.0, 0.0, w, 8.0);
        call(&mut app.e, "doc.transaction_commit", json!({"doc": doc}));
        let shown = app.shows(doc, "Part", "result", d);
        assert_eq!(shown.keys.len(), bodies, "the same bodies at width {w}");
        if w == 12.0 {
            // the width it had at the start: every body the mesh the app has
            assert_eq!(shown.keys, start.keys);
            assert_eq!(shown.sent, 0);
            continue;
        }
        let changed = shown
            .keys
            .iter()
            .zip(&start.keys)
            .filter(|(a, b)| a != b)
            .count();
        // the independent box is never sent again; the rest follow the root
        assert!(
            shown.sent >= 1 && shown.sent < bodies,
            "width {w}: {} of {bodies} sent",
            shown.sent
        );
        assert!(changed >= 1, "width {w}: nothing followed the edit");
        assert_eq!(
            shown.keys.last(),
            start.keys.last(),
            "the box that depends on nothing keeps its key"
        );
    }
    // undo three edits: nothing is sent, every body the one it was
    for _ in 0..3 {
        call(&mut app.e, "doc.undo", json!({"doc": doc}));
        assert_eq!(app.shows(doc, "Part", "result", d).sent, 0);
    }
}

/// Two documents in one engine, built alike: each is asked and held to its
/// own shapes, one edited and the other not, and every key names one mesh in both.
#[test]
fn two_documents_in_one_engine_keep_their_meshes_apart() {
    let mut app = App::new();
    let (a, b) = (part(&mut app.e, "A"), part(&mut app.e, "B"));
    for doc in [a, b] {
        boss(&mut app.e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
        boss(&mut app.e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    }
    let d = 0.05;
    let (ka, kb) = (
        app.shows(a, "Part", "result", d),
        app.shows(b, "Part", "result", d),
    );
    assert_eq!((ka.keys.len(), kb.keys.len()), (2, 2));
    // edit B's second box
    let second = {
        let t = tree(&mut app.e, b);
        t["part"]["bodies"][1]["name"].as_str().unwrap().to_owned()
    };
    let spec = call(
        &mut app.e,
        "feature.get",
        json!({"doc": b, "feature": second}),
    )["call"]
        .clone();
    let sketch = spec["inputs"]["profile"][0]["object"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &mut app.e,
        "doc.transaction_begin",
        json!({"doc": b, "name": "Edit"}),
    );
    resize(&mut app.e, b, &sketch, 20.0, 0.0, 17.0, 10.0);
    call(&mut app.e, "doc.transaction_commit", json!({"doc": b}));
    let (ka2, kb2) = (
        app.shows(a, "Part", "result", d),
        app.shows(b, "Part", "result", d),
    );
    assert_eq!(ka2.keys, ka.keys, "A did not change");
    assert_eq!(ka2.sent, 0);
    assert_eq!(kb2.keys[0], kb.keys[0]);
    assert_ne!(kb2.keys[1], kb.keys[1]);
    // the two documents' first boxes are alike: whether they share a key or not, each is its mesh
    app.shows(a, "Part", "result", d);
    app.shows(b, "Part", "result", d);
    // closed: its meshes are not asked for again, the other's still are
    call(&mut app.e, "doc.close", json!({"doc": a}));
    assert_eq!(app.shows(b, "Part", "result", d).sent, 0);
}

/// A feature that fails leaves the part as it was (the body stays the build
/// before it), and the app's shapes with it; the next good edit brings the next mesh.
#[test]
fn a_feature_that_fails_leaves_the_part_and_its_meshes_as_they_were() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Fails");
    let block = boss(&mut app.e, doc, 0.0, 0.0, 20.0, 10.0, 6.0);
    let d = 0.05;
    let good = app.shows(doc, "Part", "result", d);
    let edge = edge_at(&app.e, doc, 20.0, 0.0);
    begin(&mut app.e, doc, "Fillet");
    let f = create(
        &mut app.e,
        doc,
        json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 1.0}, "options": {"type": "fillet"}}),
    );
    let rounded = app.shows(doc, "Part", "result", d);
    assert_ne!(rounded.keys, good.keys);
    // a radius no edge can have: the feature fails and the body stays as it was
    let r = call(
        &mut app.e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 50.0}, "options": {"type": "fillet"}}}),
    );
    assert_eq!(r["recompute"]["ok"], false);
    let failed = app.shows(doc, "Part", "result", d);
    assert_eq!(
        failed.keys, good.keys,
        "the failed fillet leaves the block it was"
    );
    assert_eq!(failed.sent, 0);
    // and a good radius again: the rounded mesh it had, by its key, or a new one
    call(
        &mut app.e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 1.0}, "options": {"type": "fillet"}}}),
    );
    let again = app.shows(doc, "Part", "result", d);
    assert_eq!(again.keys, rounded.keys);
    assert_eq!(again.sent, 0);
    commit(&mut app.e, doc);
    let _ = block;
}

/// The engine keeps 4,096 meshes: asked at four thousand more tolerances, the
/// first ones have gone, and asked again they are meshed again and are the same
/// mesh under the same key; a client with none gets every body's data.
#[test]
fn a_mesh_the_engine_no_longer_keeps_is_made_again_the_same_under_its_key() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Evict");
    boss(&mut app.e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    boss(&mut app.e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    let first = app.shows(doc, "Part", "result", 0.05);
    for k in 0..2200u32 {
        // a tolerance of its own each time, so that a key of its own (not through
        // the app's cache: it would list four thousand keys to every request)
        let d = 0.06 + 1e-6 * f64::from(k);
        call(
            &mut app.e,
            "shape.tessellate",
            json!({"doc": doc, "object": "Part", "linear_deflection": d, "angular_deflection": 5.7, "have": []}),
        );
    }
    let again = app.shows(doc, "Part", "result", 0.05);
    assert_eq!(again.keys, first.keys, "the same mesh, the same key");
    assert_eq!(again.sent, 0, "the app still has it");
    // a client that has nothing: every body's data
    let mut fresh = MeshCache::default();
    let (v, att) = app
        .e
        .handle("shape.tessellate", json!({"doc": doc, "object": "Part", "linear_deflection": 0.05, "angular_deflection": 5.7, "have": []}))
        .unwrap();
    let result: TessellateResult = serde_json::from_value(v).unwrap();
    assert!(result.pieces.iter().all(|p| p.faces.is_some()));
    let buffers: Vec<Vec<u8>> = att.iter().map(|a| a.1.clone()).collect();
    let shape = fresh.assemble(result, &buffers).unwrap().unwrap();
    assert_eq!(shape.positions, again.shape.positions);
}

/// What a client lists in `have` that the engine never sent, listed twice, or listed in
/// thousands is no harm: the pieces are decided by the keys the engine names.
#[test]
fn keys_in_have_that_name_nothing_or_repeat_change_nothing() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Have");
    boss(&mut app.e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    boss(&mut app.e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    let ask = |app: &mut App, have: Value| {
        app.e
            .handle("shape.tessellate", json!({"doc": doc, "object": "Part", "linear_deflection": 0.05, "angular_deflection": 5.7, "have": have}))
            .unwrap()
    };
    let (v, _) = ask(&mut app, json!([]));
    let keys: Vec<String> = v["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["key"].as_str().unwrap().to_owned())
        .collect();
    let sent = |v: &Value| {
        v["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| !p["faces"].is_null())
            .count()
    };
    assert_eq!(sent(&v), 2);
    let junk: Vec<String> = (0..10_000).map(|k| format!("junk-{k}")).collect();
    for have in [
        json!(junk),
        json!(["", " ", "0-0-0-0", "ffffffff-1-1-1"]),
        json!([keys[0], keys[0], keys[0]]),
        json!([keys[1]]),
        json!([keys[0], keys[1], keys[1]]),
        json!([]),
    ] {
        let (v, att) = ask(&mut app, have.clone());
        let listed = have.as_array().unwrap();
        let want = keys
            .iter()
            .filter(|k| !listed.iter().any(|h| h.as_str() == Some(k.as_str())))
            .count();
        assert_eq!(sent(&v), want, "{} keys listed", listed.len());
        assert_eq!(
            att.iter().all(|a| a.1.is_empty()),
            want == 0,
            "no bytes where nothing is sent"
        );
        // the keys do not change with what the client says it has
        let again: Vec<String> = v["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["key"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(again, keys);
    }
    // without `have` the shape comes whole, with every corner its own vertex
    let (v, _) = app
        .e
        .handle("shape.tessellate", json!({"doc": doc, "object": "Part", "linear_deflection": 0.05, "angular_deflection": 5.7}))
        .unwrap();
    assert!(
        v.get("pieces")
            .is_none_or(|p| p.as_array().unwrap().is_empty())
    );
    assert_eq!(v["faces"].as_array().unwrap().len(), 12);
}

/// A file saved and opened in an engine that has not run before: new keys (a key
/// names a mesh for one engine's life), data for every body, each the mesh of the
/// body opened; the app's cache of the first engine's does no harm.
#[test]
fn a_part_opened_in_another_engine_brings_its_own_meshes_whatever_the_app_holds() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Opened");
    boss(&mut app.e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    boss(&mut app.e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    assert_eq!(
        fillet(&mut app.e, doc, 30.0, 10.0, 2.0)["recompute"]["ok"],
        true
    );
    let d = 0.03;
    let before = app.shows(doc, "Part", "result", d);
    let (engine, opened) = saved_and_opened(&mut app.e, doc, "opened");
    // the same cache, another engine
    let mut next = App {
        e: engine,
        cache: std::mem::take(&mut app.cache),
        seen: HashMap::new(),
    };
    let after = next.shows(opened, "Part", "result", d);
    assert_eq!(
        after.shape.positions, before.shape.positions,
        "the same part, the same mesh"
    );
    assert_eq!(after.keys.len(), before.keys.len());
    assert_eq!(
        after.sent,
        after.keys.len(),
        "a key is for one engine's life: all new"
    );
    assert!(after.keys.iter().all(|k| !before.keys.contains(k)));
    let again = next.shows(opened, "Part", "result", d);
    assert_eq!(again.sent, 0);
}

/// A part of a thousand bodies (a pattern of one, beside another): sent as a
/// thousand pieces, each a box of its own place; an edit at the root of the row
/// sends the row's thousand and not the body beside it; the undo sends nothing;
/// and the part exports whole (one STL of 12,000 triangles, one 3MF of a thousand
/// objects) and two of them one to a file.
#[test]
fn a_part_of_a_thousand_bodies_is_sent_by_pieces_and_exported_to_a_thousand_files() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Thousand");
    let root = rectangle(&mut app.e, doc, 0.0, 0.0, 8.0, 6.0);
    let block = create(&mut app.e, doc, extrude_new_body(&root, 4.0));
    boss(&mut app.e, doc, 0.0, 40.0, 8.0, 8.0, 8.0);
    let row = create(
        &mut app.e,
        doc,
        json!({"tool": "feature.linear_pattern", "version": 1, "inputs": {"bodies": [{"object": block}], "direction": [{"object": "X_Axis", "element": ""}]}, "params": {"spacing": 12.0, "count": 1000}, "options": {"of": "bodies"}}),
    );
    let _ = row;
    let d = 0.05;
    let started = std::time::Instant::now();
    let all = app.shows(doc, "Part", "result", d);
    assert_eq!((all.keys.len(), all.sent), (1001, 1001));
    let mut distinct = all.keys.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), 1001, "a key a body");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(30),
        "{:?}",
        started.elapsed()
    );
    // the row follows its root; the body beside it does not
    call(
        &mut app.e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit"}),
    );
    resize(&mut app.e, doc, &root, 0.0, 0.0, 10.0, 6.0);
    call(&mut app.e, "doc.transaction_commit", json!({"doc": doc}));
    let wider = app.shows(doc, "Part", "result", d);
    assert_eq!(wider.keys.len(), 1001);
    assert_eq!(
        wider.sent, 1000,
        "the row's thousand, not the box beside it"
    );
    call(&mut app.e, "doc.undo", json!({"doc": doc}));
    assert_eq!(app.shows(doc, "Part", "result", d).sent, 0);
    // the files
    let dir = scratch("thousand");
    let one = call(
        &mut app.e,
        "part.export",
        json!({"doc": doc, "path": dir.join("all.stl"), "format": "stl"}),
    );
    assert_eq!(one["triangles"], 12 * 1001);
    assert_eq!(
        std::fs::metadata(dir.join("all.stl")).unwrap().len(),
        84 + 50 * 12 * 1001
    );
    // one to a file: the two bodies beside the row, which have names of their own
    let each = call(
        &mut app.e,
        "part.export",
        json!({"doc": doc, "path": dir.join("each.stl"), "format": "stl", "per_body": true,
               "bodies": ["Extrude", "Extrude001"]}),
    );
    let files: Vec<String> = each["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(files.len(), 2);
    assert!(
        files
            .iter()
            .all(|f| std::fs::metadata(f).unwrap().len() == 84 + 50 * 12)
    );
    let mf = call(
        &mut app.e,
        "part.export",
        json!({"doc": doc, "path": dir.join("all.3mf"), "format": "3mf"}),
    );
    assert_eq!(mf["bodies"], 1001);
    let _ = std::fs::remove_dir_all(dir);
}

/// What the ranges of a piece say: each face's element number from `Face1` on,
/// its starts running on by its corners, the body it belongs to, and the
/// feature that made it: the round of a fillet is the fillet's alone, the box's
/// other faces the extrude's.
#[test]
fn a_pieces_faces_say_their_numbers_their_corners_their_body_and_the_feature_that_made_them() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Ranges");
    let block = boss(&mut app.e, doc, 0.0, 0.0, 20.0, 10.0, 6.0);
    let rounded = fillet(&mut app.e, doc, 20.0, 0.0, 2.0);
    let fillet_name = rounded["feature"].as_str().unwrap().to_owned();
    let other = boss(&mut app.e, doc, 40.0, 0.0, 5.0, 5.0, 5.0);
    let shown = app.shows(doc, "Part", "result", 0.05);
    let faces = &shown.shape.result.faces;
    // the whole's faces number on through the pieces; each starts where the last ended
    let mut at = 0u32;
    for (k, f) in faces.iter().enumerate() {
        assert_eq!(f.element.as_str(), format!("Face{}", k + 1));
        assert_eq!(f.start, at, "face {}", k + 1);
        assert!(f.count % 3 == 0 && f.count > 0);
        at += f.count;
    }
    assert_eq!(at as usize, shown.shape.indices.len());
    let bodies = tree(&mut app.e, doc)["part"]["bodies"].clone();
    let first = bodies[0]["name"].as_str().unwrap().to_owned();
    let second = bodies[1]["name"].as_str().unwrap().to_owned();
    assert_eq!(second, other);
    // 7 faces of the rounded block (six and the round), 6 of the box
    assert_eq!(faces.len(), 13);
    let of = |body: &str| {
        faces
            .iter()
            .filter(|f| f.body.as_ref().map(|b| b.as_str()) == Some(body))
            .count()
    };
    assert_eq!((of(&first), of(&second)), (7, 6));
    let made_by = |name: &str| {
        faces
            .iter()
            .filter(|f| f.made_by.as_ref().map(|b| b.as_str()) == Some(name))
            .count()
    };
    assert_eq!(made_by(&fillet_name), 1, "the round is the fillet's alone");
    assert_eq!(
        made_by(&block),
        6,
        "the rounded block's other six faces are the extrude's"
    );
    assert_eq!(made_by(&other), 6);
}

/// A body that a feature made beside others (a pattern's copy) is picked for
/// export by the name the tree gives it, as every other request names it, and
/// is written; the others are not.
#[test]
fn bodies_made_beside_others_are_exported_by_the_names_the_tree_gives() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Beside");
    let block = boss(&mut e, doc, 5.0, 0.0, 10.0, 10.0, 4.0);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.linear_pattern", "version": 1, "inputs": {"bodies": [{"object": block}], "direction": [{"object": "X_Axis", "element": ""}]}, "params": {"spacing": 20.0, "count": 3}, "options": {"of": "bodies"}}),
    );
    let names: Vec<String> = tree(&mut e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(
        names[1..].iter().all(|n| n.contains(':')),
        "the copies share their feature and are named by its id too: {names:?}"
    );
    let dir = scratch("beside");
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": dir.join("one.stl"), "format": "stl", "bodies": [names[1]]}),
    );
    assert_eq!(
        (r["bodies"].as_u64(), r["triangles"].as_u64()),
        (Some(1), Some(12)),
        "{r}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Four hundred steps of an unscripted session (resizes, undos, redos, the bar
/// moved, the tolerance changed, previews opened and kept or cancelled), a seeded
/// walk, and after every step the part and one more piece asked and held to the
/// shapes the engine holds: a key never names two meshes, a shape is what it is
/// wherever the walk has been.
#[test]
fn four_hundred_unscripted_steps_leave_every_answer_the_shapes_the_engine_holds() {
    let mut app = App::new();
    let doc = part(&mut app.e, "Walk");
    let s1 = rectangle(&mut app.e, doc, 0.0, 0.0, 12.0, 8.0);
    let e1 = create(&mut app.e, doc, extrude_new_body(&s1, 6.0));
    let s2 = rectangle(&mut app.e, doc, 30.0, 0.0, 10.0, 8.0);
    let e2 = create(&mut app.e, doc, extrude_new_body(&s2, 5.0));
    let rounded = fillet(&mut app.e, doc, 12.0, 0.0, 2.0);
    assert_eq!(rounded["recompute"]["ok"], true, "{rounded}");
    let f = rounded["feature"].as_str().unwrap().to_owned();
    let pocket = rectangle(&mut app.e, doc, 3.0, 2.0, 4.0, 3.0);
    let cut = create(
        &mut app.e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": pocket}]}, "params": {"distance": 3.0}, "options": {"end": "blind", "operation": "cut"}}),
    );
    let features = [e1.clone(), e2.clone(), f.clone(), cut.clone()];
    let sketches = [s1.clone(), s2.clone()];
    let mut rng = 0x1234_5678_9ABC_DEF1u64;
    let mut next = move |n: u64| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng % n
    };
    let tolerances = [0.2, 0.05, 0.01];
    let mut d = 0.05;
    let mut tip_at = features.len() - 1;
    let mut open = false;
    let mut preview: Option<(String, String)> = None;
    // the steps the walk can undo are its own edits, not the building of the part
    let (mut edits, mut redoable) = (0usize, 0usize);
    for step in 0..400 {
        match next(12) {
            0..=2 => {
                // an edit of a sketch, kept
                if !open {
                    let s = &sketches[next(2) as usize];
                    let w = [6.0, 8.0, 10.0, 12.0, 14.0][next(5) as usize];
                    let (x, h) = if *s == s1 { (0.0, 8.0) } else { (30.0, 8.0) };
                    call(
                        &mut app.e,
                        "doc.transaction_begin",
                        json!({"doc": doc, "name": "Edit"}),
                    );
                    resize(&mut app.e, doc, s, x, 0.0, w, h);
                    call(&mut app.e, "doc.transaction_commit", json!({"doc": doc}));
                    (edits, redoable) = (edits + 1, 0);
                }
            }
            3 | 4 => {
                if !open && edits > 0 {
                    call(&mut app.e, "doc.undo", json!({"doc": doc}));
                    (edits, redoable) = (edits - 1, redoable + 1);
                }
            }
            5 | 6 => {
                if !open && redoable > 0 {
                    call(&mut app.e, "doc.redo", json!({"doc": doc}));
                    (edits, redoable) = (edits + 1, redoable - 1);
                }
            }
            7 => d = tolerances[next(3) as usize],
            8 => {
                if !open {
                    tip_at = next(features.len() as u64) as usize;
                    call(
                        &mut app.e,
                        "feature.set_tip",
                        json!({"doc": doc, "feature": features[tip_at]}),
                    );
                }
            }
            9 => {
                // a preview opened, dragged, and kept or cancelled
                if !open && tip_at == features.len() - 1 {
                    let sk = rectangle(&mut app.e, doc, 60.0, 0.0, 6.0, 6.0);
                    begin(&mut app.e, doc, "Boss-Extrude");
                    let g = create(&mut app.e, doc, extrude_new_body(&sk, 3.0));
                    open = true;
                    preview = Some((g, sk));
                }
            }
            10 => {
                if let Some((g, sk)) = &preview {
                    update(
                        &mut app.e,
                        doc,
                        g,
                        extrude_new_body(sk, 2.0 + next(9) as f64),
                    );
                }
            }
            _ => {
                if open {
                    if next(2) == 0 {
                        commit(&mut app.e, doc);
                        (edits, redoable) = (edits + 1, 0);
                        tip_at = features.len() - 1;
                        call(
                            &mut app.e,
                            "feature.set_tip",
                            json!({"doc": doc, "feature": features[tip_at]}),
                        );
                    } else {
                        abort(&mut app.e, doc);
                    }
                    open = false;
                    preview = None;
                }
            }
        }
        app.shows(doc, "Part", "result", d);
        // and one more: a feature's piece, or a sketch's curves
        match next(6) {
            0 => {
                if tip_at >= 1 {
                    app.shows(doc, &e2, "before", d);
                }
            }
            1 => {
                app.shows(doc, &features[next(3) as usize], "result", d);
            }
            2 => {
                app.shows(doc, &sketches[next(2) as usize], "result", d);
            }
            3 => {
                if tip_at == features.len() - 1 && !open {
                    app.shows(doc, &cut, "removed", d);
                }
            }
            4 => {
                if let Some((g, _)) = &preview {
                    app.shows(doc, g, "tool", d);
                    app.shows(doc, g, "before", d);
                }
            }
            _ => {}
        }
        let _ = step;
    }
}
