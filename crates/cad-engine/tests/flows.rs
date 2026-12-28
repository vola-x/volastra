//! The app's flows as it plays them, through the protocol: each test replays
//! what the app sends for one of the
//! visual scripts that played otherwise on this engine than on FreeCAD's
//! (the two-engine flows, retired with FreeCAD's
//! engine), the requests as the engine's trace recorded them
//! (`CAD_ENGINE_TRACE`), and holds the engine to what FreeCAD's
//! kernel answered there.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};

fn extrude(sketch: &str, operation: &str, length: f64) -> Value {
    decided(
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": operation}}),
    )
}

/// A rectangle's sketch on a standard plane (`XY`, `XZ`, `YZ`), in the
/// plane's own coordinates.
fn rectangle_on(e: &mut Engine, doc: DocId, plane: &str, x: [f64; 2], y: [f64; 2]) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": plane}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let c = [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]];
    let ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "add_geometry", "geometry": {"type": "line", "start": c[i], "end": c[(i + 1) % 4]}}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Rectangle", "ops": ops}),
    );
    sketch
}

/// A feature tool's session as the app plays it: a transaction, the
/// feature made, updated with each spec in turn (the drag's steps, a typed
/// value), committed. The last reply.
fn session(e: &mut Engine, doc: DocId, name: &str, specs: &[Value]) -> Value {
    call(
        e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": name}),
    );
    let mut r = call(
        e,
        "feature.create",
        json!({"doc": doc, "scope": "feature", "call": specs[0]}),
    );
    let f = r["feature"].as_str().unwrap().to_owned();
    for spec in &specs[1..] {
        r = call(
            e,
            "feature.update",
            json!({"doc": doc, "feature": f, "scope": "feature", "call": spec}),
        );
    }
    call(e, "doc.transaction_commit", json!({"doc": doc}));
    r
}

fn row(e: &mut Engine, doc: DocId, name: &str) -> Value {
    tree(e, doc)["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("no row {name}"))
        .clone()
}

fn volume(e: &Engine, doc: DocId) -> f64 {
    volumes(e, doc)
        .iter()
        .map(|(_, v)| v.parse::<f64>().unwrap())
        .sum()
}

fn get(e: &mut Engine, doc: DocId, feature: &str) -> Value {
    call(e, "feature.get", json!({"doc": doc, "feature": feature}))
}

fn faces(e: &mut Engine, doc: DocId, object: &str, part: &str) -> usize {
    let r = call(
        e,
        "shape.tessellate",
        json!({"doc": doc, "object": object, "part": part,
               "linear_deflection": 0.1, "angular_deflection": 15.0}),
    );
    r["faces"].as_array().map_or(0, Vec::len)
}

/// The edge of the part at the bar that is a line from `a` to `b` (either
/// way), by its number.
fn line_edge(e: &Engine, doc: DocId, a: [f64; 3], b: [f64; 3]) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let same = |p: [f64; 3], q: [f64; 3]| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-6);
    let mut n = 0;
    for body in bodies.0.iter() {
        for (k, info) in body.shape.topology.edges.iter().enumerate() {
            if info.curve == 0
                && ((same(info.start, a) && same(info.end, b))
                    || (same(info.start, b) && same(info.end, a)))
            {
                return format!("Edge{}", n + k + 1);
            }
        }
        n += body.shape.edges.len();
    }
    panic!("no edge from {a:?} to {b:?}")
}

/// feature-broken, feature-revolve-cut: what cuts is named a cut, from
/// its first build, and one an edit turns the other way is renameds
/// features.
#[test]
fn a_feature_that_cuts_is_named_a_cut() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Names");
    let boss = boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    assert_eq!(row(&mut e, doc, &boss)["label"], "Boss-Extrude1");
    // dragged down, away from the box: it adds; then up into it: it cuts
    let s = rectangle(&mut e, doc, 10.0, 5.0, 10.0, 8.0);
    let r = session(
        &mut e,
        doc,
        "Extrude",
        &[extrude(&s, "auto", -5.0), extrude(&s, "auto", 12.0)],
    );
    let cut = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(r["operation"], "cut", "{r}");
    let r = row(&mut e, doc, &cut);
    assert_eq!(r["label"], "Cut-Extrude1", "{r}");
    assert_eq!(r["kind"]["kind"], "cut_extrude", "{r}");
    // and back: a boss again, the next free boss name
    let d = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": cut, "call": extrude(&s, "auto", -5.0)}),
    );
    assert_eq!(d["operation"], "add", "{d}");
    assert_eq!(row(&mut e, doc, &cut)["label"], "Boss-Extrude2");
    // told to cut: named so from the start
    let s2 = rectangle(&mut e, doc, 25.0, 5.0, 5.0, 5.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": extrude(&s2, "cut", 10.0)}),
    );
    assert_eq!(
        row(&mut e, doc, r["feature"].as_str().unwrap())["label"],
        "Cut-Extrude1"
    );
    // a name the user gave stays, whatever it does
    let s3 = rectangle(&mut e, doc, 2.0, 2.0, 3.0, 3.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "label": "Vent", "call": extrude(&s3, "auto", 10.0)}),
    );
    assert_eq!(r["operation"], "cut", "{r}");
    assert_eq!(
        row(&mut e, doc, r["feature"].as_str().unwrap())["label"],
        "Vent"
    );
    // renamed inside the step that built it: no step of its own
    let undo = tree(&mut e, doc)["undo"].clone();
    let undo = undo.as_array().unwrap();
    assert_eq!(undo[0], "Extrude", "{undo:?}");
    assert!(undo.iter().all(|n| n != ""), "{undo:?}");
}

/// feature-revolve-cut: a revolve that turns into the box cuts a groove,
/// Cut-Revolve1, its operation as built.
#[test]
fn a_revolve_that_turns_into_material_is_a_cut_revolve() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Groove");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    // a small rectangle on the Front Plane, in the box's front face,
    // turned a quarter about the box's front left edge, into the box
    let s = rectangle_on(&mut e, doc, "XZ", [5.0, 10.0], [10.0, 20.0]);
    let axis = line_edge(&e, doc, [0.0, 0.0, 0.0], [0.0, 0.0, 30.0]);
    let before = volume(&e, doc);
    let spec = |angle: f64| json!({"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": s}], "axis": [{"object": "Part", "element": axis}]}, "params": {"angle": angle}});
    let mut r = session(&mut e, doc, "Revolve", &[spec(90.0)]);
    if volume(&e, doc) > before {
        // turned the other way: the quarter that goes into the box
        r = call(
            &mut e,
            "feature.update",
            json!({"doc": doc, "feature": r["feature"], "call": spec(-90.0)}),
        );
    }
    assert!(volume(&e, doc) < before, "it cuts: {r}");
    assert_eq!(r["operation"], "cut", "{r}");
    let row = row(&mut e, doc, r["feature"].as_str().unwrap());
    assert_eq!(row["label"], "Cut-Revolve1", "{row}");
    assert_eq!(row["kind"]["kind"], "cut_revolve", "{row}");
}

