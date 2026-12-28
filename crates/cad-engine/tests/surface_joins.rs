//! Joins and lofts across chains of edges on Velarium, as the app drives them: generated parts only. A ring between the rims of two
//! walled tubes that knits into one body; a strip between two walls (what a
//! sheet laid flat could not do); Tangent honoured on a
//! Boundary through one direction and on a solid's edge; a loft
//! through model edges; a network whose curves cross past where they are
//! needed; a side split by a seam read as one; undo, redo, a save and an open.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

fn plane_at(e: &mut Engine, doc: DocId, z: f64) -> String {
    let made = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "XY_Plane", "element": ""}]}, "params": {"offset": z}, "options": {"plane_method": "offset"}}}),
    );
    made["feature"].as_str().unwrap().to_owned()
}

fn sketch_on(
    e: &mut Engine,
    doc: DocId,
    plane: &str,
    geometry: Vec<cad_protocol::sketch::Geometry>,
) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": plane, "element": ""}}),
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

/// A surface wall: the curves of a sketch extruded `length` along its normal.
fn walls(e: &mut Engine, doc: DocId, sketch: &str, length: f64) {
    create(
        e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
    );
}

fn part_edge(e: &Engine, doc: DocId, p: [f64; 3]) -> Value {
    json!({"object": "Part", "element": edge_holding(e, doc, p)})
}

fn velar(rows: &[(Value, &str)]) -> Value {
    json!({"tool": "feature.velar", "version": 1, "inputs": {"edges": edge_picks(&json!(rows.iter().map(|(e, c)| json!({"edge": e, "contact": c})).collect::<Vec<_>>()))}, "options": {"start_tension": "1", "end_tension": "1"}})
}

/// Two walled tubes, a wide one below z = 0 and a narrow one above z = 30:
/// the rims of each, their middles.
fn two_tubes(e: &mut Engine, doc: DocId) -> ([[f64; 3]; 4], [[f64; 3]; 4]) {
    let low = sketch_of(e, doc, "XY", rect(-50.0, -20.0, 100.0, 40.0));
    walls(e, doc, &low, -20.0);
    let p = plane_at(e, doc, 30.0);
    let high = sketch_on(e, doc, &p, rect(-30.0, -10.0, 60.0, 20.0));
    walls(e, doc, &high, 20.0);
    (
        [
            [0.0, -20.0, 0.0],
            [50.0, 0.0, 0.0],
            [0.0, 20.0, 0.0],
            [-50.0, 0.0, 0.0],
        ],
        [
            [0.0, -10.0, 30.0],
            [30.0, 0.0, 30.0],
            [0.0, 10.0, 30.0],
            [-30.0, 0.0, 30.0],
        ],
    )
}

fn outcome(r: &Value) -> &Value {
    assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
    r
}

/// The whole of a join between two closed chains of edges, corner to corner:
/// four patches sharing their edges, on every rim within the fit, and knit with
/// the two tubes into one body open only at the far rims.
#[test]
fn a_ring_joins_two_closed_chains_and_knits_with_them() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Ring");
    let (low, high) = two_tubes(&mut e, doc);
    let rows: Vec<(Value, &str)> = low
        .iter()
        .chain(&high)
        .map(|p| (part_edge(&e, doc, *p), "tangent"))
        .collect();
    begin(&mut e, doc, "Velar");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": velar(&rows)}),
    );
    outcome(&r);
    let f = r["feature"].as_str().unwrap().to_owned();
    // every rim said to be met in tangency, and it is
    for row in r["refs"].as_array().unwrap() {
        assert!(row["problem"].is_null(), "{row}");
        assert!(
            text_of(&row["met"]).unwrap().starts_with("Tangent within"),
            "{row}"
        );
    }
    let tool = shape(&mut e, doc, &f, "tool");
    assert_eq!(faces(&tool), 4, "one patch a side");
    let b = bounds(&tool);
    assert!(
        near(b[0][2], 0.0, 1e-3) && near(b[1][2], 30.0, 1e-3),
        "{b:?}"
    );
    // it leaves the wall going on up, so it bulges out past the narrow tube's
    // sides, within the wide one's
    assert!(b[1][0] > 30.0 && b[1][0] <= 50.0 + 1e-3, "{b:?}");
    commit(&mut e, doc);
    let names: Vec<String> = bodies(&mut e, doc).into_iter().map(|b| b.0).collect();
    assert_eq!(names.len(), 3);
    let k = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": tool_call("feature.knit", json!({"surfaces": wholes(&names)}), json!({}), json!({"knit_result": "surface"}))}),
    );
    outcome(&k);
    assert_eq!(bodies(&mut e, doc).len(), 1, "one body");
    // what is left open is the two far rims and nothing else
    assert_eq!(k["refs"].as_array().unwrap().len(), 8, "{}", k["refs"]);
    for edge in k["refs"].as_array().unwrap() {
        let z = edge["points"][0][2].as_f64().unwrap();
        assert!(near(z, -20.0, 1e-3) || near(z, 50.0, 1e-3), "{edge}");
    }
}

