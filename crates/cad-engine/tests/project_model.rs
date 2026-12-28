//! Project Geometry on whole bodies and on the part: all of
//! it comes in, held fully, once; a tool's batch after it relates to its own
//! geometry however many edges came in; and a sketch that holds the model is
//! dragged as one that does not.

mod common;
use cad_engine::Engine;
use cad_protocol::sketch::PointPos;
use common::sketching::*;
use common::*;
use serde_json::{Value, json};

fn project(e: &mut Engine, doc: cad_core::ids::DocId, sketch: &str, object: &str) -> Value {
    apply(
        e,
        doc,
        sketch,
        "Project Geometry",
        json!([{"op": "project", "object": object, "element": ""}]),
    )
}

/// How many of a state's curves are of each type.
fn count(state: &Value, kind: &str) -> usize {
    state["geometry"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["geometry"]["type"] == kind)
        .count()
}

fn closed(points: &[[f64; 2]]) -> Vec<cad_protocol::sketch::Geometry> {
    (0..points.len())
        .map(|i| flows::line(points[i], points[(i + 1) % points.len()]))
        .collect()
}

/// A wedge whose slope a sketch goes on, and beside it a round, half a round
/// and a quarter of one: seen from the slope, ellipses, and elliptical arcs
/// that start and end on their ellipse's axes.
fn rounds_and_a_slope(e: &mut Engine) -> (cad_core::ids::DocId, String) {
    let doc = part(e, "Rounds");
    // the slope runs along x: a triangle in Right, extruded along x
    let wedge = flows::sketch_of(
        e,
        doc,
        "YZ",
        closed(&[[40.0, 0.0], [70.0, 0.0], [40.0, 20.0]]),
    );
    extrude(e, doc, &wedge, 30.0);
    use cad_protocol::sketch::Geometry as G;
    use std::f64::consts::{FRAC_PI_2, PI};
    let round = flows::sketch_of(
        e,
        doc,
        "XY",
        vec![G::Circle {
            center: [-30.0, 0.0],
            radius: 8.0,
        }],
    );
    extrude(e, doc, &round, 5.0);
    let half = flows::sketch_of(
        e,
        doc,
        "XY",
        vec![
            G::Arc {
                center: [0.0, 0.0],
                radius: 9.0,
                start_angle: 0.0,
                end_angle: PI,
            },
            flows::line([-9.0, 0.0], [9.0, 0.0]),
        ],
    );
    extrude(e, doc, &half, 5.0);
    let quarter = flows::sketch_of(
        e,
        doc,
        "XY",
        vec![
            G::Arc {
                center: [30.0, 0.0],
                radius: 7.0,
                start_angle: 0.0,
                end_angle: FRAC_PI_2,
            },
            flows::line([30.0, 7.0], [30.0, 0.0]),
            flows::line([30.0, 0.0], [37.0, 0.0]),
        ],
    );
    extrude(e, doc, &quarter, 5.0);
    let n = (20f64.powi(2) + 30f64.powi(2)).sqrt();
    let slope = face_at(e, doc, [15.0, 55.0, 10.0], [0.0, 20.0 / n, 30.0 / n]);
    (doc, slope)
}

#[test]
fn a_part_projected_whole_is_held_fully_whatever_way_its_rounds_are_seen() {
    let mut e = Engine::new(0);
    let (doc, slope) = rounds_and_a_slope(&mut e);
    let sketch = name_of(&open_on_face(&mut e, doc, &slope));
    let made = project(&mut e, doc, &sketch, "Part");
    let state = &made["state"];
    assert_eq!(state["solve"]["status"], "ok", "{}", state["solve"]);
    assert_eq!(state["solve"]["dof"], 0, "{}", state["solve"]);
    assert_eq!(state["solve"]["free"], json!([]));
    assert!(residual(state) < 1e-6);
    // the round's two rims, and the half's and the quarter's two each
    assert_eq!(count(state, "ellipse"), 2);
    assert_eq!(count(state, "elliptical_arc"), 4);
    // projected again: nothing more
    let again = project(&mut e, doc, &sketch, "Part");
    assert_eq!(again["new_geometry"], json!([]));
    assert_eq!(again["state"]["geometry"], state["geometry"]);
    assert_eq!(again["state"]["external"], state["external"]);
    // and nothing of it moves when pulled
    let ellipse = state["geometry"]
        .as_array()
        .unwrap()
        .iter()
        .position(|g| g["geometry"]["type"] == "elliptical_arc")
        .unwrap() as i32;
    let pulled = move_point(
        &mut e,
        doc,
        &sketch,
        ellipse,
        PointPos::None,
        [50.0, 50.0],
        "begin",
    );
    for (a, b) in [("major_radius", 1e-6), ("angle", 1e-6)] {
        let of = |s: &Value| {
            s["geometry"][ellipse as usize]["geometry"][a]
                .as_f64()
                .unwrap()
        };
        assert!((of(&pulled) - of(state)).abs() < b, "{a} moved");
    }
}

