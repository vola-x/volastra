//! Extrude, Revolve and Sweep take curves picked as their profile, through the engine's requests as the app sends them:
//! a 3D sketch's curves (Free mode's Curves are one) read as chains as a
//! loft's sections are; open ones, or ones in no plane, swept as a surface;
//! closed ones in one plane as a solid, one inside another a hole; an
//! extrude of curves in no plane asks for a direction. Each held to the same
//! shape built from a 2D sketch where there is one. Generated curves only.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

fn line(a: [f64; 3], b: [f64; 3]) -> Value {
    json!({"type": "line", "start": a, "end": b})
}

fn cubic(p: [[f64; 3]; 4]) -> Value {
    json!({"type": "b_spline", "poles": p, "knots": [0.0, 1.0], "multiplicities": [4, 4], "degree": 3})
}

/// A 3D sketch with `shapes`, one undo step: its name.
fn space_sketch(e: &mut Engine, doc: DocId, shapes: &[Value]) -> String {
    let s = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "space"}}),
    )["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let ops: Vec<Value> = shapes
        .iter()
        .map(|s| json!({"op": "add_space", "shape": s}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": s, "name": "Curves", "ops": ops}),
    );
    s
}

/// A sketch on the top plane with `geometry`: its name.
fn flat_sketch(e: &mut Engine, doc: DocId, geometry: &[Geometry]) -> String {
    let s = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    )["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    let ops: Vec<Value> = geometry
        .iter()
        .map(|g| json!({"op": "add_geometry", "geometry": g}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": s, "name": "Lines", "ops": ops}),
    );
    s
}

/// The curves `geos` of sketch `s` as a profile's picks.
fn curves(s: &str, geos: &[u32]) -> Value {
    Value::Array(
        geos.iter()
            .map(|g| json!({"object": s, "element": format!("Geo{g}")}))
            .collect(),
    )
}

fn extrude(profile: Value, distance: f64, result: &str, direction: Option<Value>) -> Value {
    let mut inputs = json!({ "profile": profile });
    if let Some(d) = direction {
        inputs["direction"] = d;
    }
    tool_call(
        "feature.extrude",
        inputs,
        json!({ "distance": distance }),
        json!({"end": "blind", "operation": "add", "merge": false, "result": result}),
    )
}

/// The part's bodies as `part.geometry` measures them, their names aside.
fn bodies(e: &mut Engine, doc: DocId) -> Vec<Value> {
    let g = call(e, "part.geometry", json!({"doc": doc}));
    g["bodies"].as_array().unwrap().clone()
}

fn num(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or_else(|| panic!("{key} in {v}"))
}

/// Two bodies alike: volume, area and box to a millionth.
fn alike(a: &Value, b: &Value) {
    for key in ["volume", "area"] {
        let (x, y) = (num(a, key), num(b, key));
        assert!(
            (x - y).abs() <= 1e-6 * x.abs().max(1.0),
            "{key}: {x} and {y}"
        );
    }
    let boxes = |v: &Value| -> Vec<f64> {
        v["box"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()))
            .collect()
    };
    for (x, y) in boxes(a).iter().zip(boxes(b)) {
        assert!((x - y).abs() < 1e-6, "box {} and {}", a["box"], b["box"]);
    }
}

fn kind(v: &Value) -> &str {
    if v["solid"] == true {
        "solid"
    } else {
        "surface"
    }
}

/// A spline in the top plane, extruded with Solid chosen: open, it is swept
/// as a surface, the one a surface extrude of a 2D sketch's spline makes.
#[test]
fn an_open_curve_extrudes_as_a_surface() {
    let mut e = Engine::new(0);
    let poles = [[0.0, 0.0], [10.0, 6.0], [20.0, -6.0], [30.0, 0.0]];
    let doc = part(&mut e, "Curves");
    let s = space_sketch(&mut e, doc, &[cubic(poles.map(|p| [p[0], p[1], 0.0]))]);
    create(&mut e, doc, extrude(curves(&s, &[0]), 10.0, "solid", None));
    let made = bodies(&mut e, doc);
    assert_eq!(made.len(), 1);
    assert_eq!(kind(&made[0]), "surface", "{}", made[0]);
    let flat = part(&mut e, "Sketch");
    let k = flat_sketch(
        &mut e,
        flat,
        &[Geometry::BSpline {
            poles: poles.to_vec(),
            weights: vec![],
            knots: vec![0.0, 1.0],
            multiplicities: vec![4, 4],
            degree: 3,
            periodic: false,
        }],
    );
    create(
        &mut e,
        flat,
        extrude(json!([{ "object": k }]), 10.0, "surface", None),
    );
    let from_sketch = bodies(&mut e, flat);
    alike(&made[0], &from_sketch[0]);
}

/// Four lines closed in the top plane, a smaller four inside them: a solid
/// with a hole, as the 2D sketch of the same eight lines makes.
#[test]
fn closed_flat_chains_extrude_as_a_solid_with_its_hole() {
    let mut e = Engine::new(0);
    let square = |lo: f64, hi: f64| {
        let c = [[lo, lo], [hi, lo], [hi, hi], [lo, hi]];
        (0..4)
            .map(move |i| (c[i], c[(i + 1) % 4]))
            .collect::<Vec<_>>()
    };
    let edges: Vec<([f64; 2], [f64; 2])> = square(0.0, 40.0)
        .into_iter()
        .chain(square(10.0, 30.0))
        .collect();
    let doc = part(&mut e, "Curves");
    let s = space_sketch(
        &mut e,
        doc,
        &edges
            .iter()
            .map(|(a, b)| line([a[0], a[1], 0.0], [b[0], b[1], 0.0]))
            .collect::<Vec<_>>(),
    );
    create(
        &mut e,
        doc,
        extrude(curves(&s, &[0, 1, 2, 3, 4, 5, 6, 7]), 10.0, "solid", None),
    );
    let made = bodies(&mut e, doc);
    assert_eq!(made.len(), 1);
    assert_eq!(kind(&made[0]), "solid");
    assert!(
        (num(&made[0], "volume") - (1600.0 - 400.0) * 10.0).abs() < 1e-6,
        "{}",
        made[0]
    );
    let flat = part(&mut e, "Sketch");
    let k = flat_sketch(
        &mut e,
        flat,
        &edges
            .iter()
            .map(|(a, b)| Geometry::Line { start: *a, end: *b })
            .collect::<Vec<_>>(),
    );
    create(
        &mut e,
        flat,
        extrude(json!([{ "object": k }]), 10.0, "solid", None),
    );
    alike(&made[0], &bodies(&mut e, flat)[0]);
}

/// A closed chain that does not lie in a plane is swept as a surface with Solid
/// chosen; extruded without a direction it goes the way the curves lie (refused,
/// it often could not build), and a direction picked turns it.
#[test]
fn a_closed_chain_in_no_plane_is_a_surface_and_asks_for_a_direction() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Curves");
    let c = [
        [0.0, 0.0, 0.0],
        [20.0, 0.0, 5.0],
        [20.0, 20.0, 0.0],
        [0.0, 20.0, 5.0],
    ];
    let s = space_sketch(
        &mut e,
        doc,
        &(0..4)
            .map(|i| line(c[i], c[(i + 1) % 4]))
            .collect::<Vec<_>>(),
    );
    let none = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": extrude(curves(&s, &[0, 1, 2, 3]), 10.0, "solid", None)}),
    );
    assert_eq!(none["recompute"]["ok"], true, "{}", none["recompute"]);
    let made = bodies(&mut e, doc);
    assert_eq!(made.len(), 1);
    assert_eq!(kind(&made[0]), "surface");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    // along the top plane's normal: a surface 10 up
    create(
        &mut e,
        doc,
        extrude(
            curves(&s, &[0, 1, 2, 3]),
            10.0,
            "solid",
            Some(json!([{ "object": "XY_Plane" }])),
        ),
    );
    let made = bodies(&mut e, doc);
    assert_eq!(made.len(), 1);
    assert_eq!(kind(&made[0]), "surface");
    let top = made[0]["box"][1][2].as_f64().unwrap();
    assert!((top - 15.0).abs() < 1e-6, "{}", made[0]["box"]);
    // read back as it was picked: its four curves and its direction
    let t = tree(&mut e, doc);
    let x = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| {
            f["kind"]["kind"] == "extrude"
                || f["label"].as_str().is_some_and(|l| l.contains("Extrude"))
        })
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .expect("the extrude");
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": x}));
    let picked: Vec<&str> = got["call"]["inputs"]["profile"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["element"].as_str().unwrap())
        .collect();
    assert_eq!(picked, ["Geo0", "Geo1", "Geo2", "Geo3"]);
    assert_eq!(got["call"]["inputs"]["direction"][0]["object"], "XY_Plane");
}

