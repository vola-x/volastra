//! Free mode through the engine's requests as the
//! app sends them: the switch and its rule, every refusal with the document
//! unchanged, the Curves changed by one short transaction a gesture, saved,
//! opened and recovered, Collapse bringing the curves of what shows into them
//! where they were, the way back to Features mode, and what 300 splines cost.
//! Generated parts only.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_occt::geom::Curve;
use cad_protocol::sketch::{Geometry, SpaceShape};
use common::flows::*;
use common::*;
use serde_json::{Value, json};

fn set_mode(e: &mut Engine, doc: DocId, mode: &str) -> Value {
    call(e, "part.set_mode", json!({"doc": doc, "mode": mode}))
}

fn mode_of(t: &Value) -> &str {
    t["part"]["mode"].as_str().unwrap_or("features")
}

fn curves_of(t: &Value) -> String {
    t["part"]["free_curves"]
        .as_str()
        .expect("the Curves")
        .to_owned()
}

fn rows(t: &Value) -> Vec<String> {
    t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect()
}

fn undo_names(t: &Value) -> Vec<String> {
    serde_json::from_value(t["undo"].clone()).unwrap()
}

/// A sketch's curves where they are (a 3D sketch's `space`).
fn space(e: &mut Engine, doc: DocId, sketch: &str) -> Vec<SpaceShape> {
    let g = call(e, "sketch.get", json!({"doc": doc, "sketch": sketch}));
    serde_json::from_value(g["state"]["space"]["geometry"].clone()).unwrap()
}

fn cubic(p: [[f64; 3]; 4]) -> Value {
    json!({"type": "b_spline", "poles": p, "knots": [0.0, 1.0], "multiplicities": [4, 4], "degree": 3})
}

/// One curve added to the Curves as the app adds it: a transaction of its
/// own, the op, the commit.
fn add_curve(e: &mut Engine, doc: DocId, curves: &str, name: &str, shape: Value) {
    begin(e, doc, name);
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": curves, "name": name, "ops": [{"op": "add_space", "shape": shape}]}),
    );
    commit(e, doc);
}

/// The body's flat face at `at` facing `normal`.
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
        n += b.shape.topology.faces.len();
    }
    panic!("no face at {at:?}");
}

/// A curve of the Curves as OCCT's, with its range.
fn occt_of(shape: &SpaceShape) -> (cad_occt::geom::CurveHandle, f64, f64) {
    let curve = match shape {
        SpaceShape::Line { start, end } => Curve::segment(*start, *end).unwrap(),
        SpaceShape::Arc { .. } | SpaceShape::WholeCircle { .. } => {
            return occt_of(&shape.as_spline());
        }
        SpaceShape::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
        } => Curve::BSpline {
            degree: *degree,
            poles: poles.clone(),
            weights: weights.clone(),
            knots: knots.clone(),
            multiplicities: multiplicities.clone(),
            periodic: false,
        },
        other => panic!("not a curve: {other:?}"),
    };
    let h = curve.to_occt().unwrap();
    let (f, l, _, _) = h.range().unwrap();
    (h, f, l)
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

/// How far `p` is from the curve: the nearest of many samples, then closed
/// in on.
fn off_curve(shape: &SpaceShape, p: [f64; 3]) -> f64 {
    let (h, f, l) = occt_of(shape);
    let n = 400;
    let at = |t: f64| dist(h.value(t).unwrap(), p);
    let step = (l - f) / n as f64;
    let best = (0..=n)
        .map(|k| f + step * k as f64)
        .min_by(|a, b| at(*a).total_cmp(&at(*b)))
        .unwrap();
    let (mut lo, mut hi) = ((best - step).max(f), (best + step).min(l));
    for _ in 0..80 {
        let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if at(a) < at(b) {
            hi = b;
        } else {
            lo = a;
        }
    }
    at((lo + hi) / 2.0)
}

