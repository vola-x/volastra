//! Every mate on real parts through the protocol, what FreeCAD's engine's kernel
//! is held to (`kernel/tests/test_assembly.py`) held of the app's: a plate with
//! a hole, a pin, a block and a link, each from its file; picks found by what
//! they are, as a user finds them, never by number.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::{bounds, shape};
use common::*;
use serde_json::{Value, json};
use std::path::PathBuf;

/// The test's parts, each its own file, and an assembly in an engine apart.
struct Bench {
    e: Engine,
    asm: DocId,
    plate: PathBuf,
    pin: PathBuf,
    block: PathBuf,
    link: PathBuf,
    base: PathBuf,
}

fn line(a: [f64; 2], b: [f64; 2]) -> Value {
    json!({"op": "add_geometry", "geometry": {"type": "line", "start": a, "end": b}})
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<Value> {
    let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect()
}

fn circle(x: f64, y: f64, r: f64) -> Value {
    json!({"op": "add_geometry", "geometry": {"type": "circle", "center": [x, y], "radius": r}})
}

fn saved(
    e: &mut Engine,
    dir: &std::path::Path,
    label: &str,
    ops: Vec<Value>,
    depth: f64,
) -> PathBuf {
    let doc = part(e, label);
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": ops}),
    );
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": depth}, "options": {"end": "blind", "operation": "add"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let file = dir.join(format!("{label}.vola"));
    call(e, "doc.save", json!({"doc": doc, "path": file}));
    call(e, "doc.close", json!({"doc": doc}));
    file
}

impl Bench {
    fn new(name: &str) -> Self {
        let dir = scratch(name);
        let mut parts = Engine::new(0);
        // 100 x 60 x 10, a hole r 5 at (20, 30)
        let mut plate = rect(0.0, 0.0, 100.0, 60.0);
        plate.push(circle(20.0, 30.0, 5.0));
        let plate = saved(&mut parts, &dir, "Plate", plate, 10.0);
        // r 5, 40 long, standing on the origin
        let pin = saved(&mut parts, &dir, "Pin", vec![circle(0.0, 0.0, 5.0)], 40.0);
        // 40 x 30 x 20 from the origin
        let block = saved(&mut parts, &dir, "Block", rect(0.0, 0.0, 40.0, 30.0), 20.0);
        // 100 x 60 x 10, holes r 5 at (20, 30) and (70, 30)
        let mut base = rect(0.0, 0.0, 100.0, 60.0);
        base.extend([circle(20.0, 30.0, 5.0), circle(70.0, 30.0, 5.0)]);
        let base = saved(&mut parts, &dir, "Base", base, 10.0);
        // holes r 5, 50 apart, the first on the origin: 70 x 20 x 10
        let mut link = rect(-10.0, -10.0, 70.0, 20.0);
        link.extend([circle(0.0, 0.0, 5.0), circle(50.0, 0.0, 5.0)]);
        let link = saved(&mut parts, &dir, "Link", link, 10.0);
        let mut e = Engine::new(100_000);
        let info = call(
            &mut e,
            "doc.new",
            json!({"label": "Bench", "assembly": true}),
        );
        let asm = serde_json::from_value(info["id"].clone()).unwrap();
        Self {
            e,
            asm,
            plate,
            pin,
            block,
            link,
            base,
        }
    }

    fn insert(&mut self, file: PathBuf, at: Option<Value>) -> String {
        let mut p = json!({"doc": self.asm, "source": {"path": file}});
        if let Some(at) = at {
            p["placement"] = at;
        }
        let r = call(&mut self.e, "assembly.insert", p);
        r["made"].as_str().unwrap().to_owned()
    }

    fn tree(&mut self) -> Value {
        tree(&mut self.e, self.asm)
    }

    /// What `element` of `component` is, as mates take it.
    fn entity(&mut self, component: &str, element: &str) -> Option<Value> {
        let r = self.e.handle(
            "assembly.entities",
            json!({"doc": self.asm, "refs": [{"component": component, "element": element}]}),
        );
        r.ok().map(|(v, _)| v["entities"][0].clone())
    }

    /// The first element of the component of `form` that `pass` takes.
    fn find(
        &mut self,
        component: &str,
        element: &str,
        form: &str,
        pass: impl Fn(&Value) -> bool,
    ) -> String {
        for i in 1..200 {
            let name = format!("{element}{i}");
            let Some(e) = self.entity(component, &name) else {
                break;
            };
            if e["form"] == form && pass(&e) {
                return name;
            }
        }
        panic!("{component} has no {form} like that");
    }

    fn cylinder(&mut self, component: &str) -> String {
        self.find(component, "Face", "cylinder", |_| true)
    }

    fn cylinder_at(&mut self, component: &str, x: f64, y: f64) -> String {
        self.find(component, "Face", "cylinder", |e| {
            near3(&e["origin"], 0, x) && near3(&e["origin"], 1, y)
        })
    }

    fn top(&mut self, component: &str, z: f64) -> String {
        self.find(component, "Face", "plane", |e| {
            near3(&e["origin"], 2, z) && num(&e["normal"][2]) > 0.5
        })
    }

    fn bottom(&mut self, component: &str, z: f64) -> String {
        self.find(component, "Face", "plane", |e| {
            near3(&e["origin"], 2, z) && num(&e["normal"][2]) < -0.5
        })
    }

    fn mate(
        &mut self,
        kind: &str,
        first: (&str, &str),
        second: (&str, &str),
        extra: Value,
    ) -> (String, Value) {
        let r = call(
            &mut self.e,
            "assembly.mate_create",
            mate_params(json!({"doc": self.asm, "spec": spec(kind, first, second, extra)})),
        );
        (r["made"].as_str().unwrap().to_owned(), r["tree"].clone())
    }

    fn remate(
        &mut self,
        mate: &str,
        kind: &str,
        first: (&str, &str),
        second: (&str, &str),
        extra: Value,
    ) -> Value {
        call(
            &mut self.e,
            "assembly.mate_update",
            mate_params(
                json!({"doc": self.asm, "mate": mate, "spec": spec(kind, first, second, extra)}),
            ),
        )["tree"]
            .clone()
    }

    fn plate_and_pin(&mut self) -> (String, String) {
        let plate = self.plate.clone();
        let pin = self.pin.clone();
        let p = self.insert(plate, None);
        let q = self.insert(pin, Some(placed([70.0, 10.0, 30.0], [0.0, 0.0, 1.0], 0.0)));
        (p, q)
    }
}

fn spec(kind: &str, first: (&str, &str), second: (&str, &str), extra: Value) -> Value {
    let mut s = json!({
        "kind": kind,
        "first": {"component": first.0, "element": first.1},
        "second": {"component": second.0, "element": second.1},
    });
    if let Value::Object(more) = extra {
        for (k, v) in more {
            s[k] = v;
        }
    }
    s
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn near3(v: &Value, i: usize, x: f64) -> bool {
    (num(&v[i]) - x).abs() < 1e-6
}

/// `angle` degrees about `axis`, then `t`.
fn placed(t: [f64; 3], axis: [f64; 3], angle: f64) -> Value {
    let a = angle.to_radians() / 2.0;
    let n = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let s = a.sin() / n;
    json!({"translation": t, "rotation": [axis[0] * s, axis[1] * s, axis[2] * s, a.cos()]})
}

fn comp<'a>(t: &'a Value, name: &str) -> &'a Value {
    t["assembly"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {t}"))
}

fn mate_of<'a>(t: &'a Value, name: &str) -> &'a Value {
    t["assembly"]["mates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {t}"))
}

fn at(t: &Value, name: &str) -> [f64; 3] {
    let v = &comp(t, name)["placement"]["translation"];
    [num(&v[0]), num(&v[1]), num(&v[2])]
}

