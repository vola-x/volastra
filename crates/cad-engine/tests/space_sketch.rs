//! 3D sketches on the app's engine, as the app drives them:
//! curves where they are, relations to the model read from the model, a
//! dimension on each plane to pin a point, the model moving under what holds to
//! it, what a surface tool takes of one. Generated parts only.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

fn space_sketch(e: &mut Engine, doc: DocId) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "space"}}),
    );
    assert!(made["state"]["space"].is_object(), "{made}");
    made["sketch"].as_str().unwrap().to_owned()
}

fn apply(e: &mut Engine, doc: DocId, sketch: &str, ops: Value) -> Value {
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": ops}),
    )
}

fn point(at: [f64; 3]) -> Value {
    json!({"op": "add_space", "shape": {"type": "point", "at": at}})
}

fn cubic(p: [[f64; 3]; 4]) -> Value {
    json!({"op": "add_space", "shape": {"type": "b_spline", "poles": p,
           "knots": [0.0, 1.0], "multiplicities": [4, 4], "degree": 3}})
}

fn plane(label: &str, x: [f64; 3], y: [f64; 3], n: [f64; 3]) -> Value {
    json!({"op": "on_plane", "plane": {"label": label,
           "frame": [[0.0, 0.0, 0.0], x, y, n]}})
}

fn top() -> Value {
    plane("Top Plane", [1., 0., 0.], [0., 1., 0.], [0., 0., 1.])
}

fn front() -> Value {
    plane("Front Plane", [1., 0., 0.], [0., 0., 1.], [0., -1., 0.])
}

fn at(state: &Value, g: usize, k: usize) -> [f64; 3] {
    let shape = &state["space"]["geometry"][g];
    let p = match shape["type"].as_str().unwrap() {
        "point" => &shape["at"],
        "b_spline" => &shape["poles"][k],
        "line" => {
            if k == 0 {
                &shape["start"]
            } else {
                &shape["end"]
            }
        }
        t => panic!("{t}"),
    };
    [
        p[0].as_f64().unwrap(),
        p[1].as_f64().unwrap(),
        p[2].as_f64().unwrap(),
    ]
}

fn rel(kind: &str, first: Value, second: Value) -> Value {
    json!({"op": "add_constraint", "kind": kind, "first": first, "second": second})
}

fn pos(geo: i32, pos: &str) -> Value {
    json!({"geo": geo, "pos": pos})
}

fn origin() -> Value {
    json!({"geo": -1, "pos": "start"})
}

fn cylinder(e: &mut Engine, doc: DocId, radius: f64, height: f64) -> (String, String) {
    let s = sketch_of(
        e,
        doc,
        "XY",
        vec![cad_protocol::sketch::Geometry::Circle {
            center: [0.0, 0.0],
            radius,
        }],
    );
    let f = create(
        e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": height}, "options": {"end": "blind", "operation": "add"}}),
    );
    (s, f)
}

#[test]
fn a_dimension_on_each_plane_pins_a_point_in_space() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Space");
    let s = space_sketch(&mut e, doc);
    let r = apply(&mut e, doc, &s, json!([point([1.0, 2.0, 3.0])]));
    assert_eq!(r["state"]["solve"]["dof"], 3, "{r}");
    // from above: x and y
    let r = apply(
        &mut e,
        doc,
        &s,
        json!([top(),
            {"op": "add_constraint", "kind": "distance_x", "first": origin(),
             "second": pos(0, "start"), "value": 10.0},
            {"op": "add_constraint", "kind": "distance_y", "first": origin(),
             "second": pos(0, "start"), "value": 20.0}]),
    );
    assert_eq!(r["state"]["solve"]["dof"], 1, "{r}");
    // from the front: how high
    let r = apply(
        &mut e,
        doc,
        &s,
        json!([front(),
            {"op": "add_constraint", "kind": "distance_y", "first": origin(),
             "second": pos(0, "start"), "value": 30.0}]),
    );
    assert_eq!(r["state"]["solve"]["dof"], 0, "{r}");
    assert_eq!(r["state"]["solve"]["status"], "ok", "{r}");
    let p = at(&r["state"], 0, 0);
    assert!(
        near(p[0], 10.0, 1e-6) && near(p[1], 20.0, 1e-6) && near(p[2], 30.0, 1e-6),
        "{p:?}"
    );
    // both planes are kept, each by what reads it
    assert_eq!(r["state"]["space"]["planes"].as_array().unwrap().len(), 2);
    // a horizontal distance in a 3D sketch is read on a plane
    let third = r["state"]["constraints"][0]["third"]["geo"]
        .as_i64()
        .unwrap();
    assert!(third <= -2_000_000, "{r}");
}

