//! Free mode's note and Edit through
//! the engine's requests as the app sends them: a body a tool made new keeps
//! how it was made while it is as the tool left it (`Body.made`), and
//! `part.remake` inside the app's transaction puts the tool back to edit, the
//! body keeping its id, name and looks; Cancel restores; a note survives a
//! save, an open and a recovery. Generated parts only.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

fn curves_of(t: &Value) -> String {
    t["part"]["free_curves"]
        .as_str()
        .expect("the Curves")
        .to_owned()
}

fn bodies_of(t: &Value) -> Vec<Value> {
    t["part"]["bodies"].as_array().unwrap().clone()
}

fn cubic(p: [[f64; 3]; 4]) -> Value {
    json!({"type": "b_spline", "poles": p, "knots": [0.0, 1.0], "multiplicities": [4, 4], "degree": 3})
}

fn sections() -> Vec<Value> {
    vec![
        cubic([
            [0.0, 0.0, 0.0],
            [10.0, 4.0, 0.0],
            [20.0, -4.0, 0.0],
            [30.0, 0.0, 0.0],
        ]),
        cubic([
            [0.0, 0.0, 15.0],
            [10.0, 6.0, 15.0],
            [20.0, -2.0, 15.0],
            [30.0, 0.0, 15.0],
        ]),
        cubic([
            [0.0, 0.0, 30.0],
            [10.0, 3.0, 30.0],
            [20.0, -5.0, 30.0],
            [30.0, 0.0, 30.0],
        ]),
        cubic([
            [0.0, 5.0, 45.0],
            [10.0, 3.0, 45.0],
            [20.0, -5.0, 45.0],
            [30.0, 0.0, 45.0],
        ]),
    ]
}

fn add_curves(e: &mut Engine, doc: DocId, sketch: &str, shapes: &[Value]) {
    begin(e, doc, "Curves");
    let ops: Vec<Value> = shapes
        .iter()
        .map(|s| json!({"op": "add_space", "shape": s}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Curves", "ops": ops}),
    );
    commit(e, doc);
}

fn loft_of(sketch: &str, curves: &[u32]) -> Value {
    let rows: Vec<Value> = curves
        .iter()
        .map(|g| {
            json!({"from": "curve", "contact": "contact",
            "curve": {"object": sketch, "element": format!("Geo{g}")}})
        })
        .collect();
    json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!(rows))}, "options": {"start_tension": "1", "end_tension": "1", "result": "surface"}})
}

/// A tool run as the app runs it, begin to OK: the tree after.
fn ok(e: &mut Engine, doc: DocId, name: &str, spec: Value) -> Value {
    begin(e, doc, name);
    let r = call(e, "feature.create", json!({"doc": doc, "call": spec}));
    assert_eq!(r["recompute"]["ok"], true, "{name}: {r}");
    commit(e, doc);
    tree(e, doc)
}

/// A blank part in Free mode with four curves in its Curves, lofted through
/// the first three: it, its Curves and the loft's body's name.
fn lofted(e: &mut Engine) -> (DocId, String, String) {
    let doc = part(e, "Note");
    let c = curves_of(&call(
        e,
        "part.set_mode",
        json!({"doc": doc, "mode": "free"}),
    ));
    add_curves(e, doc, &c, &sections());
    let t = ok(e, doc, "Loft", loft_of(&c, &[0, 1, 2]));
    let name = bodies_of(&t)[0]["name"].as_str().unwrap().to_owned();
    (doc, c, name)
}

/// A tool that takes the Curves leaves them shown in Free mode, Hide and
/// Show the user's alone; in Features mode a
/// feature still hides the sketch it absorbed.
#[test]
fn a_loft_through_the_curves_leaves_them_shown_in_free_mode_only() {
    let mut e = Engine::new(0);
    let (doc, c, _) = lofted(&mut e);
    let t = tree(&mut e, doc);
    assert_eq!(
        t["objects"][&c]["visible"], true,
        "the Curves shown: {}",
        t["objects"][&c]
    );
    // in Features mode the same Curves, an ordinary 3D sketch, are hidden by
    // the loft that takes them
    let doc = part(&mut e, "Features");
    let c = curves_of(&call(
        &mut e,
        "part.set_mode",
        json!({"doc": doc, "mode": "free"}),
    ));
    add_curves(&mut e, doc, &c, &sections());
    call(
        &mut e,
        "part.set_mode",
        json!({"doc": doc, "mode": "features"}),
    );
    let t = ok(&mut e, doc, "Loft", loft_of(&c, &[0, 1, 2]));
    assert_eq!(
        t["objects"][&c]["visible"], false,
        "absorbed: {}",
        t["objects"][&c]
    );
}