/// Half a ring's profile, closed, beside a straight curve of the same 3D
/// sketch, revolved about it: the ring a 2D sketch's revolve makes.
#[test]
fn a_closed_profile_revolves_about_a_straight_curve() {
    let mut e = Engine::new(0);
    let r = [[10.0, 0.0], [20.0, 0.0], [20.0, 5.0], [10.0, 5.0]];
    let doc = part(&mut e, "Curves");
    let mut shapes: Vec<Value> = (0..4)
        .map(|i| {
            let (a, b) = (r[i], r[(i + 1) % 4]);
            line([a[0], a[1], 0.0], [b[0], b[1], 0.0])
        })
        .collect();
    shapes.push(line([0.0, -5.0, 0.0], [0.0, 10.0, 0.0]));
    let s = space_sketch(&mut e, doc, &shapes);
    let revolve = |profile: Value, axis: Value| {
        tool_call(
            "feature.revolve",
            json!({"profile": profile, "axis": axis}),
            json!({"angle": 360.0}),
            json!({"end": "one_way", "operation": "add", "merge": false, "result": "solid"}),
        )
    };
    create(
        &mut e,
        doc,
        revolve(
            curves(&s, &[0, 1, 2, 3]),
            json!([{"object": s, "element": "Geo4"}]),
        ),
    );
    let made = bodies(&mut e, doc);
    assert_eq!(made.len(), 1);
    assert_eq!(kind(&made[0]), "solid");
    let ring = std::f64::consts::PI * (400.0 - 100.0) * 5.0;
    assert!((num(&made[0], "volume") - ring).abs() < 1e-6 * ring);
    let flat = part(&mut e, "Sketch");
    let mut lines: Vec<Geometry> = (0..4)
        .map(|i| Geometry::Line {
            start: r[i],
            end: r[(i + 1) % 4],
        })
        .collect();
    lines.push(Geometry::Line {
        start: [0.0, -5.0],
        end: [0.0, 10.0],
    });
    let k = flat_sketch(&mut e, flat, &lines);
    create(
        &mut e,
        flat,
        revolve(
            json!([{"object": k, "inside": [15.0, 2.5], "element": "Region1"}]),
            json!([{"object": k, "element": "Geo4"}]),
        ),
    );
    alike(&made[0], &bodies(&mut e, flat)[0]);
}