/// Velar between edges that do not meet, met tangent: an
/// arch, leaving each wall straight up, one face, its ends under control.
#[test]
fn a_strip_arches_between_two_walls() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Strip");
    let a = sketch_of(&mut e, doc, "XY", vec![line([0.0, 0.0], [40.0, 0.0])]);
    walls(&mut e, doc, &a, 20.0);
    let b = sketch_of(&mut e, doc, "XY", vec![line([0.0, 30.0], [40.0, 30.0])]);
    walls(&mut e, doc, &b, 20.0);
    let rows = [
        (part_edge(&e, doc, [20.0, 0.0, 20.0]), "tangent"),
        (part_edge(&e, doc, [20.0, 30.0, 20.0]), "tangent"),
    ];
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": velar(&rows)}),
    );
    outcome(&r);
    let f = r["feature"].as_str().unwrap().to_owned();
    let tool = shape(&mut e, doc, &f, "tool");
    assert_eq!(faces(&tool), 1);
    let box_ = bounds(&tool);
    // above the walls, about as high as half the gap: a round arch
    assert!(box_[1][2] > 30.0 && box_[1][2] < 40.0, "{box_:?}");
    assert!(near(box_[0][1], 0.0, 1e-3) && near(box_[1][1], 30.0, 1e-3));
    for row in r["refs"].as_array().unwrap() {
        assert!(
            text_of(&row["met"]).unwrap().starts_with("Tangent"),
            "{row}"
        );
    }
    // curvature, from flat walls: it stays a surface, and says so
    let rows = [
        (part_edge(&e, doc, [20.0, 0.0, 20.0]), "curvature"),
        (part_edge(&e, doc, [20.0, 30.0, 20.0]), "curvature"),
    ];
    let again = update(&mut e, doc, &f, velar(&rows));
    outcome(&again);
    assert!(
        text_of(&again["refs"][0]["met"])
            .unwrap()
            .contains("curvature within"),
        "{}",
        again["refs"][0]
    );
}

/// The two tubes' rims again, a Boundary through one direction: Tangent is honoured, and it is not the surface Contact
/// makes.
#[test]
fn a_boundary_through_one_direction_meets_its_edges_as_asked() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "One way");
    let a = sketch_of(&mut e, doc, "XY", vec![line([0.0, 0.0], [40.0, 0.0])]);
    walls(&mut e, doc, &a, 20.0);
    let b = sketch_of(&mut e, doc, "XY", vec![line([0.0, 30.0], [40.0, 30.0])]);
    walls(&mut e, doc, &b, 20.0);
    let spec = |e: &Engine, c: &str| json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": part_edge(e, doc, [20.0, 0.0, 20.0]), "contact": c}, {"curve": part_edge(e, doc, [20.0, 30.0, 20.0]), "contact": c}]))}, "options": {"start_tension": "1", "end_tension": "1"}});
    let contact = spec(&e, "contact");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": contact}),
    );
    outcome(&r);
    let f = r["feature"].as_str().unwrap().to_owned();
    let flat = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(near(flat[1][2], 20.0, 1e-6), "flat across {flat:?}");
    // names on the part before it, as an update takes them
    let edge_of = |r: &Value, k: usize| r["refs"][k]["element"].clone();
    let tangent = json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": edge_of(&r, 0), "contact": "tangent"}, {"curve": edge_of(&r, 1), "contact": "tangent"}]))}, "options": {"start_tension": "1", "end_tension": "1"}});
    let t = update(&mut e, doc, &f, tangent);
    outcome(&t);
    let arched = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(arched[1][2] > 30.0, "arched across {arched:?}");
    assert!(
        text_of(&t["refs"][0]["met"])
            .unwrap()
            .starts_with("Tangent within"),
        "{}",
        t["refs"][0]
    );
}

