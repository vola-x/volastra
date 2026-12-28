//! Sketch Fillet and Chamfer on a dimensioned shape: the
//! shape keeps its size, the corner a virtual sharp the
//! dimensions hold to. A line's length held on the shorter line once grew a rectangle by
//! its rounds.

mod common;

use cad_engine::Engine;
use common::sketching::*;
use common::*;
use serde_json::{Value, json};

const W: f64 = 100.0;
const H: f64 = 60.0;

/// A rectangle as the tool draws it, its two sides and its corner from the origin
/// dimensioned: fully defined, its low corner at (10, 20).
fn dimensioned(e: &mut Engine) -> (cad_core::ids::DocId, String) {
    let doc = part(e, "Fillets");
    let made = open_on_plane(e, doc, "XY");
    let sketch = name_of(&made);
    let r = level_rectangle(e, doc, &sketch, W, H);
    assert_eq!(r["state"]["solve"]["status"], "ok");
    let r = apply(
        e,
        doc,
        &sketch,
        "Dimensions",
        json!([
            {"op": "add_constraint", "kind": "distance", "first": {"geo": 0, "pos": "none"}, "value": W},
            {"op": "add_constraint", "kind": "distance", "first": {"geo": 1, "pos": "none"}, "value": H},
            {"op": "add_constraint", "kind": "distance_x", "first": {"geo": -1, "pos": "start"},
             "second": {"geo": 0, "pos": "start"}, "value": 10.0},
            {"op": "add_constraint", "kind": "distance_y", "first": {"geo": -1, "pos": "start"},
             "second": {"geo": 0, "pos": "start"}, "value": 20.0},
        ]),
    );
    assert_eq!(
        r["state"]["solve"]["status"], "ok",
        "{}",
        r["state"]["solve"]
    );
    assert_eq!(r["state"]["solve"]["dof"], 0);
    (doc, sketch)
}

/// The corner where line `i` ends and the next starts.
fn corner(i: i32, radius: f64, chamfer: bool) -> Value {
    json!({"op": "fillet", "first": {"geo": i, "pos": "end"},
           "second": {"geo": (i + 1) % 4, "pos": "start"}, "radius": radius, "chamfer": chamfer})
}

