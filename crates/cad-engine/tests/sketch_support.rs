//! Sketching against the model as the app does it: each test replays the
//! requests the app sends for one
//! piece, through the protocol, the way `preview.rs` does, and holds the
//! engine to what the app wants:
//!
//! - a sketch on a body's flat face, placed as FreeCAD's attacher places
//!   it, following its face through an edit before it, saying when the
//!   face is gone and staying where it was, undone and redone;
//! - Edit Sketch Plane between the standard planes and faces, refusing
//!   what comes after the sketch;
//! - the model under a sketch (`sketch.underlay`), what drawing snaps to:
//!   only what the sketch may refer to, a relation to it projecting it
//!   first (`cad_sketch::underlay::resolve`'s batch);
//! - external geometry held to the model through a rebuild after an edit
//!   before the sketch, a projection's copies following, a link lost said
//!   and kept where it was, Pierce and Intersection Curve.

mod common;

use cad_core::ids::DocId;
use cad_engine::{Engine, Options};
use cad_protocol::sketch::Geometry;
use common::*;
use serde_json::{Value, json};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn v3(v: &Value) -> [f64; 3] {
    serde_json::from_value(v.clone()).unwrap()
}

/// The face of the part at the bar whose plane holds `at` with normal
/// `normal`, by its number on the part.
fn face_at(e: &Engine, doc: DocId, at: [f64; 3], normal: [f64; 3]) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut n = 0;
    for b in bodies.iter() {
        for (k, f) in b.shape.topology.faces.iter().enumerate() {
            let on = (0..3)
                .map(|i| (at[i] - f.location[i]) * f.direction[i])
                .sum::<f64>()
                .abs()
                < 1e-7;
            let facing = (0..3).all(|i| (f.direction[i] - normal[i]).abs() < 1e-9);
            let inside = (0..3).all(|i| at[i] >= f.low[i] - 1e-7 && at[i] <= f.high[i] + 1e-7);
            if f.surface == 0 && on && facing && inside {
                return format!("Face{}", n + k + 1);
            }
        }
        n += b.shape.faces.len();
    }
    panic!("no face at {at:?} facing {normal:?}")
}

/// A sketch opened on `support` as the app opens one: in its own
/// transaction, `New Sketch`.
fn open_on(e: &mut Engine, doc: DocId, support: Value) -> Value {
    call(
        e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "New Sketch"}),
    );
    call(e, "sketch.create", json!({"doc": doc, "support": support}))
}

fn close(e: &mut Engine, doc: DocId) {
    call(e, "doc.transaction_commit", json!({"doc": doc}));
}

fn lines(points: &[[f64; 2]]) -> Vec<Value> {
    (0..points.len())
        .map(|i| {
            json!({"op": "add_geometry", "geometry": Geometry::Line {
                start: points[i], end: points[(i + 1) % points.len()]}})
        })
        .collect()
}

fn extrude(e: &mut Engine, doc: DocId, sketch: &str, length: f64) -> String {
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    r["feature"].as_str().unwrap().to_owned()
}