/// A solid's edge has two faces: Tangent takes the one the surface leaves away
/// from, never quietly touching, and Other Face takes the other.
#[test]
fn tangent_on_a_solids_edge_takes_a_face_and_can_take_the_other() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Solid edge");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 10.0);
    let a = sketch_of(&mut e, doc, "XY", vec![line([0.0, 60.0], [40.0, 60.0])]);
    walls(&mut e, doc, &a, 10.0);
    let box_edge = part_edge(&e, doc, [20.0, 20.0, 10.0]);
    let wall_edge = part_edge(&e, doc, [20.0, 60.0, 10.0]);
    let spec = |other: bool| json!({"tool": "feature.velar", "version": 1, "inputs": {"edges": edge_picks(&json!([{"edge": box_edge, "contact": "tangent", "other_face": other}, {"edge": wall_edge, "contact": "tangent"}]))}, "options": {"start_tension": "1", "end_tension": "1"}});
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": spec(false)}),
    );
    outcome(&r);
    assert!(
        text_of(&r["refs"][0]["met"])
            .unwrap()
            .starts_with("Tangent within"),
        "not quietly dropped: {}",
        r["refs"][0]
    );
    let f = r["feature"].as_str().unwrap().to_owned();
    let top = bounds(&shape(&mut e, doc, &f, "tool"));
    let named = r["refs"].clone();
    let other = json!({"tool": "feature.velar", "version": 1, "inputs": {"edges": edge_picks(&json!([{"edge": named[0]["element"], "contact": "tangent", "other_face": true}, {"edge": named[1]["element"], "contact": "tangent"}]))}, "options": {"start_tension": "1", "end_tension": "1"}});
    let r2 = update(&mut e, doc, &f, other);
    outcome(&r2);
    let side = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(
        (top[1][2] - side[1][2]).abs() > 0.5 || (top[0][2] - side[0][2]).abs() > 0.5,
        "the other face makes another surface: {top:?} {side:?}"
    );
}

/// A loft through model edges: each tube's rim one section however many edges
/// it is (the rows numbered by section), and its middle section passed through
/// where one is given.
#[test]
fn a_loft_goes_through_chains_of_model_edges() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Loft");
    let (low, high) = two_tubes(&mut e, doc);
    let rows: Vec<Value> = low
        .iter()
        .chain(&high)
        .map(|p| json!({"from": "curve", "curve": part_edge(&e, doc, *p), "contact": "tangent"}))
        .collect();
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!(rows))}, "options": {"start_tension": "1", "end_tension": "1", "result": "surface"}}}),
    );
    outcome(&r);
    let sections: Vec<u64> = r["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["section"].as_u64().unwrap())
        .collect();
    assert_eq!(sections, [0, 0, 0, 0, 1, 1, 1, 1]);
    let f = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(faces(&shape(&mut e, doc, &f, "tool")), 4);
    // asked for a solid, it says what to do
    let rows: Vec<Value> = r["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| json!({"from": "curve", "curve": x["element"], "contact": "contact"}))
        .collect();
    let refused = failure(
        &mut e,
        doc,
        &f,
        json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!(rows))}, "options": {"start_tension": "1", "end_tension": "1"}}),
    );
    assert!(refused.contains("Surface"), "{refused}");
}

/// A Boundary of two lines each way that cross past where they are needed: cut
/// back to the crossings, a patch of what lies inside them; a curve between
/// them passed through.
#[test]
fn a_network_whose_curves_cross_past_each_other_builds_inside_them() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Network");
    let s = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            line([-10.0, 0.0], [50.0, 0.0]),
            line([-10.0, 30.0], [50.0, 30.0]),
            line([0.0, -10.0], [0.0, 40.0]),
            line([40.0, -10.0], [40.0, 40.0]),
        ],
    );
    let curve = |k: usize| json!({"curve": {"object": s, "element": format!("Geo{k}")}});
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([curve(0), curve(1)])), "second": row_picks(&json!([curve(2), curve(3)]))}, "options": {"start_tension": "1", "end_tension": "1"}}}),
    );
    outcome(&r);
    let f = r["feature"].as_str().unwrap().to_owned();
    let b = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(
        near(b[0][0], 0.0, 1e-2) && near(b[1][0], 40.0, 1e-2),
        "cut back along x: {b:?}"
    );
    assert!(
        near(b[0][1], 0.0, 1e-2) && near(b[1][1], 30.0, 1e-2),
        "cut back along y: {b:?}"
    );
    // curves that never meet are said to be apart
    let far = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            line([0.0, 0.0], [40.0, 0.0]),
            line([0.0, 30.0], [40.0, 30.0]),
            line([0.0, 5.0], [0.0, 25.0]),
            line([40.0, 0.0], [40.0, 30.0]),
        ],
    );
    let c = |k: usize| json!({"curve": {"object": far, "element": format!("Geo{k}")}});
    let refused = failure(
        &mut e,
        doc,
        &f,
        json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([c(0), c(1)])), "second": row_picks(&json!([c(2), c(3)]))}, "options": {"start_tension": "1", "end_tension": "1"}}),
    );
    assert!(refused.contains("do not meet"), "{refused}");
}