fn state(t: &Value, mate: &str) -> String {
    mate_of(t, mate)["status"]["state"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// A unit vector of the component, as the assembly has it.
fn turned(t: &Value, name: &str, v: [f64; 3]) -> [f64; 3] {
    let q = &comp(t, name)["placement"]["rotation"];
    let (x, y, z, w) = (num(&q[0]), num(&q[1]), num(&q[2]), num(&q[3]));
    let u = [x, y, z];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let c1 = cross(u, v);
    let c2 = cross(u, c1);
    [
        v[0] + 2.0 * (w * c1[0] + c2[0]),
        v[1] + 2.0 * (w * c1[1] + c2[1]),
        v[2] + 2.0 * (w * c1[2] + c2[2]),
    ]
}

#[test]
fn coincident_faces_land_and_leave_three() {
    let mut b = Bench::new("mate-coincident");
    let (plate, pin) = b.plate_and_pin();
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    let (made, t) = b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    let m = mate_of(&t, &made);
    assert_eq!(m["label"], "Coincident1");
    assert_eq!(m["kind"], "coincident");
    assert_eq!(m["align"], "anti_aligned", "faces against each other");
    assert_eq!(m["status"]["state"], "ok");
    assert!(m["value"].is_null());
    assert!(close(at(&t, &pin)[2], 10.0, 1e-5));
    assert_eq!(comp(&t, &pin)["dof"], 3);
    assert_eq!(
        t["assembly"]["definition"],
        json!({"state": "under", "dof": 3})
    );
    assert_eq!(t["objects"][&made]["kind"]["kind"], "mate");
    assert_eq!(t["undo"][0], "Coincident1");
}

/// A mate is asked for as its tool's call (protocol 4) and answers a
/// verdict per entity, as a feature does; a call that is no mate's is
/// refused.
#[test]
fn a_mate_by_its_call_answers_a_verdict_per_entity() {
    let mut b = Bench::new("mate-call");
    let (plate, pin) = b.plate_and_pin();
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    let params = mate_params(
        json!({"doc": b.asm, "spec": spec("distance", (&plate, &top), (&pin, &foot), json!({"value": 4.0, "expression": "=4"}))}),
    );
    assert_eq!(params["call"]["params"]["distance"], 4.0);
    assert_eq!(params["expressions"]["distance"], "=4");
    let r = call(&mut b.e, "assembly.mate_create", params.clone());
    assert_eq!(
        r["verdicts"]["entities"],
        json!([{"verdict": "ok"}, {"verdict": "ok"}])
    );
    let made = r["made"].as_str().unwrap().to_owned();
    let m = mate_of(&r["tree"], &made);
    assert_eq!(m["kind"], "distance");
    assert!(close(num(&m["value"]), 4.0, 1e-9));
    assert!(close(at(&r["tree"], &pin)[2], 14.0, 1e-5));
    let mut other = params;
    other["call"]["tool"] = "feature.extrude".into();
    let why = refused(&mut b.e, "assembly.mate_create", other);
    assert!(why.contains("not a mate's call"), "{why}");
}

#[test]
fn concentric_and_coincident_leave_the_turn() {
    let mut b = Bench::new("mate-concentric");
    let (plate, pin) = b.plate_and_pin();
    let hole = b.cylinder(&plate);
    let side = b.cylinder(&pin);
    let (_, t) = b.mate("concentric", (&plate, &hole), (&pin, &side), json!({}));
    let [x, y, _] = at(&t, &pin);
    assert!(close(x, 20.0, 1e-5) && close(y, 30.0, 1e-5), "{x} {y}");
    assert_eq!(comp(&t, &pin)["dof"], 2);
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    let (_, t) = b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    assert!(close(at(&t, &pin)[2], 10.0, 1e-5));
    assert_eq!(comp(&t, &pin)["dof"], 1, "it still turns about its axis");
    for m in t["assembly"]["mates"].as_array().unwrap() {
        assert_eq!(m["status"]["state"], "ok");
    }
}

#[test]
fn tangent_round_face_on_a_flat_one() {
    let mut b = Bench::new("mate-tangent");
    let plate = b.plate.clone();
    let pin = b.pin.clone();
    let plate = b.insert(plate, None);
    // the pin lying on the plate: its axis along x
    let roll = b.insert(pin, Some(placed([30.0, 30.0, 40.0], [0.0, 1.0, 0.0], 90.0)));
    let top = b.top(&plate, 10.0);
    let side = b.cylinder(&roll);
    let (made, t) = b.mate("tangent", (&plate, &top), (&roll, &side), json!({}));
    assert_eq!(state(&t, &made), "ok");
    assert!(close(at(&t, &roll)[2], 15.0, 1e-4), "axis 5 above the top");
    // on the other side of the face
    let t = b.remate(
        &made,
        "tangent",
        (&plate, &top),
        (&roll, &side),
        json!({"flip": true}),
    );
    assert!(close(at(&t, &roll)[2], 5.0, 1e-4), "{:?}", at(&t, &roll));
}

#[test]
fn distance_and_its_other_side() {
    let mut b = Bench::new("mate-distance");
    let plate = b.plate.clone();
    let block = b.block.clone();
    let plate = b.insert(plate, None);
    let block = b.insert(
        block,
        Some(placed([10.0, 10.0, 40.0], [0.0, 0.0, 1.0], 0.0)),
    );
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&block, 0.0);
    let (made, t) = b.mate(
        "distance",
        (&plate, &top),
        (&block, &foot),
        json!({"value": 5.0}),
    );
    assert_eq!(mate_of(&t, &made)["label"], "Distance1");
    assert_eq!(mate_of(&t, &made)["value"], 5.0);
    assert!(close(at(&t, &block)[2], 15.0, 1e-4));
    // flipped: 5 below the plate's top
    let t = b.remate(
        &made,
        "distance",
        (&plate, &top),
        (&block, &foot),
        json!({"value": 5.0, "flip": true}),
    );
    assert_eq!(mate_of(&t, &made)["flip"], true);
    assert!(close(at(&t, &block)[2], 5.0, 1e-4));
    assert_eq!(state(&t, &made), "ok");
    assert_eq!(t["undo"][0], "Edit Distance1");
    // a negative distance is refused in the app's words
    let refusal = refused(
        &mut b.e,
        "assembly.mate_create",
        mate_params(
            json!({"doc": b.asm, "spec": spec("distance", (&plate, &top), (&block, &foot), json!({"value": -1.0}))}),
        ),
    );
    assert!(refusal.contains("cannot be negative"), "{refusal}");
}

#[test]
fn parallel_perpendicular_and_angle() {
    let mut b = Bench::new("mate-angles");
    let plate = b.plate.clone();
    let block = b.block.clone();
    let plate = b.insert(plate, None);
    let block = b.insert(
        block,
        Some(placed([10.0, 10.0, 40.0], [1.0, 1.0, 0.0], 20.0)),
    );
    let top = b.top(&plate, 10.0);
    let btop = b.find(&block, "Face", "plane", |e| near3(&e["normal"], 2, 1.0));
    let (made, t) = b.mate("parallel", (&plate, &top), (&block, &btop), json!({}));
    assert!(num(&json!(turned(&t, &block, [0.0, 0.0, 1.0])[2])).abs() > 1.0 - 1e-6);
    assert_eq!(comp(&t, &block)["dof"], 4);
    let t = b.remate(
        &made,
        "angle",
        (&plate, &top),
        (&block, &btop),
        json!({"value": 30.0}),
    );
    let m = mate_of(&t, &made);
    assert_eq!(
        (&m["kind"], &m["label"], &m["value"]),
        (&json!("angle"), &json!("Angle1"), &json!(30.0))
    );
    assert!(close(
        turned(&t, &block, [0.0, 0.0, 1.0])[2],
        30f64.to_radians().cos(),
        1e-5
    ));
    assert_eq!(comp(&t, &block)["dof"], 5);
    let t = b.remate(
        &made,
        "perpendicular",
        (&plate, &top),
        (&block, &btop),
        json!({}),
    );
    assert!(turned(&t, &block, [0.0, 0.0, 1.0])[2].abs() < 1e-5);
    assert_eq!(state(&t, &made), "ok");
    // Parallel does not take two vertices
    let refusal = refused(
        &mut b.e,
        "assembly.mate_create",
        mate_params(
            json!({"doc": b.asm, "spec": spec("parallel", (&plate, "Vertex1"), (&block, "Vertex1"), json!({}))}),
        ),
    );
    assert!(
        refusal.contains("Parallel cannot mate a vertex and a vertex"),
        "{refusal}"
    );
}

#[test]
fn edges_and_vertices_coincide() {
    let mut b = Bench::new("mate-edges");
    let plate = b.plate.clone();
    let block = b.block.clone();
    let plate = b.insert(plate, None);
    let block = b.insert(
        block,
        Some(placed([30.0, 20.0, 25.0], [0.0, 0.0, 1.0], 0.0)),
    );
    // a corner of the block on a corner of the plate
    let corner = b.find(&plate, "Vertex", "point", |e| {
        near3(&e["at"], 0, 100.0) && near3(&e["at"], 1, 60.0) && near3(&e["at"], 2, 10.0)
    });
    let own = b.find(&block, "Vertex", "point", |e| {
        near3(&e["at"], 0, 0.0) && near3(&e["at"], 1, 0.0) && near3(&e["at"], 2, 0.0)
    });
    let (made, t) = b.mate("coincident", (&plate, &corner), (&block, &own), json!({}));
    assert_eq!(state(&t, &made), "ok");
    let [x, y, z] = at(&t, &block);
    assert!(close(x, 100.0, 1e-5) && close(y, 60.0, 1e-5) && close(z, 10.0, 1e-5));
    assert_eq!(comp(&t, &block)["dof"], 3);
    // a straight edge of the block along one of the plate's: collinear
    let along_x = |z: f64| {
        move |e: &Value| {
            near3(&e["origin"], 2, z)
                && near3(&e["origin"], 1, 0.0)
                && num(&e["direction"][0]).abs() > 0.99
        }
    };
    let pe = b.find(&plate, "Edge", "line", along_x(10.0));
    let be = b.find(&block, "Edge", "line", along_x(0.0));
    let (made, t) = b.mate("coincident", (&plate, &pe), (&block, &be), json!({}));
    assert_ne!(state(&t, &made), "broken");
}

/// An edge in a plane, a vertex at a distance from one, an edge parallel or
/// square to a plane (a plane's normal stands square to what lies in it), a
/// vertex at a round edge's centre.
#[test]
fn edges_and_vertices_against_faces() {
    let mut b = Bench::new("mate-against");
    let plate = b.plate.clone();
    let plate = b.insert(plate, None);
    let top = b.top(&plate, 10.0);
    let cases = [
        ("coincident", "Edge", "line", json!({})),
        ("distance", "Vertex", "point", json!({"value": 7.0})),
        ("parallel", "Edge", "line", json!({})),
        ("perpendicular", "Edge", "line", json!({})),
    ];
    for (i, (kind, element, form, extra)) in cases.into_iter().enumerate() {
        let block = b.block.clone();
        let where_ = placed([10.0 + 30.0 * i as f64, 5.0, 50.0], [1.0, 2.0, 3.0], 25.0);
        let c = b.insert(block, Some(where_));
        let name = b.find(&c, element, form, |_| true);
        let (made, t) = b.mate(kind, (&plate, &top), (&c, &name), extra);
        assert_eq!(state(&t, &made), "ok", "{kind}: {}", mate_of(&t, &made));
    }
    // a pin's bottom corner at the hole's top edge's centre: a ball
    let pin = b.pin.clone();
    let pin = b.insert(pin, Some(placed([70.0, 40.0, 30.0], [0.0, 0.0, 1.0], 0.0)));
    let edge = b.find(&plate, "Edge", "circle", |e| near3(&e["centre"], 2, 10.0));
    let foot = b.find(&pin, "Vertex", "point", |_| true);
    let (made, t) = b.mate("concentric", (&plate, &edge), (&pin, &foot), json!({}));
    assert_eq!(state(&t, &made), "ok");
    assert_eq!(comp(&t, &pin)["dof"], 3);
}

#[test]
fn round_edges_coincide_concentric_and_flat() {
    let mut b = Bench::new("mate-round");
    let (plate, pin) = b.plate_and_pin();
    let hole = b.find(&plate, "Edge", "circle", |e| near3(&e["centre"], 2, 10.0));
    let foot = b.find(&pin, "Edge", "circle", |e| near3(&e["centre"], 2, 0.0));
    let (made, t) = b.mate("coincident", (&plate, &hole), (&pin, &foot), json!({}));
    assert_eq!(state(&t, &made), "ok");
    assert!(close(at(&t, &pin)[0], 20.0, 1e-4));
    assert!(close(at(&t, &pin)[2], 10.0, 1e-4));
    assert_eq!(comp(&t, &pin)["dof"], 1);
}

#[test]
fn alignment_is_asked_or_as_they_point() {
    let mut b = Bench::new("mate-align");
    let plate = b.plate.clone();
    let block = b.block.clone();
    let plate = b.insert(plate, None);
    let block = b.insert(
        block,
        Some(placed([10.0, 10.0, 40.0], [0.0, 0.0, 1.0], 0.0)),
    );
    let top = b.top(&plate, 10.0);
    let btop = b.top(&block, 20.0);
    // both point up: aligned when nothing is asked
    let (made, t) = b.mate("coincident", (&plate, &top), (&block, &btop), json!({}));
    assert_eq!(mate_of(&t, &made)["align"], "aligned");
    assert!(turned(&t, &block, [0.0, 0.0, 1.0])[2] > 0.99);
    // asked the other way: the block is turned over
    let t = b.remate(
        &made,
        "coincident",
        (&plate, &top),
        (&block, &btop),
        json!({"align": "anti_aligned"}),
    );
    assert_eq!(mate_of(&t, &made)["align"], "anti_aligned");
    assert!(turned(&t, &block, [0.0, 0.0, 1.0])[2] < -0.99);
    assert_eq!(state(&t, &made), "ok");
}

#[test]
fn lock_holds_them_where_they_are() {
    let mut b = Bench::new("mate-lock");
    let plate = b.plate.clone();
    let block = b.block.clone();
    let plate = b.insert(plate, None);
    let block = b.insert(
        block,
        Some(placed([60.0, 20.0, 30.0], [0.0, 1.0, 0.0], 15.0)),
    );
    let (made, t) = b.mate("lock", (&plate, ""), (&block, ""), json!({}));
    assert_eq!(mate_of(&t, &made)["label"], "Lock1");
    assert_eq!(state(&t, &made), "ok");
    assert_eq!(comp(&t, &block)["dof"], 0);
    let [x, y, z] = at(&t, &block);
    assert!(close(x, 60.0, 1e-5) && close(y, 20.0, 1e-5) && close(z, 30.0, 1e-5));
    assert_eq!(t["assembly"]["definition"], json!({"state": "fully"}));
}

/// The pin's foot grabbed, the pointer's ray at a slant: the foot lands where
/// the ray meets the plate, not short of it.
/// A distance with limits: the block goes where it is put, moves between them,
/// stops at each and is put nowhere past them; without them again it is held
/// where it is.
#[test]
fn a_distance_moves_between_its_limits() {
    let mut b = Bench::new("mate-distance-limits");
    let (plate, block) = (b.plate.clone(), b.block.clone());
    let plate = b.insert(plate, None);
    let up = |z: f64| placed([10.0, 10.0, z], [0.0, 0.0, 1.0], 0.0);
    let block = b.insert(block, Some(up(40.0)));
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&block, 0.0);
    let sides = (
        (block.as_str(), foot.as_str()),
        (plate.as_str(), top.as_str()),
    );
    let limits = json!({"least": 2.0, "most": 30.0});
    let (made, t) = b.mate(
        "distance",
        sides.0,
        sides.1,
        json!({"value": 5.0, "limits": limits}),
    );
    assert!(close(at(&t, &block)[2], 15.0, 1e-6));
    assert_eq!(mate_of(&t, &made)["limits"], limits);
    // it slides across the plate, turns on it and rises: four ways to move
    assert_eq!(comp(&t, &block)["dof"], 4);
    let asm = b.asm;
    for (z, want) in [(25.0, 25.0), (100.0, 40.0), (-50.0, 12.0)] {
        let r = call(
            &mut b.e,
            "assembly.move",
            json!({"doc": asm, "component": block, "placement": up(z)}),
        );
        let t = &r["tree"];
        assert!(close(at(t, &block)[2], want, 1e-5), "{:?}", at(t, &block));
        assert!(close(num(&mate_of(t, &made)["value"]), want - 10.0, 1e-5));
        assert_eq!(state(t, &made), "ok");
    }
    let refusal = refused(
        &mut b.e,
        "assembly.mate_update",
        mate_params(json!({"doc": asm, "mate": made,
            "spec": spec("distance", sides.0, sides.1, json!({"value": 31.0, "limits": limits}))})),
    );
    assert!(refusal.contains("within the limits"), "{refusal}");
    let t = b.remate(&made, "distance", sides.0, sides.1, json!({"value": 2.0}));
    assert!(mate_of(&t, &made)["limits"].is_null());
    assert_eq!(comp(&t, &block)["dof"], 3);
    assert!(close(at(&t, &block)[2], 12.0, 1e-6));
}

