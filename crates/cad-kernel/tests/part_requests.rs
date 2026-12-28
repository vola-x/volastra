//! The part requests a part document makes besides its features, on
//! the app's engine: what the user
//! gives a body (`part.set_bodies`: its name, material, finish and a mass
//! typed over the material's), a library entry renamed or deleted on the
//! bodies naming it (`part.library_step`), where references are as
//! Move/Copy takes them (`shape.locate`), Measure's distance and its ends
//! (`shape.distance`) and Mass Properties (`part.mass_properties`), with
//! their undo, redo, a feature after them, a save and an open. Played on
//! the engine where it is built (`cargo build -p cad-engine`).
//!
//! The part: a box, a post (a cylinder) and a turned cone with a ball cap
//! (a disc, a cone and a sphere), three bodies apart; a reference plane,
//! axis and point. Elements are found by what they are and
//! where (`shape.measure`), never by number.

use cad_core::ids::DocId;
use cad_kernel::{EngineLocator, KernelClient, KernelLauncher};
use serde_json::{Value, json};
use std::f64::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};

/// A request; a tool's call written under `spec` sent as `call`.
fn call(c: &KernelClient, method: &str, mut params: Value) -> Value {
    if params["spec"].get("tool").is_some()
        && let Some(call) = params.as_object_mut().and_then(|o| o.remove("spec"))
    {
        params["call"] = call;
    }
    futures::executor::block_on(c.call(method, params.clone()))
        .unwrap_or_else(|e| panic!("{method} {params}: {e}"))
        .result
}

fn refused(c: &KernelClient, method: &str, params: Value) -> String {
    match futures::executor::block_on(c.call(method, params.clone())) {
        Ok(r) => panic!("{method} {params} answered {}", r.result),
        Err(e) => e.to_string(),
    }
}

fn line(a: [f64; 2], b: [f64; 2], construction: bool) -> Value {
    json!({"op": "add_geometry", "geometry": {"type": "line", "start": a, "end": b},
           "construction": construction})
}

/// A sketch on a standard plane (`XY`, `XZ`) holding `ops`, labelled as
/// the app labels its sketches (Sketch1, Sketch2, ...).
fn sketch(c: &KernelClient, doc: DocId, plane: &str, ops: Vec<Value>) -> String {
    let n = tree(c, doc)["objects"]
        .as_object()
        .unwrap()
        .values()
        .filter(|o| o["kind"] == "sketch" || o["kind"]["kind"] == "sketch")
        .count();
    let made = call(
        c,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": plane},
               "label": format!("Sketch{}", n + 1)}),
    );
    let s = made["sketch"].as_str().unwrap().to_owned();
    call(
        c,
        "sketch.apply",
        json!({"doc": doc, "sketch": s, "name": "Draw", "ops": ops}),
    );
    s
}

fn create(c: &KernelClient, doc: DocId, spec: Value) -> Value {
    let r = call(c, "feature.create", json!({"doc": doc, "spec": spec}));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    r
}

fn extrude(sketch: &str, length: f64) -> Value {
    json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "add", "merge": false}})
}

/// The part: a box 20 x 20 x 10 at the origin, a post of radius 6 and 15
/// tall at (40, 10), a turned cone with a ball cap about the line x = 70
/// of the Front Plane; a reference plane 30 over the Top Plane, an axis
/// where the Top and Front Planes meet, a point at the box top's centre.
/// The turned profile's sketch.
fn build(c: &KernelClient, doc: DocId) -> String {
    let r = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
    let boxed = sketch(
        c,
        doc,
        "XY",
        (0..4).map(|i| line(r[i], r[(i + 1) % 4], false)).collect(),
    );
    create(c, doc, extrude(&boxed, 10.0));
    let post = sketch(
        c,
        doc,
        "XY",
        vec![
            json!({"op": "add_geometry", "geometry": {"type": "circle", "center": [40.0, 10.0],
                    "radius": 6.0}, "construction": false}),
        ],
    );
    create(c, doc, extrude(&post, 15.0));
    // on the Front Plane (x, z): along the axis, out to the cone's foot, up
    // its side to the ball, round the ball to the axis; the axis a
    // centreline of its own
    let turned = sketch(
        c,
        doc,
        "XZ",
        vec![
            line([70.0, 0.0], [80.0, 0.0], false),
            line([80.0, 0.0], [76.0, 8.0], false),
            json!({"op": "add_geometry", "geometry": {"type": "arc", "center": [70.0, 8.0],
                   "radius": 6.0, "start_angle": 0.0, "end_angle": FRAC_PI_2},
                   "construction": false}),
            line([70.0, 14.0], [70.0, 0.0], false),
            line([70.0, -5.0], [70.0, 20.0], true),
        ],
    );
    create(
        c,
        doc,
        json!({"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": turned}], "axis": [{"object": turned, "element": "Geo4"}]}, "params": {"angle": 360.0}, "options": {"operation": "add", "merge": false}}),
    );
    let top = find(c, doc, "plane", [10.0, 10.0, 10.0]);
    let xy = origin_name(c, doc, "xy_plane");
    let xz = origin_name(c, doc, "xz_plane");
    create(
        c,
        doc,
        json!({"tool": "feature.plane", "version": 1,
               "inputs": {"refs": [{"object": xy, "element": ""}]},
               "params": {"offset": 30.0}, "options": {"plane_method": "offset"}}),
    );
    create(
        c,
        doc,
        json!({"tool": "feature.axis", "version": 1,
               "inputs": {"planes": [{"object": xy, "element": ""}, {"object": xz, "element": ""}]},
               "options": {"axis_method": "two_planes"}}),
    );
    create(
        c,
        doc,
        json!({"tool": "feature.point", "version": 1,
               "inputs": {"face": [{"object": "Part", "element": top}]},
               "options": {"point_method": "face_centre"}}),
    );
    turned
}