/// A body by its name: its own edges alone. Seen square on, its upright edges
/// are its corners, where its outline ends: no points on them.
#[test]
fn a_body_projected_whole_is_its_own_outline_without_points_on_its_corners() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Two");
    let one = boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 6.0);
    boss(&mut e, doc, 50.0, 0.0, 10.0, 10.0, 6.0);
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    let made = project(&mut e, doc, &sketch, &one);
    assert_eq!(made["new_geometry"].as_array().unwrap().len(), 4);
    assert_eq!(count(&made["state"], "line"), 4);
    assert_eq!(count(&made["state"], "point"), 0);
    let both = project(&mut e, doc, &sketch, "Part");
    assert_eq!(count(&both["state"], "line"), 8);
    assert_eq!(both["state"]["solve"]["dof"], 0);
    // an edge picked on its own still gives its point
    let upright = edge_at(&e, doc, 0.0, 0.0);
    let point = apply(
        &mut e,
        doc,
        &sketch,
        "Project Geometry",
        json!([{"op": "project", "object": "Part", "element": upright}]),
    );
    assert_eq!(count(&point["state"], "point"), 1);
}

/// Two bodies one feature made, each with a name of its own that is no
/// object's (as an Import's bodies have): one projected or crossed by its name
/// is that one alone. Of several picked at once, one that gives nothing is left
/// out: refused only where none gives anything.
#[test]
fn a_body_of_several_from_one_feature_is_taken_by_its_own_name() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Pair");
    // Right (x = 0) runs through the first and past the second
    let mut squares = flows::rect(-10.0, 0.0, 30.0, 20.0);
    squares.extend(flows::rect(50.0, 0.0, 10.0, 10.0));
    let both = flows::sketch_of(&mut e, doc, "XY", squares);
    extrude(&mut e, doc, &both, 6.0);
    let names: Vec<String> = state(&mut e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    for name in &names {
        let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
        let made = project(&mut e, doc, &sketch, name);
        assert_eq!(count(&made["state"], "line"), 4, "{name}");
        close(&mut e, doc);
    }
    let sketch = name_of(&open_on_plane(&mut e, doc, "YZ"));
    let crossing = |e: &mut Engine, bodies: &[String]| {
        let ops: Vec<Value> = (bodies.iter())
            .map(|b| json!({"op": "intersect", "object": b, "element": ""}))
            .collect();
        let params =
            json!({"doc": doc, "sketch": sketch, "name": "Intersection Curve", "ops": ops});
        e.handle("sketch.apply", params).map(|(v, _)| v)
    };
    let (missed, crossed): (Vec<String>, Vec<String>) =
        (names.iter().cloned()).partition(|n| crossing(&mut e, std::slice::from_ref(n)).is_err());
    assert_eq!((missed.len(), crossed.len()), (1, 1));
    let sketch = get(&mut e, doc, &sketch);
    assert_eq!(count(&sketch, "line"), 4);
    let both = crossing(&mut e, &names).unwrap();
    assert_eq!(
        count(&both["state"], "line"),
        8,
        "the one that crosses, again"
    );
}

/// A sphere's one face has no edge to show, only its seam: picked with a box's
/// faces it is left out, and refused alone.
#[test]
fn a_face_without_edges_is_left_out_of_several() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Ball");
    boss(&mut e, doc, 40.0, 0.0, 10.0, 10.0, 6.0);
    use cad_protocol::sketch::Geometry as G;
    use std::f64::consts::FRAC_PI_2;
    let half = flows::sketch_of(
        &mut e,
        doc,
        "XZ",
        vec![
            G::Arc {
                center: [0.0, 0.0],
                radius: 9.0,
                start_angle: -FRAC_PI_2,
                end_angle: FRAC_PI_2,
            },
            flows::line([0.0, 9.0], [0.0, -9.0]),
        ],
    );
    let ball = json!({"tool": "feature.revolve", "version": 1,
        "inputs": {"profile": [{"object": half}], "axis": [{"object": half, "element": "Geo1"}]},
        "params": {"angle": 360.0}});
    call(&mut e, "feature.create", json!({"doc": doc, "call": ball}));
    let round = flows::face_at(&e, doc, [9.0, 0.0, 0.0]);
    let flat = flows::face_at(&e, doc, [45.0, 5.0, 6.0]);
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    let projecting = |e: &mut Engine, faces: &[&String]| {
        let ops: Vec<Value> = (faces.iter())
            .map(|f| json!({"op": "project", "object": "Part", "element": f}))
            .collect();
        let params = json!({"doc": doc, "sketch": sketch, "name": "Project Geometry", "ops": ops});
        e.handle("sketch.apply", params).map(|(v, _)| v)
    };
    assert!(projecting(&mut e, &[&round]).is_err());
    let made = projecting(&mut e, &[&round, &flat]).unwrap();
    assert_eq!(count(&made["state"], "line"), 4);
}