/// A sketch on a plane's point in space.
fn placed(placement: &Value, p: [f64; 2]) -> [f64; 3] {
    let v = |k: &str| -> [f64; 3] { serde_json::from_value(placement[k].clone()).unwrap() };
    let (o, x, y) = (v("origin"), v("x_axis"), v("y_axis"));
    [0, 1, 2].map(|k| o[k] + p[0] * x[k] + p[1] * y[k])
}

#[test]
fn a_blank_part_goes_to_free_mode_and_back() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Blank");
    assert_eq!(mode_of(&tree(&mut e, doc)), "features");
    let t = set_mode(&mut e, doc, "free");
    assert_eq!(mode_of(&t), "free");
    let c = curves_of(&t);
    // the Curves, the one row, an empty 3D sketch
    assert_eq!(rows(&t), std::slice::from_ref(&c));
    assert!(space(&mut e, doc, &c).is_empty());
    assert_eq!(undo_names(&t)[0], "Convert to Freeform");
    // asked again: nothing
    let again = set_mode(&mut e, doc, "free");
    assert_eq!(undo_names(&again), undo_names(&t));
    let back = set_mode(&mut e, doc, "features");
    assert_eq!(mode_of(&back), "features");
    assert_eq!(undo_names(&back)[0], "Convert to Features");
    // nothing converted: the Curves stay, an ordinary 3D sketch
    assert_eq!(curves_of(&back), c);
    let u = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(mode_of(&u), "free");
    let u = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(mode_of(&u), "features");
    assert!(u["part"]["free_curves"].is_null(), "{u}");
    assert!(rows(&u).is_empty());
    let r = call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(mode_of(&r), "free");
    assert_eq!(curves_of(&r), c);
    // and back to Free once the rule holds again
    set_mode(&mut e, doc, "features");
    assert_eq!(mode_of(&set_mode(&mut e, doc, "free")), "free");
}

#[test]
fn free_mode_waits_for_a_collapse_and_one_configuration() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Box");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let free = json!({"doc": doc, "mode": "free"});
    assert_eq!(
        refused(&mut e, "part.set_mode", free.clone()),
        "This part has features. Convert it to Freeform first."
    );
    call(&mut e, "part.collapse", json!({"doc": doc}));
    call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Other"}),
    );
    assert_eq!(
        refused(&mut e, "part.set_mode", free.clone()),
        "Delete the other configurations to use Freeform"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    // a plane stays with it, as reference geometry
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "XY_Plane", "element": ""}]}, "params": {"offset": 8.0}, "options": {"plane_method": "offset"}}}),
    );
    let t = set_mode(&mut e, doc, "free");
    assert_eq!(mode_of(&t), "free");
    // the Curves right after the Base, the plane after them
    let r = rows(&t);
    assert_eq!(r.len(), 3, "{r:?}");
    assert_eq!(r[0], "Base");
    assert_eq!(r[1], curves_of(&t));
    // nothing to collapse in Free mode: the Curves are never folded
    assert_eq!(
        refused(&mut e, "part.collapse", json!({"doc": doc})),
        "There is nothing to collapse. The part has no features."
    );
    // an assembly has no mode
    let a = call(&mut e, "doc.new", json!({"label": "Asm", "assembly": true}));
    let asm: DocId = serde_json::from_value(a["id"].clone()).unwrap();
    assert_eq!(
        refused(&mut e, "part.set_mode", json!({"doc": asm, "mode": "free"})),
        "Freeform only works on a part"
    );
}