fn set_length(e: &mut Engine, doc: DocId, feature: &str, sketch: &str, length: f64) {
    let r = call(
        e,
        "feature.update",
        json!({"doc": doc, "feature": feature, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
}

fn placement(e: &mut Engine, doc: DocId, sketch: &str) -> Value {
    call(e, "sketch.get", json!({"doc": doc, "sketch": sketch}))["placement"].clone()
}

fn status(e: &mut Engine, doc: DocId, name: &str) -> Value {
    tree(e, doc)["objects"][name]["status"].clone()
}

/// A sketch on a body's faces is placed as FreeCAD's FlatFace places it
/// (its origin the world's projected onto the face's plane, its x axis
/// the world's axis the legacy rule picks), follows its face when an edit
/// before it moves it, stays where it was and says so when the face is
/// gone, and comes back with an undo.
#[test]
fn a_sketch_on_a_face_follows_it_and_says_when_it_is_gone() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Faces");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 40.0, 20.0);
    let pad = extrude(&mut e, doc, &base, 10.0);
    // each face of the box: its normal, a point of it, the frame's x
    let faces = [
        (
            [0.0, 0.0, 1.0],
            [20.0, 10.0, 10.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 10.0],
        ),
        (
            [0.0, 0.0, -1.0],
            [20.0, 10.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ),
        (
            [0.0, -1.0, 0.0],
            [20.0, 0.0, 5.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ),
        (
            [0.0, 1.0, 0.0],
            [20.0, 20.0, 5.0],
            [-1.0, 0.0, 0.0],
            [0.0, 20.0, 0.0],
        ),
        (
            [1.0, 0.0, 0.0],
            [40.0, 10.0, 5.0],
            [0.0, 1.0, 0.0],
            [40.0, 0.0, 0.0],
        ),
        (
            [-1.0, 0.0, 0.0],
            [0.0, 10.0, 5.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 0.0],
        ),
    ];
    for (normal, at, x, origin) in faces {
        let face = face_at(&e, doc, at, normal);
        let made = open_on(
            &mut e,
            doc,
            json!({"on": "face", "object": "Part", "element": face}),
        );
        let p = &made["placement"];
        let (o, xa, n) = (v3(&p["origin"]), v3(&p["x_axis"]), v3(&p["normal"]));
        assert!(
            (0..3).all(|k| near(n[k], normal[k])),
            "normal {n:?} for {normal:?}"
        );
        assert!((0..3).all(|k| near(xa[k], x[k])), "x {xa:?} for {normal:?}");
        assert!(
            (0..3).all(|k| near(o[k], origin[k])),
            "origin {o:?} for {normal:?}"
        );
        call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    }
    // a boss drawn on the top face
    let top = face_at(&e, doc, [20.0, 10.0, 10.0], [0.0, 0.0, 1.0]);
    let made = open_on(
        &mut e,
        doc,
        json!({"on": "face", "object": "Part", "element": top}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Rectangle",
               "ops": lines(&[[5.0, 5.0], [15.0, 5.0], [15.0, 12.0], [5.0, 12.0]])}),
    );
    close(&mut e, doc);
    let boss = extrude(&mut e, doc, &sketch, 5.0);
    let top_of = |e: &Engine| {
        e.docs[&doc]
            .bodies_at_bar()
            .unwrap()
            .iter()
            .map(|b| b.shape.shape.mass_properties().unwrap().high[2])
            .fold(f64::MIN, f64::max)
    };
    assert!(near(top_of(&e), 15.0));
    // the box made taller: the sketch and its boss go up with its top
    set_length(&mut e, doc, &pad, &base, 25.0);
    assert!(near(
        v3(&placement(&mut e, doc, &sketch)["origin"])[2],
        25.0
    ));
    assert!(near(top_of(&e), 30.0), "the boss on the box's top");
    assert_eq!(status(&mut e, doc, &sketch)["state"], "ok");
    // undone and redone, it follows
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(
        v3(&placement(&mut e, doc, &sketch)["origin"])[2],
        10.0
    ));
    assert!(near(top_of(&e), 15.0));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(
        v3(&placement(&mut e, doc, &sketch)["origin"])[2],
        25.0
    ));
    // a cut through the top splits it: the sketch stays on its plane
    let slot = rectangle(&mut e, doc, 18.0, -5.0, 4.0, 30.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": slot}]}, "params": {"distance": 10.0}, "options": {"end": "through_all", "operation": "cut"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let cut = r["feature"].as_str().unwrap().to_owned();
    // moved before the sketch, the cut splits the face it is on: its
    // pieces share its plane, and the sketch stays on it
    call(
        &mut e,
        "feature.move",
        json!({"doc": doc, "feature": cut, "after": pad}),
    );
    let rows: Vec<String> = tree(&mut e, doc)["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        rows.iter().position(|r| *r == cut) < rows.iter().position(|r| *r == boss),
        "{rows:?}"
    );
    assert!(near(
        v3(&placement(&mut e, doc, &sketch)["origin"])[2],
        25.0
    ));
    assert_eq!(
        status(&mut e, doc, &sketch)["state"],
        "ok",
        "split: its pieces share its plane"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    // the box deleted: its face is gone; the sketch stays where it was (its
    // last good placement, the box's top as it was last built) and says so
    let tree = call(&mut e, "object.delete", json!({"doc": doc, "object": pad}));
    let s = &tree["objects"][&sketch]["status"];
    assert_eq!(s["state"], "error", "{s}");
    assert_eq!(english(&s["summary"]), "missing geometry");
    assert!(
        text_of(&s["message"])
            .unwrap()
            .contains("The face this sketch is on no longer exists"),
        "{s}"
    );
    let o = v3(&placement(&mut e, doc, &sketch)["origin"]);
    assert!(near(o[2], 25.0), "where it was: {o:?}");
    assert_eq!(
        status(&mut e, doc, &boss)["state"],
        "ok",
        "what it drives builds"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(status(&mut e, doc, &sketch)["state"], "ok");
    assert!(near(
        v3(&placement(&mut e, doc, &sketch)["origin"])[2],
        25.0
    ));
}

/// Edit Sketch Plane (the kernel's `test_sketch_plane.py`, through the
/// protocol): a sketch moved from Top to Front takes what it drives with
/// it, one undo step; a face made after it (one made from it among them)
/// is refused and changes nothing; a later sketch goes onto an earlier
/// face and then follows it.
#[test]
fn edit_sketch_plane_moves_a_sketch_between_planes_and_faces() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plane");
    let s = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
    let pad = extrude(&mut e, doc, &s, 5.0);
    let bounds = |e: &Engine| {
        let b = e.docs[&doc].bodies_at_bar().unwrap();
        let m = b
            .iter()
            .next()
            .unwrap()
            .shape
            .shape
            .mass_properties()
            .unwrap();
        (m.low, m.high)
    };
    let r = call(
        &mut e,
        "sketch.set_support",
        json!({"doc": doc, "sketch": s, "support": {"on": "base_plane", "plane": "XZ"}}),
    );
    assert_eq!(
        r["state"]["geometry"].as_array().unwrap().len(),
        4,
        "its geometry as it was"
    );
    assert!(near(v3(&r["placement"]["normal"])[1].abs(), 1.0));
    let (lo, hi) = bounds(&e);
    assert!(
        near(hi[2] - lo[2], 10.0) && near(hi[1] - lo[1], 5.0),
        "{lo:?} {hi:?}"
    );
    assert_eq!(status(&mut e, doc, &pad)["state"], "ok");
    let undo = tree(&mut e, doc)["undo"][0].clone();
    assert_eq!(undo, "Edit Sketch Plane");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(bounds(&e).1[2], 5.0));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    // a face of what the sketch makes: made after it, refused
    let side = face_at(&e, doc, [10.0, -5.0, 5.0], [0.0, -1.0, 0.0]);
    let said = refused(
        &mut e,
        "sketch.set_support",
        json!({"doc": doc, "sketch": s, "support": {"on": "face", "object": "Part", "element": side}}),
    );
    assert!(said.contains("comes after Sketch1"), "{said}");
    assert_eq!(status(&mut e, doc, &pad)["state"], "ok");
    let (lo, hi) = bounds(&e);
    assert!(near(hi[1] - lo[1], 5.0), "as it was");
    // a later sketch onto the box's top, then the box grows: it follows
    let later = rectangle(&mut e, doc, 5.0, 5.0, 4.0, 4.0);
    let top = face_at(&e, doc, [10.0, -2.5, 10.0], [0.0, 0.0, 1.0]);
    let r = call(
        &mut e,
        "sketch.set_support",
        json!({"doc": doc, "sketch": later, "support": {"on": "face", "object": "Part", "element": top}}),
    );
    assert!(near(v3(&r["placement"]["origin"])[2], 10.0), "{r}");
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": s, "name": "Taller", "ops": [
            {"op": "set_geometry", "geo": 1, "geometry": Geometry::Line {start: [20.0, 0.0], end: [20.0, 16.0]}},
            {"op": "set_geometry", "geo": 2, "geometry": Geometry::Line {start: [20.0, 16.0], end: [0.0, 16.0]}},
            {"op": "set_geometry", "geo": 3, "geometry": Geometry::Line {start: [0.0, 16.0], end: [0.0, 0.0]}},
        ]}),
    );
    assert!(near(v3(&placement(&mut e, doc, &later)["origin"])[2], 16.0));
    // back onto a standard plane: a plane, no face
    let r = call(
        &mut e,
        "sketch.set_support",
        json!({"doc": doc, "sketch": later, "support": {"on": "face", "object": "XY_Plane", "element": ""}}),
    );
    assert!(near(v3(&r["placement"]["origin"])[2], 0.0));
}