/// An angle limited before its hinge is made turns about the hinge once it is;
/// a lone minimum that rises past it, typed or as its variable changes, takes
/// it along; and a saved assembly has it all when opened again.
#[test]
fn an_angle_turns_about_its_hinge_between_its_limits() {
    let mut b = Bench::new("mate-angle-limits");
    let (plate, block) = (b.plate.clone(), b.block.clone());
    let plate = b.insert(plate, None);
    let block = b.insert(block, Some(placed([0.0, 0.0, 30.0], [1.0, 0.0, 0.0], 35.0)));
    let asm = b.asm;
    call(
        &mut b.e,
        "variable.set",
        json!({"doc": asm, "name": "open", "expression": "20"}),
    );
    let (floor, top) = (b.top(&plate, 10.0), b.top(&block, 20.0));
    let sides = (
        (block.as_str(), top.as_str()),
        (plate.as_str(), floor.as_str()),
    );
    let (made, _) = b.mate(
        "angle",
        sides.0,
        sides.1,
        json!({"limits": {"least": [20.0, "=open"]}}),
    );
    for axis in ["@x_axis", "@right_plane"] {
        call(
            &mut b.e,
            "assembly.mate_create",
            json!({"doc": asm, "call": {"tool": "assembly.mate", "version": 4,
                "inputs": {"entities": [{"object": block, "element": axis}, {"object": plate, "element": axis}]},
                "options": {"kind": "coincident"}}}),
        );
    }
    let t = b.tree();
    let about = &mate_of(&t, &made)["limits"]["about"]["direction"];
    assert!(close(num(&about[0]).abs(), 1.0, 1e-9), "{about}");
    assert_eq!(comp(&t, &block)["dof"], 1);
    let value = |t: &Value| num(&mate_of(t, &made)["value"]);
    assert!(close(value(&t), 35.0, 1e-4), "{}", value(&t));
    let r = call(
        &mut b.e,
        "variable.set",
        json!({"doc": asm, "name": "open", "expression": "100"}),
    );
    assert!(close(value(&r), 100.0, 1e-4), "{}", value(&r));
    let t = b.remate(
        &made,
        "angle",
        sides.0,
        sides.1,
        json!({"limits": {"least": 120.0, "most": 150.0}}),
    );
    assert!(close(value(&t), 120.0, 1e-4), "{}", value(&t));
    let file = b.plate.with_file_name("Hinged.volaasm");
    call(&mut b.e, "doc.save", json!({"doc": asm, "path": file}));
    call(&mut b.e, "doc.close", json!({"doc": asm}));
    let again = call(&mut b.e, "doc.open", json!({"path": file}));
    let t = tree(
        &mut b.e,
        serde_json::from_value(again["id"].clone()).unwrap(),
    );
    let l = &mate_of(&t, &made)["limits"];
    assert_eq!((num(&l["least"]), num(&l["most"])), (120.0, 150.0));
    assert!(close(value(&t), 120.0, 1e-4), "{}", value(&t));
}