/// feature-fillet, feature-edit: -3 typed in the
/// Fillet tool makes its fillet a chamfer, in the same place in the tree,
/// Chamfer1; and back.
#[test]
fn a_fillet_becomes_a_chamfer_and_back() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Dress");
    let boss = boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    let edge = edge_at(&e, doc, 40.0, 20.0);
    let edges = json!([{"object": boss, "element": edge}]);
    let r = session(
        &mut e,
        doc,
        "Fillet",
        &[
            json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": 2.0}, "options": {"type": "fillet"}}),
            json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": 6.0}, "options": {"type": "fillet"}}),
            json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"size": 3.0}, "options": {"type": "chamfer"}}),
        ],
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    let made = row(&mut e, doc, &f);
    assert_eq!(made["label"], "Chamfer1", "{made}");
    assert_eq!(made["kind"]["kind"], "chamfer", "{made}");
    let got = get(&mut e, doc, &f);
    assert_eq!(got["call"]["options"]["type"], "chamfer", "{got}");
    // edited back into a fillet: its old name again, one row still
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Chamfer1"}),
    );
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": f, "scope": "feature",
               "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": 4.0}, "options": {"type": "fillet"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    assert_eq!(row(&mut e, doc, &f)["label"], "Fillet1");
    // the extrude (its sketch under it) and the one dress-up
    assert_eq!(
        tree(&mut e, doc)["part"]["features"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // an extrude cannot become a fillet: refused, naming the tool to use
    let why = refused(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": boss,
               "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": 4.0}, "options": {"type": "fillet"}}}),
    );
    assert_eq!(
        why,
        "Boss-Extrude1 cannot become another kind of feature. Make a new Fillet instead."
    );
}

/// feature-edit: Edit Feature opens on what the
/// extrude did, never Auto; and what an Auto extrude decided stays when an
/// edit before it puts its profile inside a body.
#[test]
fn an_auto_extrude_keeps_what_it_did() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Kept");
    let a = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 20.0);
    let ra = session(&mut e, doc, "Extrude", &[extrude(&a, "auto", 10.0)]);
    let fa = ra["feature"].as_str().unwrap().to_owned();
    assert_eq!(get(&mut e, doc, &fa)["call"]["options"]["operation"], "add");
    // beside it, a body of its own
    let b = rectangle(&mut e, doc, 30.0, 0.0, 10.0, 10.0);
    let rb = session(&mut e, doc, "Extrude", &[extrude(&b, "auto", 10.0)]);
    let fb = rb["feature"].as_str().unwrap().to_owned();
    assert_eq!(rb["operation"], "add", "{rb}");
    let got = get(&mut e, doc, &fb);
    assert_eq!(got["call"]["options"]["operation"], "add", "{got}");
    // the first made wide enough to take the second's profile in: the
    // second still adds (merged into it), as FreeCAD's would
    resize(&mut e, doc, &a, 0.0, 0.0, 50.0, 20.0);
    assert_eq!(get(&mut e, doc, &fb)["call"]["options"]["operation"], "add");
    assert_eq!(row(&mut e, doc, &fb)["label"], "Boss-Extrude2");
    assert!(
        (volume(&e, doc) - 10_000.0).abs() < 1e-6,
        "{}",
        volume(&e, doc)
    );
}

/// feature-broken, feature-failure-details: a fillet
/// whose edge a cut put in before it took away, opened again: its edit
/// shows the edge missing where it was.
#[test]
fn a_fillets_lost_edge_is_shown_where_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Broken");
    let boss = boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    let r = fillet(&mut e, doc, 40.0, 20.0, 4.0);
    let f = r["feature"].as_str().unwrap().to_owned();
    // rolled back above the fillet, a through-all cut takes the corner
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": boss}),
    );
    let s = rectangle(&mut e, doc, 30.0, 10.0, 15.0, 15.0);
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 10.0}, "options": {"end": "through_all", "operation": "cut"}}}),
    );
    call(&mut e, "feature.set_tip", json!({"doc": doc, "feature": f}));
    assert_eq!(
        status_of(&tree(&mut e, doc), &f)["state"],
        "error",
        "the fillet lost its edge"
    );
    let got = get(&mut e, doc, &f);
    assert!(got["refs"].as_array().unwrap().is_empty(), "{got}");
    let missing = got["missing"].as_array().unwrap();
    assert_eq!(missing.len(), 1, "{got}");
    // a polyline up the corner where the edge was
    for p in missing[0].as_array().unwrap() {
        assert!((p[0].as_f64().unwrap() - 40.0).abs() < 1e-6, "{p}");
        assert!((p[1].as_f64().unwrap() - 20.0).abs() < 1e-6, "{p}");
    }
}

/// feature-failure-panel, feature-fillet-too-big: a
/// radius too big for its edge lights that edge in the pick box.
#[test]
fn a_fillet_that_does_not_fit_marks_its_edge() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Big");
    let boss = boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 10.0);
    let edge = edge_at(&e, doc, 40.0, 20.0);
    let edges = json!([{"object": boss, "element": edge}]);
    let r = session(
        &mut e,
        doc,
        "Fillet",
        &[
            json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": 2.0}, "options": {"type": "fillet"}}),
            json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": 40.0}, "options": {"type": "fillet"}}),
        ],
    );
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    assert_eq!(english(&r["refs"][0]["problem"]), "does not fit", "{r}");
    let got = get(&mut e, doc, r["feature"].as_str().unwrap());
    assert_eq!(english(&got["refs"][0]["problem"]), "does not fit", "{got}");
    // two edges, one of which fits: only the other is lit
    let boss2 = boss_at(&mut e, doc, 60.0, 0.0, 40.0, 20.0, 10.0);
    let tall = edge_at(&e, doc, 100.0, 20.0);
    let top = line_edge(&e, doc, [60.0, 0.0, 10.0], [100.0, 0.0, 10.0]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": boss2, "element": tall}, {"object": boss2, "element": top}]}, "params": {"radius": 12.0}, "options": {"type": "fillet"}}}),
    );
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    let refs = r["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 2, "{r}");
    assert!(refs[0]["problem"].is_null(), "the tall edge fits: {r}");
    assert_eq!(english(&refs[1]["problem"]), "does not fit", "{r}");
}

