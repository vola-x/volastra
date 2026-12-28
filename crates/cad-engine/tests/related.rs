//! What a selection gesture takes of the model (`shape.related`; the grammar in `cad_tools::gesture`), on generated
//! parts: a box with holes, a box rounded at its corners, a bent sheet and a
//! walled tube, two boxes side by side. Each relation is held to what is
//! true of the shape (a loop is one face's, a rim every open edge joined,
//! alike is one size), never to the numbers the engine gives its elements.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn related(e: &mut Engine, doc: DocId, elements: &[&str], relation: &str) -> BTreeSet<String> {
    related_beside(e, doc, elements, relation, None)
}

fn related_beside(
    e: &mut Engine,
    doc: DocId,
    elements: &[&str],
    relation: &str,
    beside: Option<&str>,
) -> BTreeSet<String> {
    let mut params =
        json!({"doc": doc, "object": "Part", "elements": elements, "relation": relation});
    if let Some(b) = beside {
        params["beside"] = json!(b);
    }
    let r = call(e, "shape.related", params);
    let all: Vec<String> = r["elements"]
        .as_array()
        .unwrap_or_else(|| panic!("{r}"))
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    let set: BTreeSet<String> = all.iter().cloned().collect();
    assert_eq!(set.len(), all.len(), "each once: {all:?}");
    set
}

fn set(names: &[String]) -> BTreeSet<String> {
    names.iter().cloned().collect()
}

fn extrude(e: &mut Engine, doc: DocId, sketch: &str, distance: f64, options: Value) {
    create(
        e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": distance}, "options": options}),
    );
}

fn circle(x: f64, y: f64, radius: f64) -> Geometry {
    Geometry::Circle {
        center: [x, y],
        radius,
    }
}

/// A box 100 by 40 by 20, its corner at the origin.
fn a_box(e: &mut Engine, doc: DocId) {
    let s = sketch_of(e, doc, "XY", rect(0.0, 0.0, 100.0, 40.0));
    extrude(
        e,
        doc,
        &s,
        20.0,
        json!({"end": "blind", "operation": "add"}),
    );
}

/// [`a_box`] with three holes through it down its middle: two 5 in radius
/// at x 20 and 50, one 8 at x 80; and a blind one 5 in radius at x 35, 10
/// deep from the bottom (the size of the first two, not their area).
fn a_box_with_holes() -> (Engine, DocId) {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Holes");
    a_box(&mut e, doc);
    let s = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            circle(20.0, 20.0, 5.0),
            circle(50.0, 20.0, 5.0),
            circle(80.0, 20.0, 8.0),
        ],
    );
    extrude(
        &mut e,
        doc,
        &s,
        100.0,
        json!({"end": "mid_plane", "operation": "cut"}),
    );
    let s = sketch_of(&mut e, doc, "XY", vec![circle(35.0, 20.0, 5.0)]);
    extrude(
        &mut e,
        doc,
        &s,
        10.0,
        json!({"end": "blind", "operation": "cut"}),
    );
    (e, doc)
}

/// A bent sheet (three lines drawn end to end, walled 20 up) or a walled
/// tube (a rectangle's).
fn walls(e: &mut Engine, doc: DocId, geometry: Vec<Geometry>) {
    let s = sketch_of(e, doc, "XY", geometry);
    extrude(
        e,
        doc,
        &s,
        20.0,
        json!({"end": "blind", "result": "surface", "operation": "add"}),
    );
}

#[test]
fn a_solid_edge_runs_alone_and_has_no_rim() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Box");
    a_box(&mut e, doc);
    let top_front = edge_holding(&e, doc, [50.0, 0.0, 20.0]);
    assert_eq!(
        related(&mut e, doc, &[&top_front], "run"),
        set(std::slice::from_ref(&top_front)),
        "every corner of a box is sharp"
    );
    assert!(
        related(&mut e, doc, &[&top_front], "rim").is_empty(),
        "a solid's edge is on no rim: the level is passed over"
    );
}