#[test]
fn a_drag_keeps_the_grabbed_point_under_the_pointer() {
    let mut b = Bench::new("mate-drag");
    let (plate, pin) = b.plate_and_pin();
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    let asm = b.asm;
    let still = placed([0.0; 3], [0.0, 0.0, 1.0], 0.0);
    let (o, d) = ([30.0, 20.0, 110.0], [0.1f64, 0.1, -1.0]);
    call(
        &mut b.e,
        "assembly.move",
        json!({"doc": asm, "component": pin, "placement": still, "phase": "begin"}),
    );
    call(
        &mut b.e,
        "assembly.move",
        json!({"doc": asm, "component": pin, "placement": still, "phase": "update",
               "pull": {"point": [0.0, 0.0, 0.0], "origin": o, "direction": d}}),
    );
    let r = call(
        &mut b.e,
        "assembly.move",
        json!({"doc": asm, "component": pin, "placement": still, "phase": "end"}),
    );
    // where the ray comes down to the plate's top
    let k = (o[2] - 10.0) / -d[2];
    let [x, y, z] = at(&r["tree"], &pin);
    assert!(close(x, o[0] + k * d[0], 1e-3), "{x}");
    assert!(close(y, o[1] + k * d[1], 1e-3), "{y}");
    assert!(close(z, 10.0, 1e-5), "{z}");
}

#[test]
fn fix_float_and_drag() {
    let mut b = Bench::new("mate-fix");
    let (plate, pin) = b.plate_and_pin();
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    let asm = b.asm;
    let to = |x: f64, y: f64, z: f64| placed([x, y, z], [0.0, 0.0, 1.0], 0.0);
    // a drag slides it in the plane, never off it
    let r = call(
        &mut b.e,
        "assembly.move",
        json!({"doc": asm, "component": pin, "placement": to(20.0, 20.0, 50.0)}),
    );
    let [x, y, z] = at(&r["tree"], &pin);
    assert!(
        close(z, 10.0, 1e-4) && close(x, 20.0, 1e-3) && close(y, 20.0, 1e-3),
        "{x} {y} {z}"
    );
    assert_eq!(r["tree"]["undo"][0], "Move Component");
    // a turn is named so (a turn to where it is changes nothing, so makes
    // no step: it turns 30 degrees about the plane's normal)
    let r = call(
        &mut b.e,
        "assembly.move",
        json!({"doc": asm, "component": pin, "placement": placed([20.0, 20.0, 10.0], [0.0, 0.0, 1.0], 30.0), "rotate": true}),
    );
    assert_eq!(r["tree"]["undo"][0], "Rotate Component");
    // a drag in steps is one undo step; cancel puts it back
    let before = at(&r["tree"], &pin);
    let step = |e: &mut Engine, place: Value, phase: &str| {
        call(
            e,
            "assembly.move",
            json!({"doc": asm, "component": pin, "placement": place, "phase": phase}),
        )
    };
    step(&mut b.e, to(30.0, 20.0, 10.0), "begin");
    step(&mut b.e, to(40.0, 25.0, 10.0), "update");
    let r = step(&mut b.e, to(40.0, 25.0, 10.0), "cancel");
    let now = at(&r["tree"], &pin);
    assert!(
        (0..3).all(|i| close(now[i], before[i], 1e-6)),
        "{now:?} {before:?}"
    );
    let undo = r["tree"]["undo"].as_array().unwrap().len();
    step(&mut b.e, to(30.0, 20.0, 10.0), "begin");
    step(&mut b.e, to(40.0, 25.0, 10.0), "update");
    let r = step(&mut b.e, to(40.0, 25.0, 10.0), "end");
    assert_eq!(r["tree"]["undo"].as_array().unwrap().len(), undo + 1);
    assert!(close(at(&r["tree"], &pin)[0], 40.0, 1e-3));
    // fixed, it is fully defined and does not move
    let r = call(
        &mut b.e,
        "assembly.fix",
        json!({"doc": asm, "components": [pin], "fixed": true}),
    );
    assert_eq!(comp(&r["tree"], &pin)["fixed"], true);
    assert_eq!(
        r["tree"]["assembly"]["definition"],
        json!({"state": "fully"})
    );
    let r = call(
        &mut b.e,
        "assembly.move",
        json!({"doc": asm, "component": pin, "placement": to(0.0, 0.0, 0.0)}),
    );
    assert!(close(at(&r["tree"], &pin)[0], 40.0, 1e-3));
    // floated again, and the plate too: nothing fixed still solves
    let r = call(
        &mut b.e,
        "assembly.fix",
        json!({"doc": asm, "components": [pin, plate], "fixed": false}),
    );
    assert_eq!(comp(&r["tree"], &plate)["fixed"], false);
    assert_eq!(r["tree"]["undo"][0], "Float");
    assert_eq!(r["tree"]["assembly"]["definition"]["state"], "under");
    // undo brings the fixes back, and they hold through a solve
    let r = call(&mut b.e, "doc.undo", json!({"doc": asm}));
    assert_eq!(comp(&r, &pin)["fixed"], true);
    assert_eq!(comp(&r, &plate)["fixed"], true);
    let r = call(&mut b.e, "assembly.update", json!({"doc": asm}));
    assert_eq!(comp(&r["tree"], &pin)["fixed"], true);
    let r = call(&mut b.e, "doc.redo", json!({"doc": asm}));
    assert_eq!(comp(&r, &pin)["fixed"], false);
    assert_eq!(comp(&r, &plate)["fixed"], false);
    let r = call(&mut b.e, "assembly.update", json!({"doc": asm}));
    assert_eq!(comp(&r["tree"], &pin)["fixed"], false);
}

#[test]
fn conflicts_over_define_and_repeats_are_redundant() {
    let mut b = Bench::new("mate-conflicts");
    let (plate, pin) = b.plate_and_pin();
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    let (first, _) = b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    let (second, t) = b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    assert_eq!(state(&t, &second), "redundant");
    assert_eq!(t["assembly"]["definition"]["state"], "under");
    let asm = b.asm;
    call(
        &mut b.e,
        "object.delete",
        json!({"doc": asm, "object": second}),
    );
    let (third, t) = b.mate(
        "distance",
        (&plate, &top),
        (&pin, &foot),
        json!({"value": 3.0}),
    );
    let d = &t["assembly"]["definition"];
    assert_eq!(d["state"], "over");
    // the one added over-defines, not the one it fights: that one stays met,
    // the pin where it put it
    assert_eq!(d["mates"], json!([third]));
    assert_eq!(comp(&t, &pin)["over"], true);
    assert_eq!(state(&t, &third), "conflicting");
    assert_eq!(state(&t, &first), "ok");
    assert_eq!(comp(&t, &plate)["over"], false);
    assert!(close(at(&t, &pin)[2], 10.0, 1e-3));
    // suppressed, it no longer conflicts
    let r = call(
        &mut b.e,
        "assembly.mate_suppress",
        json!({"doc": asm, "mates": [third], "suppressed": true}),
    );
    assert_eq!(mate_of(&r["tree"], &third)["suppressed"], true);
    assert_eq!(r["tree"]["assembly"]["definition"]["state"], "under");
    assert_eq!(r["tree"]["undo"][0], "Suppress");
}