/// A wheel of `teeth` square teeth, 3 thick: the extrude, and where its
/// upright edges stand.
fn wheel(e: &mut Engine, doc: DocId, teeth: i32) -> (String, Vec<[f64; 2]>) {
    let points: Vec<[f64; 2]> = (0..teeth)
        .flat_map(|k| {
            [(0.0, 20.0), (0.25, 22.0), (0.5, 22.0), (0.75, 20.0)].map(|(f, r)| (k, f, r))
        })
        .map(|(k, f, r)| {
            let t = std::f64::consts::TAU * (f64::from(k) + f) / f64::from(teeth);
            [r * t.cos(), r * t.sin()]
        })
        .collect();
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let ops: Vec<Value> = (0..points.len())
        .map(|i| json!({"op": "add_geometry", "geometry": {"type": "line", "start": points[i], "end": points[(i + 1) % points.len()]}}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Wheel", "ops": ops}),
    );
    let made = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": extrude(&sketch, "add", 3.0)}),
    );
    (made["feature"].as_str().unwrap().to_owned(), points)
}

/// A radius that does not fit a wheel's hundred and sixty upright edges is
/// refused soon: each one tried alone, to mark it, is a build of the whole
/// body, and trying them all took ten seconds here and a minute for four
/// hundred, again at each step of a preview.
#[test]
fn a_refused_fillet_of_many_edges_is_answered_soon() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Wheel");
    let (wheel, points) = wheel(&mut e, doc, 40);
    let edges: Vec<Value> = points
        .iter()
        .map(|p| json!({"object": wheel, "element": edge_at(&e, doc, p[0], p[1])}))
        .collect();
    let began = std::time::Instant::now();
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": 2.5}, "options": {"type": "fillet"}}}),
    );
    let took = began.elapsed();
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    assert_eq!(r["refs"].as_array().unwrap().len(), points.len());
    assert!(took.as_secs_f64() < 5.0, "{took:?}");
}

/// Every edge of a wheel measured in one request, as a script's `find` asks,
/// walks the body once and not once an edge (eleven seconds).
#[test]
fn measuring_every_edge_of_a_body_walks_it_once() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Wheel");
    let (_, points) = wheel(&mut e, doc, 300);
    let edges: Vec<String> = (1..=3 * points.len()).map(|i| format!("Edge{i}")).collect();
    let began = std::time::Instant::now();
    let r = call(
        &mut e,
        "shape.measure",
        json!({"doc": doc, "object": "Part", "elements": edges}),
    );
    let took = began.elapsed();
    let upright = r["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| (x["length"].as_f64().unwrap() - 3.0).abs() < 1e-9)
        .count();
    assert_eq!(upright, points.len());
    assert!(took.as_secs_f64() < 2.0, "{took:?}");
}

/// A box of its own, after others: `boss` for a part that has bodies.
fn boss_at(e: &mut Engine, doc: DocId, x: f64, y: f64, w: f64, h: f64, depth: f64) -> String {
    let sketch = rectangle(e, doc, x, y, w, h);
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": depth}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    r["feature"].as_str().unwrap().to_owned()
}

/// A block, and a slab over it on the Front Plane: feature-extrude-thin's.
fn block_and_slab(e: &mut Engine, doc: DocId) {
    let a = rectangle(e, doc, -20.0, -20.0, 40.0, 40.0);
    session(e, doc, "Extrude", &[extrude(&a, "auto", 10.0)]);
    let slab = rectangle_on(e, doc, "XZ", [-45.0, 45.0], [30.0, 35.0]);
    session(
        e,
        doc,
        "Extrude",
        &[
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": slab}]}, "params": {"distance": 60.0}, "options": {"end": "mid_plane"}}),
        ],
    );
}

fn up_to_next(sketch: &str, thin: Option<f64>) -> Value {
    let mut spec = json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 10.0}, "options": {"end": "up_to_next"}});
    if let Some(t) = thin {
        spec["options"]["result"] = json!("thin");
        spec["options"]["thin_side"] = json!("outside");
        spec["params"]["thickness"] = json!(t);
    }
    spec
}

/// feature-extrude-thin's next: the pillar Up To
/// Next stops at the slab's underside, and its dot goes there.
#[test]
fn an_up_to_next_extrudes_dot_is_where_it_stops() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Pillar");
    block_and_slab(&mut e, doc);
    let s = rectangle(&mut e, doc, 26.0, -6.0, 12.0, 12.0);
    let r = session(&mut e, doc, "Extrude", &[up_to_next(&s, None)]);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let reach = r["reach"].as_array().unwrap();
    assert_eq!(reach.len(), 1, "{r}");
    assert!((reach[0].as_f64().unwrap() - 30.0).abs() < 1e-6, "{r}");
    let got = get(&mut e, doc, r["feature"].as_str().unwrap());
    assert!(
        (got["reach"][0].as_f64().unwrap() - 30.0).abs() < 1e-6,
        "{got}"
    );
}

/// feature-extrude-thin's thin: the same pillar made
/// a 2 mm wall outside the rectangle adds, as FreeCAD's, though its
/// tool's centre lies in its hollow.
#[test]
fn a_thin_walls_auto_extrude_adds() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Wall");
    block_and_slab(&mut e, doc);
    let before = volume(&e, doc);
    let s = rectangle(&mut e, doc, 26.0, -6.0, 12.0, 12.0);
    let r = session(
        &mut e,
        doc,
        "Extrude",
        &[up_to_next(&s, None), up_to_next(&s, Some(2.0))],
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert!(volume(&e, doc) > before, "the wall adds");
    assert_eq!(r["operation"], "add", "{r}");
    let f = r["feature"].as_str().unwrap();
    assert_eq!(row(&mut e, doc, f)["label"], "Boss-Extrude3");
    assert_eq!(get(&mut e, doc, f)["call"]["options"]["operation"], "add");
    // its reach: up to the slab, though the line through the profile's
    // centre runs in the wall's hollow
    assert!((r["reach"][0].as_f64().unwrap() - 30.0).abs() < 1e-6, "{r}");
}