/// The model under a sketch, as the app asks for it
/// when a sketch opens: on the box's top, its four edges and corners, in
/// the plane, named so a relation to one links it; from the plane below, a
/// boss's circle off the plane and its seam left out; another sketch's
/// curves when shown; nothing made after the sketch.
#[test]
fn the_underlay_is_what_the_sketch_can_refer_to() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Under");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 10.0, 5.0);
    let pad = extrude(&mut e, doc, &base, 4.0);
    let top = face_at(&e, doc, [5.0, 2.5, 4.0], [0.0, 0.0, 1.0]);
    let made = open_on(
        &mut e,
        doc,
        json!({"on": "face", "object": "Part", "element": top}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let items = call(
        &mut e,
        "sketch.underlay",
        json!({"doc": doc, "sketch": sketch, "sketches": []}),
    )["items"]
        .clone();
    let items = items.as_array().unwrap();
    let mut kinds: Vec<&str> = items
        .iter()
        .map(|i| i["geometry"]["type"].as_str().unwrap())
        .collect();
    kinds.sort();
    assert_eq!(
        kinds,
        ["line"; 4]
            .iter()
            .chain(["point"; 4].iter())
            .copied()
            .collect::<Vec<_>>(),
        "{items:?}"
    );
    assert!(items.iter().all(|i| i["in_plane"] == true));
    assert!(items.iter().all(|i| i["source"]["object"] == pad.as_str()));
    // a relation to the model, as the app sends it: the item projected
    // first, then the relation to its pending external
    let edge = items
        .iter()
        .find(|i| i["geometry"]["type"] == "line")
        .unwrap();
    let r = call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Line", "ops": [
            {"op": "add_external", "object": edge["source"]["object"], "element": edge["source"]["element"]},
            {"op": "add_geometry", "geometry": {"type": "line", "start": [1.0, 1.0], "end": [3.0, 2.0]}},
            {"op": "add_constraint", "kind": "coincident", "first": {"geo": pending_geo(0), "pos": "start"},
             "second": {"geo": pending_external(0), "pos": "start"}}]}),
    );
    let state = &r["state"];
    assert_eq!(state["solve"]["status"], "ok", "{state}");
    assert_eq!(state["external"].as_array().unwrap().len(), 1);
    assert_eq!(
        state["constraints"][0]["second"],
        json!({"geo": -3, "pos": "start"})
    );
    let link = &state["external_links"][0];
    assert_eq!(
        (&link["object"], &link["element"]),
        (&edge["source"]["object"], &edge["source"]["element"])
    );
    let start = state["geometry"][0]["geometry"]["start"].clone();
    assert_eq!(
        start, state["external"][0]["geometry"]["start"],
        "held to the edge"
    );
    // linking it again links nothing new
    let r = call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Again", "ops": [
            {"op": "add_external", "object": edge["source"]["object"], "element": edge["source"]["element"]}]}),
    );
    assert_eq!(r["state"]["external"].as_array().unwrap().len(), 1);
    // a boss on top; from the base plane below, its circle is off the
    // plane, its seam line and its seam's vertex left out
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Circle", "ops": [
            {"op": "add_geometry", "geometry": {"type": "circle", "center": [5.0, 2.5], "radius": 1.0}}]}),
    );
    close(&mut e, doc);
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Not a profile", "ops": [
        {"op": "set_construction", "geo": 0, "construction": true}]}),
    );
    let boss = extrude(&mut e, doc, &sketch, 2.0);
    let below = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XY"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let items = call(
        &mut e,
        "sketch.underlay",
        json!({"doc": doc, "sketch": below}),
    )["items"]
        .clone();
    let items = items.as_array().unwrap();
    let circles: Vec<&Value> = items
        .iter()
        .filter(|i| i["geometry"]["type"] == "circle")
        .collect();
    assert_eq!(circles.len(), 1, "{items:?}");
    assert!(near(
        circles[0]["geometry"]["radius"].as_f64().unwrap(),
        1.0
    ));
    assert_eq!(circles[0]["in_plane"], false);
    assert!(
        items
            .iter()
            .any(|i| i["in_plane"] == true && i["geometry"]["type"] == "line")
    );
    // the seam: a point where only the seam and the circles meet is none
    let points: Vec<[f64; 2]> = items
        .iter()
        .filter(|i| i["geometry"]["type"] == "point")
        .map(|i| serde_json::from_value(i["geometry"]["at"].clone()).unwrap())
        .collect();
    assert_eq!(points.len(), 4, "the box's corners only: {points:?}");
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    // the sketch on top comes before the boss: an edge only the boss has
    // cannot be referred to, in words, never the engine's numbering
    let rim = {
        let bodies = e.docs[&doc].bodies_at_bar().unwrap();
        let mut n = 0;
        let mut found = None;
        for b in bodies.iter() {
            for (k, info) in b.shape.topology.edges.iter().enumerate() {
                if info.curve == 1 && near(info.location[2], 6.0) {
                    found = Some(format!("Edge{}", n + k + 1));
                }
            }
            n += b.shape.edges.len();
        }
        found.expect("the boss's top rim")
    };
    let said = refused(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Project", "ops": [
            {"op": "add_external", "object": "Part", "element": rim}]}),
    );
    assert!(
        said.contains("That edge is made by a feature after"),
        "{said}"
    );
    assert!(!said.contains(&rim), "{said}");
    // another sketch's curves come when it shows, named by its geometry
    let guide = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XZ"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": guide, "name": "Line", "ops": [
            {"op": "add_geometry", "geometry": {"type": "line", "start": [2.0, -10.0], "end": [8.0, 10.0]}}]}),
    );
    close(&mut e, doc);
    let last = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XY"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let items = call(
        &mut e,
        "sketch.underlay",
        json!({"doc": doc, "sketch": last, "sketches": [guide]}),
    )["items"]
        .clone();
    let theirs: Vec<&Value> = items
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["source"]["object"] == guide.as_str())
        .collect();
    let seen = theirs
        .iter()
        .find(|i| i["source"]["element"] == "Geo0")
        .expect("the guide's line");
    // Front's sketch x is world x, its y world z: seen from Top, the line
    // runs along x from 2 to 8
    let g = &seen["geometry"];
    assert_eq!(g["type"], "line");
    let xs = [
        g["start"][0].as_f64().unwrap(),
        g["end"][0].as_f64().unwrap(),
    ];
    assert!(
        near(xs[0].min(xs[1]), 2.0) && near(xs[0].max(xs[1]), 8.0),
        "{g}"
    );
    assert!(theirs.iter().any(|i| i["source"]["element"] == "Start0"));
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    assert!(!boss.is_empty());
}

