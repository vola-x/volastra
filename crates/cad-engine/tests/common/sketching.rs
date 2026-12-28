//! What the sketch-support tests of the engine share: a sketch opened on a
//! face in its transaction as the app opens one, relations added in one
//! batch, a drag as a hand makes it, the part's faces by geometry.

#![allow(dead_code)]

use super::*;
use cad_protocol::sketch::{ConstraintKind, GeoRef, PointPos};

pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

pub fn v3(v: &Value) -> [f64; 3] {
    serde_json::from_value(v.clone()).unwrap()
}

/// The face of the part at the bar whose plane holds `at` with normal
/// `normal`, by its number on the part.
pub fn face_at(e: &Engine, doc: DocId, at: [f64; 3], normal: [f64; 3]) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut n = 0;
    for b in bodies.iter() {
        for (k, f) in b.shape.topology.faces.iter().enumerate() {
            let on = (0..3)
                .map(|i| (at[i] - f.location[i]) * f.direction[i])
                .sum::<f64>()
                .abs()
                < 1e-6;
            let facing = (0..3).all(|i| (f.direction[i] - normal[i]).abs() < 1e-6);
            let inside = (0..3).all(|i| at[i] >= f.low[i] - 1e-6 && at[i] <= f.high[i] + 1e-6);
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
pub fn open_on(e: &mut Engine, doc: DocId, support: Value) -> Value {
    call(
        e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "New Sketch"}),
    );
    call(e, "sketch.create", json!({"doc": doc, "support": support}))
}

pub fn open_on_face(e: &mut Engine, doc: DocId, face: &str) -> Value {
    open_on(
        e,
        doc,
        json!({"on": "face", "object": "Part", "element": face}),
    )
}

pub fn open_on_plane(e: &mut Engine, doc: DocId, plane: &str) -> Value {
    open_on(e, doc, json!({"on": "base_plane", "plane": plane}))
}

pub fn close(e: &mut Engine, doc: DocId) {
    call(e, "doc.transaction_commit", json!({"doc": doc}));
}

pub fn abort(e: &mut Engine, doc: DocId) {
    call(e, "doc.transaction_abort", json!({"doc": doc}));
}

pub fn name_of(made: &Value) -> String {
    made["sketch"].as_str().unwrap().to_owned()
}

pub fn apply(e: &mut Engine, doc: DocId, sketch: &str, name: &str, ops: Value) -> Value {
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": name, "ops": ops}),
    )
}

pub fn get(e: &mut Engine, doc: DocId, sketch: &str) -> Value {
    call(e, "sketch.get", json!({"doc": doc, "sketch": sketch}))["state"].clone()
}

pub fn placement(e: &mut Engine, doc: DocId, sketch: &str) -> Value {
    call(e, "sketch.get", json!({"doc": doc, "sketch": sketch}))["placement"].clone()
}

pub fn status(e: &mut Engine, doc: DocId, name: &str) -> Value {
    tree(e, doc)["objects"][name]["status"].clone()
}

/// The ops that draw a closed outline of lines, joined end to end.
pub fn outline(points: &[[f64; 2]]) -> Vec<Value> {
    (0..points.len())
        .map(|i| {
            json!({"op": "add_geometry", "geometry": Geometry::Line {
                start: points[i], end: points[(i + 1) % points.len()]}})
        })
        .collect()
}

/// A rectangle of lines whose corners are joined and sides level, as the
/// Corner Rectangle tool draws one, in one batch (the first line's
/// geometry id is 0).
pub fn level_rectangle(e: &mut Engine, doc: DocId, sketch: &str, w: f64, h: f64) -> Value {
    let mut ops = outline(&[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]);
    for i in 0..4i32 {
        ops.push(json!({"op": "add_constraint", "kind": "coincident",
            "first": {"geo": pending_geo(i as usize), "pos": "end"},
            "second": {"geo": pending_geo((i as usize + 1) % 4), "pos": "start"}}));
    }
    for (i, kind) in ["horizontal", "vertical", "horizontal", "vertical"]
        .into_iter()
        .enumerate()
    {
        ops.push(json!({"op": "add_constraint", "kind": kind,
            "first": {"geo": pending_geo(i), "pos": "none"}}));
    }
    apply(e, doc, sketch, "Rectangle", json!(ops))
}

pub fn extrude(e: &mut Engine, doc: DocId, sketch: &str, length: f64) -> String {
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    r["feature"].as_str().unwrap().to_owned()
}

pub fn set_length(e: &mut Engine, doc: DocId, feature: &str, sketch: &str, length: f64) {
    let r = call(
        e,
        "feature.update",
        json!({"doc": doc, "feature": feature, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
}

/// A drag step as the app sends it.
pub fn move_point(
    e: &mut Engine,
    doc: DocId,
    sketch: &str,
    geo: i32,
    pos: PointPos,
    to: [f64; 2],
    phase: &str,
) -> Value {
    call(
        e,
        "sketch.move_point",
        json!({"doc": doc, "sketch": sketch, "geo": geo, "pos": pos, "to": to, "phase": phase}),
    )
}

pub fn line_ends(state: &Value, i: usize) -> ([f64; 2], [f64; 2]) {
    let g = &state["geometry"][i]["geometry"];
    (
        serde_json::from_value(g["start"].clone()).unwrap(),
        serde_json::from_value(g["end"].clone()).unwrap(),
    )
}

/// The bounds `[min, max]` of the mesh of `object`'s `part`.
pub fn bounds(e: &mut Engine, doc: DocId, object: &str, part: &str) -> [[f64; 3]; 2] {
    let r = call(
        e,
        "shape.tessellate",
        json!({"doc": doc, "object": object, "part": part,
               "linear_deflection": 0.1, "angular_deflection": 15.0}),
    );
    serde_json::from_value(r["bbox"].clone()).unwrap()
}

/// The residual of every relation of `state` as the engine's solver
/// reads it: the sketch is solved as sent and nothing may be left unmet.
pub fn residual(state: &Value) -> f64 {
    let s: cad_protocol::sketch::SketchState =
        serde_json::from_value(state.clone()).expect("a sketch state");
    cad_gcs::corpus::worst_residual(&s)
}

pub fn kind(k: ConstraintKind) -> Value {
    serde_json::to_value(k).unwrap()
}

pub fn at(geo: i32, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: cad_protocol::sketch::GeoId(geo),
        pos,
    }
}