/// feature-extrude-cut-misses, feature-failure-panel:
/// a feature that does not build is skipped, so the part after it is the
/// part before it, never nothing: the preview keeps showing the part.
#[test]
fn a_feature_that_does_not_build_leaves_the_part_as_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Missed");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    let s = rectangle(&mut e, doc, 60.0, 0.0, 10.0, 10.0);
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Extrude"}),
    );
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "scope": "feature", "call": extrude(&s, "auto", 10.0)}),
    );
    let f = r["feature"].as_str().unwrap().to_owned();
    // forced to cut (W): it meets nothing
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": f, "scope": "feature", "call": extrude(&s, "cut", 10.0)}),
    );
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    assert_eq!(faces(&mut e, doc, &f, "result"), 6, "the box, not nothing");
    assert_eq!(faces(&mut e, doc, &f, "before"), 6);
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    // a fillet too big for its edge, the same
    let r = fillet(&mut e, doc, 40.0, 20.0, 40.0);
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(faces(&mut e, doc, &f, "result"), 6);
}

/// feature-fillet-edges: a fillet of an edge that
/// runs into a rounded corner carries on around it and along the next
/// edge, and says so.
#[test]
fn a_fillet_says_the_tangent_edges_it_carries_on_along() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Tangent");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    let r = fillet(&mut e, doc, 40.0, 20.0, 6.0);
    let first = r["feature"].as_str().unwrap().to_owned();
    // the top edge along the back, into the rounded corner
    let top = line_edge(&e, doc, [0.0, 20.0, 30.0], [34.0, 20.0, 30.0]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": first, "element": top}]}, "params": {"radius": 2.0}, "options": {"type": "fillet"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let follows = r["follows"].as_array().unwrap();
    assert_eq!(
        follows.len(),
        2,
        "around the corner and along the side: {r}"
    );
    assert!(!follows.contains(&json!(top)), "{r}");
}

/// feature-broken's why, feature-failure-details:
/// the card of a fillet that lost its edge says so in the app's words
/// and lights where the edge was; the engine's own words behind Details.
#[test]
fn a_fillet_that_lost_its_edge_says_so_and_lights_where_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Card");
    let boss = boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    let r = fillet(&mut e, doc, 40.0, 20.0, 4.0);
    let f = r["feature"].as_str().unwrap().to_owned();
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": boss}),
    );
    let s = rectangle(&mut e, doc, 30.0, 10.0, 15.0, 15.0);
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 10.0}, "options": {"end": "through_all", "operation": "cut"}}}),
    );
    let r = call(&mut e, "feature.set_tip", json!({"doc": doc, "feature": f}));
    let status = status_of(&r, &f);
    assert_eq!(
        english(&status["message"]),
        "An earlier change to the model removed its edge.",
        "{status}"
    );
    assert_eq!(english(&status["summary"]), "missing geometry", "{status}");
    assert!(
        status["detail"].as_str().unwrap().contains("lost"),
        "{status}"
    );
    let blame = status["blame"].as_array().unwrap();
    assert_eq!(blame.len(), 1, "{status}");
    for p in blame[0].as_array().unwrap() {
        assert!((p[0].as_f64().unwrap() - 40.0).abs() < 1e-6, "{p}");
        assert!((p[1].as_f64().unwrap() - 20.0).abs() < 1e-6, "{p}");
    }
    // a radius too big for its one edge: that edge lit
    let doc = part(&mut e, "Big");
    boss_at(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 10.0);
    let r = fillet(&mut e, doc, 40.0, 20.0, 40.0);
    let f = r["feature"].as_str().unwrap().to_owned();
    let status = status_of(&tree(&mut e, doc), &f);
    assert_eq!(status["blame"].as_array().unwrap().len(), 1, "{status}");
}

/// feature-hide-face-body, file-reopen-view: a Hide
/// is one step of the part's undo, the app's own edit kept by its number
/// (`part.library_step`): Cmd-Z takes the Hide back, not
/// the box before it, and the number saves with the part.
#[test]
fn a_hide_is_a_step_of_the_parts_undo() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Shown");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 20.0, 10.0);
    boss_at(&mut e, doc, 40.0, 0.0, 20.0, 20.0, 10.0);
    let boxes = volume(&e, doc);
    let t = call(
        &mut e,
        "part.library_step",
        json!({"doc": doc, "name": "Hide", "step": 1}),
    );
    assert_eq!(t["part"]["library_step"], 1, "{}", t["part"]);
    assert_eq!(t["undo"][0], "Hide", "{}", t["undo"]);
    let u = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(
        u["part"]["library_step"],
        Value::Null,
        "the Hide taken back"
    );
    assert_eq!(volume(&e, doc), boxes, "both boxes still there");
    let r = call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(r["part"]["library_step"], 1, "the Hide made again");
    // saved and opened: the part's undo is gone, its number stays
    let dir = scratch("library-step");
    let path = dir.join("Shown.vola");
    let save = save_later(&mut e, json!({"doc": doc, "path": path}));
    save(&mut e).expect("saved");
    let mut o = Engine::new(0);
    let opened = call(&mut o, "doc.open", json!({"path": path}));
    let id: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    assert_eq!(tree(&mut o, id)["part"]["library_step"], 1);
    // a material renamed in the library: a step of its own, the bodies
    // naming it following
    let t = call(
        &mut e,
        "part.library_step",
        json!({"doc": doc, "name": "Rename Material", "step": 2,
               "renames": [{"kind": "material", "from": "Steel", "to": "Iron"}]}),
    );
    assert_eq!(t["part"]["library_step"], 2);
    assert_eq!(t["undo"][0], "Rename Material");
}