fn geometry_of(e: &mut Engine, doc: DocId) -> Vec<Value> {
    let g = call(e, "part.geometry", json!({"doc": doc}));
    g["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let mut b = b.clone();
            b.as_object_mut().unwrap().remove("name");
            b
        })
        .collect()
}

/// The loft folded says how it was made; a curve moved, Edit and OK make it
/// again through the curves as they are now, the same body (id, name,
/// label, material and the user's name kept).
#[test]
fn edit_remakes_a_loft_through_its_curves_as_they_are_now() {
    let mut e = Engine::new(0);
    let (doc, c, name) = lofted(&mut e);
    let t = tree(&mut e, doc);
    let body = bodies_of(&t)[0].clone();
    assert_eq!(body["made"], "Loft", "{body}");
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [name], "change": {"set": "material", "value": "Steel"}}),
    );
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [name], "change": {"set": "label", "value": "Hull"}}),
    );
    // the middle curve's start moved, a drag of its own
    begin(&mut e, doc, "Drag");
    for phase in ["begin", "end"] {
        call(
            &mut e,
            "sketch.move_point",
            json!({"doc": doc, "sketch": c, "geo": 1, "pos": "start", "to": [-3.0, 2.0], "to3": [-3.0, 2.0, 15.0], "phase": phase}),
        );
    }
    commit(&mut e, doc);
    let before = geometry_of(&mut e, doc);
    // Edit: the loft back, its three curves picked
    begin(&mut e, doc, "Edit Surface-Loft1");
    let r = call(&mut e, "part.remake", json!({"doc": doc, "body": name}));
    let f = r["feature"].as_str().unwrap().to_owned();
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["tool"], "feature.loft");
    // the Curves stay a row of their own while it is open, never its child: the Features panel keeps listing them
    let open = tree(&mut e, doc);
    let rows = open["part"]["features"].as_array().unwrap();
    assert!(rows.iter().any(|r| r["name"] == c.as_str()), "{rows:?}");
    assert!(
        rows.iter().all(|r| !r["children"]
            .as_array()
            .is_some_and(|k| k.iter().any(|x| x == c.as_str()))),
        "{rows:?}"
    );
    assert_eq!(
        got["call"]["inputs"]["profiles"].as_array().unwrap().len(),
        3
    );
    commit(&mut e, doc);
    let t = tree(&mut e, doc);
    let rows: Vec<&str> = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(rows, ["Base", c.as_str()]);
    let now = bodies_of(&t);
    assert_eq!(now.len(), 1);
    assert_eq!(now[0]["id"], body["id"]);
    assert_eq!(now[0]["name"], body["name"]);
    assert_eq!(now[0]["label"], "Hull");
    assert_eq!(now[0]["material"], "Steel");
    assert_eq!(now[0]["made"], "Loft");
    let after = geometry_of(&mut e, doc);
    assert_ne!(after, before, "the loft made again");
    // as a loft through the curves as they are now
    let doc2 = part(&mut e, "Again");
    let s = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc2, "support": {"on": "space"}}),
    )["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let moved =
        call(&mut e, "sketch.get", json!({"doc": doc, "sketch": c}))["state"]["space"]["geometry"]
            .as_array()
            .unwrap()
            .clone();
    add_curves(&mut e, doc2, &s, &moved);
    create(&mut e, doc2, loft_of(&s, &[0, 1, 2]));
    assert_eq!(after, geometry_of(&mut e, doc2));
    // undo and redo across the Edit
    assert_eq!(
        serde_json::from_value::<Vec<String>>(t["undo"].clone()).unwrap()[0],
        "Edit Surface-Loft1"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(geometry_of(&mut e, doc), before);
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(geometry_of(&mut e, doc), after);
}

/// Edit then Cancel: as it was.
#[test]
fn edit_then_cancel_changes_nothing() {
    let mut e = Engine::new(0);
    let (doc, _, name) = lofted(&mut e);
    let before = tree(&mut e, doc);
    begin(&mut e, doc, "Edit");
    call(&mut e, "part.remake", json!({"doc": doc, "body": name}));
    abort(&mut e, doc);
    assert_eq!(tree(&mut e, doc), before);
}

/// A tool that changes the body drops its note in that step; undo brings it
/// back. A body a collapse made and one a fillet changed keep none.
#[test]
fn a_note_holds_only_while_the_body_is_as_its_tool_left_it() {
    let mut e = Engine::new(0);
    let (doc, _, name) = lofted(&mut e);
    // the loft's top edge, carried on by Extend Surface
    let top = {
        let all = e.docs[&doc].bodies_at_bar().unwrap();
        let b = all.iter().next().unwrap();
        let k = b
            .shape
            .topology
            .edges
            .iter()
            .position(|x| (x.low[2] - 30.0).abs() < 1e-6 && (x.high[2] - 30.0).abs() < 1e-6)
            .unwrap();
        format!("Edge{}", k + 1)
    };
    let t = ok(
        &mut e,
        doc,
        "Extend Surface",
        json!({"tool": "feature.extend_surface", "version": 1, "inputs": {"edges": [{"object": "Part", "element": top}]}, "params": {"distance": 4.0}, "options": {"extension": "same_surface"}}),
    );
    assert!(bodies_of(&t)[0]["made"].is_null(), "{}", bodies_of(&t)[0]);
    let why = {
        begin(&mut e, doc, "Edit");
        let w = refused(&mut e, "part.remake", json!({"doc": doc, "body": name}));
        abort(&mut e, doc);
        w
    };
    assert!(why.contains("has no history"), "{why}");
    let u = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(bodies_of(&u)[0]["made"], "Loft");

    // a collapse's bodies and a fillet's keep none
    let doc = part(&mut e, "Box");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    call(&mut e, "part.collapse", json!({"doc": doc}));
    call(&mut e, "part.set_mode", json!({"doc": doc, "mode": "free"}));
    assert!(bodies_of(&tree(&mut e, doc))[0]["made"].is_null());
    let edge = edge_at(&e, doc, 0.0, 0.0);
    let t = ok(
        &mut e,
        doc,
        "Fillet",
        json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 1.0}}),
    );
    assert!(bodies_of(&t)[0]["made"].is_null());
    // and Edit outside a transaction, or in Features mode, is refused
    let name = bodies_of(&t)[0]["name"].as_str().unwrap().to_owned();
    assert_eq!(
        refused(&mut e, "part.remake", json!({"doc": doc, "body": name})),
        "Edit needs a change to be in progress. Begin one first."
    );
}