fn get(e: &mut Engine, doc: DocId, sketch: &str) -> Value {
    call(e, "sketch.get", json!({"doc": doc, "sketch": sketch}))["state"].clone()
}

fn apply(e: &mut Engine, doc: DocId, sketch: &str, name: &str, ops: Value) -> Value {
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": name, "ops": ops}),
    )
}

/// External geometry held to the model (the sketch solver's link table):
/// Project Geometry of the box's top brings its edges in with
/// construction copies held to them (fully defined); the box made bigger,
/// the copies follow; the feature they came from deleted, the links say
/// they are missing and stay where they were, the sketch's card; an
/// in-sketch undo with the lost link changes no link, unlinking one frees
/// its copy, and undoing that keeps it gone.
#[test]
fn externals_follow_the_model_and_say_when_they_are_lost() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Links");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 10.0, 5.0);
    let pad = extrude(&mut e, doc, &base, 4.0);
    let top = face_at(&e, doc, [5.0, 2.5, 4.0], [0.0, 0.0, 1.0]);
    // on Top, under the box's top face: its edges projected down onto it
    let sketch = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XY"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Project",
        json!([{"op": "project", "object": "Part", "element": top}]),
    );
    close(&mut e, doc);
    let state = &r["state"];
    assert_eq!(r["new_geometry"].as_array().unwrap().len(), 4, "{r}");
    assert!(
        state["geometry"]
            .as_array()
            .unwrap()
            .iter()
            .all(|g| g["construction"] == true)
    );
    assert_eq!(state["solve"]["status"], "ok", "{}", state["solve"]);
    assert_eq!(state["solve"]["dof"], 0, "held to the model");
    assert_eq!(state["external_links"].as_array().unwrap().len(), 4);
    let xs = |s: &Value| {
        let mut v: Vec<f64> = s["geometry"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| {
                [
                    g["geometry"]["start"][0].as_f64().unwrap(),
                    g["geometry"]["end"][0].as_f64().unwrap(),
                ]
            })
            .collect();
        v.sort_by(f64::total_cmp);
        (v[0], v[v.len() - 1])
    };
    assert!(near(xs(state).1 - xs(state).0, 10.0));
    // the box made wider: the copies follow
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": base, "name": "Wider", "ops": [
            {"op": "set_geometry", "geo": 0, "geometry": Geometry::Line {start: [0.0, 0.0], end: [14.0, 0.0]}},
            {"op": "set_geometry", "geo": 1, "geometry": Geometry::Line {start: [14.0, 0.0], end: [14.0, 5.0]}},
            {"op": "set_geometry", "geo": 2, "geometry": Geometry::Line {start: [14.0, 5.0], end: [0.0, 5.0]}},
        ]}),
    );
    let now = get(&mut e, doc, &sketch);
    assert!(
        near(xs(&now).1 - xs(&now).0, 14.0),
        "the copies follow: {:?}",
        xs(&now)
    );
    assert_eq!(now["solve"]["dof"], 0);
    assert_eq!(status(&mut e, doc, &sketch)["state"], "ok");
    // the box gone: every link missing, kept where it was, said
    let before = now.clone();
    call(&mut e, "object.delete", json!({"doc": doc, "object": pad}));
    let s = status(&mut e, doc, &sketch);
    assert_eq!(
        (text_of(&s["summary"]), text_of(&s["message"])),
        (
            Some("missing geometry"),
            Some(
                "4 parts of the model this sketch is linked to no longer exist – those links are now broken and will not update."
            )
        ),
        "{s}"
    );
    let lost = get(&mut e, doc, &sketch);
    assert!(
        lost["external_links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["missing"] == true)
    );
    assert_eq!(lost["external"], before["external"], "kept where it was");
    assert_eq!(lost["geometry"], before["geometry"]);
    // an in-sketch undo with the lost links still there changes no link
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch"}),
    );
    apply(
        &mut e,
        doc,
        &sketch,
        "Line",
        json!([{"op": "add_geometry", "geometry": {"type": "line", "start": [20.0, 20.0], "end": [30.0, 30.0]}}]),
    );
    let back = apply(
        &mut e,
        doc,
        &sketch,
        "Undo",
        json!([{"op": "restore", "geometry": lost["geometry"],
        "constraints": lost["constraints"], "external": lost["external_links"]}]),
    )["state"]
        .clone();
    assert_eq!(back["external_links"], lost["external_links"]);
    assert_eq!(
        back["constraints"].as_array().unwrap().len(),
        lost["constraints"].as_array().unwrap().len()
    );
    // unlinked, the copy stays, free of the model; undone, it stays gone
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Unlink",
        json!([{"op": "delete_external", "geo": -3}]),
    );
    assert_eq!(r["state"]["external_links"].as_array().unwrap().len(), 3);
    assert_eq!(
        r["state"]["geometry"].as_array().unwrap().len(),
        4,
        "the copy stays"
    );
    let back = apply(
        &mut e,
        doc,
        &sketch,
        "Undo",
        json!([{"op": "restore", "geometry": lost["geometry"],
        "constraints": lost["constraints"], "external": lost["external_links"]}]),
    )["state"]
        .clone();
    assert_eq!(
        back["external_links"].as_array().unwrap().len(),
        3,
        "gone for good"
    );
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    // the whole delete undone: the links found again
    call(&mut e, "doc.undo", json!({"doc": doc}));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(status(&mut e, doc, &sketch)["state"], "ok");
    let again = get(&mut e, doc, &sketch);
    assert!(
        again["external_links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l.get("missing").is_none()),
        "{again}"
    );
}