/// feature-rollback-sketch: the bar dropped between
/// a feature and the sketch it absorbed leaves the sketch built, a row of
/// its own above the bar and shown, and the feature below it, not built; dropped under the feature again, the sketch is back
/// under it.
#[test]
fn the_bar_between_a_feature_and_its_sketch_lets_the_sketch_loose() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Between");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 10.0);
    let s = rectangle(&mut e, doc, 10.0, 5.0, 8.0, 8.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": extrude(&s, "auto", 15.0)}),
    );
    let f = r["feature"].as_str().unwrap().to_owned();
    let names = |t: &Value| -> Vec<String> {
        t["part"]["features"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let t = tree(&mut e, doc);
    assert!(!names(&t).contains(&s), "absorbed under its feature");
    let t = call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": f, "before": true}),
    );
    assert_eq!(t["part"]["tip"], s, "the bar just under the sketch");
    let rows = names(&t);
    let (at_sketch, at_feature) = (
        rows.iter().position(|n| *n == s).expect("a row of its own"),
        rows.iter().position(|n| *n == f).unwrap(),
    );
    assert!(at_sketch < at_feature, "{rows:?}");
    assert!(
        t["part"]["features"][at_feature]["children"]
            .as_array()
            .unwrap()
            .is_empty(),
        "{}",
        t["part"]["features"][at_feature]
    );
    assert_eq!(t["objects"][&s]["visible"], true, "shown, to edit");
    assert_eq!(t["part"]["features"][at_sketch]["visible"], true);
    // under the feature again: the sketch goes back under it, hidden
    let t = call(&mut e, "feature.set_tip", json!({"doc": doc, "feature": f}));
    assert!(!names(&t).contains(&s));
    assert_eq!(t["part"]["tip"], f);
    assert_eq!(t["objects"][&s]["visible"], false);
}

// ---- the flows' fixes on cad-features's features

/// The part's face holding `p`, by its number on the part at the bar.
fn face_at(e: &Engine, doc: DocId, p: [f64; 3]) -> String {
    let all = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut n = 0;
    for b in all.iter() {
        for i in 1..=b.shape.faces.len() as u32 {
            let f = b.shape.topology.faces[i as usize - 1];
            if (0..3).any(|k| p[k] < f.low[k] - 1e-6 || p[k] > f.high[k] + 1e-6) {
                continue;
            }
            let face = b.shape.shape.sub_shape(cad_occt::Kind::Face, i).unwrap();
            if face.distances_of(&[p]).unwrap()[0] < 1e-6 {
                return format!("Face{}", n + i);
            }
        }
        n += b.shape.faces.len() as u32;
    }
    panic!("no face at {p:?}")
}

/// feature-shell's and feature-broken's (on Shell): a shell whose open face
/// an edit before it took away says so ("A selected face no longer exists."),
/// and its preview keeps the part before it, never nothing; a shell is
/// refused becoming a draft as the kernel refuses it.
#[test]
fn a_shell_that_lost_its_face_says_so_and_leaves_the_part_as_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Hollow");
    let boss = boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    let side = face_at(&e, doc, [40.0, 10.0, 15.0]);
    let faces_of = json!([{"object": boss, "element": side}]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.shell", "version": 1, "inputs": {"faces": faces_of}, "params": {"thickness": 2.0}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let shell = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(row(&mut e, doc, &shell)["label"], "Shell1");
    let why = refused(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": shell,
               "call": {"tool": "feature.draft", "version": 1, "inputs": {"neutral": [{"object": "XY_Plane", "element": ""}], "faces": faces_of}, "params": {"angle": 3.0}}}),
    );
    assert_eq!(
        why,
        "Shell1 cannot become another kind of feature. Make a new Draft instead."
    );
    // rolled back above the shell, a through-all cut takes its side away
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": boss}),
    );
    let s = rectangle(&mut e, doc, 30.0, -5.0, 20.0, 30.0);
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 10.0}, "options": {"end": "through_all", "operation": "cut"}}}),
    );
    let r = call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": shell}),
    );
    let status = status_of(&r, &shell);
    assert_eq!(status["state"], "error", "{status}");
    assert_eq!(english(&status["summary"]), "missing geometry", "{status}");
    assert_eq!(
        english(&status["message"]),
        "A selected face no longer exists.",
        "{status}"
    );
    // the cut box's six faces, before it and through it
    assert_eq!(faces(&mut e, doc, &shell, "before"), 6);
    assert_eq!(faces(&mut e, doc, &shell, "result"), 6);
}

/// feature-extrude-regions' and feature-edit's (on the engine's
/// profiles): an Auto extrude of some of a sketch's regions, or of a
/// body's face, decides (a probe just past the profile) and keeps it:
/// named for it, opened as it, and still a cut once an edit before it
/// takes the material away.
#[test]
fn an_auto_extrude_of_a_region_or_a_face_keeps_what_it_did() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Region");
    let a = rectangle(&mut e, doc, 0.0, 0.0, 40.0, 20.0);
    session(&mut e, doc, "Extrude", &[extrude(&a, "auto", 30.0)]);
    // a rectangle in the box's footprint halved by a line: its right half
    // up into the box
    let made = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let s = made["sketch"].as_str().unwrap().to_owned();
    let c = [[10.0, 5.0], [30.0, 5.0], [30.0, 15.0], [10.0, 15.0]];
    let mut ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "add_geometry", "geometry": {"type": "line", "start": c[i], "end": c[(i + 1) % 4]}}))
        .collect();
    ops.push(json!({"op": "add_geometry", "geometry": {"type": "line", "start": [20.0, 5.0], "end": [20.0, 15.0]}}));
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": s, "name": "Draw", "ops": ops}),
    );
    let region = json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": profile_picks(&json!({"from": "sketch", "sketch": s, "regions": [[25.0, 10.0]]}))}, "params": {"distance": 12.0}, "options": {"end": "blind"}});
    let r = session(&mut e, doc, "Extrude", &[region]);
    assert_eq!(r["operation"], "cut", "{r}");
    let cut = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(row(&mut e, doc, &cut)["label"], "Cut-Extrude1");
    assert_eq!(
        get(&mut e, doc, &cut)["call"]["options"]["operation"],
        "cut"
    );
    // the box made small, away from the region: still a cut
    resize(&mut e, doc, &a, 0.0, 0.0, 5.0, 5.0);
    assert_eq!(row(&mut e, doc, &cut)["label"], "Cut-Extrude1");
    assert_eq!(
        get(&mut e, doc, &cut)["call"]["options"]["operation"],
        "cut"
    );
    // the box's top, down into it: a cut; up: a boss merged into it
    resize(&mut e, doc, &a, 0.0, 0.0, 40.0, 20.0);
    let top = face_at(&e, doc, [2.0, 2.0, 30.0]);
    let on_top = |length: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": "Part", "element": top}]}, "params": {"distance": length}, "options": {"end": "blind"}});
    let r = session(&mut e, doc, "Extrude", &[on_top(-4.0)]);
    assert_eq!(r["operation"], "cut", "{r}");
    assert_eq!(
        row(&mut e, doc, r["feature"].as_str().unwrap())["label"],
        "Cut-Extrude2"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let r = session(&mut e, doc, "Extrude", &[on_top(4.0)]);
    assert_eq!(r["operation"], "add", "{r}");
    let f = r["feature"].as_str().unwrap();
    assert_eq!(row(&mut e, doc, f)["label"], "Boss-Extrude2");
    assert_eq!(get(&mut e, doc, f)["call"]["options"]["operation"], "add");
}

