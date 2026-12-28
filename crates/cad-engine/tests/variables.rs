//! Variables through the protocol: dimensions of sketches and inputs of
//! features bound to them, what a change does to the part, the listing
//! the app shows, renames and deletes, and the same after a save and an
//! open or a crash.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};

/// A four-sided sketch on the top plane anchored at the origin, its sides
/// horizontal and vertical, its width the dimension 8 and its height the
/// dimension 9 (the slice of the engine's own tests), extruded 5 mm into a
/// body of its own.
fn constrained_box(e: &mut Engine, doc: DocId, w: f64, h: f64) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    let mut ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "add_geometry", "geometry": {"type": "line", "start": c[i], "end": c[(i + 1) % 4]}}))
        .collect();
    let p = |i: i32, pos: &str| json!({"geo": pending_geo(i as usize), "pos": pos});
    let mut rel = |kind: &str, a: Value, b: Option<Value>, v: Option<f64>| {
        ops.push(json!({"op": "add_constraint", "kind": kind, "first": a, "second": b, "value": v}))
    };
    for i in 0..4 {
        rel(
            "coincident",
            p(i, "end"),
            Some(p((i + 1) % 4, "start")),
            None,
        );
    }
    rel("horizontal", p(0, "none"), None, None);
    rel("horizontal", p(2, "none"), None, None);
    rel("vertical", p(1, "none"), None, None);
    rel("vertical", p(3, "none"), None, None);
    rel("distance", p(0, "none"), None, Some(w));
    rel("distance", p(1, "none"), None, Some(h));
    rel(
        "coincident",
        p(0, "start"),
        Some(json!({"geo": -1, "pos": "start"})),
        None,
    );
    let applied = call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Rectangle", "ops": ops}),
    );
    assert_eq!(applied["state"]["solve"]["dof"], 0, "{applied}");
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 5.0}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    sketch
}

fn bind_dimension(e: &mut Engine, doc: DocId, sketch: &str, constraint: u32, text: &str) {
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Bind", "ops": [{"op": "set_expression", "constraint": constraint, "expression": text}]}),
    );
}

fn dimension(e: &mut Engine, doc: DocId, sketch: &str, constraint: usize) -> (f64, Value) {
    let g = call(e, "sketch.get", json!({"doc": doc, "sketch": sketch}));
    let c = &g["state"]["constraints"][constraint];
    (c["value"].as_f64().unwrap(), c["expression"].clone())
}

fn volume(e: &Engine, doc: DocId) -> f64 {
    volumes(e, doc)[0].1.parse().unwrap()
}

/// A dimension bound to a variable follows it: the sketch solved again,
/// the geometry moved, the feature built on it rebuilt, the part's volume
/// the new one; one undo step each way; the same in a file saved and
/// opened, and after a crash.
#[test]
fn a_sketch_dimension_bound_to_a_variable_follows_it_through_the_part() {
    let dir = scratch("dimension");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "Plate");
    let sketch = constrained_box(&mut e, doc, 20.0, 10.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "20"}),
    );
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "h", "expression": "=w / 2"}),
    );
    bind_dimension(&mut e, doc, &sketch, 8, "=w");
    bind_dimension(&mut e, doc, &sketch, 9, "=h");
    assert_eq!(volume(&e, doc), 20.0 * 10.0 * 5.0);
    let steps = tree(&mut e, doc)["undo"].as_array().unwrap().len();
    // a change of w moves both (h follows w)
    let t = call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "30"}),
    );
    assert_eq!(t["undo"][0], "Edit Variable");
    assert_eq!(t["undo"].as_array().unwrap().len(), steps + 1);
    assert_eq!(volume(&e, doc), 30.0 * 15.0 * 5.0);
    assert_eq!(dimension(&mut e, doc, &sketch, 8), (30.0, json!("=w")));
    let used: Vec<(&str, Vec<&str>)> = t["part"]["variables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["name"].as_str().unwrap(),
                v["used_by"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|u| u.as_str().unwrap())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        used,
        vec![("w", vec!["h", "Sketch1"]), ("h", vec!["Sketch1"])]
    );
    for f in t["part"]["features"].as_array().unwrap() {
        assert_eq!(f["status"]["state"], "ok", "{f}");
    }
    // undone and redone
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(volume(&e, doc), 20.0 * 10.0 * 5.0);
    assert_eq!(dimension(&mut e, doc, &sketch, 8).0, 20.0);
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(volume(&e, doc), 30.0 * 15.0 * 5.0);
    // saved, opened by another engine, changed there
    let file = dir.join("Plate.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut other = Engine::new(0);
    let opened: DocId =
        serde_json::from_value(call(&mut other, "doc.open", json!({"path": file}))["id"].clone())
            .unwrap();
    assert_eq!(volume(&other, opened), 30.0 * 15.0 * 5.0);
    assert_eq!(
        dimension(&mut other, opened, &sketch, 8),
        (30.0, json!("=w"))
    );
    call(
        &mut other,
        "variable.set",
        json!({"doc": opened, "name": "w", "expression": "40"}),
    );
    assert_eq!(volume(&other, opened), 40.0 * 20.0 * 5.0);
    // crashed after more work, recovered, the binding still there
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "12"}),
    );
    let want = state(&mut e, doc);
    let journal = journal_of(&e, doc, &dir);
    drop(e);
    let (mut again, back) = recovered(&journal, options).unwrap();
    assert_eq!(state(&mut again, back), want);
    assert_eq!(volume(&again, back), 12.0 * 6.0 * 5.0);
    let _ = std::fs::remove_dir_all(dir);
}