/// Convert to Freeform…: `collapse` folds the features
/// in and switches in one undo step, refused as the dialog says (several
/// configurations, the rollback bar not at the end) with the part as it was;
/// one Undo brings every feature back in Features mode.
#[test]
fn convert_to_freeform_collapses_and_switches_in_one_step() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Box");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    boss(&mut e, doc, 30.0, 0.0, 10.0, 10.0, 5.0);
    let before = tree(&mut e, doc);
    let convert = json!({"doc": doc, "mode": "free", "collapse": true});
    call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Other"}),
    );
    assert_eq!(
        refused(&mut e, "part.set_mode", convert.clone()),
        "Delete the other configurations to use Freeform"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": "Extrude"}),
    );
    assert_eq!(
        refused(&mut e, "part.set_mode", convert.clone()),
        "Move the rollback bar to the end first"
    );
    let last = rows(&before).last().unwrap().clone();
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": last}),
    );
    let ready = tree(&mut e, doc);
    assert_eq!(rows(&ready), rows(&before));
    let t = call(&mut e, "part.set_mode", convert.clone());
    assert_eq!(mode_of(&t), "free");
    let r = rows(&t);
    assert_eq!(r, ["Base".to_owned(), curves_of(&t)], "{r:?}");
    assert_eq!(undo_names(&t)[0], "Convert to Freeform");
    // one step on top of what was there
    assert_eq!(undo_names(&t)[1..], undo_names(&ready)[..]);
    assert_eq!(t["part"]["bodies"].as_array().unwrap().len(), 2);
    let u = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(mode_of(&u), "features");
    assert_eq!(rows(&u), rows(&before));
    // a part with nothing to fold needs none: the flag changes nothing
    let blank = part(&mut e, "Blank");
    let t = call(
        &mut e,
        "part.set_mode",
        json!({"doc": blank, "mode": "free", "collapse": true}),
    );
    assert_eq!(mode_of(&t), "free");
    assert_eq!(undo_names(&t), ["Convert to Freeform"]);
}

/// In a part Hide and Show are the app's: with `shown`, a Convert keeps the
/// curves of the sketches named, one a feature took among them, and none of
/// one the engine shows that the app hid; without it, what the engine shows.
#[test]
fn convert_keeps_the_curves_of_what_the_app_shows() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Shown");
    let extrude = boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let loose = rectangle(&mut e, doc, 100.0, 100.0, 5.0, 5.0);
    let t = tree(&mut e, doc);
    let taken = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == extrude.as_str())
        .unwrap()["children"][0]
        .as_str()
        .unwrap()
        .to_owned();
    // the x of every end the Curves hold
    let xs = |e: &mut Engine, t: &Value| -> Vec<f64> {
        let mut xs: Vec<f64> = space(e, doc, &curves_of(t))
            .iter()
            .flat_map(|s| match s {
                SpaceShape::Line { start, end } => vec![start[0], end[0]],
                other => panic!("a rectangle's lines only: {other:?}"),
            })
            .collect();
        xs.sort_by(f64::total_cmp);
        xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        xs
    };
    let t = call(
        &mut e,
        "part.set_mode",
        json!({"doc": doc, "mode": "free", "collapse": true, "shown": [taken]}),
    );
    assert_eq!(
        xs(&mut e, &t),
        [0.0, 20.0],
        "the taken sketch's, not {loose}'s"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let t = call(
        &mut e,
        "part.set_mode",
        json!({"doc": doc, "mode": "free", "collapse": true}),
    );
    assert_eq!(
        xs(&mut e, &t),
        [100.0, 105.0],
        "the loose sketch's, as the engine shows"
    );
}

