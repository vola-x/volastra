//! A part's meshes as the engine keeps them (`shape.tessellate` asked with
//! `have`, as pieces). A mesh is named by the build its body came from
//! (the result's fingerprint, never a dump of its shape) and by the
//! tolerance: after an edit only the body that changed is meshed and sent
//! again; an undo names the meshes of before again, which the client and
//! the engine kept; another tolerance names every body anew. The pieces
//! are the whole's triangles, on one thread or many.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::envelope::AttachmentMeta;
use common::*;
use serde_json::{Value, json};

type Attachments = Vec<(AttachmentMeta, Vec<u8>)>;

fn tessellate(e: &mut Engine, doc: DocId, d: f64, have: Option<&[String]>) -> (Value, Attachments) {
    let mut p =
        json!({"doc": doc, "object": "Part", "linear_deflection": d, "angular_deflection": 5.7});
    if let Some(have) = have {
        p["have"] = json!(have);
    }
    e.handle("shape.tessellate", p.clone())
        .unwrap_or_else(|err| panic!("shape.tessellate {p}: {err:?}"))
}

fn keys(r: &Value) -> Vec<String> {
    r["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["key"].as_str().unwrap().to_owned())
        .collect()
}

/// Which pieces came with their data.
fn sent(r: &Value) -> Vec<bool> {
    r["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.get("faces").is_some_and(|f| !f.is_null()))
        .collect()
}

fn floats(a: &Attachments, name: &str) -> Vec<f32> {
    let (_, bytes) = a
        .iter()
        .find(|(m, _)| m.name == name)
        .unwrap_or_else(|| panic!("no {name}"));
    bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

/// Three boxes, three bodies; the second's sketch returned for an edit.
fn three_boxes(e: &mut Engine) -> (DocId, String) {
    let doc = part(e, "Boxes");
    boss(e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let second = rectangle(e, doc, 20.0, 0.0, 10.0, 10.0);
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": second}]}, "params": {"distance": 5.0}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    boss(e, doc, 40.0, 0.0, 10.0, 10.0, 5.0);
    (doc, second)
}

#[test]
fn an_edit_sends_again_only_the_body_it_changed_and_an_undo_none() {
    let mut e = Engine::default();
    let (doc, second) = three_boxes(&mut e);
    let (first, a) = tessellate(&mut e, doc, 0.05, Some(&[]));
    let k = keys(&first);
    assert_eq!(k.len(), 3);
    assert_eq!(sent(&first), [true, true, true]);
    assert!(!floats(&a, "positions").is_empty());
    // asked again with every key kept: nothing sent, nothing in the bytes
    let (again, a) = tessellate(&mut e, doc, 0.05, Some(&k));
    assert_eq!(keys(&again), k);
    assert_eq!(sent(&again), [false, false, false]);
    assert!(floats(&a, "positions").is_empty());

    // the second box made deeper: its mesh only is new
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Resize"}),
    );
    resize(&mut e, doc, &second, 20.0, 0.0, 10.0, 14.0);
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    let (edited, a) = tessellate(&mut e, doc, 0.05, Some(&k));
    let k2 = keys(&edited);
    assert_eq!(k2[0], k[0]);
    assert_ne!(k2[1], k[1], "the body changed: its mesh is another");
    assert_eq!(k2[2], k[2]);
    assert_eq!(sent(&edited), [false, true, false]);
    let positions = floats(&a, "positions");
    // a box: six faces of four corners, which a face's two triangles share
    assert_eq!(positions.len(), 6 * 4 * 3);
    assert!(
        positions
            .chunks_exact(3)
            .any(|p| (p[1] - 14.0).abs() < 1e-6),
        "the deeper box's mesh"
    );

    // undone: the meshes of before by name, kept by the client and the
    // engine alike
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let both: Vec<String> = k.iter().chain(&k2).cloned().collect();
    let (undone, a) = tessellate(&mut e, doc, 0.05, Some(&both));
    assert_eq!(keys(&undone), k, "an undo names the meshes of before");
    assert_eq!(sent(&undone), [false, false, false]);
    assert!(floats(&a, "positions").is_empty());

    // another tolerance: every body named anew, every one sent
    let (finer, _) = tessellate(&mut e, doc, 0.01, Some(&both));
    let k3 = keys(&finer);
    assert!(k3.iter().all(|x| !both.contains(x)), "{k3:?}");
    assert_eq!(sent(&finer), [true, true, true]);
}

#[test]
fn the_pieces_are_the_wholes_triangles_on_one_thread_or_many() {
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let mut e = Engine::default();
            let (doc, _) = three_boxes(&mut e);
            let r = fillet(&mut e, doc, 10.0, 0.0, 2.0);
            assert_eq!(r["recompute"]["ok"], true, "{r}");
            let (whole, w) = tessellate(&mut e, doc, 0.01, None);
            let (pieces, p) = tessellate(&mut e, doc, 0.01, Some(&[]));
            (whole, w, pieces, p)
        })
    };
    let (whole, w, pieces, p) = run(1);
    let (_, w8, _, p8) = run(8);
    for name in ["positions", "normals", "edge_positions", "vertex_positions"] {
        assert_eq!(
            floats(&w, name),
            floats(&p, name),
            "{name}: the pieces one after another are the whole"
        );
        assert_eq!(
            floats(&w, name),
            floats(&w8, name),
            "{name}: one thread and eight"
        );
        assert_eq!(
            floats(&p, name),
            floats(&p8, name),
            "{name}: one thread and eight, as pieces"
        );
    }
    // the whole's faces number on through the bodies; each piece's from one
    let faces = whole["faces"].as_array().unwrap().len();
    let counted: u64 = pieces["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["counts"][0].as_u64().unwrap())
        .sum();
    assert_eq!(faces as u64, counted);
    assert_eq!(pieces["pieces"][0]["faces"][0]["element"], "Face1");
    assert_eq!(pieces["pieces"][1]["faces"][0]["element"], "Face1");
}

/// A Rebuild (`doc.recompute`, forced) builds every feature again from the
/// same inputs, and what it builds can differ from before (the engine's OCCT
/// changed since a part's results were made: a cut that left a face now
/// cuts): every body is named anew and sent, so the client
/// never keeps the shape of before. A recompute not forced names them as
/// they were.
#[test]
fn a_rebuild_names_every_body_anew() {
    let mut e = Engine::default();
    let (doc, _) = three_boxes(&mut e);
    let (first, _) = tessellate(&mut e, doc, 0.05, Some(&[]));
    let before = keys(&first);
    call(&mut e, "doc.recompute", json!({"doc": doc, "force": false}));
    let (again, _) = tessellate(&mut e, doc, 0.05, Some(&before));
    assert_eq!(keys(&again), before);
    assert_eq!(sent(&again), vec![false; before.len()]);
    call(&mut e, "doc.recompute", json!({"doc": doc}));
    let (rebuilt, _) = tessellate(&mut e, doc, 0.05, Some(&before));
    let after = keys(&rebuilt);
    assert_eq!(after.len(), before.len());
    assert!(
        after.iter().all(|k| !before.contains(k)),
        "{before:?} {after:?}"
    );
    assert_eq!(sent(&rebuilt), vec![true; after.len()]);
}

/// Each face and edge says its shape with the mesh, so the view takes only what a tool's input
/// takes: a box with one upright edge rounded has its round face, its flat
/// ones, the round's quarter circles and its straight edges; whole or as
/// pieces, and as the topology has them.
#[test]
fn every_face_and_edge_says_its_shape() {
    let mut e = Engine::default();
    let doc = part(&mut e, "Kinds");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let r = fillet(&mut e, doc, 10.0, 10.0, 2.0);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let count = |list: &Value, kind: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == kind)
            .count()
    };
    let (whole, _) = tessellate(&mut e, doc, 0.05, None);
    let faces = &whole["faces"];
    let edges = &whole["edges"];
    assert_eq!(count(faces, "round"), 1, "the round: {faces}");
    assert_eq!(
        count(faces, "flat"),
        6,
        "the box's six sides, one cut short: {faces}"
    );
    assert_eq!(count(faces, "other"), 0, "{faces}");
    assert_eq!(
        count(edges, "circular"),
        2,
        "the round's quarter circles: {edges}"
    );
    let n = edges.as_array().unwrap().len();
    assert_eq!(
        count(edges, "straight"),
        n - 2,
        "every other edge is a line: {edges}"
    );
    // as the engine's topology numbers them
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let t = &bodies.iter().next().expect("one body").shape.topology;
    for (i, f) in faces.as_array().unwrap().iter().enumerate() {
        let want = if t.faces[i].surface == 0 {
            "flat"
        } else {
            "round"
        };
        assert_eq!(f["kind"], want, "Face{}", i + 1);
    }
    // the pieces say the same
    let (pieces, _) = tessellate(&mut e, doc, 0.05, Some(&[]));
    let p = &pieces["pieces"][0];
    assert_eq!(count(&p["faces"], "round"), 1, "{p}");
    assert_eq!(count(&p["edges"], "circular"), 2, "{p}");
}