/// A curve of the loft deleted: Edit opens the loft with that pick lost; a
/// new curve picked, OK.
#[test]
fn a_lost_pick_is_picked_again_in_edit() {
    let mut e = Engine::new(0);
    let (doc, c, name) = lofted(&mut e);
    let id = bodies_of(&tree(&mut e, doc))[0]["id"].clone();
    begin(&mut e, doc, "Delete");
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": c, "name": "Delete", "ops": [{"op": "delete_geometry", "geo": 2}]}),
    );
    commit(&mut e, doc);
    // the body as it was: nothing updates on its own
    assert_eq!(bodies_of(&tree(&mut e, doc))[0]["made"], "Loft");
    begin(&mut e, doc, "Edit");
    let f = call(&mut e, "part.remake", json!({"doc": doc, "body": name}))["feature"]
        .as_str()
        .unwrap()
        .to_owned();
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    let lost = got["lost"].as_array().map_or(0, |l| l.len());
    let verdicts = got["verdicts"].to_string();
    assert!(lost > 0 || verdicts.contains("lost"), "{got}");
    // the curve after it, now the third, picked in its place
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": loft_of(&c, &[0, 1, 2])}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    commit(&mut e, doc);
    let t = tree(&mut e, doc);
    assert_eq!(bodies_of(&t).len(), 1);
    assert_eq!(bodies_of(&t)[0]["id"], id);
}