/// The variable a dimension follows cannot be deleted while it does, and
/// the refusal names the sketch; unbound it can.
#[test]
fn a_variable_a_dimension_follows_is_not_deleted_until_it_is_set_free() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plate");
    let sketch = constrained_box(&mut e, doc, 20.0, 10.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "20"}),
    );
    bind_dimension(&mut e, doc, &sketch, 8, "=w");
    let why = refused(&mut e, "variable.delete", json!({"doc": doc, "name": "w"}));
    assert_eq!(why, "w is used by Sketch1. Change those first.");
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Unbind", "ops": [{"op": "set_expression", "constraint": 8, "expression": null}]}),
    );
    call(&mut e, "variable.delete", json!({"doc": doc, "name": "w"}));
    let left = tree(&mut e, doc)["part"]["variables"].clone();
    assert!(left.is_null() || left == json!([]), "{left}");
    assert_eq!(
        dimension(&mut e, doc, &sketch, 8),
        (20.0, Value::Null),
        "the value it had"
    );
}

/// A name changed is changed in the dimension that follows it, and the
/// next change of the sketch does not bring the old name back.
#[test]
fn renaming_a_variable_renames_it_in_the_sketch_dimension_bound_to_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plate");
    let sketch = constrained_box(&mut e, doc, 20.0, 10.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "20"}),
    );
    bind_dimension(&mut e, doc, &sketch, 8, "=w");
    call(
        &mut e,
        "variable.rename",
        json!({"doc": doc, "from": "w", "to": "width"}),
    );
    assert_eq!(dimension(&mut e, doc, &sketch, 8).1, json!("=width"));
    // any later edit of the sketch
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Other", "ops": [{"op": "placeholder"}]}),
    );
    assert_eq!(dimension(&mut e, doc, &sketch, 8).1, json!("=width"));
    let t = call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "width", "expression": "25"}),
    );
    for f in t["part"]["features"].as_array().unwrap() {
        assert_eq!(f["status"]["state"], "ok", "{f}");
    }
    assert_eq!(dimension(&mut e, doc, &sketch, 8).0, 25.0);
    assert_eq!(volume(&e, doc), 25.0 * 10.0 * 5.0);
}