/// A part of well over a thousand edges, projected whole: the rectangle drawn
/// after it is joined at its own corners (a batch's new geometry was numbered
/// into the model's edges, and the relations refused), and an edit and a step
/// of a drag stay quick, neither projecting nor solving the rest again.
#[test]
fn a_tool_after_a_big_part_projected_relates_its_own_geometry_and_is_quick() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Many");
    let mut squares = vec![];
    for i in 0..12 {
        for j in 0..10 {
            squares.extend(flows::rect(
                100.0 + 9.0 * i as f64,
                9.0 * j as f64,
                5.0,
                5.0,
            ));
        }
    }
    let base = flows::sketch_of(&mut e, doc, "XY", squares);
    extrude(&mut e, doc, &base, 4.0);
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    let t = std::time::Instant::now();
    let made = project(&mut e, doc, &sketch, "Part");
    eprintln!("120 blocks projected whole: {:?}", t.elapsed());
    assert!(made["state"]["external"].as_array().unwrap().len() > 1000);
    assert_eq!(count(&made["state"], "line"), 480);
    let drawn = level_rectangle(&mut e, doc, &sketch, 30.0, 20.0);
    assert_eq!(drawn["state"]["solve"]["status"], "ok");
    // two corners' places, less the sides level: where it is and its size
    assert_eq!(drawn["state"]["solve"]["dof"], 4);
    let quickest = |times: &mut Vec<std::time::Duration>| *times.iter().min().unwrap();
    let mut edits = vec![];
    for k in 0..8 {
        let t = std::time::Instant::now();
        apply(
            &mut e,
            doc,
            &sketch,
            "Line",
            json!([{"op": "add_geometry", "geometry":
                {"type": "line", "start": [0.0, -5.0 - k as f64], "end": [30.0, -5.0]}}]),
        );
        edits.push(t.elapsed());
    }
    let mut steps = vec![];
    for k in 0..12 {
        let phase = if k == 0 { "begin" } else { "update" };
        let t = std::time::Instant::now();
        move_point(
            &mut e,
            doc,
            &sketch,
            481,
            PointPos::End,
            [30.0 + k as f64, 20.0 + k as f64],
            phase,
        );
        steps.push(t.elapsed());
    }
    let (edit, step) = (quickest(&mut edits), quickest(&mut steps[1..].to_vec()));
    eprintln!("then a line {edit:?}, a step of a drag {step:?}");
    assert!(edit.as_millis() < 100, "a line took {edit:?}");
    assert!(step.as_millis() < 50, "a step took {step:?}");
}

/// Two rods end to end, with an edge of the model projected beside them and
/// without: a drag that takes the elbow through its straight and folds it goes
/// the same way in both, step by step. The one holding the model's edge was
/// read as it was built at every step, so each began the drag again.
#[test]
fn a_sketch_holding_the_model_is_dragged_as_one_that_does_not() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Rods");
    boss(&mut e, doc, 100.0, 0.0, 30.0, 20.0, 6.0);
    let mut paths = vec![];
    for holds in [false, true] {
        let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
        apply(
            &mut e,
            doc,
            &sketch,
            "Rods",
            json!([
                {"op": "add_geometry",
                    "geometry": {"type": "line", "start": [0.0, 0.0], "end": [30.0, 10.0]}},
                {"op": "add_geometry",
                    "geometry": {"type": "line", "start": [30.0, 10.0], "end": [60.0, 0.0]}},
                {"op": "add_constraint", "kind": "coincident",
                    "first": {"geo": pending_geo(0), "pos": "start"}, "second": {"geo": -1, "pos": "start"}},
                {"op": "add_constraint", "kind": "coincident",
                    "first": {"geo": pending_geo(0), "pos": "end"}, "second": {"geo": pending_geo(1), "pos": "start"}},
                {"op": "add_constraint", "kind": "distance",
                    "first": {"geo": pending_geo(0), "pos": "none"}, "value": 32.0},
                {"op": "add_constraint", "kind": "distance",
                    "first": {"geo": pending_geo(1), "pos": "none"}, "value": 32.0},
            ]),
        );
        if holds {
            project(&mut e, doc, &sketch, "Part");
        }
        let mut path = vec![];
        for k in 0..=40 {
            let a = k as f64 / 40.0;
            // out past its reach, back, and round over the top
            let to = [60.0 + 20.0 * (a * 9.0).sin(), 50.0 * a];
            let phase = match k {
                0 => "begin",
                40 => "end",
                _ => "update",
            };
            let s = move_point(&mut e, doc, &sketch, 1, PointPos::End, to, phase);
            path.push((line_ends(&s, 0).1, line_ends(&s, 1).1));
        }
        let kept = get(&mut e, doc, &sketch);
        assert_eq!(line_ends(&kept, 1).1, path.last().unwrap().1);
        paths.push(path);
        close(&mut e, doc);
    }
    for (k, (a, b)) in paths[0].iter().zip(&paths[1]).enumerate() {
        let off =
            (a.0[0] - b.0[0]).hypot(a.0[1] - b.0[1]) + (a.1[0] - b.1[0]).hypot(a.1[1] - b.1[1]);
        assert!(
            off < 1e-6,
            "step {k}: {a:?} without the edge, {b:?} with it"
        );
    }
}