#[test]
fn a_curve_ends_on_a_curved_face_tangent_and_as_curved_and_follows_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Space");
    let (profile, boss) = cylinder(&mut e, doc, 20.0, 40.0);
    let face = face_at(&e, doc, [20.0, 0.0, 20.0]);
    let s = space_sketch(&mut e, doc);
    // from off the cylinder, away from it
    let r = apply(
        &mut e,
        doc,
        &s,
        json!([
            cubic([
                [25.0, 0.0, 20.0],
                [30.0, 5.0, 22.0],
                [40.0, 10.0, 25.0],
                [60.0, 20.0, 30.0]
            ]),
            {"op": "add_external", "object": "Part", "element": face},
            rel("point_on_curve", pos(0, "start"), json!({"geo": pending_external(0), "pos": "none"})),
            rel("curvature", pos(0, "start"), json!({"geo": pending_external(0), "pos": "none"})),
        ]),
    );
    assert_eq!(r["state"]["solve"]["status"], "ok", "{r}");
    let [x, y, z] = at(&r["state"], 0, 0);
    let radius = (x * x + y * y).sqrt();
    assert!(near(radius, 20.0, 1e-4), "on the face: {radius}");
    // the way it leaves lies in the face
    let q = at(&r["state"], 0, 1);
    let d = [q[0] - x, q[1] - y, q[2] - z];
    let along = (d[0] * x + d[1] * y) / radius;
    let long = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    assert!((along / long).abs() < 1e-4, "tangent: {along} of {long}");
    // the cylinder made wider: what holds to it goes with it
    resize_circle(&mut e, doc, &profile, 30.0);
    let _ = boss;
    let got = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": s}));
    let [x, y, _] = at(&got["state"], 0, 0);
    assert!(near((x * x + y * y).sqrt(), 30.0, 1e-3), "{x} {y}");
}

fn resize_circle(e: &mut Engine, doc: DocId, sketch: &str, radius: f64) {
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Resize", "ops": [
            {"op": "set_geometry", "geo": 0, "geometry":
                {"type": "circle", "center": [0.0, 0.0], "radius": radius}}]}),
    );
}

#[test]
fn a_curve_of_one_goes_in_a_surface_and_comes_back_from_a_save() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Space");
    let s = space_sketch(&mut e, doc);
    let r = apply(
        &mut e,
        doc,
        &s,
        json!([
            cubic([
                [0.0, 0.0, 0.0],
                [10.0, 5.0, 10.0],
                [20.0, -5.0, 20.0],
                [30.0, 0.0, 30.0]
            ]),
            cubic([
                [0.0, 40.0, 10.0],
                [10.0, 45.0, 20.0],
                [20.0, 35.0, 30.0],
                [30.0, 40.0, 40.0]
            ])
        ]),
    );
    assert_eq!(r["state"]["solve"]["dof"], 24, "{r}");
    // not flat: it has height
    let wires = shape(&mut e, doc, &s, "result");
    let b = bounds(&wires);
    assert!(b[1][2] > 35.0, "{b:?}");
    // a loft through its two curves, picked as a surface tool picks them
    let row = |g: u32| {
        json!({"from": "curve", "contact": "contact",
        "curve": {"object": s, "element": format!("Geo{g}")}})
    };
    let surface = create(
        &mut e,
        doc,
        json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!([row(0), row(1)]))}, "options": {"start_tension": "1", "end_tension": "1", "result": "surface"}}),
    );
    let got = shape(&mut e, doc, &surface, "result");
    assert!(faces(&got) >= 1, "{got}");
    let b = bounds(&got);
    assert!(b[1][2] > 35.0 && b[1][1] > 39.0, "{b:?}");

    // undo takes the curve's move back, redo brings it
    let before = at(
        &call(&mut e, "sketch.get", json!({"doc": doc, "sketch": s}))["state"],
        0,
        3,
    );
    call(
        &mut e,
        "sketch.move_point",
        json!({"doc": doc, "sketch": s, "geo": 0, "pos": "end", "to": [0.0, 0.0],
               "to3": [33.0, 3.0, 33.0], "phase": "end"}),
    );
    let moved = at(
        &call(&mut e, "sketch.get", json!({"doc": doc, "sketch": s}))["state"],
        0,
        3,
    );
    assert!(near(moved[2], 33.0, 1e-6), "{moved:?}");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let back = at(
        &call(&mut e, "sketch.get", json!({"doc": doc, "sketch": s}))["state"],
        0,
        3,
    );
    assert!(near(back[2], before[2], 1e-6), "{back:?}");
    call(&mut e, "doc.redo", json!({"doc": doc}));

    // saved and opened again it is where it was
    let (mut e, doc) = saved_and_opened(&mut e, doc, "space");
    let got = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": s}));
    let again = at(&got["state"], 0, 3);
    assert!(near(again[2], 33.0, 1e-6), "{got}");
}