/// A value the sketch cannot be solved at: the change is taken and the
/// sketch (and what is built on it) shows the failure naming the variable,
/// or the sketch holds the last solution; either way a later value or an
/// undo mends it, and nothing panics.
#[test]
fn a_value_a_sketch_cannot_be_solved_at_is_taken_and_mended_by_a_later_one() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plate");
    let sketch = constrained_box(&mut e, doc, 20.0, 10.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "20"}),
    );
    bind_dimension(&mut e, doc, &sketch, 8, "=w");
    let mut states = vec![];
    for value in ["0", "-5", "0.000000001", "1000000000000", "20"] {
        let t = call(
            &mut e,
            "variable.set",
            json!({"doc": doc, "name": "w", "expression": value}),
        );
        let ok = t["part"]["features"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["status"]["state"] == "ok");
        states.push((value, ok));
        // the engine answers and the document is whole
        assert_eq!(t["part"]["variables"][0]["expression"], value);
    }
    assert_eq!(
        states.last(),
        Some(&("20", true)),
        "mended by a value it fits: {states:?}"
    );
    assert_eq!(volume(&e, doc), 20.0 * 10.0 * 5.0);
    // undone through all of it
    for _ in 0..5 {
        call(&mut e, "doc.undo", json!({"doc": doc}));
    }
    assert_eq!(
        tree(&mut e, doc)["part"]["variables"][0]["expression"],
        "20"
    );
}

/// The listing in the document's state: text, value, comment, error,
/// users by label, former names; in the order the variables were made.
#[test]
fn the_listing_in_the_document_state_says_everything_about_each_variable() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plate");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    fillet(&mut e, doc, 20.0, 0.0, 2.0);
    for (name, text, comment) in [
        ("width", "40", Some("overall")),
        ("half", "=width / 2", None),
        ("zero", "0", None),
        ("ratio", "=width / zero", Some("does not have a value")),
        ("r", "1.5", None),
    ] {
        let mut p = json!({"doc": doc, "name": name, "expression": text});
        if let Some(c) = comment {
            p["comment"] = json!(c);
        }
        call(&mut e, "variable.set", p);
    }
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": "Fillet"}),
    );
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": "Fillet", "expressions": {"radius": "=r"},
               "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": got["call"]["inputs"]["edges"]}, "params": {"radius": 1.5}, "options": {"type": "fillet"}}}),
    );
    call(
        &mut e,
        "variable.rename",
        json!({"doc": doc, "from": "half", "to": "h2"}),
    );
    let t = tree(&mut e, doc);
    let l = t["part"]["variables"].as_array().unwrap();
    let names: Vec<&str> = l.iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["width", "h2", "zero", "ratio", "r"]);
    assert_eq!(l[0]["comment"], "overall");
    assert_eq!(
        (l[0]["value"].as_f64(), l[0]["error"].clone()),
        (Some(40.0), Value::Null)
    );
    assert_eq!(l[0]["used_by"], json!(["h2", "ratio"]));
    assert_eq!(l[1]["expression"], "=width / 2");
    assert_eq!(l[1]["former"], json!(["half"]));
    // sent by its id, its English beside it
    assert_eq!(l[3]["error"]["id"], "core-expr-division-by-zero");
    assert_eq!(l[3]["error"]["en"], "Division by zero");
    assert_eq!(l[3]["comment"], "does not have a value");
    assert_eq!(l[4]["used_by"], json!(["Fillet1"]));
    // what the feature panel lists for the fillet: its radius with its text
    let props = call(
        &mut e,
        "object.properties",
        json!({"doc": doc, "object": "Fillet"}),
    );
    let radius = props["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Radius")
        .unwrap();
    assert_eq!(radius["expression"], "=r");
    // refusals, in the app's words
    for (params, says) in [
        (
            json!({"name": "2x", "expression": "1"}),
            "is not a valid name",
        ),
        (json!({"name": "mm", "expression": "1"}), "is already"),
        (
            json!({"name": "ok", "expression": "=nope"}),
            "No variable is called nope",
        ),
        (json!({"name": "ok", "expression": "1 +"}), ""),
        (
            json!({"name": "width", "expression": "=h2"}),
            "cannot use itself",
        ),
        (json!({"name": "fresh"}), "needs a value"),
    ] {
        let mut p = params.clone();
        p["doc"] = json!(doc);
        let why = refused(&mut e, "variable.set", p);
        assert!(why.contains(says) && !why.is_empty(), "{params}: {why}");
    }
    for (from, to, says) in [
        ("nope", "x", "No variable is called nope"),
        ("r", "width", "already"),
        ("r", "9", "not a valid name"),
    ] {
        let why = refused(
            &mut e,
            "variable.rename",
            json!({"doc": doc, "from": from, "to": to}),
        );
        assert!(why.contains(says), "{from} -> {to}: {why}");
    }
    let why = refused(&mut e, "variable.delete", json!({"doc": doc, "name": "r"}));
    assert_eq!(why, "r is used by Fillet1. Change those first.");
    // none of the refusals was a step
    assert_eq!(tree(&mut e, doc)["undo"], t["undo"]);
}