#[test]
fn a_loop_goes_round_the_face_beside_the_edge_and_not_round_its_holes() {
    let (mut e, doc) = a_box_with_holes();
    let top = face_at(&e, doc, [50.0, 2.0, 20.0]);
    let front = face_at(&e, doc, [50.0, 0.0, 10.0]);
    let top_front = edge_holding(&e, doc, [50.0, 0.0, 20.0]);
    let top_outline = set(&[
        top_front.clone(),
        edge_holding(&e, doc, [50.0, 40.0, 20.0]),
        edge_holding(&e, doc, [0.0, 20.0, 20.0]),
        edge_holding(&e, doc, [100.0, 20.0, 20.0]),
    ]);
    let front_outline = set(&[
        top_front.clone(),
        edge_holding(&e, doc, [50.0, 0.0, 0.0]),
        edge_holding(&e, doc, [0.0, 0.0, 10.0]),
        edge_holding(&e, doc, [100.0, 0.0, 10.0]),
    ]);
    assert_eq!(
        related_beside(&mut e, doc, &[&top_front], "loop", Some(&top)),
        top_outline,
        "round the top: its outline, none of the holes' rims"
    );
    assert_eq!(
        related_beside(&mut e, doc, &[&top_front], "loop", Some(&front)),
        front_outline,
        "the same edge, round the front"
    );
    let some = related_beside(&mut e, doc, &[&top_front], "loop", None);
    assert!(
        some == top_outline || some == front_outline,
        "no face given: one beside it, {some:?}"
    );
    let far = face_at(&e, doc, [50.0, 40.0, 10.0]);
    let fallback = related_beside(&mut e, doc, &[&top_front], "loop", Some(&far));
    assert!(
        fallback == top_outline || fallback == front_outline,
        "a face not beside it is passed over"
    );

    // a hole's rim: round the top it is the hole's loop alone; round the hole
    // it stops at the seam, never down to the rim below
    let rim = edge_holding(&e, doc, [20.0, 25.0, 20.0]);
    let round_top = related_beside(&mut e, doc, &[&rim], "loop", Some(&top));
    assert!(round_top.contains(&rim));
    assert!(!round_top.contains(&top_front), "{round_top:?}");
    let wall = face_at(&e, doc, [15.0, 20.0, 10.0]);
    let round_wall = related_beside(&mut e, doc, &[&rim], "loop", Some(&wall));
    let below = edge_holding(&e, doc, [20.0, 25.0, 0.0]);
    assert!(round_wall.contains(&rim));
    assert!(!round_wall.contains(&below), "the seam joins nothing");
}

#[test]
fn alike_edges_are_of_one_kind_and_size() {
    let (mut e, doc) = a_box_with_holes();
    // a point of each rim a quarter of the way round, off the seam
    let rims = |e: &Engine, x: f64, r: f64| {
        vec![
            edge_holding(e, doc, [x, 20.0 + r, 20.0]),
            edge_holding(e, doc, [x, 20.0 + r, 0.0]),
        ]
    };
    let blind = vec![
        edge_holding(&e, doc, [35.0, 25.0, 0.0]),
        edge_holding(&e, doc, [35.0, 25.0, 10.0]),
    ];
    let small: Vec<String> = [rims(&e, 20.0, 5.0), rims(&e, 50.0, 5.0), blind].concat();
    let rim = small[0].clone();
    assert_eq!(
        related(&mut e, doc, &[&rim], "alike"),
        set(&small),
        "every rim of a hole of that size, top and bottom, the blind one's too; not the larger"
    );
    let big = rims(&e, 80.0, 8.0);
    assert_eq!(related(&mut e, doc, &[&big[0]], "alike"), set(&big));

    let long = vec![
        edge_holding(&e, doc, [50.0, 0.0, 20.0]),
        edge_holding(&e, doc, [50.0, 40.0, 20.0]),
        edge_holding(&e, doc, [50.0, 0.0, 0.0]),
        edge_holding(&e, doc, [50.0, 40.0, 0.0]),
    ];
    assert_eq!(
        related(&mut e, doc, &[&long[0]], "alike"),
        set(&long),
        "a line: its length and direction"
    );
    let upright = vec![
        edge_holding(&e, doc, [0.0, 0.0, 10.0]),
        edge_holding(&e, doc, [100.0, 0.0, 10.0]),
        edge_holding(&e, doc, [0.0, 40.0, 10.0]),
        edge_holding(&e, doc, [100.0, 40.0, 10.0]),
    ];
    assert_eq!(related(&mut e, doc, &[&upright[2]], "alike"), set(&upright));
}