#[test]
fn the_model_under_one_comes_where_it_is_and_it_can_be_held_to_an_edge() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Space");
    let (_, _) = cylinder(&mut e, doc, 20.0, 40.0);
    let s = space_sketch(&mut e, doc);
    let u = call(&mut e, "sketch.underlay", json!({"doc": doc, "sketch": s}));
    let items = u["items"].as_array().unwrap();
    // the rim above and the rim below, seen from above the same circle: two
    let rims = items
        .iter()
        .filter(|i| i["source"]["element"].as_str().unwrap().starts_with("Edge"))
        .filter(|i| i["space"]["type"] == "b_spline")
        .count();
    assert!(rims >= 2, "{u}");
    let upper = items
        .iter()
        .find(|i| {
            i["space"]["type"] == "b_spline"
                && i["space"]["poles"][0][2]
                    .as_f64()
                    .is_some_and(|z| near(z, 40.0, 1e-6))
        })
        .unwrap_or_else(|| panic!("{u}"));
    let element = upper["source"]["element"].as_str().unwrap();
    let r = apply(
        &mut e,
        doc,
        &s,
        json!([
            point([25.0, 0.0, 45.0]),
            {"op": "add_external", "object": upper["source"]["object"], "element": element},
            rel("point_on_curve", pos(0, "start"), json!({"geo": pending_external(0), "pos": "none"})),
        ]),
    );
    assert_eq!(r["state"]["solve"]["status"], "ok", "{r}");
    assert_eq!(r["state"]["solve"]["dof"], 1, "{r}");
    let [x, y, z] = at(&r["state"], 0, 0);
    assert!(
        near((x * x + y * y).sqrt(), 20.0, 1e-4) && near(z, 40.0, 1e-4),
        "{x} {y} {z}"
    );
}

fn arc(start: [f64; 3], center: [f64; 3], end: [f64; 3], normal: [f64; 3]) -> Value {
    json!({"op": "add_space", "shape": {"type": "arc", "start": start, "center": center,
           "end": end, "normal": normal}})
}

/// An arc in a 3D sketch: a true circle wherever it is, held to what it is held
/// to, the edge a surface tool takes, and as it was after a save.
#[test]
fn an_arc_in_space_is_a_true_circle_and_goes_in_a_surface() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Space");
    let s = space_sketch(&mut e, doc);
    let r = apply(
        &mut e,
        doc,
        &s,
        json!([
            // tilted: in the plane x = z
            arc(
                [20.0, 0.0, 20.0],
                [0.0, 0.0, 0.0],
                [0.0, 28.284271247, 0.0],
                [-std::f64::consts::FRAC_1_SQRT_2, 0.0, std::f64::consts::FRAC_1_SQRT_2]
            ),
            arc(
                [20.0, 0.0, 60.0],
                [0.0, 0.0, 40.0],
                [0.0, 28.284271247, 40.0],
                [-std::f64::consts::FRAC_1_SQRT_2, 0.0, std::f64::consts::FRAC_1_SQRT_2]
            ),
            {"op": "add_constraint", "kind": "radius",
             "first": {"geo": 0, "pos": "none"}, "value": 40.0},
        ]),
    );
    assert_eq!(r["state"]["solve"]["status"], "ok", "{r}");
    assert_eq!(r["state"]["solve"]["dof"], 8 + 7, "{r}");
    let radius = |state: &Value, g: usize| {
        let (a, c) = (at_arc(state, g, "start"), at_arc(state, g, "center"));
        let (b, d) = (at_arc(state, g, "end"), c);
        let len = |p: [f64; 3], q: [f64; 3]| {
            ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
        };
        (len(a, c), len(b, d))
    };
    let (a, b) = radius(&r["state"], 0);
    assert!(near(a, 40.0, 1e-5) && near(b, 40.0, 1e-5), "{a} {b}");

    // the sketch's edges are on the circle
    let wires = shape(&mut e, doc, &s, "result");
    let b = bounds(&wires);
    assert!(b[1][2] > 50.0, "{b:?}");
    // a loft through the two, picked as a surface tool picks them
    let row = |g: u32| {
        json!({"from": "curve", "contact": "contact",
               "curve": {"object": s, "element": format!("Geo{g}")}})
    };
    let surface = create(
        &mut e,
        doc,
        json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!([row(0), row(1)]))}, "options": {"start_tension": "1", "end_tension": "1", "result": "surface"}}),
    );
    let got = shape(&mut e, doc, &surface, "result");
    assert!(faces(&got) >= 1, "{got}");

    let (mut e, doc) = saved_and_opened(&mut e, doc, "space");
    let got = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": s}));
    assert_eq!(got["state"]["space"]["geometry"][0]["type"], "arc", "{got}");
    let (a, _) = radius(&got["state"], 0);
    assert!(near(a, 40.0, 1e-5), "{a}");
}

fn at_arc(state: &Value, g: usize, key: &str) -> [f64; 3] {
    let p = &state["space"]["geometry"][g][key];
    [
        p[0].as_f64().unwrap(),
        p[1].as_f64().unwrap(),
        p[2].as_f64().unwrap(),
    ]
}