/// A variable changed inside the app's open edit session joins it: one
/// step for the session; one refused part way takes back its own changes
/// and not the session's earlier ones.
#[test]
fn variable_requests_in_a_session_join_it_and_a_refused_one_takes_back_only_itself() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plate");
    let sketch = constrained_box(&mut e, doc, 20.0, 10.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "20"}),
    );
    bind_dimension(&mut e, doc, &sketch, 8, "=w");
    let steps = tree(&mut e, doc)["undo"].as_array().unwrap().len();
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch1"}),
    );
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "26"}),
    );
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "d", "expression": "=w * 2"}),
    );
    let before = state(&mut e, doc);
    // refused part way: a ring
    assert!(
        refused(
            &mut e,
            "variable.set",
            json!({"doc": doc, "name": "w", "expression": "=d"})
        )
        .contains("cannot use itself")
    );
    assert_eq!(state(&mut e, doc), before);
    assert_eq!(volume(&e, doc), 26.0 * 10.0 * 5.0);
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    let t = tree(&mut e, doc);
    assert_eq!(
        t["undo"].as_array().unwrap().len(),
        steps + 1,
        "one step for the session"
    );
    assert_eq!(t["undo"][0], "Edit Sketch1");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(volume(&e, doc), 20.0 * 10.0 * 5.0);
    assert_eq!(
        tree(&mut e, doc)["part"]["variables"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "d is gone with the session"
    );
}

/// A sketch's dimension that varies by configuration: once
/// each configuration has been shown, going from one to another leaves the
/// others built and builds nothing, whichever was showing before.
#[test]
fn switching_configurations_of_a_sketch_that_varies_leaves_the_others_built() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plate");
    let sketch = constrained_box(&mut e, doc, 20.0, 10.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "20"}),
    );
    bind_dimension(&mut e, doc, &sketch, 8, "=w");
    let id = |t: &Value, name: &str| {
        t["part"]["configurations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    };
    call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Medium"}),
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Long"}),
    );
    let (default, medium, long) = (id(&t, "Default"), id(&t, "Medium"), id(&t, "Long"));
    for (c, w) in [(medium, "31.7"), (long, "43.3")] {
        call(
            &mut e,
            "configuration.set_value",
            json!({"doc": doc, "id": c, "variable": "w", "expression": w}),
        );
    }
    // each shown once: built
    for c in [default, medium, long] {
        call(&mut e, "configuration.show", json!({"doc": doc, "id": c}));
    }
    let statuses = |t: &Value| -> Vec<(String, String)> {
        t["part"]["configurations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["name"].as_str().unwrap().to_owned(),
                    c["status"].as_str().unwrap_or("none").to_owned(),
                )
            })
            .collect()
    };
    let all_built = |t: &Value| statuses(t).iter().all(|(_, s)| s == "built");
    // round and round, in every order: nothing goes out of date, nothing is built
    for c in [default, long, medium, default, medium, long, default] {
        let before = e.docs[&doc].built_anew;
        let t = call(&mut e, "configuration.show", json!({"doc": doc, "id": c}));
        assert!(all_built(&t), "showing {c}: {:?}", statuses(&t));
        assert_eq!(
            e.docs[&doc].built_anew, before,
            "showing {c} built something"
        );
    }
}