/// feature-revolve-cut's: an Auto revolve decides once, as an extrude
/// does: one
/// that added keeps adding when an edit before it puts material where it
/// turns.
#[test]
fn an_auto_revolve_keeps_what_it_did() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Turned");
    let a = rectangle(&mut e, doc, 0.0, 0.0, 40.0, 20.0);
    session(&mut e, doc, "Extrude", &[extrude(&a, "add", 30.0)]);
    // on the Front Plane beside the origin, turned a quarter about the Z
    // axis away from the box
    let s = rectangle_on(&mut e, doc, "XZ", [5.0, 10.0], [10.0, 20.0]);
    let spec = |angle: f64| json!({"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": s}], "axis": [{"object": "Z_Axis", "element": ""}]}, "params": {"angle": angle}});
    let box_volume = volume(&e, doc);
    let mut r = session(&mut e, doc, "Revolve", &[spec(-90.0)]);
    if volume(&e, doc) < box_volume {
        r = call(
            &mut e,
            "feature.update",
            json!({"doc": doc, "feature": r["feature"], "call": spec(90.0)}),
        );
    }
    assert_eq!(r["operation"], "add", "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    assert!(volume(&e, doc) > box_volume);
    // the box made to take in where it turns: it still adds, inside it
    resize(&mut e, doc, &a, 0.0, -20.0, 40.0, 40.0);
    assert_eq!(get(&mut e, doc, &f)["call"]["options"]["operation"], "add");
    assert_eq!(row(&mut e, doc, &f)["label"], "Revolve1");
    let v = volume(&e, doc);
    assert!((v - 40.0 * 40.0 * 30.0).abs() < 1e-6, "{v}");
}

/// feature-mirror's and tool-preview-building's: a
/// mirror's copies are a shape of its own, as FreeCAD's Part::Compound of
/// its Part::Mirrorings, which the preview draws see-through over the part
/// before it: a body mirrored apart, its image; a cut mirrored, the cut's
/// copy, the mirror cutting as its copies do. A pattern of bodies' copies
/// the same.
#[test]
fn a_mirrors_copies_are_a_shape_of_its_own() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Mirrored");
    let a = boss(&mut e, doc, 10.0, 0.0, 20.0, 20.0, 10.0);
    let r = session(
        &mut e,
        doc,
        "Mirror",
        &[
            json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": a}], "plane": [{"object": "YZ_Plane", "element": ""}]}, "options": {"of": "bodies"}}),
        ],
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(faces(&mut e, doc, &f, "tool"), 6, "its image");
    assert_eq!(faces(&mut e, doc, &f, "before"), 6);
    assert_eq!(faces(&mut e, doc, &f, "result"), 12);
    // a slot through the box, mirrored the same way: into the image
    let s = rectangle(&mut e, doc, 12.0, 5.0, 4.0, 4.0);
    let cut = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 10.0}, "options": {"end": "through_all", "operation": "cut"}}}),
    );
    let cut = cut["feature"].as_str().unwrap().to_owned();
    let before = volume(&e, doc);
    let r = session(
        &mut e,
        doc,
        "Mirror",
        &[
            json!({"tool": "feature.mirror", "version": 1, "inputs": {"features": [{"object": cut}], "plane": [{"object": "YZ_Plane", "element": ""}]}, "options": {"of": "features"}}),
        ],
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert_eq!(r["operation"], "cut", "{r}");
    let m = r["feature"].as_str().unwrap().to_owned();
    assert!(volume(&e, doc) < before);
    assert_eq!(faces(&mut e, doc, &m, "tool"), 6, "the slot's copy");
    assert!(faces(&mut e, doc, &m, "removed") > 0);
    // a pattern of the first box: its copy its own shape too
    let r = session(
        &mut e,
        doc,
        "Linear Pattern",
        &[
            json!({"tool": "feature.linear_pattern", "version": 1, "inputs": {"bodies": [{"object": a}], "direction": [{"object": "X_Axis", "element": ""}], "skip": []}, "params": {"spacing": 50.0, "count": 2}, "options": {"of": "bodies"}}),
        ],
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let p = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(faces(&mut e, doc, &p, "tool"), 10, "the slotted box's copy");
}

/// The bodies at the bar, by count.
fn body_count(e: &mut Engine, doc: DocId) -> usize {
    tree(e, doc)["part"]["bodies"].as_array().unwrap().len()
}

/// feature-pattern-variables: a circular pattern's Instances and Angle
/// typed =n and =half, bound to the part's variables: kept, and
/// following n; a count rounded as the app rounds one typed, at least
/// what its tool takes. A linear pattern's counts and a move's values
/// the same.
#[test]
fn a_patterns_count_and_a_moves_values_follow_variables() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Bound");
    let pin = boss(&mut e, doc, 20.0, -2.0, 4.0, 4.0, 10.0);
    for (name, text) in [("n", "6"), ("half", "180")] {
        call(
            &mut e,
            "variable.set",
            json!({"doc": doc, "name": name, "expression": text}),
        );
    }
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "expressions": {"count": "=n", "angle": "=half"},
               "call": {"tool": "feature.circular_pattern", "version": 1, "inputs": {"bodies": [{"object": pin}], "axis": [{"object": "Z_Axis", "element": ""}], "skip": []}, "params": {"count": 6, "angle": 180.0}, "options": {"of": "bodies", "equal": true}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(body_count(&mut e, doc), 6);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "n", "expression": "3"}),
    );
    assert_eq!(body_count(&mut e, doc), 3);
    let got = get(&mut e, doc, &f);
    assert_eq!(got["call"]["params"]["count"], 3.0, "{got}");
    assert_eq!(got["expressions"]["count"], "=n", "{got}");
    // 2.5 is 3, as the app rounds; 1 is the two a circular pattern takes
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "n", "expression": "2.5"}),
    );
    assert_eq!(body_count(&mut e, doc), 3);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "n", "expression": "1"}),
    );
    assert_eq!(body_count(&mut e, doc), 2);
    // a linear pattern's Instances, and a move's ΔX and copies
    let doc = part(&mut e, "Rows");
    let block = boss(&mut e, doc, 0.0, 0.0, 4.0, 4.0, 2.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "k", "expression": "4"}),
    );
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "expressions": {"count": "=k"},
               "call": {"tool": "feature.linear_pattern", "version": 1, "inputs": {"bodies": [{"object": block}], "direction": [{"object": "X_Axis", "element": ""}], "skip": []}, "params": {"spacing": 10.0, "count": 4}, "options": {"of": "bodies"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert_eq!(body_count(&mut e, doc), 4);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "expressions": {"dy": "=k * 10", "count": "=k / 2"},
               "call": {"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": block}]}, "params": {"dx": 0.0, "dy": 40.0, "dz": 0.0, "count": 2}, "options": {"how": "translate", "copy": true}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let m = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(body_count(&mut e, doc), 6);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "k", "expression": "6"}),
    );
    // six in the row, and three copies of the first 60 mm apart
    assert_eq!(body_count(&mut e, doc), 9);
    let got = get(&mut e, doc, &m);
    assert_eq!(got["call"]["params"]["dy"], 60.0, "{got}");
    assert_eq!(got["call"]["params"]["count"], 3.0, "{got}");
    assert_eq!(got["expressions"]["dy"], "=k * 10", "{got}");
}