/// Pierce and Intersection Curve: a point held where another sketch's line crosses the
/// plane follows the line, says when it no longer crosses and follows
/// again when it does; a box's section comes in as the sketch's own
/// rectangle, held to it.
#[test]
fn pierce_and_intersection_curve_follow_what_crosses() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Crossing");
    // Front: a line from (2, -10) to (8, 10) in x, z: it crosses Top at x 5
    let guide = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XZ"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    apply(
        &mut e,
        doc,
        &guide,
        "Line",
        json!([{"op": "add_geometry", "geometry": Geometry::Line {start: [2.0, -10.0], end: [8.0, 10.0]}}]),
    );
    close(&mut e, doc);
    let section = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XY"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = apply(
        &mut e,
        doc,
        &section,
        "Pierce",
        json!([
        {"op": "add_geometry", "geometry": Geometry::Point {at: [0.0, 0.0]}},
        {"op": "pierce", "point": {"geo": pending_geo(0), "pos": "start"}, "object": guide, "element": "Geo0"}]),
    );
    close(&mut e, doc);
    assert_eq!(r["new_constraints"].as_array().unwrap().len(), 1, "{r}");
    let at = |s: &Value| -> [f64; 2] {
        serde_json::from_value(s["geometry"][0]["geometry"]["at"].clone()).unwrap()
    };
    let p = at(&r["state"]);
    assert!(near(p[0], 5.0) && near(p[1], 0.0), "{p:?}");
    assert_eq!(r["state"]["external_links"][0]["mode"], "intersection");
    // the guide moved: the point follows
    apply(
        &mut e,
        doc,
        &guide,
        "Move",
        json!([{"op": "set_geometry", "geo": 0, "geometry": Geometry::Line {start: [8.0, -10.0], end: [14.0, 10.0]}}]),
    );
    let p = at(&get(&mut e, doc, &section));
    assert!(near(p[0], 11.0), "follows: {p:?}");
    // lifted above Top: no longer crossing, said, kept where it was
    apply(
        &mut e,
        doc,
        &guide,
        "Lift",
        json!([{"op": "set_geometry", "geo": 0, "geometry": Geometry::Line {start: [8.0, 5.0], end: [14.0, 25.0]}}]),
    );
    let s = status(&mut e, doc, &section);
    assert_eq!(
        english(&s["message"]),
        "Part of the model this sketch is linked to no longer crosses the sketch's plane – those links are now broken and will not update.",
        "{s}"
    );
    let state = get(&mut e, doc, &section);
    assert_eq!(state["external_links"][0]["missing"], true);
    assert!(near(at(&state)[0], 11.0), "kept where it was");
    // crossing again: follows again
    apply(
        &mut e,
        doc,
        &guide,
        "Lower",
        json!([{"op": "set_geometry", "geo": 0, "geometry": Geometry::Line {start: [2.0, -10.0], end: [8.0, 10.0]}}]),
    );
    assert_eq!(status(&mut e, doc, &section)["state"], "ok");
    let state = get(&mut e, doc, &section);
    assert!(state["external_links"][0].get("missing").is_none());
    assert!(near(at(&state)[0], 5.0));

    // Intersection Curve of a box from Front: its outline in the plane,
    // profile geometry held to it
    let base = rectangle(&mut e, doc, -5.0, -5.0, 10.0, 10.0);
    let pad = extrude(&mut e, doc, &base, 4.0);
    let front = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XZ"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let body = tree(&mut e, doc)["part"]["bodies"][0]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = apply(
        &mut e,
        doc,
        &front,
        "Intersection Curve",
        json!([{"op": "intersect", "object": body, "element": ""}]),
    );
    let lines: Vec<&Value> = r["state"]["geometry"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["geometry"]["type"] == "line")
        .collect();
    assert_eq!(lines.len(), 4, "{}", r["state"]);
    assert!(
        lines.iter().all(|g| g["construction"] == false),
        "profile geometry"
    );
    assert_eq!(r["state"]["solve"]["dof"], 0, "held to the body");
    assert!(
        r["state"]["external_links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["mode"] == "intersection")
    );
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    // the whole part at once: the same
    let front = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XZ"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = apply(
        &mut e,
        doc,
        &front,
        "Intersection Curve",
        json!([{"op": "intersect", "object": "Part", "element": ""}]),
    );
    assert_eq!(r["new_geometry"].as_array().unwrap().len(), 4);
    close(&mut e, doc);
    // the box taller: the section follows
    set_length(&mut e, doc, &pad, &base, 9.0);
    let ys: Vec<f64> = get(&mut e, doc, &front)["geometry"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| {
            [
                g["geometry"]["start"][1].as_f64().unwrap(),
                g["geometry"]["end"][1].as_f64().unwrap(),
            ]
        })
        .collect();
    let hi = ys.iter().cloned().fold(f64::MIN, f64::max);
    assert!(near(hi.abs(), 9.0), "{ys:?}");
}