/// A tool that made several bodies (a pattern's copies) notes each: Edit
/// from either remakes both, and one changed by another tool drops both.
#[test]
fn a_note_of_several_bodies_holds_for_all_of_them() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Copies");
    boss(&mut e, doc, 0.0, 0.0, 8.0, 8.0, 4.0);
    call(&mut e, "part.collapse", json!({"doc": doc}));
    call(&mut e, "part.set_mode", json!({"doc": doc, "mode": "free"}));
    let source = bodies_of(&tree(&mut e, doc))[0]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let t = ok(
        &mut e,
        doc,
        "Linear Pattern",
        tool_call(
            "feature.linear_pattern",
            json!({"bodies": [{"object": source}], "direction": [{"object": "X_Axis", "element": ""}]}),
            json!({"spacing": 20.0, "count": 3}),
            json!({"of": "bodies"}),
        ),
    );
    let all = bodies_of(&t);
    assert_eq!(all.len(), 3, "{all:?}");
    assert!(all[0]["made"].is_null());
    assert_eq!(all[1]["made"], "Linear Pattern");
    assert_eq!(all[2]["made"], "Linear Pattern");
    let ids: Vec<Value> = all.iter().map(|b| b["id"].clone()).collect();
    // Edit from the second copy, a wider spacing: both move, ids kept
    let second = all[2]["name"].as_str().unwrap().to_owned();
    begin(&mut e, doc, "Edit");
    let f = call(&mut e, "part.remake", json!({"doc": doc, "body": second}))["feature"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": tool_call(
            "feature.linear_pattern",
            json!({"bodies": [{"object": source}], "direction": [{"object": "X_Axis", "element": ""}]}),
            json!({"spacing": 30.0, "count": 3}),
            json!({"of": "bodies"}),
        )}),
    );
    commit(&mut e, doc);
    let t = tree(&mut e, doc);
    let now: Vec<Value> = bodies_of(&t).iter().map(|b| b["id"].clone()).collect();
    assert_eq!(now, ids);
    let m = call(&mut e, "part.mass_properties", json!({"doc": doc}));
    let xs: Vec<f64> = m["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["centre"][0].as_f64().unwrap())
        .collect();
    assert!(xs.iter().any(|x| (x - 64.0).abs() < 1e-6), "{xs:?}");
    // one copy filleted: both notes go
    let edge = edge_holding(&e, doc, [64.0, 0.0, 0.0]);
    let t = ok(
        &mut e,
        doc,
        "Fillet",
        json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 1.0}}),
    );
    assert!(
        bodies_of(&t).iter().all(|b| b["made"].is_null()),
        "{:?}",
        bodies_of(&t)
    );
}

/// Notes through a save, an open and a journal recovery: Edit works there.
#[test]
fn notes_save_open_and_recover() {
    let dir = scratch("free-notes");
    let mut e = Engine::with_options(0, journaled(&dir));
    let (doc, _, name) = lofted(&mut e);
    let path = dir.join("noted.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": path}));
    let mut again = Engine::new(0);
    let opened: DocId =
        serde_json::from_value(call(&mut again, "doc.open", json!({"path": path}))["id"].clone())
            .unwrap();
    assert_eq!(bodies_of(&tree(&mut again, opened))[0]["made"], "Loft");
    begin(&mut again, opened, "Edit");
    call(
        &mut again,
        "part.remake",
        json!({"doc": opened, "body": name}),
    );
    commit(&mut again, opened);
    assert_eq!(bodies_of(&tree(&mut again, opened))[0]["made"], "Loft");

    let mut e2 = Engine::with_options(0, journaled(&dir));
    let (doc2, _, _) = lofted(&mut e2);
    let journal = journal_of(&e2, doc2, &dir);
    drop(e2);
    let (mut back, id) = recovered(&journal, journaled(&dir)).expect("recovered");
    assert_eq!(bodies_of(&tree(&mut back, id))[0]["made"], "Loft");
}