/// A component's standard planes, axes and origin, and the assembly's own, mate
/// as faces, edges and vertices do, read back as datums, save and open as they
/// were, and go with the component.
#[test]
fn components_mate_to_planes_axes_and_origins() {
    let mut b = Bench::new("mate-datums");
    let plate = b.plate.clone();
    let block = b.block.clone();
    let plate = b.insert(plate, None);
    let block = b.insert(
        block,
        Some(placed([70.0, 25.0, 30.0], [1.0, 1.0, 0.0], 20.0)),
    );
    let t = b.tree();
    let own = t["assembly"]["name"].as_str().unwrap().to_owned();
    let asm = b.asm;
    let got = call(
        &mut b.e,
        "assembly.entities",
        json!({"doc": asm, "refs": [
            {"component": own, "element": "", "datum": "top_plane"},
            {"component": block, "element": "", "datum": "z_axis"}]}),
    );
    assert_eq!(got["entities"][0]["form"], "plane");
    assert_eq!(got["entities"][0]["normal"], json!([0.0, 0.0, 1.0]));
    assert_eq!(got["entities"][1]["form"], "line");
    let datum = |c: &str, d: &str| json!({"component": c, "element": "", "datum": d});
    let mate = |e: &mut Engine, kind: &str, a: Value, c: Value| {
        call(
            e,
            "assembly.mate_create",
            mate_params(json!({"doc": asm, "spec": {"kind": kind, "first": a, "second": c}})),
        )
    };
    let r = mate(
        &mut b.e,
        "coincident",
        datum(&own, "front_plane"),
        datum(&block, "front_plane"),
    );
    let t = &r["tree"];
    let made = r["made"].as_str().unwrap();
    assert_eq!(mate_of(t, made)["first"]["datum"], "front_plane");
    assert_eq!(mate_of(t, made)["second"]["datum"], "front_plane");
    assert_eq!(state(t, made), "ok");
    assert!(
        close(at(t, &block)[1], 0.0, 1e-5),
        "on the assembly's Front Plane"
    );
    assert_eq!(comp(t, &block)["dof"], 3);
    let top = b.top(&plate, 10.0);
    let r = mate(
        &mut b.e,
        "coincident",
        json!({"component": plate, "element": top}),
        datum(&block, "origin"),
    );
    assert!(
        close(at(&r["tree"], &block)[2], 10.0, 1e-5),
        "its origin on the plate's top"
    );
    assert_eq!(comp(&r["tree"], &block)["dof"], 2);
    let r = mate(
        &mut b.e,
        "coincident",
        datum(&plate, "right_plane"),
        datum(&block, "z_axis"),
    );
    let t = &r["tree"];
    let [x, _, z] = at(t, &block);
    assert!(close(x, 0.0, 1e-5) && close(z, 10.0, 1e-5), "{x} {z}");
    assert_eq!(comp(t, &block)["dof"], 0);
    assert_eq!(t["assembly"]["definition"], json!({"state": "fully"}));
    // the assembly's own planes only: never its faces
    let refusal = refused(
        &mut b.e,
        "assembly.mate_create",
        mate_params(json!({"doc": asm, "spec": {"kind": "coincident",
            "first": {"component": own, "element": "Face1"}, "second": datum(&block, "top_plane")}})),
    );
    assert!(!refusal.is_empty());
    // saved and opened as it was
    let dir = scratch("mate-datums-saved");
    let path = dir.join("Centred.vola");
    let before = b.tree();
    call(&mut b.e, "doc.save", json!({"doc": asm, "path": path}));
    call(&mut b.e, "doc.close", json!({"doc": asm}));
    let info = call(&mut b.e, "doc.open", json!({"path": path}));
    let again: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let t = tree(&mut b.e, again);
    let sides = |t: &Value| -> Vec<(Value, Value)> {
        t["assembly"]["mates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| (m["first"].clone(), m["second"].clone()))
            .collect()
    };
    assert_eq!(sides(&t), sides(&before));
    assert_eq!(t["assembly"]["definition"], json!({"state": "fully"}));
    // they go with the component, and undo brings them back
    let t = call(
        &mut b.e,
        "object.delete",
        json!({"doc": again, "object": block}),
    );
    assert_eq!(t["assembly"]["mates"], json!([]));
    let t = call(&mut b.e, "doc.undo", json!({"doc": again}));
    assert_eq!(t["assembly"]["mates"].as_array().unwrap().len(), 3);
    assert_eq!(t["assembly"]["definition"], json!({"state": "fully"}));
}

#[test]
fn deleting_a_component_takes_its_mates() {
    let mut b = Bench::new("mate-delete");
    let (plate, pin) = b.plate_and_pin();
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    let (made, _) = b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    let asm = b.asm;
    let t = call(
        &mut b.e,
        "object.delete",
        json!({"doc": asm, "object": pin}),
    );
    let names: Vec<&Value> = t["assembly"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["name"])
        .collect();
    assert_eq!(names, [&json!(plate)]);
    assert_eq!(t["assembly"]["mates"], json!([]));
    assert!(t["objects"].get(&made).is_none());
    assert_eq!(t["undo"][0], "Delete Pin");
    let t = call(&mut b.e, "doc.undo", json!({"doc": asm}));
    assert_eq!(t["assembly"]["mates"].as_array().unwrap().len(), 1);
    let t = call(
        &mut b.e,
        "object.delete",
        json!({"doc": asm, "object": plate}),
    );
    assert_eq!(t["assembly"]["mates"], json!([]));
    assert_eq!(t["assembly"]["components"].as_array().unwrap().len(), 1);
}

/// A distance above a face and below it, a tangency on either side of a face,
/// each where the equations put it, met.
#[test]
fn distances_on_either_side() {
    let mut b = Bench::new("mate-sides");
    let plate = b.plate.clone();
    let block = b.block.clone();
    let pin = b.pin.clone();
    let plate = b.insert(plate, None);
    let block = b.insert(
        block,
        Some(placed([10.0, 10.0, 40.0], [0.0, 0.0, 1.0], 0.0)),
    );
    let roll = b.insert(pin, Some(placed([30.0, 45.0, 40.0], [0.0, 1.0, 0.0], 90.0)));
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&block, 0.0);
    let side = b.cylinder(&roll);
    let (made, t) = b.mate(
        "distance",
        (&plate, &top),
        (&block, &foot),
        json!({"value": 6.0}),
    );
    assert!(close(at(&t, &block)[2], 16.0, 1e-5));
    let (rolled, t) = b.mate("tangent", (&plate, &top), (&roll, &side), json!({}));
    assert!(close(at(&t, &roll)[2], 15.0, 1e-5));
    for (flip, z_block, z_roll) in [(true, 4.0, 5.0), (false, 16.0, 15.0)] {
        let t = b.remate(
            &made,
            "distance",
            (&plate, &top),
            (&block, &foot),
            json!({"value": 6.0, "flip": flip}),
        );
        assert!(
            close(at(&t, &block)[2], z_block, 1e-5),
            "{flip}: {:?}",
            at(&t, &block)
        );
        let t = b.remate(
            &rolled,
            "tangent",
            (&plate, &top),
            (&roll, &side),
            json!({"flip": flip}),
        );
        assert!(
            close(at(&t, &roll)[2], z_roll, 1e-5),
            "{flip}: {:?}",
            at(&t, &roll)
        );
        for m in t["assembly"]["mates"].as_array().unwrap() {
            assert_eq!(m["status"]["state"], "ok", "{m}");
        }
    }
}