/// A closed square of four curves swept along a spline of the same 3D
/// sketch: a solid, as a 2D sketch's square swept along the same spline.
#[test]
fn a_closed_chain_sweeps_along_a_spline() {
    let mut e = Engine::new(0);
    let sq = [[-2.0, -2.0], [2.0, -2.0], [2.0, 2.0], [-2.0, 2.0]];
    let path = cubic([
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 10.0],
        [5.0, 0.0, 20.0],
        [10.0, 0.0, 30.0],
    ]);
    let doc = part(&mut e, "Curves");
    let mut shapes: Vec<Value> = (0..4)
        .map(|i| {
            let (a, b) = (sq[i], sq[(i + 1) % 4]);
            line([a[0], a[1], 0.0], [b[0], b[1], 0.0])
        })
        .collect();
    shapes.push(path.clone());
    let s = space_sketch(&mut e, doc, &shapes);
    let sweep = |profile: Value, path: Value| {
        tool_call(
            "feature.sweep",
            json!({"profile": profile, "path": path}),
            json!({}),
            json!({"operation": "add", "merge": false, "result": "solid", "twist": "none"}),
        )
    };
    create(
        &mut e,
        doc,
        sweep(
            curves(&s, &[0, 1, 2, 3]),
            json!([{"object": s, "element": "Geo4"}]),
        ),
    );
    let made = bodies(&mut e, doc);
    assert_eq!(made.len(), 1);
    assert_eq!(kind(&made[0]), "solid");
    let flat = part(&mut e, "Sketch");
    let k = flat_sketch(
        &mut e,
        flat,
        &(0..4)
            .map(|i| Geometry::Line {
                start: sq[i],
                end: sq[(i + 1) % 4],
            })
            .collect::<Vec<_>>(),
    );
    let p = space_sketch(&mut e, flat, &[path]);
    create(
        &mut e,
        flat,
        sweep(
            json!([{ "object": k }]),
            json!([{"object": p, "element": "Geo0"}]),
        ),
    );
    alike(&made[0], &bodies(&mut e, flat)[0]);
}