/// What a sketch found of the model goes into `.vola` with it: a part
/// whose sketch lost its face (kept where its face last was) and holds a
/// projection opens as it was, the sketch where it was, its links and
/// card as before; a recovery of its journal too.
#[test]
fn a_placed_sketch_opens_as_it_was_saved() {
    let dir = scratch("placed");
    let mut e = Engine::with_options(0, journaled(&dir));
    let doc = part(&mut e, "Placed");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 40.0, 20.0);
    let pad = extrude(&mut e, doc, &base, 10.0);
    let other = rectangle(&mut e, doc, 60.0, 0.0, 10.0, 10.0);
    extrude(&mut e, doc, &other, 3.0);
    let top = face_at(&e, doc, [20.0, 10.0, 10.0], [0.0, 0.0, 1.0]);
    let sketch = open_on(
        &mut e,
        doc,
        json!({"on": "face", "object": "Part", "element": top}),
    )["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let far = face_at(&e, doc, [65.0, 5.0, 3.0], [0.0, 0.0, 1.0]);
    apply(
        &mut e,
        doc,
        &sketch,
        "Project",
        json!([{"op": "project", "object": "Part", "element": far}]),
    );
    close(&mut e, doc);
    set_length(&mut e, doc, &pad, &base, 25.0);
    call(&mut e, "object.delete", json!({"doc": doc, "object": pad}));
    let before = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": sketch}));
    assert!(
        near(v3(&before["placement"]["origin"])[2], 25.0),
        "{}",
        before["placement"]
    );
    let card = status(&mut e, doc, &sketch);
    assert_eq!(english(&card["summary"]), "missing geometry");
    let file = dir.join("placed.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let journal = e.docs[&doc].journal_file().unwrap().to_owned();
    // opened in an engine of its own: built from the file, not from here
    let mut fresh = Engine::new(100);
    let info = call(&mut fresh, "doc.open", json!({"path": file}));
    let again: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let after = call(
        &mut fresh,
        "sketch.get",
        json!({"doc": again, "sketch": sketch}),
    );
    assert_eq!(after["placement"], before["placement"], "where it was");
    assert_eq!(after["state"], before["state"]);
    assert_eq!(status(&mut fresh, again, &sketch), card);
    // recovered from its journal, the same
    let (mut back, id) = recovered(&journal, Options::default()).expect("recovered");
    let got = call(
        &mut back,
        "sketch.get",
        json!({"doc": id, "sketch": sketch}),
    );
    assert_eq!(got["placement"], before["placement"]);
    assert_eq!(got["state"]["external"], before["state"]["external"]);
}

/// Project Geometry of an ellipse: the copy comes
/// with its axes and foci, as one drawn does, and is held whole, nothing
/// left to turn: by another sketch's ellipse's axes, linked too (the
/// Ellipse tool always draws them), or by the vertex a body's ellipse
/// closes at; turned or grown, the source takes the copy with it.
#[test]
fn a_projected_ellipse_is_held_whole_and_follows() {
    use cad_sketch::ellipse::Frame;
    use cad_sketch::tools::ellipse::axes_ops;
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Ellipses");
    let ellipse = |c: [f64; 2], a: f64, b: f64, angle: f64| Geometry::Ellipse {
        center: c,
        major_radius: a,
        minor_radius: b,
        angle,
    };
    // the source: an ellipse drawn with its axes, as the Ellipse tool does
    let source = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XY"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let drawn = ellipse([20.0, 10.0], 12.0, 5.0, 0.4);
    let mut ops = vec![json!({"op": "add_geometry", "geometry": drawn, "construction": false})];
    let (f, _, _) = Frame::of(&drawn).unwrap();
    ops.extend(
        axes_ops(&f, 0)
            .into_iter()
            .map(|op| serde_json::to_value(op).unwrap()),
    );
    apply(&mut e, doc, &source, "Ellipse", json!(ops));
    close(&mut e, doc);
    let copy_of = |e: &mut Engine, sketch: &str| -> (Value, Vec<Value>) {
        let s = get(e, doc, sketch);
        let geo = s["geometry"].as_array().unwrap().clone();
        (s, geo)
    };
    let sketch = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XY"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Project",
        json!([{"op": "project", "object": source, "element": "Geo0"}]),
    );
    close(&mut e, doc);
    assert_eq!(r["new_geometry"].as_array().unwrap().len(), 1, "{r}");
    let (state, geo) = copy_of(&mut e, &sketch);
    let kinds: Vec<&str> = geo
        .iter()
        .map(|g| g["geometry"]["type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["ellipse", "line", "line", "point", "point"]);
    assert_eq!(state["solve"]["status"], "ok", "{}", state["solve"]);
    assert_eq!(state["solve"]["dof"], 0, "nothing left to turn");
    // the source turned and grown: the copy turns and grows with it
    let turned = ellipse([20.0, 10.0], 14.0, 6.0, 1.1);
    let (f, _, _) = Frame::of(&turned).unwrap();
    let (major, minor, foci) = f.axes();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": source, "name": "Turn", "ops": [
            {"op": "set_geometry", "geo": 0, "geometry": turned},
            {"op": "set_geometry", "geo": 1, "geometry": Geometry::Line {start: major[0], end: major[1]}},
            {"op": "set_geometry", "geo": 2, "geometry": Geometry::Line {start: minor[0], end: minor[1]}},
            {"op": "set_geometry", "geo": 3, "geometry": Geometry::Point {at: foci[0]}},
            {"op": "set_geometry", "geo": 4, "geometry": Geometry::Point {at: foci[1]}},
        ]}),
    );
    let (state, geo) = copy_of(&mut e, &sketch);
    let got: Geometry = serde_json::from_value(geo[0]["geometry"].clone()).unwrap();
    let Geometry::Ellipse {
        center,
        major_radius,
        minor_radius,
        angle,
    } = got
    else {
        panic!("{got:?}")
    };
    assert!(near(center[0], 20.0) && near(center[1], 10.0), "{center:?}");
    assert!(near(major_radius, 14.0) && near(minor_radius, 6.0));
    let turn = (angle - 1.1).rem_euclid(std::f64::consts::PI);
    assert!(
        turn.min(std::f64::consts::PI - turn) < 1e-7,
        "turned with it: {angle}"
    );
    assert_eq!(state["solve"]["dof"], 0);
    // a body's ellipse: an extruded ellipse's top edge, held by the vertex
    // it closes at
    let profile = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XY"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    apply(
        &mut e,
        doc,
        &profile,
        "Ellipse",
        json!([{"op": "add_geometry", "geometry": ellipse([-30.0, 0.0], 9.0, 4.0, 0.3), "construction": false}]),
    );
    close(&mut e, doc);
    extrude(&mut e, doc, &profile, 6.0);
    let edge = {
        let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
        let mut found = None;
        for b in bodies.iter() {
            for (k, info) in b.shape.topology.edges.iter().enumerate() {
                if info.curve == 2 && (info.middle[2] - 6.0).abs() < 1e-9 {
                    found = Some(format!("Edge{}", k + 1));
                }
            }
        }
        found.expect("the top's ellipse")
    };
    let below = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XY"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = apply(
        &mut e,
        doc,
        &below,
        "Project",
        json!([{"op": "project", "object": "Part", "element": edge}]),
    );
    close(&mut e, doc);
    let state = &r["state"];
    assert_eq!(state["solve"]["status"], "ok", "{}", state["solve"]);
    assert_eq!(
        state["solve"]["dof"], 0,
        "held by its seam: {}",
        state["solve"]
    );
    assert_eq!(
        state["external"].as_array().unwrap().len(),
        2,
        "the ellipse and the vertex it closes at"
    );
}