/// An Angle or a Perpendicular between faces parallel when made has nowhere its
/// equation says to go: the solve starts again from the part turned, and a flap
/// tilts about its hinge.
#[test]
fn an_angle_and_a_square_from_parallel_faces() {
    let mut b = Bench::new("mate-flap");
    let plate = b.plate.clone();
    let block = b.block.clone();
    let plate = b.insert(plate, None);
    let flap = b.insert(
        block.clone(),
        Some(placed([50.0, 20.0, 10.0], [0.0, 0.0, 1.0], 0.0)),
    );
    let top = b.top(&plate, 10.0);
    let hinge = b.find(&flap, "Edge", "line", |e| {
        near3(&e["origin"], 2, 0.0)
            && near3(&e["origin"], 1, 0.0)
            && num(&e["direction"][0]).abs() > 0.99
    });
    b.mate("coincident", (&plate, &top), (&flap, &hinge), json!({}));
    let ftop = b.top(&flap, 20.0);
    let (made, t) = b.mate(
        "angle",
        (&plate, &top),
        (&flap, &ftop),
        json!({"value": 25.0}),
    );
    assert_eq!(state(&t, &made), "ok");
    let up = turned(&t, &flap, [0.0, 0.0, 1.0]);
    assert!(close(up[2].acos().to_degrees(), 25.0, 1e-5), "{up:?}");
    let along = turned(&t, &flap, [1.0, 0.0, 0.0]);
    assert!(close(along[0], 1.0, 1e-6), "about its hinge: {along:?}");
    // its hinge slides and turns in the plate: the angle took its tilt
    assert_eq!(comp(&t, &flap)["dof"], 3);
    let square = b.insert(
        block,
        Some(placed([-50.0, 0.0, 40.0], [0.0, 0.0, 1.0], 0.0)),
    );
    let stop = b.top(&square, 20.0);
    let (made, t) = b.mate("perpendicular", (&plate, &top), (&square, &stop), json!({}));
    assert_eq!(state(&t, &made), "ok");
    assert!(turned(&t, &square, [0.0, 0.0, 1.0])[2].abs() < 1e-6);
}

/// An Angle on faces a Parallel already holds can never be met: it is reported
/// conflicting, never dropped, the Parallel stays met and the block where it put
/// it.
#[test]
fn a_contradicting_angle_is_reported() {
    let mut b = Bench::new("mate-contradict");
    let plate = b.plate.clone();
    let block = b.block.clone();
    let plate = b.insert(plate, None);
    let block = b.insert(
        block,
        Some(placed([10.0, 10.0, 40.0], [1.0, 1.0, 0.0], 20.0)),
    );
    let top = b.top(&plate, 10.0);
    let btop = b.find(&block, "Face", "plane", |e| near3(&e["normal"], 2, 1.0));
    let (parallel, t) = b.mate("parallel", (&plate, &top), (&block, &btop), json!({}));
    let before = comp(&t, &block)["placement"].clone();
    let (angle, t) = b.mate(
        "angle",
        (&plate, &top),
        (&block, &btop),
        json!({"value": 30.0}),
    );
    assert_eq!(
        t["assembly"]["definition"],
        json!({"state": "over", "mates": [angle]})
    );
    assert_eq!(state(&t, &angle), "conflicting");
    assert_eq!(state(&t, &parallel), "ok");
    assert_eq!(comp(&t, &block)["over"], true);
    let after = &comp(&t, &block)["placement"];
    for key in ["translation", "rotation"] {
        for (x, y) in before[key]
            .as_array()
            .unwrap()
            .iter()
            .zip(after[key].as_array().unwrap())
        {
            assert!(close(num(x), num(y), 1e-9), "{before} {after}");
        }
    }
}

/// A pin a third of a degree off its hole's axis and a millimetre aside goes in
/// square, met, and slides along the axis no more than it must.
#[test]
fn near_parallel_axes() {
    let mut b = Bench::new("mate-near");
    let plate = b.plate.clone();
    let pin = b.pin.clone();
    let plate = b.insert(plate, None);
    let pin = b.insert(pin, Some(placed([21.0, 30.5, 10.0], [1.0, 0.4, 0.0], 0.3)));
    let hole = b.cylinder(&plate);
    let side = b.cylinder(&pin);
    let (made, t) = b.mate("concentric", (&plate, &hole), (&pin, &side), json!({}));
    assert_eq!(state(&t, &made), "ok");
    assert!(close(turned(&t, &pin, [0.0, 0.0, 1.0])[2], 1.0, 1e-9));
    let [x, y, z] = at(&t, &pin);
    assert!((x - 20.0).hypot(y - 30.0) < 1e-6, "{x} {y}");
    assert!(close(z, 10.0, 0.1), "{z}");
    assert_eq!(comp(&t, &pin)["dof"], 2);
}

/// A loop closed twice: a link pinned to a base at both ends and sitting on it
/// is fully defined; the second pin holds only the turn the first left, and a
/// Parallel added after holds nothing new.
#[test]
fn a_link_pinned_at_both_ends() {
    let mut b = Bench::new("mate-both-ends");
    let base = b.base.clone();
    let link = b.link.clone();
    let base = b.insert(base, None);
    let link = b.insert(link, Some(placed([25.0, 35.0, 30.0], [0.0, 0.0, 1.0], 8.0)));
    let hole = b.cylinder_at(&base, 20.0, 30.0);
    let near = b.cylinder_at(&link, 0.0, 0.0);
    b.mate("concentric", (&base, &hole), (&link, &near), json!({}));
    let top = b.top(&base, 10.0);
    let under = b.bottom(&link, 0.0);
    b.mate("coincident", (&base, &top), (&link, &under), json!({}));
    let other = b.cylinder_at(&base, 70.0, 30.0);
    let far = b.cylinder_at(&link, 50.0, 0.0);
    let (second, t) = b.mate("concentric", (&base, &other), (&link, &far), json!({}));
    assert_eq!(state(&t, &second), "ok");
    assert_eq!(t["assembly"]["definition"], json!({"state": "fully"}));
    let ltop = b.top(&link, 10.0);
    let (again, t) = b.mate("parallel", (&base, &top), (&link, &ltop), json!({}));
    assert_eq!(state(&t, &again), "redundant");
    assert_eq!(t["assembly"]["definition"], json!({"state": "fully"}));
    let [x, y, z] = at(&t, &link);
    assert!(
        close(x, 20.0, 1e-5) && close(y, 30.0, 1e-5) && close(z, 10.0, 1e-5),
        "{x} {y} {z}"
    );
}

/// Twenty-four links, each pinned to the one before: every mate met, each link
/// as free as a hinge on a hinge in a plane lets it; the assembly itself a turn
/// a link; a drag of the last keeps them met.
#[test]
fn a_chain_of_many_links() {
    let n = 24;
    let mut b = Bench::new("mate-chain");
    let link = b.link.clone();
    let comps: Vec<String> = (0..n)
        .map(|k| {
            let k = k as f64;
            b.insert(
                link.clone(),
                Some(placed(
                    [55.0 * k, 3.0 * k, 12.0 * k],
                    [0.0, 0.0, 1.0],
                    7.0 * k,
                )),
            )
        })
        .collect();
    let far = b.cylinder_at(&comps[0], 50.0, 0.0);
    let near = b.cylinder_at(&comps[0], 0.0, 0.0);
    let top = b.top(&comps[0], 10.0);
    let under = b.bottom(&comps[0], 0.0);
    let mut t = Value::Null;
    for w in comps.windows(2) {
        b.mate("concentric", (&w[0], &far), (&w[1], &near), json!({}));
        t = b
            .mate("coincident", (&w[0], &top), (&w[1], &under), json!({}))
            .1;
    }
    let met = |t: &Value| {
        t["assembly"]["mates"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["status"]["state"] == "ok")
    };
    assert!(met(&t), "{}", t["assembly"]["mates"]);
    let dof: Vec<i64> = comps
        .iter()
        .map(|c| comp(&t, c)["dof"].as_i64().unwrap())
        .collect();
    assert_eq!(dof[..4], [0, 1, 2, 3]);
    assert!(dof[3..].iter().all(|d| *d == 3), "{dof:?}");
    assert_eq!(
        t["assembly"]["definition"],
        json!({"state": "under", "dof": n - 1}),
        "as a whole, a turn a link"
    );
    let asm = b.asm;
    let last = comps.last().unwrap();
    let still = placed([0.0; 3], [0.0, 0.0, 1.0], 0.0);
    call(
        &mut b.e,
        "assembly.move",
        json!({"doc": asm, "component": last, "placement": still, "phase": "begin"}),
    );
    call(
        &mut b.e,
        "assembly.move",
        json!({"doc": asm, "component": last, "placement": still, "phase": "update",
               "pull": {"point": [0.0, 0.0, 5.0], "origin": [300.0, 200.0, 900.0],
                        "direction": [0.1, 0.05, -1.0]}}),
    );
    let r = call(
        &mut b.e,
        "assembly.move",
        json!({"doc": asm, "component": last, "placement": still, "phase": "end"}),
    );
    assert!(met(&r["tree"]), "{}", r["tree"]["assembly"]["mates"]);
}