/// A hole of four sides, one of them split in two by a vertex, is four sides:
/// the two rows read as one curve, and the fill the square's, not a trimmed
/// sheet. Said apart, they are two.
#[test]
fn a_side_split_at_a_vertex_is_read_as_one_and_can_be_said_to_be_two() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Split side");
    let s = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            line([0.0, 0.0], [20.0, 0.0]),
            line([20.0, 0.0], [40.0, 0.0]),
            line([40.0, 0.0], [40.0, 30.0]),
            line([40.0, 30.0], [0.0, 30.0]),
            line([0.0, 30.0], [0.0, 0.0]),
        ],
    );
    let edge = |k: usize, joined: Option<bool>| {
        let mut v = json!({"edge": {"object": s, "element": format!("Geo{k}")}});
        if let Some(j) = joined {
            v["joined"] = json!(j);
        }
        v
    };
    let spec = |second: Option<bool>| json!({"tool": "feature.velar", "version": 1, "inputs": {"edges": edge_picks(&json!([edge(0, None), edge(1, second), edge(2, None), edge(3, None), edge(4, None)]))}, "options": {"start_tension": "1", "end_tension": "1"}});
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": spec(None)}),
    );
    outcome(&r);
    assert_eq!(r["refs"][1]["joined"], true, "{}", r["refs"][1]);
    let f = r["feature"].as_str().unwrap().to_owned();
    let apart = update(&mut e, doc, &f, spec(Some(false)));
    outcome(&apart);
    assert!(apart["refs"][1]["joined"].is_null(), "{}", apart["refs"][1]);
}

/// A ring through a session: previewed, committed, undone and redone, saved
/// and opened with the same result.
#[test]
fn a_ring_goes_through_undo_redo_and_a_save() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Session");
    let (low, high) = two_tubes(&mut e, doc);
    let rows: Vec<(Value, &str)> = low
        .iter()
        .chain(&high)
        .map(|p| (part_edge(&e, doc, *p), "tangent"))
        .collect();
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Velar");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": velar(&rows)}),
    );
    outcome(&r);
    let f = r["feature"].as_str().unwrap().to_owned();
    commit(&mut e, doc);
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 3);
    undo_redo(&mut e, doc, &before, &after);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["inputs"]["edges"].as_array().unwrap().len(), 8);
    assert_eq!(got["call"]["inputs"]["edges"][0]["choice"], "tangent");
    assert_eq!(got["call"]["params"]["start_tension"], 1.0);
    let (mut again, opened) = saved_and_opened(&mut e, doc, "ring");
    assert_eq!(bodies(&mut again, opened), after);
    let tool = shape(&mut again, opened, &f, "tool");
    assert_eq!(faces(&tool), 4);
}

/// A Bridge Curve between two walls' top edges, tangent to both: a curve of its
/// own, no body, an edge a Loft or a Velar takes as a guide; held to a sketch's
/// point it needs a face to be tangent to, and says so.
#[test]
fn a_bridge_curve_leaves_each_end_as_asked_and_guides_a_join() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Bridge");
    let a = sketch_of(&mut e, doc, "XY", vec![line([0.0, 0.0], [40.0, 0.0])]);
    walls(&mut e, doc, &a, 20.0);
    let b = sketch_of(&mut e, doc, "XY", vec![line([0.0, 30.0], [40.0, 30.0])]);
    walls(&mut e, doc, &b, 20.0);
    let before = bodies(&mut e, doc).len();
    // an upright edge of each wall, carried on past its top: over the gap
    let upright = |e: &Engine, y: f64| part_edge(e, doc, [0.0, y, 10.0]);
    let spec = bridge(
        chosen(upright(&e, 0.0), "tangent"),
        chosen(upright(&e, 30.0), "tangent"),
    );
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    outcome(&r);
    let f = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(bodies(&mut e, doc).len(), before, "no body");
    let t = tree(&mut e, doc);
    let curves = t["part"]["curves"].as_array().unwrap();
    assert!(curves.iter().any(|c| c["name"] == json!(f)), "{curves:?}");
    let tool = shape(&mut e, doc, &f, "tool");
    let box_ = bounds(&tool);
    assert!(box_[1][2] > 30.0, "over the gap: {box_:?}");
    assert!(near(box_[0][1], 0.0, 1e-3) && near(box_[1][1], 30.0, 1e-3));
    // it comes back as it was given
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["inputs"]["start"][0]["choice"], "tangent");
    // a sketch's point has no way of its own
    let s = sketch_of(&mut e, doc, "XY", vec![line([60.0, 0.0], [70.0, 0.0])]);
    let far = upright(&e, 30.0);
    let refused = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": bridge(
            json!({"object": s, "element": "Start0", "choice": "tangent"}),
            chosen(far, "tangent"),
        )}),
    );
    assert_eq!(refused["recompute"]["ok"], false);
    assert!(
        text_of(&refused["recompute"]["failures"][0]["message"])
            .unwrap()
            .contains("face"),
        "{refused}"
    );
}