/// A triangle anchored at the origin, its base horizontal and as long as
/// dimension 5, its other sides 25 and 17 long: solved by iteration, not
/// by one linear step. Extruded 5 mm.
fn triangle(e: &mut Engine, doc: DocId, base: f64) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let c = [[0.0, 0.0], [base, 0.0], [1.6, 16.9]];
    let mut ops: Vec<Value> = (0..3)
        .map(|i| json!({"op": "add_geometry", "geometry": {"type": "line", "start": c[i], "end": c[(i + 1) % 3]}}))
        .collect();
    let p = |i: i32, pos: &str| json!({"geo": pending_geo(i as usize), "pos": pos});
    let mut rel = |kind: &str, a: Value, b: Option<Value>, v: Option<f64>| {
        ops.push(json!({"op": "add_constraint", "kind": kind, "first": a, "second": b, "value": v}))
    };
    for i in 0..3 {
        rel(
            "coincident",
            p(i, "end"),
            Some(p((i + 1) % 3, "start")),
            None,
        );
    }
    rel("horizontal", p(0, "none"), None, None);
    rel(
        "coincident",
        p(0, "start"),
        Some(json!({"geo": -1, "pos": "start"})),
        None,
    );
    rel("distance", p(0, "none"), None, Some(base));
    rel("distance", p(1, "none"), None, Some(25.0));
    rel("distance", p(2, "none"), None, Some(17.0));
    let applied = call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Triangle", "ops": ops}),
    );
    assert_eq!(applied["state"]["solve"]["dof"], 0, "{applied}");
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1,
               "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 5.0},
               "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    sketch
}

/// The same of a sketch the solver iterates on: the geometry a
/// configuration comes to must not depend on which one was showing before
/// it, or every switch finds the others changed and builds them again.
#[test]
fn switching_configurations_of_an_iterated_sketch_leaves_the_others_built() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Gusset");
    let sketch = triangle(&mut e, doc, 20.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "20"}),
    );
    bind_dimension(&mut e, doc, &sketch, 5, "=w");
    let id = |t: &Value, name: &str| {
        t["part"]["configurations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    };
    call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Medium"}),
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Long"}),
    );
    let (default, medium, long) = (id(&t, "Default"), id(&t, "Medium"), id(&t, "Long"));
    for (c, w) in [(medium, "24.3"), (long, "30.1")] {
        call(
            &mut e,
            "configuration.set_value",
            json!({"doc": doc, "id": c, "variable": "w", "expression": w}),
        );
    }
    for c in [default, medium, long] {
        call(&mut e, "configuration.show", json!({"doc": doc, "id": c}));
    }
    let statuses = |t: &Value| -> Vec<(String, String)> {
        t["part"]["configurations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["name"].as_str().unwrap().to_owned(),
                    c["status"].as_str().unwrap_or("none").to_owned(),
                )
            })
            .collect()
    };
    for c in [default, long, medium, default, medium, long, default] {
        let before = e.docs[&doc].built_anew;
        let t = call(&mut e, "configuration.show", json!({"doc": doc, "id": c}));
        assert!(
            statuses(&t).iter().all(|(_, s)| s == "built"),
            "showing {c}: {:?}",
            statuses(&t)
        );
        assert_eq!(
            e.docs[&doc].built_anew, before,
            "showing {c} built something"
        );
    }
}

/// A spacing bound to an expression that comes to a minus goes the way of its
/// sign, as the same minus typed does: the call's minus turns the pattern
/// round, and the bound number carries the minus too.
#[test]
fn a_spacing_bound_to_a_minus_goes_the_way_a_minus_typed_does() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Row");
    let pin = boss(&mut e, doc, 0.0, 0.0, 6.0, 6.0, 4.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "pitch", "expression": "10"}),
    );
    let mut row = |expressions: Value| {
        let r = call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "expressions": expressions, "call": tool_call(
                "feature.linear_pattern",
                json!({"bodies": [{"object": pin}], "direction": [{"object": "X_Axis", "element": ""}]}),
                json!({"spacing": -10.0, "count": 2}),
                json!({"of": "bodies"}),
            )}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
        let m = call(&mut e, "part.mass_properties", json!({"doc": doc}));
        let mut x: Vec<f64> = m["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["centre"][0].as_f64().unwrap())
            .collect();
        x.sort_by(f64::total_cmp);
        call(&mut e, "doc.undo", json!({"doc": doc}));
        x
    };
    let typed = row(json!({}));
    let bound = row(json!({"spacing": "=-pitch"}));
    assert!(typed[0] < -5.0, "a minus typed goes toward -x: {typed:?}");
    assert_eq!(typed, bound);
}