#[test]
fn alike_faces_are_parallel_planes_and_holes_of_a_size() {
    let (mut e, doc) = a_box_with_holes();
    let top = face_at(&e, doc, [50.0, 2.0, 20.0]);
    let bottom = face_at(&e, doc, [50.0, 2.0, 0.0]);
    let floor = face_at(&e, doc, [35.0, 20.0, 10.0]);
    assert_eq!(
        related(&mut e, doc, &[&top], "alike"),
        set(&[top.clone(), bottom.clone(), floor]),
        "every face parallel, the blind hole's floor too"
    );
    let front = face_at(&e, doc, [50.0, 0.0, 10.0]);
    let back = face_at(&e, doc, [50.0, 40.0, 10.0]);
    assert_eq!(
        related(&mut e, doc, &[&front], "alike"),
        set(&[front.clone(), back.clone()])
    );
    let small = [
        face_at(&e, doc, [15.0, 20.0, 10.0]),
        face_at(&e, doc, [45.0, 20.0, 10.0]),
        face_at(&e, doc, [30.0, 20.0, 5.0]),
    ];
    assert_eq!(
        related(&mut e, doc, &[&small[1]], "alike"),
        set(&small),
        "by radius: the blind hole, half as deep, is alike"
    );
    let big = face_at(&e, doc, [72.0, 20.0, 10.0]);
    assert_eq!(
        related(&mut e, doc, &[&big], "alike"),
        set(std::slice::from_ref(&big))
    );
}

#[test]
fn smooth_faces_run_on_across_rounds_and_stop_at_a_sharp_edge() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Rounded");
    a_box(&mut e, doc);
    for (x, y) in [(0.0, 0.0), (100.0, 0.0), (100.0, 40.0), (0.0, 40.0)] {
        let r = fillet(&mut e, doc, x, y, 5.0);
        assert_eq!(r["recompute"]["ok"], true, "{r}");
    }
    let front = face_at(&e, doc, [50.0, 0.0, 10.0]);
    let round = related(&mut e, doc, &[&front], "smooth");
    assert_eq!(round.len(), 8, "four sides and four rounds: {round:?}");
    for p in [[50.0, 40.0, 10.0], [0.0, 20.0, 10.0], [100.0, 20.0, 10.0]] {
        assert!(round.contains(&face_at(&e, doc, p)), "{p:?}");
    }
    let top = face_at(&e, doc, [50.0, 20.0, 20.0]);
    assert!(!round.contains(&top), "the top meets them square");
    assert_eq!(
        related(&mut e, doc, &[&top], "smooth"),
        set(std::slice::from_ref(&top))
    );
    let a_round = round
        .iter()
        .find(|f| ![&front].contains(f))
        .cloned()
        .unwrap();
    assert_eq!(
        related(&mut e, doc, &[&a_round], "smooth"),
        round,
        "from any of them, the same faces"
    );
}

#[test]
fn a_rim_goes_round_a_sheet_whatever_corners_it_turns() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    walls(
        &mut e,
        doc,
        vec![
            line([-60.0, -40.0], [-20.0, -50.0]),
            line([-20.0, -50.0], [20.0, -50.0]),
            line([20.0, -50.0], [60.0, -40.0]),
        ],
    );
    let top = edge_holding(&e, doc, [0.0, -50.0, 20.0]);
    assert_eq!(
        related(&mut e, doc, &[&top], "run").len(),
        3,
        "the run: along the top, not round the corners at its ends"
    );
    let rim = related(&mut e, doc, &[&top], "rim");
    assert_eq!(
        rim.len(),
        8,
        "three along the top, three along the bottom, two ends: {rim:?}"
    );
    for p in [[0.0, -50.0, 0.0], [-60.0, -40.0, 10.0], [60.0, -40.0, 10.0]] {
        assert!(rim.contains(&edge_holding(&e, doc, p)), "{p:?}");
    }
    let fold = edge_holding(&e, doc, [-20.0, -50.0, 10.0]);
    assert!(!rim.contains(&fold), "a fold between two walls is no rim");
    assert!(related(&mut e, doc, &[&fold], "rim").is_empty());

    let mut e = Engine::new(0);
    let doc = part(&mut e, "Tube");
    walls(&mut e, doc, rect(-50.0, -20.0, 100.0, 40.0));
    let top = edge_holding(&e, doc, [0.0, -20.0, 20.0]);
    let rim = related(&mut e, doc, &[&top], "rim");
    assert_eq!(rim.len(), 4, "a tube's top rim alone: {rim:?}");
    assert!(!rim.contains(&edge_holding(&e, doc, [0.0, -20.0, 0.0])));
}