fn tree(c: &KernelClient, doc: DocId) -> Value {
    call(c, "doc.tree", json!({"doc": doc}))
}

/// The engine's name for one of the part's own planes or its point
/// (`Part.origin`).
fn origin_name(c: &KernelClient, doc: DocId, which: &str) -> String {
    tree(c, doc)["part"]["origin"][which]
        .as_str()
        .unwrap()
        .to_owned()
}

/// What each face, edge and vertex of the part at the bar is, by name.
fn elements(c: &KernelClient, doc: DocId) -> Vec<Value> {
    let m = call(
        c,
        "shape.tessellate",
        json!({"doc": doc, "object": "Part", "linear_deflection": 0.1,
               "angular_deflection": 15.0}),
    );
    let faces = m["faces"].as_array().unwrap().len();
    let edges = m["edges"].as_array().unwrap().len();
    let vertices = m["vertex_count"].as_u64().unwrap() as usize;
    let names: Vec<String> = (1..=faces)
        .map(|i| format!("Face{i}"))
        .chain((1..=edges).map(|i| format!("Edge{i}")))
        .chain((1..=vertices).map(|i| format!("Vertex{i}")))
        .collect();
    // one at a time: an engine that cannot say what a degenerate edge
    // (a turned profile's pole) is fails the whole request for it
    names
        .iter()
        .filter_map(|n| {
            futures::executor::block_on(c.call(
                "shape.measure",
                json!({"doc": doc, "object": "Part", "elements": [n]}),
            ))
            .ok()
            .map(|r| r.result["elements"][0].clone())
        })
        .collect()
}

fn v3(v: &Value) -> [f64; 3] {
    [
        v[0].as_f64().unwrap(),
        v[1].as_f64().unwrap(),
        v[2].as_f64().unwrap(),
    ]
}

fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= tol)
}

/// The one element of `form` whose position is `at` (a face's centre of
/// mass, a line's middle, a circle's centre, a vertex).
fn find(c: &KernelClient, doc: DocId, form: &str, at: [f64; 3]) -> String {
    let all = elements(c, doc);
    let hits: Vec<&Value> = all
        .iter()
        .filter(|e| e["form"] == form && near(v3(&e["position"]), at, 1e-6))
        .collect();
    assert_eq!(hits.len(), 1, "one {form} at {at:?}: {hits:?}");
    hits[0]["element"].as_str().unwrap().to_owned()
}

/// The one element of `form` whose position is within `tol` of `at`.
fn find_near(c: &KernelClient, doc: DocId, form: &str, at: [f64; 3], tol: f64) -> String {
    let all = elements(c, doc);
    let hits: Vec<&Value> = all
        .iter()
        .filter(|e| e["form"] == form && near(v3(&e["position"]), at, tol))
        .collect();
    assert_eq!(hits.len(), 1, "one {form} near {at:?}: {hits:?}");
    hits[0]["element"].as_str().unwrap().to_owned()
}

/// Each body at the bar as the tree gives it, by label: (label, material,
/// finish, mass).
fn bodies(t: &Value) -> Vec<Value> {
    t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            json!([
                b["label"],
                b.get("material"),
                b.get("finish"),
                b.get("mass")
            ])
        })
        .collect()
}

