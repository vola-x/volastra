//! Suppress and Unsuppress through the protocol:
//! `feature.suppress` leaves features out of the build, one
//! undo step; what builds on one builds on the part as it is without it;
//! what does not build without it is suppressed with it, never failed;
//! putting one back puts back what it went with; the tree says each, and
//! the file keeps it. Each test names the behaviour.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::*;
use serde_json::{Value, json};

fn suppress(e: &mut Engine, doc: DocId, features: &[&str], on: bool) -> Value {
    call(
        e,
        "feature.suppress",
        json!({"doc": doc, "features": features, "suppressed": on}),
    )
}

fn row(tree: &Value, name: &str) -> Value {
    tree["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("{name} is no row: {}", tree["part"]["features"]))
        .clone()
}

/// Whether a row is suppressed, and with what: (row's flag, status).
fn said(tree: &Value, name: &str) -> (bool, Value) {
    let r = row(tree, name);
    (r["suppressed"].as_bool().unwrap(), r["status"].clone())
}

fn mine() -> Value {
    json!({"state": "suppressed"})
}

fn with(name: &str) -> Value {
    json!({"state": "suppressed", "with": name})
}

/// Nothing in the tree failed.
fn no_failures(tree: &Value) {
    for (name, o) in tree["objects"].as_object().unwrap() {
        assert_ne!(o["status"]["state"], "error", "{name}: {}", o["status"]);
    }
}

fn total(v: &[(u64, String)]) -> f64 {
    v.iter().map(|(_, x)| x.parse::<f64>().unwrap()).sum()
}

fn cut_across(e: &mut Engine, doc: DocId, y: f64) -> String {
    let sketch = rectangle(e, doc, -5.0, y, 60.0, 1.0);
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 40.0}, "options": {"end": "mid_plane", "operation": "cut"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    r["feature"].as_str().unwrap().to_owned()
}

/// A fillet suppressed leaves its body as it was before it, the row struck
/// out (its own) and nothing failed; one undo step, named for it; put
/// back, the body is rounded again; Undo and Redo go back and forth.
#[test]
fn a_suppressed_fillet_leaves_its_body_as_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Fillet");
    let pad = boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let made = fillet(&mut e, doc, 10.0, 0.0, 2.0);
    let round = made["feature"].as_str().unwrap().to_owned();
    let rounded = volumes(&e, doc);
    let t = suppress(&mut e, doc, &[&round], true);
    assert_eq!(said(&t, &round), (true, mine()));
    assert_eq!(said(&t, &pad), (false, json!({"state": "ok"})));
    assert_eq!(t["objects"][&round]["status"], mine());
    no_failures(&t);
    assert_eq!(
        t["undo"][0],
        format!("Suppress {}", row(&t, &round)["label"].as_str().unwrap())
    );
    let boxed = volumes(&e, doc);
    assert_eq!(boxed.len(), 1);
    assert!((total(&boxed) - 500.0).abs() < 1e-6, "{boxed:?}");
    // the same again changes nothing, and is no step
    let again = suppress(&mut e, doc, &[&round], true);
    assert_eq!(again["undo"], t["undo"]);
    let t = suppress(&mut e, doc, &[&round], false);
    assert_eq!(said(&t, &round), (false, json!({"state": "ok"})));
    assert_eq!(volumes(&e, doc), rounded);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(said(&tree(&mut e, doc), &round), (true, mine()));
    assert_eq!(volumes(&e, doc), boxed);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(!said(&tree(&mut e, doc), &round).0);
    assert_eq!(volumes(&e, doc), rounded);
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(volumes(&e, doc), boxed);
}