/// Each request Free mode has none of is refused by name, the document
/// as it was after each.
#[test]
fn free_mode_refuses_what_it_has_none_of_and_changes_nothing() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Free");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    call(&mut e, "part.collapse", json!({"doc": doc}));
    let t = set_mode(&mut e, doc, "free");
    let c = curves_of(&t);
    let top = face_at(&e, doc, [10.0, 5.0, 5.0], [0.0, 0.0, 1.0]);
    let flange = json!({"tool": "feature.base_flange", "version": 1, "inputs": {"profile": [{"object": "Part", "element": top}]}, "params": {"thickness": 1.0}});
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "sketch.create",
            json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
            "Freeform has no sketches. Draw curves directly in the model, on the plane you are looking at.",
        ),
        (
            "sketch.create",
            json!({"doc": doc, "support": {"on": "face", "object": "Part", "element": top}}),
            "Freeform has no sketches. Draw curves directly in the model, on the plane you are looking at.",
        ),
        (
            "sketch.create",
            json!({"doc": doc, "support": {"on": "space"}}),
            "Freeform has no sketches. Draw curves directly in the model, on the plane you are looking at.",
        ),
        (
            "feature.set_tip",
            json!({"doc": doc, "feature": null}),
            "Freeform does not have a rollback bar, because its bodies do not have a history",
        ),
        (
            "feature.move",
            json!({"doc": doc, "feature": c, "after": "Base"}),
            "Freeform has no timeline to reorder",
        ),
        (
            "feature.suppress",
            json!({"doc": doc, "features": [c], "suppressed": true}),
            "Freeform has no features to suppress",
        ),
        (
            "configuration.add",
            json!({"doc": doc, "name": "Other"}),
            "Freeform does not support configurations. Convert to Features to add one.",
        ),
        (
            "configuration.vary",
            json!({"doc": doc, "variable": "w"}),
            "Freeform does not support configurations. Convert to Features to add one.",
        ),
        (
            "configuration.set_property",
            json!({"doc": doc}),
            "Freeform does not support configurations. Convert to Features to add one.",
        ),
        (
            "feature.create",
            json!({"doc": doc, "call": flange}),
            "Sheet metal works in Features mode only",
        ),
        (
            "object.delete",
            json!({"doc": doc, "object": c}),
            "The Curves row cannot be deleted. Delete its curves instead.",
        ),
        (
            "part.delete_features",
            json!({"doc": doc, "objects": [c]}),
            "The Curves row cannot be deleted. Delete its curves instead.",
        ),
    ];
    for (method, params, why) in cases {
        let before = tree(&mut e, doc);
        assert_eq!(
            refused(&mut e, method, params.clone()),
            why,
            "{method} {params}"
        );
        assert_eq!(tree(&mut e, doc), before, "{method} changed the part");
    }
    // in Features mode each is taken again: a sketch on the top plane
    set_mode(&mut e, doc, "features");
    call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
}

/// The Curves are changed with no session: a click one short transaction, a
/// drag one too from press to release, an aborted drag nothing.
#[test]
fn the_curves_change_one_short_transaction_a_gesture() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Gestures");
    let c = curves_of(&set_mode(&mut e, doc, "free"));
    add_curve(
        &mut e,
        doc,
        &c,
        "Spline",
        cubic([
            [0.0; 3],
            [10.0, 5.0, 0.0],
            [20.0, -5.0, 3.0],
            [30.0, 0.0, 0.0],
        ]),
    );
    let t = tree(&mut e, doc);
    assert_eq!(undo_names(&t)[..2], ["Spline", "Convert to Freeform"]);
    assert_eq!(space(&mut e, doc, &c).len(), 1);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(space(&mut e, doc, &c).is_empty());
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(space(&mut e, doc, &c).len(), 1);
    // a drag: the press opens it, the steps move, the release commits it
    let steps = undo_names(&tree(&mut e, doc)).len();
    begin(&mut e, doc, "Drag");
    for (phase, to) in [
        ("begin", [1.0, 1.0, 0.0]),
        ("update", [2.0, 2.0, 1.0]),
        ("update", [3.0, 2.0, 2.0]),
        ("end", [4.0, 2.0, 2.0]),
    ] {
        call(
            &mut e,
            "sketch.move_point",
            json!({"doc": doc, "sketch": c, "geo": 0, "pos": "start", "to": [to[0], to[1]], "to3": to, "phase": phase}),
        );
    }
    commit(&mut e, doc);
    let t = tree(&mut e, doc);
    assert_eq!(undo_names(&t).len(), steps + 1);
    assert_eq!(undo_names(&t)[0], "Drag");
    let moved = space(&mut e, doc, &c);
    assert!(
        dist(moved[0].points()[0], [4.0, 2.0, 2.0]) < 1e-9,
        "{moved:?}"
    );
    // a drag aborted (Esc): the curve back, no step
    begin(&mut e, doc, "Drag");
    for (phase, to) in [("begin", [4.0, 2.0, 2.0]), ("update", [9.0, 9.0, 9.0])] {
        call(
            &mut e,
            "sketch.move_point",
            json!({"doc": doc, "sketch": c, "geo": 0, "pos": "start", "to": [to[0], to[1]], "to3": to, "phase": phase}),
        );
    }
    abort(&mut e, doc);
    assert_eq!(space(&mut e, doc, &c), moved);
    assert_eq!(undo_names(&tree(&mut e, doc)).len(), steps + 1);
}