/// A curve's end of the Curves, where it is: the last pole of curve `geo`.
fn curve_end(e: &mut Engine, doc: DocId, c: &str, geo: usize) -> Vec<f64> {
    let s = call(e, "sketch.get", json!({"doc": doc, "sketch": c}));
    let poles = s["state"]["space"]["geometry"][geo]["poles"]
        .as_array()
        .unwrap()
        .clone();
    serde_json::from_value(poles.last().unwrap().clone()).unwrap()
}

/// A drag of a held curve's end, as the app sends one while its tool runs: begin, a step, end, each `sketch.move_point` with no
/// transaction of its own.
fn drag_end(e: &mut Engine, doc: DocId, c: &str, geo: u32, to: [[f64; 3]; 3]) {
    for (phase, at) in ["begin", "update", "end"].iter().zip(to) {
        call(
            e,
            "sketch.move_point",
            json!({"doc": doc, "sketch": c, "geo": geo, "pos": "end",
                "to": [at[0], at[1]], "to3": at, "phase": phase}),
        );
    }
}

/// A held curve moved while a Loft previews joins the Loft's step: inside the transaction the app opened for the tool,
/// `sketch.move_point` begin to end, then `feature.update` with the same
/// call: OK is one step, the folded body a loft through the curve as it was
/// moved, the Curves keeping it; Undo takes both back at once. The same
/// aborted puts the curve back and leaves nothing.
#[test]
fn a_held_curve_moved_while_a_loft_previews_joins_its_step() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Tweak");
    let c = curves_of(&call(
        &mut e,
        "part.set_mode",
        json!({"doc": doc, "mode": "free"}),
    ));
    add_curves(&mut e, doc, &c, &sections());
    let steps = |t: &Value| t["undo"].as_array().map_or(0, Vec::len);
    let before = steps(&tree(&mut e, doc));
    let spec = loft_of(&c, &[0, 1, 2]);
    let to = [[30.0, 0.0, 17.0], [30.0, 0.0, 19.0], [30.0, 0.0, 21.0]];

    // aborted: the curve back, no body, no step
    begin(&mut e, doc, "Loft");
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let name = r["feature"].as_str().unwrap().to_owned();
    drag_end(&mut e, doc, &c, 1, to);
    assert_eq!(curve_end(&mut e, doc, &c, 1), [30.0, 0.0, 21.0]);
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": name, "call": spec}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    abort(&mut e, doc);
    let t = tree(&mut e, doc);
    assert_eq!(curve_end(&mut e, doc, &c, 1), [30.0, 0.0, 15.0]);
    assert!(bodies_of(&t).is_empty());
    assert_eq!(steps(&t), before);

    // the loft's preview before the move, to tell the moved one apart
    begin(&mut e, doc, "Loft");
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    let name = r["feature"].as_str().unwrap().to_owned();
    let unmoved = geometry_of(&mut e, doc);
    drag_end(&mut e, doc, &c, 1, to);
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": name, "call": spec}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let previewed = geometry_of(&mut e, doc);
    assert_ne!(
        previewed, unmoved,
        "the preview built through the moved curve"
    );
    commit(&mut e, doc);
    let t = tree(&mut e, doc);
    assert_eq!(steps(&t), before + 1, "one step: {}", t["undo"]);
    assert_eq!(bodies_of(&t).len(), 1);
    assert_eq!(curve_end(&mut e, doc, &c, 1), [30.0, 0.0, 21.0]);
    let after = geometry_of(&mut e, doc);
    assert_eq!(after, previewed, "kept as it previewed");
    // as a loft through the curves as they are now, built straight
    let doc2 = part(&mut e, "Again");
    let s = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc2, "support": {"on": "space"}}),
    )["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let moved =
        call(&mut e, "sketch.get", json!({"doc": doc, "sketch": c}))["state"]["space"]["geometry"]
            .as_array()
            .unwrap()
            .clone();
    add_curves(&mut e, doc2, &s, &moved);
    create(&mut e, doc2, loft_of(&s, &[0, 1, 2]));
    assert_eq!(after, geometry_of(&mut e, doc2));
    // Undo takes the curve and the loft back together
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let t = tree(&mut e, doc);
    assert!(bodies_of(&t).is_empty());
    assert_eq!(curve_end(&mut e, doc, &c, 1), [30.0, 0.0, 15.0]);
}