/// feature-draft's and feature-draft-handle's: the faces
/// a draft tilts are the draft's own, as FreeCAD's history says (each
/// generated by the face it was; the kernel's `_made_by`), so its preview
/// tints them as a running tool's faces and a click on one names the
/// Draft; the rest of the box stays the extrude's.
#[test]
fn a_drafts_faces_are_its_own() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Tapered");
    let boss = boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 10.0);
    let front = face_at(&e, doc, [20.0, 0.0, 5.0]);
    let right = face_at(&e, doc, [40.0, 10.0, 5.0]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.draft", "version": 1, "inputs": {"neutral": [{"object": "XY_Plane", "element": ""}], "faces": [{"object": boss, "element": front}, {"object": boss, "element": right}]}, "params": {"angle": 1.0}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let draft = r["feature"].as_str().unwrap().to_owned();
    let shape = call(
        &mut e,
        "shape.tessellate",
        json!({"doc": doc, "object": draft, "part": "result",
               "linear_deflection": 0.1, "angular_deflection": 15.0}),
    );
    let makers: Vec<&str> = shape["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["made_by"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(makers.len(), 6, "{makers:?}");
    assert_eq!(
        makers.iter().filter(|m| **m == draft).count(),
        2,
        "the two faces it drafted: {makers:?}"
    );
    assert_eq!(
        makers.iter().filter(|m| **m == boss).count(),
        4,
        "{makers:?}"
    );
}

/// feature-delete-dependents' (Confirm Delete): a box, a fillet and a
/// shell on it; the box deleted with everything it breaks: the sketch it
/// absorbed is a row of its own again and shown.
#[test]
fn a_deleted_features_sketch_shows_again() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Gone");
    let s = rectangle(&mut e, doc, 0.0, 0.0, 40.0, 20.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": extrude(&s, "add", 10.0)}),
    );
    let boss = r["feature"].as_str().unwrap().to_owned();
    let f = fillet(&mut e, doc, 40.0, 20.0, 2.0);
    let fillet_name = f["feature"].as_str().unwrap().to_owned();
    let top = face_at(&e, doc, [10.0, 10.0, 10.0]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.shell", "version": 1, "inputs": {"faces": [{"object": "Part", "element": top}]}, "params": {"thickness": 1.0}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let shell = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(tree(&mut e, doc)["objects"][&s]["visible"], false);
    // asked: it breaks the two after it
    let r = call(
        &mut e,
        "part.delete_features",
        json!({"doc": doc, "objects": [boss], "ask": true}),
    );
    let breaks: Vec<&str> = r["breaks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();
    assert_eq!(breaks, [fillet_name.as_str(), shell.as_str()], "{r}");
    // Delete All: the sketch stays, shown
    let r = call(
        &mut e,
        "part.delete_features",
        json!({"doc": doc, "objects": [boss, fillet_name, shell]}),
    );
    let t = &r["tree"];
    assert_eq!(t["objects"][&s]["visible"], true, "{t}");
    let rows: Vec<&str> = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(rows, [s.as_str()], "a row of its own: {rows:?}");
    // undone: hidden under its feature again
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(tree(&mut e, doc)["objects"][&s]["visible"], false);
}

/// sketch-missing-reference's: Sketch2 projects
/// Sketch1's top line and starts a line on the copy's end. The app snaps
/// to the sketch's own points before the underlay's at the same distance,
/// so the underlay's point at that end must be where the copy ends to the
/// last bit, as FreeCAD's are (both its sketch shape's vertex); an ulp
/// apart, the point won, the line held to a vertex of Sketch1's own, and
/// losing the line lost two references where FreeCAD's loses one. The
/// corners as the app's clicks give them, off round numbers.
#[test]
fn another_sketchs_point_is_where_its_projected_curve_ends() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Ends");
    let (x0, x1) = (-15.00001547601212, 15.000015476012146);
    let (y0, y1) = (-9.999991814171157, 9.999991814171171);
    let c = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let made = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let one = made["sketch"].as_str().unwrap().to_owned();
    let ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "add_geometry", "geometry": {"type": "line", "start": c[i], "end": c[(i + 1) % 4]}}))
        .collect();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": one, "name": "Rectangle", "ops": ops}),
    );
    let made = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let two = made["sketch"].as_str().unwrap().to_owned();
    let r = call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": two, "name": "Project Geometry",
               "ops": [{"op": "project", "object": one, "element": "Geo2"}]}),
    );
    let copy = r["state"]["geometry"][0]["geometry"].clone();
    let under = call(
        &mut e,
        "sketch.underlay",
        json!({"doc": doc, "sketch": two, "sketches": [one]}),
    );
    let at = |element: &str| -> Value {
        under["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["source"]["element"] == element)
            .unwrap_or_else(|| panic!("no {element}: {under}"))["geometry"]["at"]
            .clone()
    };
    // Geo2 runs from the top right corner to the top left one
    assert_eq!(at("End2"), copy["end"], "{under}\n{copy}");
    assert_eq!(at("End1"), copy["start"], "{under}\n{copy}");
}