/// A body's first feature suppressed takes with it what is built on that
/// body (suppressed with it, saying so, never failed) and leaves the other
/// body; putting back what went with it puts it back too (its
/// parents), and all of it builds again.
#[test]
fn a_body_suppressed_takes_what_is_built_on_it_and_leaves_the_others() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Two bodies");
    let a = boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let b = boss(&mut e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    let made = fillet(&mut e, doc, 10.0, 0.0, 2.0);
    let round = made["feature"].as_str().unwrap().to_owned();
    let whole = volumes(&e, doc);
    let t = suppress(&mut e, doc, &[&a], true);
    assert_eq!(said(&t, &a), (true, mine()));
    assert_eq!(said(&t, &round), (true, with(&a)));
    assert_eq!(said(&t, &b), (false, json!({"state": "ok"})));
    no_failures(&t);
    let left = volumes(&e, doc);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!((total(&left) - 500.0).abs() < 1e-6, "{left:?}");
    assert_eq!(t["part"]["bodies"].as_array().unwrap().len(), 1);
    // the fillet put back: the box it is on comes back with it
    let t = suppress(&mut e, doc, &[&round], false);
    assert!(!said(&t, &a).0);
    assert_eq!(said(&t, &round), (false, json!({"state": "ok"})));
    assert_eq!(volumes(&e, doc), whole);
    // one step: undone, both are out again
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let t = tree(&mut e, doc);
    assert_eq!(said(&t, &a), (true, mine()));
    assert_eq!(said(&t, &round), (true, with(&a)));
}

/// A cut through two bodies after one body's feature is suppressed cuts
/// the other; with both suppressed it has nothing to cut and goes with
/// them, never failed.
#[test]
fn a_cut_after_a_suppressed_body_cuts_what_is_left() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Cut");
    let a = boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let b = boss(&mut e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    let cut = cut_across(&mut e, doc, 4.0);
    let both = volumes(&e, doc);
    assert!((total(&both) - 900.0).abs() < 1e-6, "{both:?}");
    let t = suppress(&mut e, doc, &[&a], true);
    assert_eq!(said(&t, &cut), (false, json!({"state": "ok"})));
    let left = volumes(&e, doc);
    // B cut across in two: a body each
    assert_eq!(left.len(), 2, "{left:?}");
    assert!((total(&left) - 450.0).abs() < 1e-6, "B cut: {left:?}");
    let t = suppress(&mut e, doc, &[&b], true);
    assert!(said(&t, &cut).0, "{}", row(&t, &cut));
    assert_eq!(t["objects"][&cut]["status"]["state"], "suppressed");
    no_failures(&t);
    assert!(volumes(&e, doc).is_empty());
}

/// A cut suppressed between two bodies and a later cut: the later one
/// builds on the whole part as it is without the first (both bodies, not
/// only the last one made), each body cut once.
#[test]
fn what_follows_a_suppressed_cut_builds_on_the_whole_part_before_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Two cuts");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    boss(&mut e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    let first = cut_across(&mut e, doc, 2.0);
    let second = cut_across(&mut e, doc, 6.0);
    assert!((total(&volumes(&e, doc)) - 800.0).abs() < 1e-6);
    let t = suppress(&mut e, doc, &[&first], true);
    assert_eq!(said(&t, &first), (true, mine()));
    assert_eq!(said(&t, &second), (false, json!({"state": "ok"})));
    no_failures(&t);
    let now = volumes(&e, doc);
    // each body cut once across, in two pieces of 300 and 150: a body each
    assert_eq!(now.len(), 4, "both bodies, each cut once: {now:?}");
    assert!((total(&now) - 900.0).abs() < 1e-6, "{now:?}");
    for (_, v) in &now {
        let v = v.parse::<f64>().unwrap();
        assert!(
            (v - 300.0).abs() < 1e-6 || (v - 150.0).abs() < 1e-6,
            "{now:?}"
        );
    }
}

/// A cut that fails is skipped as a suppressed one is: a later cut builds
/// on the whole part before it. It passed its last base's bodies alone, so
/// the later cut lost the other body.
#[test]
fn what_follows_a_failed_cut_builds_on_the_whole_part_before_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Failed cut");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    boss(&mut e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    // a cut that touches nothing fails
    let sketch = rectangle(&mut e, doc, -5.0, 100.0, 60.0, 1.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 40.0}, "options": {"end": "mid_plane", "operation": "cut"}}}),
    );
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    let failed = r["feature"].as_str().unwrap().to_owned();
    let second = cut_across(&mut e, doc, 6.0);
    let t = tree(&mut e, doc);
    assert_eq!(said(&t, &second), (false, json!({"state": "ok"})));
    assert_eq!(status_of(&t, &failed)["state"], "error");
    let now = volumes(&e, doc);
    // each body cut once across, in two pieces of 300 and 150: a body each
    assert_eq!(now.len(), 4, "both bodies, each cut once: {now:?}");
    assert!((total(&now) - 900.0).abs() < 1e-6, "{now:?}");
    for (_, v) in &now {
        let v = v.parse::<f64>().unwrap();
        assert!(
            (v - 300.0).abs() < 1e-6 || (v - 150.0).abs() < 1e-6,
            "{now:?}"
        );
    }
}