/// A body's `Body::name` by its label.
fn body(t: &Value, label: &str) -> String {
    t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["label"] == label)
        .unwrap_or_else(|| panic!("no body {label}: {}", t["part"]["bodies"]))["name"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn set(c: &KernelClient, doc: DocId, names: &[String], change: Value) -> Value {
    call(
        c,
        "part.set_bodies",
        json!({"doc": doc, "bodies": names, "change": change}),
    )
}

/// What one engine's run gave, held to the other's.
#[derive(Debug, Default)]
struct Outcome {
    /// The bodies (label, material, finish, mass) after each step.
    bodies: Vec<Vec<Value>>,
    /// The undo list after each step.
    undo: Vec<Vec<Value>>,
    /// Each reference's place, in the order asked.
    places: Vec<Value>,
    /// Each pair's distance and its ends.
    distances: Vec<(f64, [[f64; 3]; 2])>,
    /// Each body's volume, area, centre and inertia.
    masses: Vec<Value>,
    /// The refusals, in order.
    refusals: Vec<String>,
}

fn run(c: &KernelClient, file: &Path) -> Outcome {
    let mut out = Outcome::default();
    let doc: DocId = serde_json::from_value(
        call(c, "doc.new", json!({"label": "Requests", "part": true}))["id"].clone(),
    )
    .unwrap();
    let turned_sketch = build(c, doc);
    let t = tree(c, doc);
    let names: Vec<String> = t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), 3, "{}", t["part"]["bodies"]);
    let (boxed, post, turned) = (names[0].clone(), names[1].clone(), names[2].clone());
    let step = |out: &mut Outcome, t: &Value| {
        out.bodies.push(bodies(t));
        out.undo.push(t["undo"].as_array().unwrap().clone());
    };
    step(&mut out, &t);

    // ---------------------------------------------------- set_bodies
    let t = set(
        c,
        doc,
        std::slice::from_ref(&post),
        json!({"set": "label", "value": "  Post  "}),
    );
    step(&mut out, &t);
    let t = set(
        c,
        doc,
        &[boxed.clone(), turned.clone()],
        json!({"set": "material", "value": "Steel"}),
    );
    step(&mut out, &t);
    let t = set(
        c,
        doc,
        std::slice::from_ref(&boxed),
        json!({"set": "finish", "value": "Polished"}),
    );
    step(&mut out, &t);
    let post_now = body(&t, "Post");
    let t = set(
        c,
        doc,
        std::slice::from_ref(&post_now),
        json!({"set": "look", "value": {"material": "Aluminium", "finish": null}}),
    );
    step(&mut out, &t);
    let t = set(
        c,
        doc,
        std::slice::from_ref(&turned),
        json!({"set": "mass", "value": {"mass": 2.5, "centre": [1.0, null, 3.0]}}),
    );
    step(&mut out, &t);
    // the same again: nothing changes, no step
    let t = set(
        c,
        doc,
        &[boxed.clone(), turned.clone()],
        json!({"set": "material", "value": "Steel"}),
    );
    step(&mut out, &t);
    // nothing typed takes the override off
    let t = set(
        c,
        doc,
        std::slice::from_ref(&turned),
        json!({"set": "mass", "value": {"centre": [null, null, null]}}),
    );
    step(&mut out, &t);
    let t = set(
        c,
        doc,
        std::slice::from_ref(&turned),
        json!({"set": "mass", "value": {"mass": 0.75}}),
    );
    step(&mut out, &t);
    // refused: a body that is not there, a mass that is none
    out.refusals.push(refused(
        c,
        "part.set_bodies",
        json!({"doc": doc, "bodies": ["Nothing"], "change": {"set": "label", "value": "X"}}),
    ));
    out.refusals.push(refused(
        c,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [turned], "change": {"set": "mass", "value": {"mass": -1.0}}}),
    ));
    // undone and made again
    let t = call(c, "doc.undo", json!({"doc": doc}));
    step(&mut out, &t);
    let t = call(c, "doc.redo", json!({"doc": doc}));
    step(&mut out, &t);

    // --------------------------------------------- library renames
    let t = call(
        c,
        "part.library_step",
        json!({"doc": doc, "name": "Rename Material", "step": 7,
               "renames": [{"kind": "material", "from": "Steel", "to": "Iron"}]}),
    );
    step(&mut out, &t);
    assert_eq!(t["part"]["library_step"], 7);
    let t = call(
        c,
        "part.library_step",
        json!({"doc": doc, "name": "Delete Finish", "step": 8,
               "renames": [{"kind": "finish", "from": "Polished", "to": null},
                           {"kind": "material", "from": "Iron", "to": "Cast Iron"}]}),
    );
    step(&mut out, &t);
    let t = call(c, "doc.undo", json!({"doc": doc}));
    step(&mut out, &t);
    assert_eq!(t["part"]["library_step"], 7);
    let t = call(c, "doc.redo", json!({"doc": doc}));
    step(&mut out, &t);

    // a feature after the material: the body keeps it
    let edge = find(c, doc, "line", [20.0, 10.0, 10.0]);
    create(
        c,
        doc,
        json!({"tool": "feature.fillet", "version": 1,
               "inputs": {"edges": [{"object": "Part", "element": edge}]},
               "params": {"radius": 2.0}, "options": {"type": "fillet"}}),
    );
    let t = tree(c, doc);
    step(&mut out, &t);
    // a body renamed back: its feature's name again
    let post_now = body(&t, "Post");
    let t = set(c, doc, &[post_now], json!({"set": "label", "value": ""}));
    step(&mut out, &t);

    // --------------------------------------------------- locate
    let t = tree(c, doc);
    let part = &t["part"];
    let origin = &part["origin"];
    let plane = part["planes"].as_array().unwrap().last().unwrap()["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let axis = part["axes"].as_array().unwrap().last().unwrap()["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let point = part["points"].as_array().unwrap().last().unwrap()["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let axes: Vec<String> = part["axes"].as_array().unwrap()[..3]
        .iter()
        .map(|a| a["name"].as_str().unwrap().to_owned())
        .collect();
    let at = |object: &str, element: &str| json!({"object": object, "element": element});
    let mut refs = vec![
        at("Part", &find(c, doc, "line", [0.0, 10.0, 10.0])),
        at("Part", &find(c, doc, "line", [0.0, 20.0, 5.0])),
        at("Part", &find(c, doc, "circle", [40.0, 10.0, 15.0])),
        at("Part", &find(c, doc, "plane", [10.0, 10.0, 0.0])),
        at("Part", &find(c, doc, "plane", [40.0, 10.0, 15.0])),
        at("Part", &find(c, doc, "cylinder", [40.0, 10.0, 7.5])),
        at("Part", &find_near(c, doc, "cone", [70.0, 0.0, 3.6], 0.5)),
        at("Part", &find_near(c, doc, "sphere", [70.0, 0.0, 11.0], 0.5)),
        at("Part", &find(c, doc, "point", [0.0, 0.0, 0.0])),
        at("Part", &find(c, doc, "point", [0.0, 20.0, 10.0])),
        at(origin["xy_plane"].as_str().unwrap(), ""),
        at(origin["xz_plane"].as_str().unwrap(), ""),
        at(origin["yz_plane"].as_str().unwrap(), ""),
        at(origin["point"].as_str().unwrap(), ""),
        at(&plane, ""),
        at(&axis, ""),
        at(&point, ""),
        // refused in words
        at(&boxed, ""),
        at("Nothing", ""),
        at("Part", "Face999"),
        at("Part", "Wire1"),
    ];
    refs.extend(axes.iter().map(|a| at(a, "")));
    // a sketch's curves and points: the turned profile's
    for e in [
        "Geo0", "Geo1", "Geo2", "Geo4", "Start1", "End1", "Start2", "End2", "Geo9", "Start9",
    ] {
        refs.push(at(&turned_sketch, e));
    }
    let places = call(c, "shape.locate", json!({"doc": doc, "refs": refs}));
    out.places = places["places"].as_array().unwrap().clone();
    assert_eq!(out.places.len(), refs.len());

    // -------------------------------------------------- distance
    let top = find(c, doc, "plane", [40.0, 10.0, 15.0]);
    let bottom = find(c, doc, "plane", [10.0, 10.0, 0.0]);
    let rim = find(c, doc, "circle", [40.0, 10.0, 15.0]);
    let cone = find_near(c, doc, "cone", [70.0, 0.0, 3.6], 0.5);
    let ball = find_near(c, doc, "sphere", [70.0, 0.0, 11.0], 0.5);
    let corner = find(c, doc, "point", [0.0, 0.0, 0.0]);
    let side = find(c, doc, "line", [0.0, 20.0, 5.0]);
    let cylinder = find(c, doc, "cylinder", [40.0, 10.0, 7.5]);
    for (a, b) in [
        (&top, &bottom),
        (&rim, &cone),
        (&corner, &ball),
        (&side, &cylinder),
        (&top, &rim),
        (&cylinder, &cone),
    ] {
        let d = call(
            c,
            "shape.distance",
            json!({"doc": doc, "object": "Part", "a": a, "b": b}),
        );
        let p = &d["points"];
        out.distances
            .push((d["distance"].as_f64().unwrap(), [v3(&p[0]), v3(&p[1])]));
    }
    out.refusals.push(refused(
        c,
        "shape.distance",
        json!({"doc": doc, "object": "Part", "a": top, "b": "Face999"}),
    ));

    // ------------------------------------------- mass properties
    let m = call(c, "part.mass_properties", json!({"doc": doc}));
    out.masses = m["bodies"].as_array().unwrap().clone();

    // ------------------------------------------- saved and opened
    call(c, "doc.save", json!({"doc": doc, "path": file}));
    call(c, "doc.close", json!({"doc": doc}));
    let opened = call(c, "doc.open", json!({"path": file}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(c, doc);
    out.bodies.push(bodies(&t));
    assert_eq!(t["part"]["library_step"], 8, "{}", t["part"]);
    call(c, "doc.close", json!({"doc": doc}));
    out
}

fn scratch(engine: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("cad-part-requests-{engine}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn played(launcher: KernelLauncher, file: &Path) -> Outcome {
    let spawned = launcher.spawn().expect("the engine starts");
    let client = spawned.client.clone();
    let out = run(&client, file);
    futures::executor::block_on(client.shutdown()).unwrap();
    out
}

/// What each engine must give on its own: the records as set, the steps
/// named as the kernel names them.
fn check(o: &Outcome) {
    let labels = |i: usize| -> Vec<Value> { o.bodies[i].iter().map(|b| b[0].clone()).collect() };
    assert_eq!(labels(1)[1], "Post", "trimmed: {:?}", o.bodies[1]);
    assert_eq!(o.bodies[2][0][1], "Steel");
    assert_eq!(o.bodies[2][2][1], "Steel");
    assert_eq!(o.bodies[3][0][2], "Polished");
    assert_eq!(o.bodies[4][1][1], "Aluminium");
    assert_eq!(o.bodies[4][1][2], Value::Null);
    assert_eq!(
        o.bodies[5][2][3],
        json!({"mass": 2.5, "centre": [1.0, null, 3.0]})
    );
    assert_eq!(
        o.bodies[6], o.bodies[5],
        "the same material again changes nothing"
    );
    assert_eq!(o.undo[6], o.undo[5], "and makes no step");
    assert_eq!(o.bodies[7][2][3], Value::Null, "nothing typed: no override");
    assert_eq!(o.bodies[8][2][3], json!({"mass": 0.75}));
    assert_eq!(o.bodies[9], o.bodies[7], "undone");
    assert_eq!(o.bodies[10], o.bodies[8], "made again");
    assert_eq!(o.bodies[11][0][1], "Iron", "renamed in the library");
    assert_eq!(o.bodies[11][2][1], "Iron");
    assert_eq!(o.bodies[12][0][1], "Cast Iron");
    assert_eq!(o.bodies[12][0][2], Value::Null, "a deleted finish is unset");
    assert_eq!(o.bodies[13], o.bodies[11], "the library edit undone");
    assert_eq!(o.bodies[14], o.bodies[12]);
    assert_eq!(o.bodies[15][0][1], "Cast Iron", "kept through a fillet");
    assert_ne!(o.bodies[16][1][0], "Post", "named after its feature again");
    assert_eq!(o.bodies[17], o.bodies[16], "saved and opened as it was");
    // newest first, named as the kernel names them
    let undo: Vec<&str> = o.undo[14].iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(
        &undo[..9],
        [
            "Delete Finish",
            "Rename Material",
            "Override Mass",
            "Remove Mass Override",
            "Override Mass",
            "Apply Aluminium",
            "Apply Polished",
            "Apply Steel",
            "Rename Body",
        ],
        "{undo:?}"
    );
    for (d, _) in &o.distances {
        assert!(d.is_finite() && *d >= 0.0);
    }
}

#[test]
fn the_part_requests_answer_on_the_engine() {
    let Some(exe) = EngineLocator::find() else {
        eprintln!("skipping: the engine is not built (cargo build -p cad-engine)");
        return;
    };
    let dir = scratch("engine");
    let o = played(KernelLauncher::new(exe), &dir.join("Requests.vola"));
    let _ = std::fs::remove_dir_all(dir);
    check(&o);
}

/// `x` turned a quarter round the line through `p` along `d` (unit), the
/// right-hand way.
fn quarter_turn(x: [f64; 3], p: [f64; 3], d: [f64; 3]) -> [f64; 3] {
    let v = [x[0] - p[0], x[1] - p[1], x[2] - p[2]];
    let along = d[0] * v[0] + d[1] * v[1] + d[2] * v[2];
    let cross = [
        d[1] * v[2] - d[2] * v[1],
        d[2] * v[0] - d[0] * v[2],
        d[0] * v[1] - d[1] * v[0],
    ];
    std::array::from_fn(|k| p[k] + cross[k] + d[k] * along)
}

/// What one engine's Move/Copy gave: each way's bodies' centres, and the
/// volume a revolve added.
type Turns = (Vec<(String, Vec<[f64; 3]>)>, f64);

/// Move/Copy about and along every line an axis can be read from, where the
/// engine took a straight edge and a round face alone: a flat face's
/// normal, a circle's axis, a cone's and a ball's, the Top Plane's and a
/// reference plane's normal, a sketch arc's axis. A copy of the box, edited
/// from one way to the next as the app edits it; each copy where the line
/// `shape.locate` gives the preview says. Then a revolve about the cone's
/// foot, a circular model edge, Merge off: a ring of its own.
fn turns(c: &KernelClient) -> Turns {
    let doc: DocId = serde_json::from_value(
        call(c, "doc.new", json!({"label": "Turns", "part": true}))["id"].clone(),
    )
    .unwrap();
    let turned_sketch = build(c, doc);
    let t = tree(c, doc);
    let part = &t["part"];
    let boxed = part["bodies"][0]["name"].as_str().unwrap().to_owned();
    let plane = part["planes"].as_array().unwrap().last().unwrap()["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let xy = origin_name(c, doc, "xy_plane");
    let at = |object: &str, element: &str| json!({"object": object, "element": element});
    let refs = [
        (
            "the box's bottom",
            at("Part", &find(c, doc, "plane", [10.0, 10.0, 0.0])),
        ),
        (
            "the post's top",
            at("Part", &find(c, doc, "plane", [40.0, 10.0, 15.0])),
        ),
        (
            "the post's rim",
            at("Part", &find(c, doc, "circle", [40.0, 10.0, 15.0])),
        ),
        (
            "the cone",
            at("Part", &find_near(c, doc, "cone", [70.0, 0.0, 3.6], 0.5)),
        ),
        (
            "the ball",
            at("Part", &find_near(c, doc, "sphere", [70.0, 0.0, 11.0], 0.5)),
        ),
        ("the Top Plane", at(&xy, "")),
        ("a reference plane", at(&plane, "")),
        ("the turned profile's arc", at(&turned_sketch, "Geo2")),
    ];
    let centres = || -> Vec<[f64; 3]> {
        call(c, "part.mass_properties", json!({"doc": doc}))["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| v3(&b["centre"]))
            .collect()
    };
    let start = centres()[0];
    let mut out = vec![];
    let mut f: Option<String> = None;
    for (what, r) in &refs {
        for spec in [
            json!({"tool": "feature.move_bodies", "version": 1,
                   "inputs": {"bodies": [{"object": boxed}], "axis": [r]},
                   "params": {"angle": 90.0},
                   "options": {"how": "rotate", "about": "axis", "copy": true}}),
            json!({"tool": "feature.move_bodies", "version": 1,
                   "inputs": {"bodies": [{"object": boxed}], "along": [r]},
                   "params": {"distance": 5.0},
                   "options": {"how": "along", "copy": true}}),
        ] {
            let how = &spec["options"];
            let name = match &f {
                None => {
                    let r = create(c, doc, spec.clone());
                    r["feature"].as_str().unwrap().to_owned()
                }
                Some(name) => {
                    let r = call(
                        c,
                        "feature.update",
                        json!({"doc": doc, "feature": name, "spec": spec}),
                    );
                    assert_eq!(r["recompute"]["ok"], true, "{what}: {r}");
                    name.clone()
                }
            };
            f = Some(name.clone());
            let now = centres();
            // where the preview's line says the copy goes
            let p = call(
                c,
                "shape.locate",
                json!({"doc": doc, "refs": [r], "before": name}),
            );
            let line = &p["places"][0]["line"];
            assert!(line.is_object(), "{what} has a line: {p}");
            let (point, direction) = (v3(&line["point"]), v3(&line["direction"]));
            let want = if how["how"] == "rotate" {
                quarter_turn(start, point, direction)
            } else {
                std::array::from_fn(|k| start[k] + 5.0 * direction[k])
            };
            assert!(
                now.iter().any(|x| near(*x, want, 1e-7)),
                "{what}, {}: a copy at {want:?}: {now:?}",
                how["how"]
            );
            out.push((format!("{what}, {}", how["how"]), now));
        }
    }
    // a ring 2 x 2 on the Front Plane whose middle is 21 from the cone's axis
    let r = [[90.0, 0.0], [92.0, 0.0], [92.0, 2.0], [90.0, 2.0]];
    let ring = sketch(
        c,
        doc,
        "XZ",
        (0..4).map(|i| line(r[i], r[(i + 1) % 4], false)).collect(),
    );
    let foot = find(c, doc, "circle", [70.0, 0.0, 0.0]);
    let volume = || -> f64 {
        call(c, "part.mass_properties", json!({"doc": doc}))["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["volume"].as_f64().unwrap_or(0.0))
            .sum()
    };
    let before = volume();
    create(
        c,
        doc,
        json!({"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": ring}], "axis": [at("Part", &foot)]}, "params": {"angle": 360.0}, "options": {"operation": "add", "merge": false}}),
    );
    let added = volume() - before;
    call(c, "doc.close", json!({"doc": doc}));
    (out, added)
}

#[test]
fn move_copy_and_revolve_turn_about_every_line_the_kernel_reads() {
    let Some(exe) = EngineLocator::find() else {
        eprintln!("skipping: the engine is not built (cargo build -p cad-engine)");
        return;
    };
    let spawned = KernelLauncher::new(exe).spawn().expect("the engine starts");
    let (_, added) = turns(&spawned.client);
    futures::executor::block_on(spawned.client.shutdown()).unwrap();
    let ring = 2.0 * std::f64::consts::PI * 21.0 * 4.0;
    assert!((added - ring).abs() < 1e-6, "the ring: {added}, {ring}");
}

/// A STEP file's bodies, surfaces among them, opened as a part on one
/// engine: each body weighed (a surface by its area: no volume), one
/// renamed and given a material (the Import's row and the part's bodies
/// say the name), the material renamed in the library.
fn imported(c: &KernelClient, file: &Path) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    // as the app opens a STEP file: a new part, Import1 run in it
    let doc: DocId = serde_json::from_value(
        call(c, "doc.new", json!({"label": "Surfaces", "part": true}))["id"].clone(),
    )
    .unwrap();
    create(
        c,
        doc,
        json!({"tool": "feature.import", "version": 1, "options": {"file": file}}),
    );
    let m = call(c, "part.mass_properties", json!({"doc": doc}));
    let masses = m["bodies"].as_array().unwrap().clone();
    let t = tree(c, doc);
    let first = t["part"]["bodies"][0]["name"].as_str().unwrap().to_owned();
    set(
        c,
        doc,
        std::slice::from_ref(&first),
        json!({"set": "label", "value": "Skin"}),
    );
    let t = set(
        c,
        doc,
        &[first],
        json!({"set": "material", "value": "Carbon"}),
    );
    let rows: Vec<Value> = t["part"]["features"][0]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| json!([b["label"], b["kind"], b["ticked"]]))
        .collect();
    let t = call(
        c,
        "part.library_step",
        json!({"doc": doc, "name": "Rename Material", "step": 1,
               "renames": [{"kind": "material", "from": "Carbon", "to": "Carbon Fibre"}]}),
    );
    call(c, "doc.close", json!({"doc": doc}));
    (masses, rows, bodies(&t))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
        .canonicalize()
        .expect("the fixture is there")
}

#[test]
fn imported_surfaces_weigh_and_rename() {
    let file = fixture("step/surfaces.step");
    let Some(exe) = EngineLocator::find() else {
        eprintln!("skipping: the engine is not built (cargo build -p cad-engine)");
        return;
    };
    let spawned = KernelLauncher::new(exe).spawn().expect("the engine starts");
    let client = spawned.client.clone();
    let (masses, rows, bodies) = imported(&client, &file);
    futures::executor::block_on(client.shutdown()).unwrap();
    assert!(
        masses.iter().any(|m| m.get("volume").is_none()),
        "a surface has no volume: {masses:?}"
    );
    assert_eq!(rows[0][0], "Skin", "{rows:?}");
    assert_eq!(bodies[0][0], "Skin");
    assert_eq!(bodies[0][1], "Carbon Fibre");
}

/// The median of `runs` timings of `f`, after a warm-up run.
fn median(runs: usize, mut f: impl FnMut(usize)) -> std::time::Duration {
    f(0);
    let mut times: Vec<std::time::Duration> = (1..=runs)
        .map(|i| {
            let t = std::time::Instant::now();
            f(i);
            t.elapsed()
        })
        .collect();
    times.sort();
    times[runs / 2]
}

/// The requests timed on the generated aircraft (`make big-part`), one
/// engine: each a median of 7 through the protocol, as the app asks.
fn big_part_times(c: &KernelClient, file: &Path) -> Vec<(&'static str, std::time::Duration)> {
    let doc: DocId = serde_json::from_value(
        call(c, "doc.new", json!({"label": "Aircraft", "part": true}))["id"].clone(),
    )
    .unwrap();
    create(
        c,
        doc,
        json!({"tool": "feature.import", "version": 1, "options": {"file": file}}),
    );
    let t = tree(c, doc);
    let names: Vec<String> = t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_owned())
        .collect();
    eprintln!("big part: {} bodies", names.len());
    let mut out = vec![];
    let looks = ["Steel", "Aluminium"];
    out.push((
        "set_bodies: a material on every body",
        median(7, |i| {
            set(
                c,
                doc,
                &names,
                json!({"set": "material", "value": looks[i % 2]}),
            );
        }),
    ));
    out.push((
        "set_bodies: one body renamed",
        median(7, |i| {
            set(
                c,
                doc,
                &names[..1],
                json!({"set": "label", "value": format!("Body {i}")}),
            );
        }),
    ));
    out.push((
        "library_step: a material renamed on every body",
        median(7, |i| {
            let (from, to) = (looks[(i + 1) % 2], looks[i % 2]);
            call(
                c,
                "part.library_step",
                json!({"doc": doc, "name": "Rename Material", "step": 100 + i,
                       "renames": [{"kind": "material", "from": from, "to": to}]}),
            );
        }),
    ));
    out.push((
        "doc.undo of a material",
        median(7, |_| {
            call(c, "doc.undo", json!({"doc": doc}));
            call(c, "doc.redo", json!({"doc": doc}));
        }) / 2,
    ));
    // the first face of the first and last bodies, and their first edges
    let m = call(
        c,
        "shape.tessellate",
        json!({"doc": doc, "object": "Part", "linear_deflection": 0.5,
               "angular_deflection": 15.0, "have": []}),
    );
    let faces = m["faces"].as_array().map_or(0, Vec::len).max(
        m["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["faces"].as_u64().unwrap() as usize)
            .sum(),
    );
    let last = format!("Face{faces}");
    out.push((
        "shape.measure: two faces",
        median(7, |_| {
            call(
                c,
                "shape.measure",
                json!({"doc": doc, "object": "Part", "elements": ["Face1", last]}),
            );
        }),
    ));
    out.push((
        "shape.distance: faces of two bodies",
        median(7, |_| {
            call(
                c,
                "shape.distance",
                json!({"doc": doc, "object": "Part", "a": "Face1", "b": last}),
            );
        }),
    ));
    out.push((
        "shape.locate: a vertex, an edge, a face, the origin",
        median(7, |_| {
            call(
                c,
                "shape.locate",
                json!({"doc": doc, "refs": [
                    {"object": "Part", "element": "Vertex1"},
                    {"object": "Part", "element": "Edge1"},
                    {"object": "Part", "element": "Face1"},
                    {"object": origin_name(c, doc, "point"), "element": ""}]}),
            );
        }),
    ));
    let t = std::time::Instant::now();
    call(c, "part.mass_properties", json!({"doc": doc}));
    out.push(("part.mass_properties: every body, first", t.elapsed()));
    out.push((
        "part.mass_properties: every body, again",
        median(7, |_| {
            call(c, "part.mass_properties", json!({"doc": doc}));
        }),
    ));
    call(c, "doc.close", json!({"doc": doc}));
    out
}

/// How fast the engine answers the part requests on a big part: a
/// measurement (`make big-part` first), not a check.
#[test]
#[ignore = "a measurement: make big-part, then cargo test -p cad-kernel --test part_requests -- --ignored --nocapture"]
fn big_part_requests_speed() {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/big-part.step");
    if !file.is_file() {
        eprintln!("skipping: no target/big-part.step (make big-part)");
        return;
    }
    let file = file.canonicalize().unwrap();
    let on = |launcher: KernelLauncher| {
        let spawned = launcher.spawn().expect("the engine starts");
        let client = spawned.client.clone();
        let out = big_part_times(&client, &file);
        futures::executor::block_on(client.shutdown()).unwrap();
        out
    };
    let Some(exe) = EngineLocator::find() else {
        eprintln!("skipping: the engine is not built (cargo build --release -p cad-engine)");
        return;
    };
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1e3;
    for (what, t) in on(KernelLauncher::new(exe)) {
        eprintln!("{what}: {:.2} ms", ms(t));
    }
}