/// What a surface tool was given and the part before it no longer has is listed
/// where it was given, each its own, so its box can say so and its × take it out
/// (a Boundary's edges, a Knit's surfaces, once an earlier feature changed).
#[test]
fn a_surface_tool_says_what_it_lost_where_it_was_given() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Lost");
    // a block whose top edges a Boundary runs between
    let s = sketch_of(&mut e, doc, "XY", rect(-20.0, -10.0, 40.0, 20.0));
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 10.0}, "options": {"end": "blind", "operation": "add"}}),
    );
    let a = part_edge(&e, doc, [0.0, -10.0, 10.0]);
    let b = part_edge(&e, doc, [0.0, 10.0, 10.0]);
    let curve = |c: &Value| json!({"curve": c, "contact": "contact"});
    let boundary = create(
        &mut e,
        doc,
        json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([curve(&a), curve(&b)])), "second": row_picks(&json!([]))}, "options": {"start_tension": "1", "end_tension": "1"}}),
    );
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": boundary}),
    );
    assert!(got.get("lost").is_none_or(|l| *l == json!([])), "{got}");

    // the block a disc now: neither edge is there any more
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": s, "name": "Change", "ops": [{"op": "delete_geometry", "geo": 3},
               {"op": "delete_geometry", "geo": 2}, {"op": "delete_geometry", "geo": 1},
               {"op": "delete_geometry", "geo": 0},
               {"op": "add_geometry", "geometry":
                   {"type": "circle", "center": [0.0, 0.0], "radius": 20.0}}]}),
    );
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": boundary}),
    );
    let lost = got["lost"].as_array().expect("lost");
    assert_eq!(lost.len(), 2, "{got}");
    assert_ne!(
        lost[0]["element"], lost[1]["element"],
        "each its own: {got}"
    );
    let given: Vec<Value> = got["call"]["inputs"]["first"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| json!({"object": c["object"], "element": c["element"]}))
        .collect();
    for l in lost {
        assert_eq!(english(&l["problem"]), "missing");
        assert_eq!(l["label"], "Edge");
        assert!(given.contains(&l["element"]), "where it was given: {got}");
    }
}

#[test]
fn a_knit_says_which_surfaces_it_lost() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Lost");
    let wall = |e: &mut Engine, a: [f64; 2], b: [f64; 2]| {
        let s = sketch_of(e, doc, "XY", vec![line(a, b)]);
        create(
            e,
            doc,
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 10.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
        )
    };
    let a = wall(&mut e, [0.0, 0.0], [20.0, 0.0]);
    let b = wall(&mut e, [20.0, 0.0], [20.0, 15.0]);
    let knit = create(
        &mut e,
        doc,
        tool_call(
            "feature.knit",
            json!({"surfaces": wholes(&[&a, &b])}),
            json!({}),
            json!({"knit_result": "surface"}),
        ),
    );
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": knit}));
    assert!(got.get("lost").is_none_or(|l| *l == json!([])), "{got}");
    // the second deleted before it
    call(&mut e, "feature.set_tip", json!({"doc": doc, "feature": b}));
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": tool_call("feature.delete_body", json!({"bodies": wholes(&[&b])}), json!({}), json!({}))}),
    );
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": knit}),
    );
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": knit}));
    let lost = got["lost"].as_array().expect("lost");
    assert_eq!(lost.len(), 1, "{got}");
    assert_eq!(english(&lost[0]["problem"]), "deleted");
    assert_eq!(lost[0]["element"]["element"], "");
    let given: Vec<&Value> = got["call"]["inputs"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| &b["object"])
        .collect();
    assert!(given.contains(&&lost[0]["element"]["object"]), "{got}");
}