#[test]
fn the_mode_and_the_curves_save_open_and_recover() {
    let dir = scratch("free-files");
    let build = |e: &mut Engine| -> (DocId, String) {
        let doc = part(e, "Saved");
        boss(e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
        call(e, "part.collapse", json!({"doc": doc}));
        let c = curves_of(&set_mode(e, doc, "free"));
        add_curve(
            e,
            doc,
            &c,
            "Spline",
            cubic([
                [0.0; 3],
                [10.0, 5.0, 8.0],
                [20.0, -5.0, 9.0],
                [30.0, 0.0, 6.0],
            ]),
        );
        add_curve(
            e,
            doc,
            &c,
            "Line",
            json!({"type": "line", "start": [0.0, 0.0, 6.0], "end": [0.0, 10.0, 6.0]}),
        );
        (doc, c)
    };
    let mut e = Engine::with_options(0, journaled(&dir));
    let (doc, c) = build(&mut e);
    let want = space(&mut e, doc, &c);
    assert_eq!(want.len(), 2);
    let path = dir.join("saved.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": path}));
    let mut again = Engine::new(0);
    let opened: DocId =
        serde_json::from_value(call(&mut again, "doc.open", json!({"path": path}))["id"].clone())
            .unwrap();
    let t = tree(&mut again, opened);
    assert_eq!(mode_of(&t), "free");
    assert_eq!(curves_of(&t), c);
    assert_eq!(space(&mut again, opened, &c), want);

    let mut e2 = Engine::with_options(0, journaled(&dir));
    let (doc2, c2) = build(&mut e2);
    let journal = journal_of(&e2, doc2, &dir);
    let want2 = space(&mut e2, doc2, &c2);
    drop(e2);
    let (mut back, id) = recovered(&journal, journaled(&dir)).expect("recovered");
    let t = tree(&mut back, id);
    assert_eq!(mode_of(&t), "free");
    assert_eq!(space(&mut back, id, &curves_of(&t)), want2);
}