/// A sketch on a reference plane, and an extrude of it: the plane
/// suppressed is not listed, the sketch and the extrude go with it (the
/// sketch, losing its plane, would otherwise stay where it was); the
/// extrude put back puts the plane back.
#[test]
fn a_plane_suppressed_takes_the_sketch_on_it_and_what_is_made_of_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plane");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "XY_Plane", "element": ""}]}, "params": {"offset": 10.0}, "options": {"plane_method": "offset"}}}),
    );
    let plane = made["feature"].as_str().unwrap().to_owned();
    let s = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": plane, "element": ""}}),
    );
    let sketch = s["sketch"].as_str().unwrap().to_owned();
    let c = [[0.0, 0.0], [8.0, 0.0], [8.0, 8.0], [0.0, 8.0]];
    let ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "add_geometry", "geometry": Geometry::Line {start: c[i], end: c[(i + 1) % 4]}}))
        .collect();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Square", "ops": ops}),
    );
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 2.0}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    let pad = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(volumes(&e, doc).len(), 1);
    let t = suppress(&mut e, doc, &[&plane], true);
    assert_eq!(said(&t, &plane), (true, mine()));
    assert_eq!(t["objects"][&sketch]["status"], with(&plane));
    assert_eq!(said(&t, &pad), (true, with(&plane)));
    no_failures(&t);
    assert!(
        !t["part"]["planes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == plane),
        "{}",
        t["part"]["planes"]
    );
    assert!(volumes(&e, doc).is_empty());
    let t = suppress(&mut e, doc, &[&pad], false);
    assert!(!said(&t, &plane).0);
    assert!(!said(&t, &pad).0);
    assert_eq!(t["objects"][&sketch]["status"], json!({"state": "ok"}));
    assert_eq!(volumes(&e, doc).len(), 1);
}

/// What is suppressed is the part's: saved and opened in another engine it
/// is out as it was, the one it went with named, and put back there it
/// builds.
#[test]
fn a_part_saves_and_opens_with_what_is_suppressed() {
    let dir = scratch("suppress-files");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Saved");
    let a = boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    boss(&mut e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    let made = fillet(&mut e, doc, 10.0, 0.0, 2.0);
    let round = made["feature"].as_str().unwrap().to_owned();
    let whole = volumes(&e, doc);
    suppress(&mut e, doc, &[&a], true);
    let out = volumes(&e, doc);
    let file = dir.join("Saved.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut other = Engine::new(0);
    let info = call(&mut other, "doc.open", json!({"path": file}));
    let back: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let t = tree(&mut other, back);
    assert_eq!(said(&t, &a), (true, mine()));
    assert_eq!(said(&t, &round), (true, with(&a)));
    assert_eq!(volumes(&other, back), out);
    suppress(&mut other, back, &[&a], false);
    assert_eq!(
        volumes(&other, back)
            .into_iter()
            .map(|(_, v)| v)
            .collect::<Vec<_>>(),
        whole.into_iter().map(|(_, v)| v).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Refused with why: the part's own planes, nothing named, and while the
/// app has a transaction open (a tool running).
#[test]
fn what_cannot_be_suppressed_is_refused_saying_why() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Refusals");
    let pad = boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let why = refused(
        &mut e,
        "feature.suppress",
        json!({"doc": doc, "features": ["XY_Plane"], "suppressed": true}),
    );
    assert!(why.contains("standard planes"), "{why}");
    let why = refused(
        &mut e,
        "feature.suppress",
        json!({"doc": doc, "features": [], "suppressed": true}),
    );
    assert!(why.starts_with("Select the features"), "{why}");
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Fillet"}),
    );
    let why = refused(
        &mut e,
        "feature.suppress",
        json!({"doc": doc, "features": [pad], "suppressed": true}),
    );
    assert!(why.contains("Finish"), "{why}");
}