/// sketch-snap-other-curves': Sketch1's ellipse projected into Sketch2 is
/// held fully, every relation the projection's own (the app counts none
/// of them); Sketch1's ellipse moved by its centre and turned by its
/// major's end, the copy follows it, still the same curve. Held by its
/// centre and radii alone it was free to turn, and came out turned beside
/// it (DOF 3, 4 relations where FreeCAD's follows, 2 and 2).
#[test]
fn another_sketchs_ellipse_projected_follows_it() {
    use cad_protocol::sketch::{ConstraintKind, Geometry, SketchState};
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Ellipses");
    let new_sketch = |e: &mut Engine| {
        let made = call(
            e,
            "sketch.create",
            json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
        );
        made["sketch"].as_str().unwrap().to_owned()
    };
    // as the Ellipse tool draws one: the curve, its axes and foci
    let one = new_sketch(&mut e);
    let frame = cad_sketch::ellipse::Frame::new([30.0, 20.0], 15.0, 8.0, 0.0);
    let mut ops = vec![json!({"op": "add_geometry", "construction": false,
        "geometry": {"type": "ellipse", "center": [30.0, 20.0], "major_radius": 15.0,
                     "minor_radius": 8.0, "angle": 0.0}})];
    for op in cad_sketch::tools::ellipse::axes_ops(&frame, 0) {
        ops.push(serde_json::to_value(op).unwrap());
    }
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": one, "name": "Ellipse", "ops": ops}),
    );
    let two = new_sketch(&mut e);
    let r = call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": two, "name": "Project Geometry",
               "ops": [{"op": "project", "object": one, "element": "Geo0"}]}),
    );
    let held = |state: &Value| {
        let state: SketchState = serde_json::from_value(state.clone()).unwrap();
        let model = cad_sketch::model::SketchModel::new(state.clone());
        let own = state
            .constraints
            .iter()
            .filter(|c| c.kind != ConstraintKind::InternalAlignment && !model.is_lock(c))
            .count();
        let copy = state.geometry[0].geometry.clone();
        let ext = state
            .external
            .iter()
            .find(|g| matches!(g.geometry, Geometry::Ellipse { .. }))
            .expect("the ellipse linked")
            .geometry
            .clone();
        (
            state.solve.dof,
            own,
            cad_sketch::geometry::same_curve(&copy, &ext, 1e-6),
        )
    };
    assert_eq!(held(&r["state"]), (0, 0, true), "{}", r["state"]);
    // Sketch1's ellipse moved by its centre, then turned by its major's end
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch1"}),
    );
    for (geo, pos, to) in [(0, "mid", [36.0, 26.0]), (1, "end", [44.0, 40.0])] {
        for phase in ["begin", "update", "end"] {
            call(
                &mut e,
                "sketch.move_point",
                json!({"doc": doc, "sketch": one, "geo": geo, "pos": pos, "to": to, "phase": phase}),
            );
        }
    }
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    let moved = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": one}));
    let angle = match moved["state"]["geometry"][0]["geometry"]["angle"].as_f64() {
        Some(a) => a,
        None => panic!("{moved}"),
    };
    assert!(angle.abs() > 0.1, "turned: {angle}");
    let got = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": two}));
    assert_eq!(held(&got["state"]), (0, 0, true), "{}", got["state"]);
}

/// feature-extrude-regions-edit's: an extrude of some of a sketch's
/// regions, opened for an edit, has its dot inside the biggest region
/// picked, never at the middle of the whole sketch, which a frame's
/// region leaves out.
#[test]
fn a_region_extrudes_dot_is_inside_the_region() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Frame");
    let made = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let s = made["sketch"].as_str().unwrap().to_owned();
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| -> Vec<Value> {
        let c = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        (0..4)
            .map(|i| json!({"op": "add_geometry", "geometry": {"type": "line", "start": c[i], "end": c[(i + 1) % 4]}}))
            .collect()
    };
    let mut ops = rect(0.0, 0.0, 40.0, 20.0);
    ops.extend(rect(10.0, 5.0, 30.0, 15.0));
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": s, "name": "Draw", "ops": ops}),
    );
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": profile_picks(&json!({"from": "sketch", "sketch": s, "regions": [[5.0, 10.0]]}))}, "params": {"distance": 10.0}, "options": {"end": "blind"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let got = get(&mut e, doc, r["feature"].as_str().unwrap());
    let a: Vec<f64> = got["anchor"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let in_hole = a[0] > 10.0 && a[0] < 30.0 && a[1] > 5.0 && a[1] < 15.0;
    let in_outline = a[0] > 0.0 && a[0] < 40.0 && a[1] > 0.0 && a[1] < 20.0;
    assert!(in_outline && !in_hole, "on the frame: {a:?}");
}

/// The flows' card on the engine's patterns (where a pattern's input is
/// lost): a linear pattern of a hole whose hole was deleted alone
/// (Confirm Delete's Delete Only This) fails saying what it was given is
/// gone (`patterns.link_went`, `health.GONE`), not that a feature it
/// copies did not build.
#[test]
fn a_pattern_whose_feature_is_gone_says_so() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Seedless");
    boss(&mut e, doc, 0.0, 0.0, 80.0, 40.0, 10.0);
    let top = face_at(&e, doc, [40.0, 20.0, 10.0]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": "Part", "element": top, "at": [10.0, 10.0, 10.0]}]}, "options": {"size": "M6", "end": "through_all"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let hole = r["feature"].as_str().unwrap().to_owned();
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.linear_pattern", "version": 1, "inputs": {"features": [{"object": hole}], "direction": [{"object": "X_Axis", "element": ""}], "skip": []}, "params": {"spacing": 15.0, "count": 3}, "options": {"of": "features"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let pattern = r["feature"].as_str().unwrap().to_owned();
    let t = call(&mut e, "object.delete", json!({"doc": doc, "object": hole}));
    let status = status_of(&t, &pattern);
    assert_eq!(status["state"], "error", "{status}");
    assert_eq!(english(&status["summary"]), "missing geometry", "{status}");
    assert_eq!(
        english(&status["message"]),
        "A selected face or edge no longer exists.",
        "{status}"
    );
}