/// What is drawn, construction apart: its box.
fn drawn_box(state: &Value) -> [[f64; 2]; 2] {
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for g in state["geometry"].as_array().unwrap() {
        if g["construction"] == Value::Bool(true) {
            continue;
        }
        let geo = &g["geometry"];
        let mut points: Vec<[f64; 2]> = vec![];
        match geo["type"].as_str().unwrap() {
            "line" => {
                points.push(serde_json::from_value(geo["start"].clone()).unwrap());
                points.push(serde_json::from_value(geo["end"].clone()).unwrap());
            }
            "arc" => {
                let c: [f64; 2] = serde_json::from_value(geo["center"].clone()).unwrap();
                let r = geo["radius"].as_f64().unwrap();
                let (a0, a1) = (
                    geo["start_angle"].as_f64().unwrap(),
                    geo["end_angle"].as_f64().unwrap(),
                );
                let n = 64;
                for k in 0..=n {
                    let a = a0 + (a1 - a0) * k as f64 / n as f64;
                    points.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
                }
            }
            _ => {}
        }
        for p in points {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
    }
    [lo, hi]
}

fn sharps(state: &Value) -> Vec<[f64; 2]> {
    state["geometry"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["geometry"]["type"] == "point" && g["construction"] == Value::Bool(true))
        .map(|g| serde_json::from_value(g["geometry"]["at"].clone()).unwrap())
        .collect()
}

fn keeps_its_size(state: &Value, what: &str) {
    assert_eq!(state["solve"]["status"], "ok", "{what}: {}", state["solve"]);
    let [lo, hi] = drawn_box(state);
    for (got, want) in [
        (lo[0], 10.0),
        (lo[1], 20.0),
        (hi[0], 10.0 + W),
        (hi[1], 20.0 + H),
    ] {
        assert!(
            (got - want).abs() < 1e-6,
            "{what}: the box is {lo:?} to {hi:?}"
        );
    }
    assert!(
        residual(state) < 1e-9,
        "{what}: residual {}",
        residual(state)
    );
}

#[test]
fn a_dimensioned_rectangle_rounded_at_every_corner_keeps_its_size() {
    let mut e = Engine::new(0);
    let (doc, sketch) = dimensioned(&mut e);
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Sketch Fillet",
        json!([
            corner(0, 5.0, false),
            corner(1, 5.0, false),
            corner(2, 5.0, false),
            corner(3, 5.0, false)
        ]),
    );
    let state = &r["state"];
    keeps_its_size(state, "four rounds");
    // each round's radius dimensioned: still fully defined
    assert_eq!(state["solve"]["dof"], 0, "still fully defined");
    // a virtual sharp at each corner a dimension measures to: the origin's, and the ends
    // of the two sides dimensioned; the corner nothing measures to has none
    let mut at = sharps(state);
    at.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut want = vec![[10.0, 20.0], [110.0, 20.0], [110.0, 80.0]];
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(at.len(), 3, "{at:?}");
    for (p, q) in at.iter().zip(&want) {
        assert!(
            (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6,
            "{at:?}"
        );
    }
    // the dimensions read as they were
    let values: Vec<f64> = state["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["value"].as_f64())
        .collect();
    for v in [W, H, 10.0, 20.0] {
        assert!(values.contains(&v), "{v} in {values:?}");
    }
}

#[test]
fn rounding_one_corner_and_then_its_neighbour_keeps_the_size_each_time() {
    let mut e = Engine::new(0);
    let (doc, sketch) = dimensioned(&mut e);
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Sketch Fillet",
        json!([corner(0, 8.0, false)]),
    );
    keeps_its_size(&r["state"], "one round");
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Sketch Fillet",
        json!([corner(1, 3.0, false)]),
    );
    keeps_its_size(&r["state"], "two rounds of two sizes");
}

#[test]
fn a_chamfered_corner_keeps_the_size_too() {
    let mut e = Engine::new(0);
    let (doc, sketch) = dimensioned(&mut e);
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Sketch Chamfer",
        json!([corner(0, 6.0, true), corner(2, 4.0, true)]),
    );
    keeps_its_size(&r["state"], "two chamfers");
}

/// A dimension changed after the round still drives the shape: the sharp is the corner.
#[test]
fn a_dimension_changed_after_the_rounds_still_drives_the_shape() {
    let mut e = Engine::new(0);
    let (doc, sketch) = dimensioned(&mut e);
    apply(
        &mut e,
        doc,
        &sketch,
        "Sketch Fillet",
        json!([
            corner(0, 5.0, false),
            corner(1, 5.0, false),
            corner(2, 5.0, false),
            corner(3, 5.0, false)
        ]),
    );
    let state = get(&mut e, doc, &sketch);
    let width = state["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .position(|c| c["value"].as_f64() == Some(W))
        .expect("the width");
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Dimension",
        json!([{"op": "set_datum", "constraint": width, "value": 150.0}]),
    );
    let state = &r["state"];
    assert_eq!(state["solve"]["status"], "ok", "{}", state["solve"]);
    let [lo, hi] = drawn_box(state);
    assert!((hi[0] - lo[0] - 150.0).abs() < 1e-6, "{lo:?} to {hi:?}");
    assert!((hi[1] - lo[1] - H).abs() < 1e-6, "{lo:?} to {hi:?}");
}

/// A corner nothing holds gets no sharp.
#[test]
fn a_corner_nothing_holds_gets_no_sharp() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plain");
    let made = open_on_plane(&mut e, doc, "XY");
    let sketch = name_of(&made);
    level_rectangle(&mut e, doc, &sketch, W, H);
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Sketch Fillet",
        json!([corner(0, 5.0, false)]),
    );
    assert!(sharps(&r["state"]).is_empty());
}
