//! Split Surface as the app drives it: a sketch's curves,
//! swept square to its plane, split faces of one body, the body staying
//! one; what takes a piece after it (Delete Face) finds it again after an
//! edit before it; a curve that stops inside a face refused, or carried on
//! straight with Extend; one curving back round refused even so; a face no
//! curve splits refused; a curved sheet split by a sketch above it; Undo
//! and Redo, a save and an open.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

/// A 45 x 27 x 10 box from (-20, -12) (the flows' box) and its body's id.
fn box_part(e: &mut Engine, label: &str) -> (DocId, String) {
    let doc = part(e, label);
    let b = boss(e, doc, -20.0, -12.0, 45.0, 27.0, 10.0);
    (doc, b)
}

fn on_part(elements: &[&str]) -> Vec<Value> {
    elements
        .iter()
        .map(|x| json!({"object": "Part", "element": x}))
        .collect()
}

fn split_spec(sketch: &str, faces: &[&str], extend: bool) -> Value {
    json!({"tool": "feature.split_surface", "version": 1, "inputs": {"sketch": [{"object": sketch}], "faces": on_part(faces)}, "options": {"extend": extend}})
}

/// The bodies at the bar: their kinds and how many faces each has.
fn kinds_and_faces(e: &mut Engine, doc: DocId) -> Vec<(String, usize)> {
    let t = tree(e, doc);
    let kinds: Vec<String> = t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["kind"].as_str().unwrap().to_owned())
        .collect();
    let g = call(e, "part.geometry", json!({"doc": doc}));
    let faces: Vec<usize> = g["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["faces"].as_u64().unwrap() as usize)
        .collect();
    kinds.into_iter().zip(faces).collect()
}

/// The area of the part's first body.
fn area(e: &mut Engine, doc: DocId) -> f64 {
    let g = call(e, "part.geometry", json!({"doc": doc}));
    g["bodies"][0]["area"].as_f64().unwrap()
}

/// The area of a face of the part.
fn face_area(e: &mut Engine, doc: DocId, face: &str) -> f64 {
    let m = call(
        e,
        "shape.measure",
        json!({"doc": doc, "object": "Part", "elements": [face]}),
    );
    m["elements"][0]["area"].as_f64().unwrap_or(f64::NAN)
}

/// A line across the box's top splits it in two, the box one solid of
/// seven faces, its volume as it was; the left piece deleted by Delete
/// Face opens the box there; the box made higher before the split, the
/// split and the delete build again on the top where it now is; Undo and
/// Redo; a save and an open.
#[test]
fn a_line_across_the_top_splits_it_and_a_piece_is_deleted_after_an_edit() {
    let mut e = Engine::new(0);
    let (doc, b) = box_part(&mut e, "Split");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let line = sketch_of(&mut e, doc, "XY", vec![line([2.0, -25.0], [2.0, 28.0])]);
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Split Surface");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": split_spec(&line, &[&top], false)}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
    let f = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(r["refs"].as_array().unwrap().len(), 1, "{r}");
    assert!(near(r["anchor"][2].as_f64().unwrap(), 10.0, 1e-6), "{r}");
    commit(&mut e, doc);
    assert_eq!(kinds_and_faces(&mut e, doc), [("solid".to_owned(), 7)]);
    assert!(near(volume(&mut e, doc), 45.0 * 27.0 * 10.0, 1e-6));
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].1, before[0].1, "the box keeps its id");
    // the sketch is absorbed under it
    let t = tree(&mut e, doc);
    let row = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == json!(f))
        .cloned()
        .unwrap_or_default();
    assert_eq!(row["kind"]["kind"], "split_surface", "{t}");
    assert_eq!(row["children"], json!([line]), "{row}");
    let g = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(g["call"]["inputs"]["sketch"][0]["object"], json!(line));
    assert_eq!(g["call"]["inputs"]["faces"].as_array().unwrap().len(), 1);
    undo_redo(&mut e, doc, &before, &after);

    // the piece left of the line taken out
    let left = face_at(&e, doc, [-10.0, 0.0, 10.0]);
    let delete = create(
        &mut e,
        doc,
        json!({"tool": "feature.delete_face", "version": 1, "inputs": {"faces": on_part(&[&left])}, "options": {"delete_option": "delete"}}),
    );
    assert_eq!(kinds_and_faces(&mut e, doc), [("surface".to_owned(), 6)]);
    // the box's faces but the top's left piece, 22 by 27
    let whole = 2.0 * (45.0 * 27.0 + 45.0 * 10.0 + 27.0 * 10.0);
    assert!(near(area(&mut e, doc), whole - 22.0 * 27.0, 1e-6));
    let _ = delete;

    // the box made 14 high, before the split
    let spec = call(&mut e, "feature.get", json!({"doc": doc, "feature": b}))["call"].clone();
    let mut higher = spec.clone();
    higher["params"]["distance"] = json!(14.0);
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": b, "call": higher}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
    assert_eq!(kinds_and_faces(&mut e, doc), [("surface".to_owned(), 6)]);
    // the piece left out is still the left one (the right is 23 by 27),
    // on the top where it is now
    let whole = 2.0 * (45.0 * 27.0 + 45.0 * 14.0 + 27.0 * 14.0);
    assert!(near(area(&mut e, doc), whole - 22.0 * 27.0, 1e-6));

    let (mut again, opened) = saved_and_opened(&mut e, doc, "split-surface");
    assert_eq!(
        kinds_and_faces(&mut again, opened),
        [("surface".to_owned(), 6)]
    );
}