/// In Features mode the extrude keeps its curves: one moved, it builds
/// again from where the curve is now.
#[test]
fn the_extrude_follows_its_curves_in_features_mode() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Curves");
    let s = space_sketch(&mut e, doc, &[line([0.0, 0.0, 0.0], [30.0, 0.0, 0.0])]);
    // one straight line has no normal: along the top plane's
    let up = Some(json!([{ "object": "XY_Plane" }]));
    create(&mut e, doc, extrude(curves(&s, &[0]), 10.0, "surface", up));
    let before = num(&bodies(&mut e, doc)[0], "area");
    assert!((before - 300.0).abs() < 1e-6, "{before}");
    begin(&mut e, doc, "Drag");
    for phase in ["begin", "end"] {
        call(
            &mut e,
            "sketch.move_point",
            json!({"doc": doc, "sketch": s, "geo": 0, "pos": "end", "to": [40.0, 0.0], "to3": [40.0, 0.0, 0.0], "phase": phase}),
        );
    }
    commit(&mut e, doc);
    let after = num(&bodies(&mut e, doc)[0], "area");
    assert!((after - 400.0).abs() < 1e-6, "{after}");
}

/// In Free mode the extrude of the Curves' curves folds at OK: one body, no
/// feature left but the Base and the Curves, the curves still there.
#[test]
fn an_extrude_of_the_curves_folds_in_free_mode() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Free");
    let t = call(&mut e, "part.set_mode", json!({"doc": doc, "mode": "free"}));
    let c = t["part"]["free_curves"].as_str().unwrap().to_owned();
    begin(&mut e, doc, "Curves");
    let sq = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
    let ops: Vec<Value> = (0..4)
        .map(|i| {
            let (a, b) = (sq[i], sq[(i + 1) % 4]);
            json!({"op": "add_space", "shape": line([a[0], a[1], 0.0], [b[0], b[1], 0.0])})
        })
        .collect();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": c, "name": "Curves", "ops": ops}),
    );
    commit(&mut e, doc);
    begin(&mut e, doc, "Extrude");
    create(
        &mut e,
        doc,
        extrude(curves(&c, &[0, 1, 2, 3]), 5.0, "solid", None),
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
    let made = bodies(&mut e, doc);
    assert_eq!(made.len(), 1);
    assert!((num(&made[0], "volume") - 2000.0).abs() < 1e-6);
    let state = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": c}));
    assert_eq!(
        state["state"]["space"]["geometry"]
            .as_array()
            .unwrap()
            .len(),
        4,
        "the curves stay"
    );
}