/// Collapse brings the curves of what shows into the Curves, where they
/// are: a sketch on a plane at 30° (a line, an arc, a circle, an ellipse, a
/// spline and a construction line), a sketch hidden, a 3D sketch shown.
#[test]
fn a_collapse_brings_the_curves_that_show_where_they_are() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Curves");
    boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 12.0);
    let top = face_at(&e, doc, [15.0, 10.0, 12.0], [0.0, 0.0, 1.0]);
    let edge = {
        let bodies = e.docs[&doc].bodies_at_bar().unwrap();
        let t = &bodies.iter().next().unwrap().shape.topology;
        let i = t
            .edges
            .iter()
            .position(|x| {
                x.curve == 0
                    && x.start[1].abs() < 1e-9
                    && x.end[1].abs() < 1e-9
                    && (x.start[2] - 12.0).abs() < 1e-9
                    && (x.end[2] - 12.0).abs() < 1e-9
            })
            .unwrap();
        format!("Edge{}", i + 1)
    };
    let tilted = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "Part", "element": top}, {"object": "Part", "element": edge}]}, "params": {"angle": 30.0}, "options": {"plane_method": "angle"}}}),
    );
    let plane = tilted["feature"].as_str().unwrap().to_owned();
    let s = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": plane, "element": ""}}),
    );
    let flat = s["sketch"].as_str().unwrap().to_owned();
    let line = Geometry::Line {
        start: [2.0, 1.0],
        end: [14.0, 6.0],
    };
    let arc = Geometry::Arc {
        center: [5.0, 10.0],
        radius: 4.0,
        start_angle: 0.3,
        end_angle: 2.4,
    };
    let circle = Geometry::Circle {
        center: [20.0, 4.0],
        radius: 3.0,
    };
    let ellipse = Geometry::Ellipse {
        center: [20.0, 14.0],
        major_radius: 5.0,
        minor_radius: 2.0,
        angle: 0.4,
    };
    let spline = Geometry::BSpline {
        poles: vec![[0.0, 16.0], [4.0, 20.0], [8.0, 14.0], [12.0, 18.0]],
        weights: vec![],
        knots: vec![0.0, 1.0],
        multiplicities: vec![4, 4],
        degree: 3,
        periodic: false,
    };
    let helper = Geometry::Line {
        start: [0.0, 0.0],
        end: [0.0, 20.0],
    };
    let mut ops: Vec<Value> = [&line, &arc, &circle, &ellipse, &spline]
        .iter()
        .map(|g| json!({"op": "add_geometry", "geometry": g}))
        .collect();
    ops.push(json!({"op": "add_geometry", "geometry": helper, "construction": true}));
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": flat, "name": "Draw", "ops": ops}),
    );
    let placement =
        call(&mut e, "sketch.get", json!({"doc": doc, "sketch": flat}))["placement"].clone();
    // a sketch hidden: nothing of it comes
    let hidden = rectangle(&mut e, doc, 100.0, 100.0, 5.0, 5.0);
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": hidden, "visible": false}),
    );
    // a 3D sketch shown: its curves as they are
    let s3 = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "space"}}),
    )["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let in_space = [
        cubic([
            [0.0, 0.0, 30.0],
            [5.0, 8.0, 34.0],
            [10.0, -4.0, 38.0],
            [15.0, 0.0, 30.0],
        ]),
        json!({"type": "line", "start": [0.0, 0.0, 40.0], "end": [10.0, 10.0, 45.0]}),
    ];
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": s3, "name": "Draw", "ops": in_space.iter().map(|s| json!({"op": "add_space", "shape": s})).collect::<Vec<_>>()}),
    );
    let s3_shapes = space(&mut e, doc, &s3);

    let t = call(&mut e, "part.collapse", json!({"doc": doc}));
    let c = curves_of(&t);
    let got = space(&mut e, doc, &c);
    // five of the flat sketch's, none of the hidden one's, two in space
    assert_eq!(got.len(), 7, "{got:#?}");
    // where each was, point by point along it
    let on = |p: [f64; 2]| placed(&placement, p);
    let along = |n: usize, f: &dyn Fn(f64) -> [f64; 2]| -> Vec<[f64; 3]> {
        (0..=n).map(|k| on(f(k as f64 / n as f64))).collect()
    };
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let expected: Vec<Vec<[f64; 3]>> = vec![
        along(24, &|t| [lerp(2.0, 14.0, t), lerp(1.0, 6.0, t)]),
        along(24, &|t| {
            let a = lerp(0.3, 2.4, t);
            [5.0 + 4.0 * a.cos(), 10.0 + 4.0 * a.sin()]
        }),
        along(48, &|t| {
            let a = std::f64::consts::TAU * t;
            [20.0 + 3.0 * a.cos(), 4.0 + 3.0 * a.sin()]
        }),
        along(48, &|t| {
            let a = std::f64::consts::TAU * t;
            let (u, v) = ((0.4f64).cos(), (0.4f64).sin());
            let (x, y) = (5.0 * a.cos(), 2.0 * a.sin());
            [20.0 + x * u - y * v, 14.0 + x * v + y * u]
        }),
    ];
    for (k, points) in expected.iter().enumerate() {
        for p in points {
            let off = off_curve(&got[k], *p);
            assert!(off < 1e-6, "curve {k} is {off} off at {p:?}: {:?}", got[k]);
        }
    }
    // a line as a line, an arc as an arc, its ends where they were
    let SpaceShape::Line { start, end } = &got[0] else {
        panic!("{:?}", got[0]);
    };
    assert!(dist(*start, on([2.0, 1.0])) < 1e-9 && dist(*end, on([14.0, 6.0])) < 1e-9);
    let SpaceShape::Arc { start, end, .. } = &got[1] else {
        panic!("{:?}", got[1]);
    };
    assert!(
        dist(
            *start,
            on([5.0 + 4.0 * 0.3f64.cos(), 10.0 + 4.0 * 0.3f64.sin()])
        ) < 1e-9
    );
    assert!(
        dist(
            *end,
            on([5.0 + 4.0 * 2.4f64.cos(), 10.0 + 4.0 * 2.4f64.sin()])
        ) < 1e-9
    );
    // a circle a whole circle, an ellipse a closed rational
    // spline, clamped
    assert!(
        matches!(got[2], SpaceShape::WholeCircle { .. }),
        "{:?}",
        got[2]
    );
    {
        let k = 3;
        let SpaceShape::BSpline { poles, weights, .. } = &got[k] else {
            panic!("{:?}", got[k]);
        };
        assert!(
            dist(poles[0], *poles.last().unwrap()) < 1e-9,
            "curve {k} closes"
        );
        assert!(
            weights.iter().any(|w| (w - 1.0).abs() > 1e-6),
            "curve {k} rational"
        );
    }
    // the spline as itself
    let SpaceShape::BSpline { poles, .. } = &got[4] else {
        panic!("{:?}", got[4]);
    };
    let want: Vec<[f64; 3]> = [[0.0, 16.0], [4.0, 20.0], [8.0, 14.0], [12.0, 18.0]]
        .map(on)
        .to_vec();
    assert!(
        poles.iter().zip(&want).all(|(a, b)| dist(*a, *b) < 1e-9),
        "{poles:?}"
    );
    // the 3D sketch's as they were
    assert_eq!(got[5..], s3_shapes[..]);
    // the sketches gone, the Curves right after the Base
    let r = rows(&t);
    assert_eq!(r[0], "Base");
    assert_eq!(r[1], c);
    assert!(
        !r.contains(&flat) && !r.contains(&hidden) && !r.contains(&s3),
        "{r:?}"
    );
    // and a collapse in Features mode of a part with the Curves adds to them
    let more = rectangle(&mut e, doc, 0.0, 0.0, 4.0, 4.0);
    let t = call(&mut e, "part.collapse", json!({"doc": doc}));
    assert_eq!(curves_of(&t), c);
    assert_eq!(space(&mut e, doc, &c).len(), 11);
    assert!(!rows(&t).contains(&more));
    // undone: the sketches as they were
    let u = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(rows(&u).contains(&more));
    assert_eq!(space(&mut e, doc, &c).len(), 7);
}