#[test]
fn a_change_of_kind_takes_every_element_s() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Kinds");
    a_box(&mut e, doc);
    let top = face_at(&e, doc, [50.0, 20.0, 20.0]);
    let bottom = face_at(&e, doc, [50.0, 20.0, 0.0]);
    let corners = |e: &Engine, z: f64| -> Vec<String> {
        [[0.0, 0.0], [100.0, 0.0], [100.0, 40.0], [0.0, 40.0]]
            .iter()
            .map(|[x, y]| vertex_at(e, doc, [*x, *y, z]))
            .collect()
    };
    assert_eq!(
        related(&mut e, doc, &[&top], "vertices"),
        set(&corners(&e, 20.0))
    );
    assert_eq!(related(&mut e, doc, &[&top], "edges").len(), 4);
    assert_eq!(
        related(&mut e, doc, &[&top, &bottom], "edges").len(),
        8,
        "every element's, once each"
    );
    assert_eq!(
        related(&mut e, doc, &[&top], "faces"),
        set(std::slice::from_ref(&top))
    );

    let top_front = edge_holding(&e, doc, [50.0, 0.0, 20.0]);
    let front = face_at(&e, doc, [50.0, 0.0, 10.0]);
    assert_eq!(
        related(&mut e, doc, &[&top_front], "faces"),
        set(&[top.clone(), front])
    );
    assert_eq!(related(&mut e, doc, &[&top_front], "vertices").len(), 2);

    let corner = vertex_at(&e, doc, [0.0, 0.0, 20.0]);
    assert_eq!(related(&mut e, doc, &[&corner], "edges").len(), 3);
    assert_eq!(related(&mut e, doc, &[&corner], "faces").len(), 3);
    let two = [corner.clone(), vertex_at(&e, doc, [100.0, 0.0, 20.0])];
    assert!(
        related(&mut e, doc, &[&two[0], &two[1]], "edges").contains(&top_front),
        "the edge between two corners, once"
    );
}

#[test]
fn each_relation_stays_on_the_body_clicked() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Two");
    boss(&mut e, doc, 0.0, 0.0, 30.0, 30.0, 10.0);
    boss(&mut e, doc, 100.0, 0.0, 30.0, 30.0, 10.0);
    let top = face_at(&e, doc, [115.0, 15.0, 10.0]);
    let bottom = face_at(&e, doc, [115.0, 15.0, 0.0]);
    assert_eq!(
        related(&mut e, doc, &[&top], "alike"),
        set(&[top.clone(), bottom]),
        "the other box's top and bottom are alike too, and not taken"
    );
    let edge = edge_holding(&e, doc, [115.0, 0.0, 10.0]);
    let round = related(&mut e, doc, &[&edge], "loop");
    assert_eq!(round.len(), 4);
    for el in &round {
        assert_ne!(*el, edge_holding(&e, doc, [15.0, 0.0, 10.0]));
    }
}

#[test]
fn a_relation_that_does_not_apply_answers_with_the_element() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Box");
    a_box(&mut e, doc);
    let edge = edge_holding(&e, doc, [50.0, 0.0, 20.0]);
    let corner = vertex_at(&e, doc, [0.0, 0.0, 20.0]);
    assert_eq!(
        related(&mut e, doc, &[&edge], "smooth"),
        set(std::slice::from_ref(&edge))
    );
    assert_eq!(
        related(&mut e, doc, &[&corner], "loop"),
        set(std::slice::from_ref(&corner))
    );
    assert_eq!(
        related(&mut e, doc, &[&corner], "alike"),
        set(std::slice::from_ref(&corner))
    );
    assert!(related(&mut e, doc, &[], "run").is_empty());
    assert_eq!(
        related(&mut e, doc, &["Edge9999"], "run"),
        set(&["Edge9999".to_owned()]),
        "not found: itself, so a click still takes what it was on"
    );
}