/// Another sketch's ellipse seen edge-on in the underlay is the line over
/// its extent, exactly: half of it sqrt(a^2 cos^2 + b^2 sin^2) of its turn
/// either side of its centre (from samples, a 24 mm
/// ellipse came out 2.7e-3 mm short, FreeCAD's 1.4e-2); an arc of one to
/// where it turns back and to its ends.
#[test]
fn an_ellipse_seen_edge_on_is_the_line_over_its_whole_extent() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "EdgeOn");
    let (a, b, phi) = (12.0f64, 5.0f64, 0.4f64);
    let guide = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XZ"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    apply(
        &mut e,
        doc,
        &guide,
        "Ellipses",
        json!([
            {"op": "add_geometry", "geometry": Geometry::Ellipse {
                center: [10.0, 5.0], major_radius: a, minor_radius: b, angle: phi}, "construction": false},
            {"op": "add_geometry", "geometry": Geometry::EllipticalArc {
                center: [-20.0, 8.0], major_radius: 9.0, minor_radius: 3.0, angle: 1.2,
                start_angle: 0.3, end_angle: 2.0}, "construction": false},
        ]),
    );
    close(&mut e, doc);
    let top = open_on(&mut e, doc, json!({"on": "base_plane", "plane": "XY"}))["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let items = call(
        &mut e,
        "sketch.underlay",
        json!({"doc": doc, "sketch": top, "sketches": [guide]}),
    )["items"]
        .clone();
    let line_of = |element: &str| -> ([f64; 2], [f64; 2]) {
        let it = items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["source"]["element"] == element)
            .unwrap_or_else(|| panic!("{element} in {items}"));
        let g: Geometry = serde_json::from_value(it["geometry"].clone()).unwrap();
        match g {
            Geometry::Line { start, end } => (start, end),
            other => panic!("{element}: {other:?}"),
        }
    };
    // seen from Top, the XZ plane's x runs along the line (z is the sketch's
    // y there, gone)
    let (p, q) = line_of("Geo0");
    let half = (a * a * phi.cos().powi(2) + b * b * phi.sin().powi(2)).sqrt();
    let (lo, hi) = (p[0].min(q[0]), p[0].max(q[0]));
    assert!(
        (lo - (10.0 - half)).abs() < 1e-9 && (hi - (10.0 + half)).abs() < 1e-9,
        "{lo} {hi}, wanted {} {}",
        10.0 - half,
        10.0 + half
    );
    // the arc: its x over its parameters, the extremes among its ends and
    // where it turns back
    let (p, q) = line_of("Geo1");
    let x = |t: f64| -20.0 + 9.0 * t.cos() * 1.2f64.cos() - 3.0 * t.sin() * 1.2f64.sin();
    let samples: Vec<f64> = (0..=200000)
        .map(|k| x(0.3 + 1.7 * k as f64 / 200000.0))
        .collect();
    let want = (
        samples.iter().copied().fold(f64::INFINITY, f64::min),
        samples.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    );
    let got = (p[0].min(q[0]), p[0].max(q[0]));
    assert!(
        (got.0 - want.0).abs() < 1e-8 && (got.1 - want.1).abs() < 1e-8,
        "{got:?}, wanted {want:?}"
    );
}