/// A run of edges (`shape.edge_run`): a tube's rim all the way round, whatever
/// corners it turns, for the tube has another; an edge between two of its walls
/// alone, nothing tangent to it; a wall's bent rim, not on down its end.
#[test]
fn a_run_of_edges_goes_on_along_the_rim_and_stops_at_a_corner_of_a_solid() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Run");
    let tube = sketch_of(&mut e, doc, "XY", rect(-50.0, -20.0, 100.0, 40.0));
    walls(&mut e, doc, &tube, 20.0);
    let edge = edge_holding(&e, doc, [0.0, -20.0, 20.0]);
    let run = call(
        &mut e,
        "shape.edge_run",
        json!({"doc": doc, "object": "Part", "element": edge}),
    );
    assert_eq!(run["edges"].as_array().unwrap().len(), 4, "{run}");
    let side = edge_holding(&e, doc, [-50.0, -20.0, 10.0]);
    let run = call(
        &mut e,
        "shape.edge_run",
        json!({"doc": doc, "object": "Part", "element": side}),
    );
    assert_eq!(run["edges"].as_array().unwrap().len(), 1, "{run}");

    let mut e = Engine::new(0);
    let doc = part(&mut e, "Wall");
    let bent = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            cad_protocol::sketch::Geometry::Line {
                start: [-60.0, -40.0],
                end: [-20.0, -50.0],
            },
            cad_protocol::sketch::Geometry::Line {
                start: [-20.0, -50.0],
                end: [20.0, -50.0],
            },
            cad_protocol::sketch::Geometry::Line {
                start: [20.0, -50.0],
                end: [60.0, -40.0],
            },
        ],
    );
    walls(&mut e, doc, &bent, 20.0);
    let edge = edge_holding(&e, doc, [0.0, -50.0, 20.0]);
    let run = call(
        &mut e,
        "shape.edge_run",
        json!({"doc": doc, "object": "Part", "element": edge}),
    );
    assert_eq!(run["edges"].as_array().unwrap().len(), 3, "{run}");
}

/// A point on the tube's outer wall of [`window_across_a_seam`].
fn on_wall(y: f64, z: f64) -> [f64; 3] {
    [(400.0 - z * z).sqrt(), y, z]
}

/// A tube about Y, 20 in radius, with its seam down +X and a window cut through
/// there, 10 wide in Z and running from Y 10 to 20. OCCT must end the seam at a
/// vertex, so the window's rims at Y 10 and 20 are two edges each where the view
/// draws and picks one.
fn window_across_a_seam() -> (Engine, DocId) {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Window");
    let profile = sketch_of(&mut e, doc, "XY", rect(10.0, 0.0, 10.0, 30.0));
    create(
        &mut e,
        doc,
        json!({"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": profile}], "axis": [{"object": "Y_Axis", "element": ""}]}, "params": {"angle": 360.0}}),
    );
    let window = sketch_of(&mut e, doc, "YZ", rect(10.0, -5.0, 10.0, 10.0));
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": window}]}, "params": {"distance": 100.0}, "options": {"end": "mid_plane", "operation": "cut"}}),
    );
    // the case itself: with the seam anywhere else these prove nothing
    for y in [10.0, 20.0] {
        assert_ne!(
            edge_holding(&e, doc, on_wall(y, 2.5)),
            edge_holding(&e, doc, on_wall(y, -2.5)),
            "the rim at {y} is split"
        );
    }
    (e, doc)
}