/// In an assembly a component's elements are its part's result's, as
/// `shape.measure` reads them: every relation asked of a
/// component answers what it answers of the part itself, element for
/// element, its numbers the part's.
#[test]
fn a_component_answers_as_its_part_does() {
    let dir = scratch("related-component");
    let (mut e, doc) = a_box_with_holes();
    let file = dir.join("Holes.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let top = face_at(&e, doc, [10.0, 10.0, 20.0]);
    let top_front = edge_holding(&e, doc, [10.0, 0.0, 20.0]);
    let rim = edge_holding(&e, doc, [15.0, 20.0, 20.0]);
    let corner = vertex_at(&e, doc, [0.0, 0.0, 20.0]);

    let asm = {
        let v = call(
            &mut e,
            "doc.new",
            json!({"label": "Holder", "assembly": true}),
        );
        serde_json::from_value::<DocId>(v["id"].clone()).unwrap()
    };
    let r = call(
        &mut e,
        "assembly.insert",
        json!({"doc": asm, "source": {"path": file}}),
    );
    let component = r["made"].as_str().unwrap().to_owned();
    let of = |e: &mut Engine, doc: DocId, object: &str, elements: &[&str], relation: &str| {
        let r = call(
            e,
            "shape.related",
            json!({"doc": doc, "object": object, "elements": elements, "relation": relation}),
        );
        r["elements"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"))
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect::<BTreeSet<String>>()
    };
    for (elements, relation) in [
        (vec![top_front.as_str()], "run"),
        (vec![top_front.as_str()], "loop"),
        (vec![rim.as_str()], "alike"),
        (vec![top.as_str()], "alike"),
        (vec![top.as_str()], "smooth"),
        (vec![top.as_str()], "edges"),
        (vec![corner.as_str()], "faces"),
        (vec![top.as_str(), top_front.as_str()], "vertices"),
    ] {
        let in_part = of(&mut e, doc, "Part", &elements, relation);
        let in_assembly = of(&mut e, asm, &component, &elements, relation);
        assert!(!in_part.is_empty(), "{relation} of {elements:?}");
        assert_eq!(in_assembly, in_part, "{relation} of {elements:?}");
    }
    // something that is no component: the element alone, as anything not found
    assert_eq!(
        of(&mut e, asm, "NoSuchThing", &[&top], "alike"),
        BTreeSet::from([top.clone()])
    );

    // a part of two bodies, asked on its second: numbered across both, as the
    // part numbers them, and staying on that body
    let two = part(&mut e, "Two");
    boss(&mut e, two, 0.0, 0.0, 30.0, 30.0, 10.0);
    boss(&mut e, two, 100.0, 0.0, 30.0, 30.0, 10.0);
    let file = dir.join("Two.vola");
    call(&mut e, "doc.save", json!({"doc": two, "path": file}));
    let top = face_at(&e, two, [115.0, 15.0, 10.0]);
    let edge = edge_holding(&e, two, [115.0, 0.0, 10.0]);
    let r = call(
        &mut e,
        "assembly.insert",
        json!({"doc": asm, "source": {"path": file}}),
    );
    let component = r["made"].as_str().unwrap().to_owned();
    for (elements, relation) in [
        (vec![top.as_str()], "alike"),
        (vec![edge.as_str()], "loop"),
        (vec![top.as_str()], "edges"),
    ] {
        let in_part = of(&mut e, two, "Part", &elements, relation);
        let in_assembly = of(&mut e, asm, &component, &elements, relation);
        assert!(!in_part.is_empty(), "{relation} of {elements:?}");
        assert_eq!(in_assembly, in_part, "{relation} of {elements:?}");
    }
    let first_body = edge_holding(&e, two, [15.0, 0.0, 10.0]);
    assert!(
        !of(&mut e, asm, &component, &[&edge], "loop").contains(&first_body),
        "not the first body's edge of the same place"
    );
}