/// Back in Features mode the Curves edit as any 3D sketch does, and a
/// feature on a face of a body the Base keeps builds.
#[test]
fn in_features_mode_the_curves_are_a_3d_sketch_and_the_base_takes_features() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Back");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    call(&mut e, "part.collapse", json!({"doc": doc}));
    let c = curves_of(&set_mode(&mut e, doc, "free"));
    set_mode(&mut e, doc, "features");
    // an edit of its own, outside any transaction: one step as named
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": c, "name": "Line", "ops": [{"op": "add_space", "shape": {"type": "line", "start": [0.0, 0.0, 9.0], "end": [5.0, 5.0, 9.0]}}]}),
    );
    let t = tree(&mut e, doc);
    assert_eq!(undo_names(&t)[0], "Line");
    assert_eq!(space(&mut e, doc, &c).len(), 1);
    // an extrude of the top of the body the Base keeps
    let top = face_at(&e, doc, [10.0, 5.0, 5.0], [0.0, 0.0, 1.0]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": "Part", "element": top}]}, "params": {"distance": 4.0}, "options": {"end": "blind"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let bodies = e.docs[&doc].bodies_at_bar().unwrap();
    let volume: f64 = bodies.iter().map(|b| b.shape.shape.volume().unwrap()).sum();
    assert!((volume - 20.0 * 10.0 * 9.0).abs() < 1e-6, "{volume}");
    // and Free mode waits for a collapse again
    assert_eq!(
        refused(&mut e, "part.set_mode", json!({"doc": doc, "mode": "free"})),
        "This part has features. Convert it to Freeform first."
    );
}