/// Each row's curve, and whether it runs on from the row above.
fn rows_of(r: &Value) -> Vec<(u64, bool)> {
    r["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["section"].as_u64().unwrap(), x["joined"] == json!(true)))
        .collect()
}

/// All of the window's width, not the half on the side of the seam picked.
fn spans_the_window(e: &mut Engine, doc: DocId, r: &Value) {
    let f = r["feature"].as_str().unwrap();
    let got = bounds(&shape(e, doc, f, "tool"));
    assert!(near(got[0][2], -5.0, 1e-3), "from {got:?}");
    assert!(near(got[1][2], 5.0, 1e-3), "to {got:?}");
}

/// A Boundary through one direction takes all of a rim a seam splits from one
/// pick of it, as the view lights it, however its other curve is cut; each pick
/// one row. Not the half the pick names, with a surface ending at the seam.
#[test]
fn a_boundary_takes_all_of_a_rim_a_seam_splits() {
    let (mut e, doc) = window_across_a_seam();
    let spec = json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": part_edge(&e, doc, on_wall(20.0, 2.5)), "contact": "contact"}, {"curve": part_edge(&e, doc, on_wall(10.0, 2.5)), "contact": "contact"}]))}, "options": {"start_tension": "1", "end_tension": "1"}});
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    outcome(&r);
    spans_the_window(&mut e, doc, &r);
    assert_eq!(rows_of(&r), [(0, false), (1, false)]);
    // lit as it is built: all of it, whichever half was picked
    for row in r["refs"].as_array().unwrap() {
        let z: Vec<f64> = row["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p[2].as_f64().unwrap())
            .collect();
        let (low, high) = (
            z.iter().copied().fold(f64::MAX, f64::min),
            z.iter().copied().fold(f64::MIN, f64::max),
        );
        assert!(
            near(low, -5.0, 1e-3) && near(high, 5.0, 1e-3),
            "lit from {low} to {high}"
        );
    }

    // a rim across from one edge, unsplit: sections of two edges and of one
    let (mut e, doc) = window_across_a_seam();
    let far = sketch_of(&mut e, doc, "XY", vec![line([40.0, 15.0], [50.0, 15.0])]);
    walls(&mut e, doc, &far, 5.0);
    let across = part_edge(&e, doc, [40.0, 15.0, 2.5]);
    let spec = json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": part_edge(&e, doc, on_wall(20.0, 2.5)), "contact": "contact"}, {"curve": across, "contact": "contact"}]))}, "options": {"start_tension": "1", "end_tension": "1"}});
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    outcome(&r);
    let f = r["feature"].as_str().unwrap();
    let got = bounds(&shape(&mut e, doc, f, "tool"));
    assert!(near(got[0][2], -5.0, 1e-3), "the rim's far half: {got:?}");
    assert_eq!(rows_of(&r), [(0, false), (1, false)]);
}

/// Through two directions too: the rims one way, the window's sides the other.
#[test]
fn a_network_takes_all_of_a_rim_a_seam_splits() {
    let (mut e, doc) = window_across_a_seam();
    let side = |e: &Engine, z: f64| part_edge(e, doc, on_wall(15.0, z));
    let spec = json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": part_edge(&e, doc, on_wall(20.0, 2.5)), "contact": "contact"}, {"curve": part_edge(&e, doc, on_wall(10.0, -2.5)), "contact": "contact"}])), "second": row_picks(&json!([{"curve": side(&e, 5.0), "contact": "contact"}, {"curve": side(&e, -5.0), "contact": "contact"}]))}, "options": {"start_tension": "1", "end_tension": "1"}});
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    outcome(&r);
    spans_the_window(&mut e, doc, &r);
    assert_eq!(r["refs"].as_array().unwrap().len(), 4, "{}", r["refs"]);
    assert!(
        rows_of(&r).iter().all(|(_, joined)| !joined),
        "{}",
        r["refs"]
    );
}

/// A surface Loft's curve rows read a rim as a Boundary does.
#[test]
fn a_loft_takes_all_of_a_rim_a_seam_splits() {
    let (mut e, doc) = window_across_a_seam();
    let row = |e: &Engine, y: f64| json!({"from": "curve", "curve": part_edge(e, doc, on_wall(y, 2.5)), "contact": "contact"});
    let spec = json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!([row(&e, 20.0), row(&e, 10.0)]))}, "options": {"start_tension": "1", "end_tension": "1", "result": "surface"}});
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    outcome(&r);
    spans_the_window(&mut e, doc, &r);
    assert_eq!(rows_of(&r), [(0, false), (1, false)]);
}

/// A Velar took the whole rim already. What each pick came to goes back to its
/// own row: the rows after a split rim were one out, the side below it told it
/// ran on from the rim.
#[test]
fn a_velar_says_each_pick_on_its_own_row_past_a_rim_a_seam_splits() {
    let (mut e, doc) = window_across_a_seam();
    let edge = |e: &Engine, y: f64, z: f64| part_edge(e, doc, on_wall(y, z));
    let spec = velar(&[
        (edge(&e, 20.0, 2.5), "contact"),
        (edge(&e, 15.0, 5.0), "contact"),
        (edge(&e, 10.0, 2.5), "contact"),
        (edge(&e, 15.0, -5.0), "contact"),
    ]);
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    outcome(&r);
    spans_the_window(&mut e, doc, &r);
    let rows = rows_of(&r);
    assert_eq!(rows.len(), 4, "one row a pick: {rows:?}");
    assert!(rows.iter().all(|(_, joined)| !joined), "{rows:?}");
    let mut curves: Vec<u64> = rows.iter().map(|(c, _)| *c).collect();
    curves.dedup();
    assert_eq!(curves.len(), 4, "each side its own: {rows:?}");
}