/// A release's STEP of an assembly: every component, where it is. Read back, the
/// plate 100 x 60 x 10 at the origin, the pin standing 40 on top of it.
#[test]
fn an_assembly_exports_as_step_with_its_components_placed() {
    let mut b = Bench::new("mate-export");
    let plate = b.plate.clone();
    let pin = b.pin.clone();
    b.insert(plate, None);
    b.insert(pin, Some(placed([20.0, 30.0, 10.0], [0.0, 0.0, 1.0], 0.0)));
    let dir = scratch("mate-export-out");
    let path = dir.join("out").join("Hinge.step");
    let asm = b.asm;
    let r = call(
        &mut b.e,
        "part.export",
        json!({"doc": asm, "path": path, "format": "step"}),
    );
    assert_eq!(r["files"], json!([path]));
    assert_eq!(r["bodies"], 2);
    assert!(r["skipped"].is_null(), "{r}");
    let text = std::fs::read_to_string(&path).unwrap();
    for name in ["Bench", "Plate", "Pin"] {
        assert!(text.contains(&format!("'{name}'")), "no product {name}");
    }
    // read as any part reads a STEP file: both bodies, each where it was put
    let mut r = Engine::new(0);
    let back = part(&mut r, "Back");
    let made = call(
        &mut r,
        "feature.create",
        json!({"doc": back, "call": {"tool": "feature.import", "version": 1, "options": {"file": path}}}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    let t = tree(&mut r, back);
    let bodies = t["part"]["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 2, "{}", t["part"]["bodies"]);
    let whole = bounds(&shape(&mut r, back, "Part", "result"));
    let wanted = [[0.0, 0.0, 0.0], [100.0, 60.0, 50.0]];
    for (corner, want) in whole.iter().zip(&wanted) {
        for (x, y) in corner.iter().zip(want) {
            assert!(close(*x, *y, 1e-3), "{whole:?}");
        }
    }
    // a mesh is no export of an assembly
    let refusal = refused(
        &mut b.e,
        "part.export",
        json!({"doc": asm, "path": dir.join("Hinge.stl"), "format": "stl"}),
    );
    assert_eq!(refusal, "An assembly can only be exported as STEP");
    // nothing in it: nothing to write
    let info = call(
        &mut b.e,
        "doc.new",
        json!({"label": "Empty", "assembly": true}),
    );
    let refusal = refused(
        &mut b.e,
        "part.export",
        json!({"doc": info["id"], "path": dir.join("Empty.step"), "format": "step"}),
    );
    assert_eq!(
        refusal,
        "The assembly does not have any components to export yet"
    );
}

/// The PDM's Use Release: the component keeps its name, place and mates and
/// shows the other version; a file that names itself labels it.
#[test]
fn a_component_points_at_another_version_of_its_part() {
    let mut b = Bench::new("mate-replace");
    let dir = scratch("mate-replace-versions");
    let mut parts = Engine::new(0);
    let mut files = vec![];
    for (n, length) in [(1, 40.0), (2, 55.0)] {
        let doc = part(&mut parts, "Pin");
        let made = call(
            &mut parts,
            "sketch.create",
            json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
        );
        let sketch = made["sketch"].as_str().unwrap().to_owned();
        call(
            &mut parts,
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": [circle(0.0, 0.0, 5.0)]}),
        );
        call(
            &mut parts,
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "add"}}}),
        );
        let file = dir.join(format!("v{n}")).join("item.vola");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        call(
            &mut parts,
            "doc.save",
            json!({"doc": doc, "path": file, "keep_name": true, "data": {"file": {"name": "Pin"}}}),
        );
        call(&mut parts, "doc.close", json!({"doc": doc}));
        files.push(file);
    }
    let plate = b.plate.clone();
    let plate = b.insert(plate, None);
    let pin = b.insert(
        files[0].clone(),
        Some(placed([20.0, 30.0, 30.0], [0.0, 0.0, 1.0], 0.0)),
    );
    let t = b.tree();
    assert_eq!(
        comp(&t, &pin)["part"]["label"],
        "Pin",
        "as the file names itself"
    );
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    let asm = b.asm;
    let r = call(
        &mut b.e,
        "assembly.replace",
        json!({"doc": asm, "components": [pin], "source": {"path": files[1]}}),
    );
    let t = &r["tree"];
    assert_eq!(comp(t, &pin)["part"]["path"], json!(files[1]));
    assert_eq!(t["undo"][0], "Replace with Pin");
    assert_eq!(
        state(t, t["assembly"]["mates"][0]["name"].as_str().unwrap()),
        "ok"
    );
    assert!(close(at(t, &pin)[2], 10.0, 1e-5));
    assert_eq!(
        bounds(&shape(&mut b.e, asm, &pin, "result"))[1][2],
        55.0,
        "the other version shows"
    );
    let t = call(&mut b.e, "doc.undo", json!({"doc": asm}));
    assert_eq!(comp(&t, &pin)["part"]["path"], json!(files[0]));
}

/// Every version of an item is a copy of one file and shares its uid: an assembly
/// opened links its component's own file, never another version's.
#[test]
fn a_component_finds_its_own_file_before_a_version_sharing_its_uid() {
    let dir = scratch("mate-own-file");
    let mut parts = Engine::new(0);
    let doc = part(&mut parts, "Pin");
    let made = call(
        &mut parts,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    call(
        &mut parts,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": [circle(0.0, 0.0, 5.0)]}),
    );
    let extrude = call(
        &mut parts,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 40.0}, "options": {"end": "blind", "operation": "add"}}}),
    );
    let feature = extrude["feature"].as_str().unwrap().to_owned();
    let v1 = dir.join("v1").join("item.vola");
    std::fs::create_dir_all(v1.parent().unwrap()).unwrap();
    call(
        &mut parts,
        "doc.save",
        json!({"doc": doc, "path": v1, "keep_name": true, "data": {"file": {"name": "Pin"}}}),
    );
    call(&mut parts, "doc.close", json!({"doc": doc}));
    let v2 = dir.join("v2").join("item.vola");
    std::fs::create_dir_all(v2.parent().unwrap()).unwrap();
    std::fs::copy(&v1, &v2).unwrap();

    let mut e = Engine::new(100_000);
    let info = call(
        &mut e,
        "doc.new",
        json!({"label": "Hinge", "assembly": true}),
    );
    let asm: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let r = call(
        &mut e,
        "assembly.insert",
        json!({"doc": asm, "source": {"path": v1}}),
    );
    let pin = r["made"].as_str().unwrap().to_owned();
    let asm_path = dir.join("Hinge.vola");
    call(&mut e, "doc.save", json!({"doc": asm, "path": asm_path}));
    call(&mut e, "doc.close", json!({"doc": asm}));
    // the other version, open beside it and longer
    let info = call(&mut e, "doc.open", json!({"path": v2}));
    let other: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": other, "feature": feature}),
    );
    let mut spec = got["call"].clone();
    spec["params"]["distance"] = json!(55.0);
    call(
        &mut e,
        "feature.update",
        json!({"doc": other, "feature": feature, "call": spec}),
    );
    call(&mut e, "doc.save", json!({"doc": other}));
    let info = call(&mut e, "doc.open", json!({"path": asm_path}));
    let again: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let t = tree(&mut e, again);
    assert_eq!(comp(&t, &pin)["part"]["path"], json!(v1));
    assert_eq!(bounds(&shape(&mut e, again, &pin, "result"))[1][2], 40.0);
}

/// A part moved next to the assembly is found; one that is gone is named missing
/// and its mates say so.
#[test]
fn a_moved_part_is_found_and_a_lost_one_is_missing() {
    let mut b = Bench::new("mate-moved");
    let (plate, pin) = b.plate_and_pin();
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    let (made, _) = b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    let dir = scratch("mate-moved-assembly");
    let path = dir.join("Hinge.vola");
    let asm = b.asm;
    call(&mut b.e, "doc.save", json!({"doc": asm, "path": path}));
    call(&mut b.e, "doc.close", json!({"doc": asm}));
    // the pin moves next to the assembly; the plate is lost
    let moved = dir.join("Pin.vola");
    std::fs::rename(&b.pin, &moved).unwrap();
    std::fs::remove_file(&b.plate).unwrap();
    let info = call(&mut b.e, "doc.open", json!({"path": path}));
    let again: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let t = tree(&mut b.e, again);
    assert!(
        comp(&t, &pin)["part"]
            .get("missing")
            .is_none_or(|m| m == false)
    );
    assert_eq!(comp(&t, &pin)["part"]["path"], json!(moved));
    assert_eq!(comp(&t, &plate)["part"]["missing"], true);
    assert_eq!(comp(&t, &plate)["part"]["label"], "Plate");
    let m = mate_of(&t, &made);
    assert_eq!(m["status"]["state"], "broken");
    let why = text_of(&m["status"]["message"]).unwrap();
    assert!(why.contains("Plate is missing"), "{why}");
    let refusal = refused(
        &mut b.e,
        "shape.tessellate",
        json!({"doc": again, "object": plate, "element": "result"}),
    );
    assert!(!refusal.is_empty());
}