/// A circle inside the top makes a disc of it, the top a ring round it.
#[test]
fn a_circle_inside_the_top_makes_a_disc_of_it() {
    let mut e = Engine::new(0);
    let (doc, _) = box_part(&mut e, "Disc");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let ring = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::Circle {
            center: [0.0, 0.0],
            radius: 5.0,
        }],
    );
    create(&mut e, doc, split_spec(&ring, &[&top], false));
    assert_eq!(kinds_and_faces(&mut e, doc), [("solid".to_owned(), 7)]);
    let disc = face_at(&e, doc, [0.0, 0.0, 10.0]);
    assert!(near(
        face_area(&mut e, doc, &disc),
        std::f64::consts::PI * 25.0,
        1e-6
    ));
}

/// A line that stops inside the top is refused, saying so; with Extend
/// its end is carried on straight to the top's edge and the top splits.
#[test]
fn a_line_that_stops_inside_is_refused_unless_it_is_extended() {
    let mut e = Engine::new(0);
    let (doc, _) = box_part(&mut e, "Extend");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let short = sketch_of(&mut e, doc, "XY", vec![line([2.0, -25.0], [2.0, 3.0])]);
    let middle = sketch_of(&mut e, doc, "XY", vec![line([-5.0, 0.0], [5.0, 0.0])]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": split_spec(&short, &[&top], false)}),
    );
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    let why = r["recompute"]["failures"].to_string();
    assert!(why.contains("stops inside a face"), "{why}");
    let r = update(&mut e, doc, &f, split_spec(&short, &[&top], true));
    assert_eq!(r["recompute"]["ok"], true);
    assert_eq!(kinds_and_faces(&mut e, doc), [("solid".to_owned(), 7)]);
    // the two halves either side of x = 2, the whole of the top's depth
    let right = face_at(&e, doc, [10.0, 14.0, 10.0]);
    assert!(near(face_area(&mut e, doc, &right), 23.0 * 27.0, 1e-6));

    // a line in the middle, both its ends inside: carried on both ways
    let r = update(&mut e, doc, &f, split_spec(&middle, &[&top], true));
    assert_eq!(r["recompute"]["ok"], true);
    assert_eq!(kinds_and_faces(&mut e, doc), [("solid".to_owned(), 7)]);
}

/// A curve curving back round (an arc of most of a circle): carried on
/// straight, its two ends run into each other before the edge: refused.
#[test]
fn an_arc_curving_back_round_is_refused_even_extended() {
    let mut e = Engine::new(0);
    let (doc, _) = box_part(&mut e, "Curl");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let curl = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::Arc {
            center: [0.0, 0.0],
            radius: 5.0,
            start_angle: 0.5,
            end_angle: 2.0 * std::f64::consts::PI - 0.5,
        }],
    );
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": split_spec(&curl, &[&top], true)}),
    );
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    let why = r["recompute"]["failures"].to_string();
    assert!(why.contains("would meet another curve"), "{why}");
}

/// A face picked that no curve crosses (the box's side, square to the
/// sketch's plane and past the line) fails it.
#[test]
fn a_face_no_curve_splits_is_refused() {
    let mut e = Engine::new(0);
    let (doc, _) = box_part(&mut e, "Missed");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let side = face_at(&e, doc, [25.0, 0.0, 5.0]);
    let line = sketch_of(&mut e, doc, "XY", vec![line([2.0, -25.0], [2.0, 28.0])]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": split_spec(&line, &[&top, &side], false)}),
    );
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    let why = r["recompute"]["failures"].to_string();
    assert!(why.contains("do not cross every selected face"), "{why}");
}