/// 300 splines in the Curves, chains of three tangent where they meet: an
/// added curve and a drag step, each as the app sends it, within the app's
/// tenth of a second.
#[test]
fn three_hundred_curves_stay_inside_the_budget() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Many");
    let c = curves_of(&set_mode(&mut e, doc, "free"));
    let mut ops = vec![];
    for chain in 0..100 {
        let y = chain as f64 * 7.0;
        for k in 0..3 {
            let x = k as f64 * 30.0;
            ops.push(json!({"op": "add_space", "shape": cubic([[x, y, 0.0], [x + 10.0, y + 3.0, 2.0], [x + 20.0, y - 3.0, 4.0], [x + 30.0, y, 0.0]])}));
        }
    }
    for chain in 0..100 {
        let first = chain * 3;
        for k in 0..2 {
            ops.push(json!({"op": "add_constraint", "kind": "tangent", "first": {"geo": first + k, "pos": "end"}, "second": {"geo": first + k + 1, "pos": "start"}}));
        }
    }
    begin(&mut e, doc, "Draw");
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": c, "name": "Draw", "ops": ops}),
    );
    commit(&mut e, doc);
    assert_eq!(space(&mut e, doc, &c).len(), 300);
    // one more curve, a click's transaction
    let t = std::time::Instant::now();
    add_curve(
        &mut e,
        doc,
        &c,
        "Spline",
        cubic([
            [0.0, -20.0, 0.0],
            [10.0, -17.0, 2.0],
            [20.0, -23.0, 4.0],
            [30.0, -20.0, 0.0],
        ]),
    );
    let added = t.elapsed();
    // a drag's step
    begin(&mut e, doc, "Drag");
    call(
        &mut e,
        "sketch.move_point",
        json!({"doc": doc, "sketch": c, "geo": 1, "pos": "start", "to": [30.0, 0.0], "to3": [30.0, 0.0, 0.0], "phase": "begin"}),
    );
    let t = std::time::Instant::now();
    call(
        &mut e,
        "sketch.move_point",
        json!({"doc": doc, "sketch": c, "geo": 1, "pos": "start", "to": [32.0, 4.0], "to3": [32.0, 4.0, 3.0], "phase": "update"}),
    );
    let step = t.elapsed();
    call(
        &mut e,
        "sketch.move_point",
        json!({"doc": doc, "sketch": c, "geo": 1, "pos": "start", "to": [32.0, 4.0], "to3": [32.0, 4.0, 3.0], "phase": "end"}),
    );
    commit(&mut e, doc);
    eprintln!("300 curves in the Curves: a curve added {added:?}, a drag step {step:?}");
    let budget = std::time::Duration::from_millis(100);
    assert!(added < budget, "a curve added took {added:?}");
    assert!(step < budget, "a drag step took {step:?}");
}