/// An autosave opens as the assembly, its parts with it, and it can still take
/// parts.
#[test]
fn an_autosave_opens_as_the_assembly_with_its_parts() {
    let mut b = Bench::new("mate-autosave");
    let (plate, pin) = b.plate_and_pin();
    let top = b.top(&plate, 10.0);
    let foot = b.bottom(&pin, 0.0);
    b.mate("coincident", (&plate, &top), (&pin, &foot), json!({}));
    let dir = scratch("mate-autosave-copy");
    let copy = dir.join("Recovery").join("Hinge.vola");
    let asm = b.asm;
    call(
        &mut b.e,
        "doc.save",
        json!({"doc": asm, "path": copy, "copy": true}),
    );
    call(&mut b.e, "doc.close", json!({"doc": asm}));
    let info = call(
        &mut b.e,
        "doc.open",
        json!({"path": copy, "recovered": {"file": null, "label": "Hinge"}}),
    );
    let again: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let t = tree(&mut b.e, again);
    assert!(t["path"].is_null(), "never saved: Save As names one");
    assert_eq!(t["label"], "Hinge");
    for c in t["assembly"]["components"].as_array().unwrap() {
        assert!(c["part"].get("missing").is_none_or(|m| m == false), "{c}");
    }
    assert_eq!(t["assembly"]["mates"].as_array().unwrap().len(), 1);
    let block = b.block.clone();
    let r = call(
        &mut b.e,
        "assembly.insert",
        json!({"doc": again, "source": {"path": block}, "placement": placed([0.0, 0.0, 50.0], [0.0, 0.0, 1.0], 0.0)}),
    );
    assert_eq!(
        r["tree"]["assembly"]["components"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

/// A part moved somewhere the assembly would not look, open in the same engine,
/// is found by its uid. (Open in an engine of its own, the app hands its result
/// over: `a_part_stays_in_its_own_engine_and_its_result_goes_over`.)
#[test]
fn a_moved_part_open_beside_it_is_found_by_its_uid() {
    let mut b = Bench::new("mate-uid");
    let (_, pin) = b.plate_and_pin();
    let dir = scratch("mate-uid-assembly");
    let path = dir.join("asm").join("Hinge.vola");
    let asm = b.asm;
    call(&mut b.e, "doc.save", json!({"doc": asm, "path": path}));
    call(&mut b.e, "doc.close", json!({"doc": asm}));
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let moved = elsewhere.join("Pin.vola");
    std::fs::rename(&b.pin, &moved).unwrap();
    call(&mut b.e, "doc.open", json!({"path": moved}));
    let info = call(&mut b.e, "doc.open", json!({"path": path}));
    let again: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let t = tree(&mut b.e, again);
    let part = &comp(&t, &pin)["part"];
    assert!(part.get("missing").is_none_or(|m| m == false), "{part}");
    assert_eq!(part["path"], json!(moved));
}

/// `part.geometry` of an assembly: its components and mates as
/// they stand, and each body measured where its component puts it, so a mate
/// that moves one moves its numbers.
#[test]
fn an_assemblys_geometry_is_its_bodies_where_they_are() {
    let mut b = Bench::new("assembly-geometry");
    let (plate, block) = (b.plate.clone(), b.block.clone());
    let p = b.insert(plate, None);
    let k = b.insert(block, None);
    let g = call(&mut b.e, "part.geometry", json!({"doc": b.asm}));
    assert_eq!(g["components"][0]["name"], "Plate<1>", "{g}");
    assert_eq!(g["components"][0]["fixed"], true, "{g}");
    assert_eq!(g["components"][1]["fixed"], false, "{g}");
    assert_eq!(g["components"][1]["dof"], 6, "{g}");
    assert_eq!(g["definition"], "under 6", "{g}");
    assert!(g.get("mates").is_none(), "{g}");
    let body = |g: &Value, i: usize| g["bodies"][i].clone();
    assert_eq!(body(&g, 0)["name"], "Plate<1> › Boss-Extrude1", "{g}");
    assert_eq!(body(&g, 1)["name"], "Block<1> › Boss-Extrude1", "{g}");
    assert_eq!(body(&g, 1)["solid"], true);
    assert_eq!(body(&g, 1)["valid"], true);
    assert!((num(&body(&g, 1)["volume"]) - 24000.0).abs() < 1e-6, "{g}");

    // the block's bottom on the plate's top: it stands 10 up, whole, the plate
    // where it was; a Coincident leaves its top where it says
    let top = b.top(&p, 10.0);
    let bottom = b.bottom(&k, 0.0);
    let (_, _) = b.mate("coincident", (&p, &top), (&k, &bottom), json!({}));
    let after = call(&mut b.e, "part.geometry", json!({"doc": b.asm}));
    assert_eq!(after["mates"][0]["kind"], "Coincident", "{after}");
    assert_eq!(after["mates"][0]["state"], "ok", "{after}");
    assert_eq!(
        after["mates"][0]["first"],
        format!("Plate<1> › {top}"),
        "{after}"
    );
    assert_eq!(after["components"][1]["dof"], 3, "{after}");
    assert_eq!(body(&after, 0)["centre"], body(&g, 0)["centre"], "{after}");
    let (low, high) = (&body(&after, 1)["box"][0][2], &body(&after, 1)["box"][1][2]);
    assert!((num(low) - 10.0).abs() < 1e-6, "{after}");
    assert!((num(high) - 30.0).abs() < 1e-6, "{after}");
    assert!((num(&body(&after, 1)["volume"]) - 24000.0).abs() < 1e-6);
    let at = &after["components"][1]["at"];
    assert!((num(&at[2][3]) - 10.0).abs() < 1e-6, "{at}");
    assert!(
        cad_protocol::geometry::problems(&after).is_empty(),
        "{after}"
    );
}

/// The engine's half of the Mate's contract: one of every kind its set (`Picks::ASSEMBLY`)
/// takes, read as a mate takes it (`assembly.entities`): a flat face, a
/// round one, a straight edge, a circular one, a vertex, a component's
/// planes, axes and origin, and a component whole (Lock). A face or an edge
/// of another shape the set offers too: the engine tells what it truly is, and a mate on one it cannot take says why.
#[test]
fn the_mates_set_is_read_kind_by_kind() {
    use cad_tools::{EdgeKind, Element, FaceFacts, FaceKind, Picks, conformance::examples};
    let mut b = Bench::new("mate-set");
    let plate = b.plate.clone();
    let p = b.insert(plate, None);
    let top = b.top(&p, 10.0);
    let hole = b.cylinder(&p);
    let straight = b.find(&p, "Edge", "line", |_| true);
    let circular = b.find(&p, "Edge", "circle", |_| true);
    let mut read = 0;
    for e in examples(Picks::ASSEMBLY) {
        let element = match e {
            Element::Face(FaceFacts {
                kind: Some(FaceKind::Flat),
                ..
            }) => top.clone(),
            Element::Face(FaceFacts {
                kind: Some(FaceKind::Round),
                ..
            }) => hole.clone(),
            Element::Edge(Some(EdgeKind::Straight)) => straight.clone(),
            Element::Edge(Some(EdgeKind::Circular)) => circular.clone(),
            Element::Vertex => "Vertex1".into(),
            Element::Plane => "@front_plane".into(),
            Element::Axis => "@z_axis".into(),
            Element::Point => "@origin".into(),
            Element::Component => String::new(),
            // a plate has no freeform face or edge: what a mate makes of
            // one is the engine's to tell (`recognised`)
            Element::Face(_) | Element::Edge(_) => continue,
            // `vertices` takes a part's sketch points too: an assembly
            // shows no sketch
            Element::SketchPoint { .. } => continue,
            other => panic!("ASSEMBLY offers {other:?}, no mate's pick"),
        };
        // a datum by its token, as a pick names it (`MateRef::from_pick`)
        let r = match element.strip_prefix('@') {
            Some(datum) => json!({"component": p, "datum": datum}),
            None => json!({"component": p, "element": element}),
        };
        let got = call(
            &mut b.e,
            "assembly.entities",
            json!({"doc": b.asm, "refs": [r]}),
        );
        assert!(
            !got["entities"][0].is_null(),
            "{e:?} ({element:?}) is no entity: {got}"
        );
        read += 1;
    }
    assert!(read >= 9, "{read} kinds read");
}