/// A feature made when the view showed a rim's two halves apart, both picked:
/// each is the row it was, nothing taken twice.
#[test]
fn both_halves_of_a_rim_picked_are_one_curve_of_two_rows() {
    let (mut e, doc) = window_across_a_seam();
    let row = |e: &Engine, y: f64, z: f64| json!({"curve": part_edge(e, doc, on_wall(y, z)), "contact": "contact"});
    let spec = json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([row(&e, 20.0, 2.5), row(&e, 20.0, -2.5), row(&e, 10.0, 2.5), row(&e, 10.0, -2.5)]))}, "options": {"start_tension": "1", "end_tension": "1"}});
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    outcome(&r);
    spans_the_window(&mut e, doc, &r);
    assert_eq!(rows_of(&r), [(0, false), (0, true), (1, false), (1, true)]);
}

/// A pick with its own choice (how a curve's end meets what it is on).
fn chosen(mut pick: Value, choice: &str) -> Value {
    pick["choice"] = json!(choice);
    pick
}

/// A Bridge Curve's call between two ends, each a pick with its choice.
fn bridge(start: Value, end: Value) -> Value {
    tool_call(
        "feature.bridge_curve",
        json!({"start": [start], "end": [end]}),
        json!({"start_tension": 1.0, "end_tension": 1.0}),
        json!({}),
    )
}

/// Whether the part's last body, a flat sheet above the origin, faces up.
fn front_up(e: &mut Engine, doc: DocId) -> bool {
    let g = call(e, "part.geometry", json!({"doc": doc, "check": "front"}));
    let last = g["bodies"].as_array().unwrap().last().unwrap();
    last["mesh"]["volume"].as_f64().unwrap() > 0.0
}

/// The front of a Boundary round an outline whose first curve's wall stands
/// square to it is one side whatever the last digits of the sketch under it
/// are: the wall says neither way, and rounding picked it.
#[test]
fn a_boundary_square_to_the_walls_round_it_faces_one_way() {
    use cad_protocol::sketch::Geometry;
    let arc = |centre: [f64; 2], radius: f64, from: f64, to: f64| Geometry::Arc {
        center: centre,
        radius,
        start_angle: from,
        end_angle: to,
    };
    // the same clicks as two versions of the app drew them
    let arcs = [
        arc(
            [-1.4210854715202004e-14, -10.666629732573293],
            22.666634752114934,
            0.489956230478466,
            2.651636423111327,
        ),
        arc(
            [-1.0658141036401503e-14, -10.666654051374875],
            22.66665182358437,
            0.48995704473797086,
            2.6516356088518225,
        ),
    ];
    // each closed by a line, its ends' last digits either way
    let ends = [19.999983528342398, 19.999989905994656];
    let last = [
        [0.0, 0.0],
        [1.7763568394002505e-15, 0.0],
        [0.0, 1.7763568394002505e-15],
    ];
    let mut fronts = vec![];
    for (a, x) in arcs.iter().zip(ends) {
        for y in last {
            let mut e = Engine::new(0);
            let doc = part(&mut e, "Front");
            let s = sketch_of(
                &mut e,
                doc,
                "XY",
                vec![a.clone(), line([-x, y[0]], [x, y[1]])],
            );
            walls(&mut e, doc, &s, 30.0);
            let across = part_edge(&e, doc, [0.0, 0.0, 30.0]);
            let Geometry::Arc { center, radius, .. } = a else {
                unreachable!()
            };
            let round = part_edge(&e, doc, [center[0], center[1] + radius, 30.0]);
            for (first, second) in [(&round, &across), (&across, &round)] {
                let made = call(
                    &mut e,
                    "feature.create",
                    json!({"doc": doc, "call": {"tool": "feature.boundary", "version": 2, "inputs": {"first": row_picks(&json!([{"curve": first}])), "second": row_picks(&json!([{"curve": second}]))}}}),
                );
                outcome(&made);
                fronts.push(front_up(&mut e, doc));
            }
        }
    }
    assert!(fronts.iter().all(|f| *f == fronts[0]), "{fronts:?}");
}