/// A curved sheet (an arc extruded 40 both ways into a surface) split by
/// a line on the Top Plane under it, along it, swept up through the sheet:
/// one surface of two faces; a shorter line, extended, does the same.
#[test]
fn a_curved_sheet_is_split_by_a_sketch_under_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let arc = sketch_of(
        &mut e,
        doc,
        "XZ",
        vec![Geometry::Arc {
            center: [0.0, 0.0],
            radius: 25.0,
            start_angle: 0.3,
            end_angle: std::f64::consts::PI - 0.3,
        }],
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": arc}]}, "params": {"distance": 40.0}, "options": {"end": "mid_plane", "result": "surface", "operation": "add"}}),
    );
    assert_eq!(kinds_and_faces(&mut e, doc), [("surface".to_owned(), 1)]);
    let sheet = face_at(&e, doc, [0.0, 0.0, 25.0]);
    let along = sketch_of(&mut e, doc, "XY", vec![line([3.0, -30.0], [3.0, 30.0])]);
    let short = sketch_of(&mut e, doc, "XY", vec![line([3.0, -5.0], [3.0, 5.0])]);
    let f = create(&mut e, doc, split_spec(&along, &[&sheet], false));
    assert_eq!(kinds_and_faces(&mut e, doc), [("surface".to_owned(), 2)]);
    let why = failure(&mut e, doc, &f, split_spec(&short, &[&sheet], false));
    assert!(why.contains("stops inside a face"), "{why}");
    update(&mut e, doc, &f, split_spec(&short, &[&sheet], true));
    assert_eq!(kinds_and_faces(&mut e, doc), [("surface".to_owned(), 2)]);
}

/// A line that starts on another (a T) splits as it is, not stopping
/// inside: the top in three; a spline across the curved sheet splits it
/// as a line does.
#[test]
fn a_t_and_a_spline_split_as_drawn() {
    let mut e = Engine::new(0);
    let (doc, _) = box_part(&mut e, "Tee");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let tee = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            line([2.0, -25.0], [2.0, 28.0]),
            line([2.0, 0.0], [30.0, 0.0]),
        ],
    );
    create(&mut e, doc, split_spec(&tee, &[&top], false));
    assert_eq!(kinds_and_faces(&mut e, doc), [("solid".to_owned(), 8)]);
    let corner = face_at(&e, doc, [10.0, 8.0, 10.0]);
    assert!(near(face_area(&mut e, doc, &corner), 23.0 * 15.0, 1e-6));

    let doc = part(&mut e, "Spline");
    let arc = sketch_of(
        &mut e,
        doc,
        "XZ",
        vec![Geometry::Arc {
            center: [0.0, 0.0],
            radius: 25.0,
            start_angle: 0.3,
            end_angle: std::f64::consts::PI - 0.3,
        }],
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": arc}]}, "params": {"distance": 40.0}, "options": {"end": "mid_plane", "result": "surface", "operation": "add"}}),
    );
    let sheet = face_at(&e, doc, [0.0, 0.0, 25.0]);
    let wave = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::BSpline {
            poles: vec![[-4.0, -30.0], [6.0, -10.0], [-6.0, 10.0], [4.0, 30.0]],
            weights: vec![],
            knots: vec![0.0, 1.0],
            multiplicities: vec![4, 4],
            degree: 3,
            periodic: false,
        }],
    );
    create(&mut e, doc, split_spec(&wave, &[&sheet], false));
    let g = call(&mut e, "part.geometry", json!({"doc": doc}));
    assert_eq!(g["bodies"][0]["faces"], 2, "{g}");
    assert_eq!(g["bodies"][0]["valid"], true, "{g}");
    // the sheet's four edges, the two arcs each split where the curve
    // crosses them, and the curve one edge across it
    assert_eq!(g["bodies"][0]["edges"], 7, "{g}");
    assert_eq!(g["bodies"][0]["vertices"], 6, "{g}");
}

/// The edges of the part the view draws (points to draw and pick).
fn drawn_edges(e: &mut Engine, doc: DocId) -> usize {
    let m = shape(e, doc, "Part", "result");
    m["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["count"].as_u64().unwrap_or(0) > 0)
        .count()
}

/// A line split across a flat face is drawn and can be picked: its edge
/// lies between two faces of one plane, as a sheet's flat is split along
/// its bends, but the split made it. The box's top was
/// split in two by it, the two side edges it crosses each in two.
#[test]
fn a_split_line_on_a_flat_face_is_drawn() {
    let mut e = Engine::new(0);
    let (doc, _) = box_part(&mut e, "Split");
    let before = drawn_edges(&mut e, doc);
    assert_eq!(before, 12, "a box's edges");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let line = sketch_of(&mut e, doc, "XY", vec![line([2.0, -25.0], [2.0, 28.0])]);
    begin(&mut e, doc, "Split Surface");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": split_spec(&line, &[&top], false)}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
    commit(&mut e, doc);
    assert_eq!(
        drawn_edges(&mut e, doc),
        before + 3,
        "the split's line, and the two edges it crosses each in two"
    );
}
