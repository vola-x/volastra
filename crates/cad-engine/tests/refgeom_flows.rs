//! Reference planes, axes and points as the app's tools drive them:
//! a transaction, the datum made, then
//! updated at every drag step or typed value with the part asked again
//! after each (`app_state::preview_shape`: a plane's build shows the part
//! as it is, `shape.tessellate`'s `result`), committed or taken back, undone
//! and redone, saved and opened; a sketch on a reference plane following
//! it; a pattern about a reference axis, as the showcase's; and what a
//! datum says when what it is placed by moves or goes.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};

fn shape(e: &mut Engine, doc: DocId, object: &str, part: &str) -> Value {
    call(
        e,
        "shape.tessellate",
        json!({"doc": doc, "object": object, "part": part,
               "linear_deflection": 0.1, "angular_deflection": 15.0}),
    )
}

fn faces(v: &Value) -> usize {
    v["faces"].as_array().map_or(0, Vec::len)
}

fn v3(v: &Value) -> [f64; 3] {
    serde_json::from_value(v.clone()).unwrap()
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
}

/// The part's face at `p` (on the part at the bar) whose normal is `n`.
fn face(e: &Engine, doc: DocId, p: [f64; 3], n: [f64; 3]) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut k = 0;
    for b in bodies.iter() {
        for (i, f) in b.shape.topology.faces.iter().enumerate() {
            if f.surface == 0
                && near(f.direction, n)
                && (0..3)
                    .map(|j| (p[j] - f.location[j]) * n[j])
                    .sum::<f64>()
                    .abs()
                    < 1e-9
            {
                return format!("Face{}", k + i + 1);
            }
        }
        k += b.shape.faces.len();
    }
    panic!("no face at {p:?} facing {n:?}")
}

/// A made plane's frame, an axis's origin and direction, a point's place,
/// as the tree lists them; none when it is not listed.
fn listed(e: &mut Engine, doc: DocId, name: &str) -> Option<Value> {
    let t = tree(e, doc);
    for key in ["planes", "axes", "points"] {
        if let Some(x) = t["part"][key]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == name)
        {
            return Some(x.clone());
        }
    }
    None
}

fn plane_origin(e: &mut Engine, doc: DocId, name: &str) -> [f64; 3] {
    v3(&listed(e, doc, name).expect("listed")["frame"][0])
}

fn offset(face: &str, value: f64) -> Value {
    json!({"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "Part", "element": face}]}, "params": {"offset": value}, "options": {"plane_method": "offset"}})
}

fn plane_card(e: &mut Engine, doc: DocId, name: &str) -> Value {
    let t = tree(e, doc);
    status_of(&t, name)
}

#[test]
fn an_offset_planes_tool_follows_every_drag_step_and_is_kept_or_taken_back() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plane tool");
    boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 12.0);
    let top = face(&e, doc, [15.0, 10.0, 12.0], [0.0, 0.0, 1.0]);
    // the tool opens: the plane made on the face picked, its preview the
    // part as it is
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Plane"}),
    );
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": offset(&top, 10.0)}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    let p = made["feature"].as_str().unwrap().to_owned();
    assert_eq!(faces(&shape(&mut e, doc, &p, "result")), 6);
    assert!(near(plane_origin(&mut e, doc, &p), [0.0, 0.0, 22.0]));
    // the handle dragged up, through the face and below it, and a value
    // typed
    for value in [11.5, 18.0, 0.0, -4.25, -30.0, 7.75] {
        let r = call(
            &mut e,
            "feature.update",
            json!({"doc": doc, "feature": p, "call": offset(&top, value)}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
        assert_eq!(faces(&shape(&mut e, doc, &p, "result")), 6);
        assert!(
            near(plane_origin(&mut e, doc, &p), [0.0, 0.0, 12.0 + value]),
            "at {value}"
        );
        // its edit's handle starts on the face it is offset from
        let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": p}));
        assert!(near(v3(&got["anchor"]), [0.0, 0.0, 12.0]), "{got}");
        assert_eq!(got["call"]["params"]["offset"], value);
    }
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    assert_eq!(tree(&mut e, doc)["undo"][0], "Plane");
    // undone: gone from the part's planes; redone: back where it was
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(listed(&mut e, doc, &p).is_none());
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(plane_origin(&mut e, doc, &p), [0.0, 0.0, 19.75]));

    // a second one taken back: nothing of it stays
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Plane"}),
    );
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": p, "element": ""}]}, "params": {"offset": 3.0}, "options": {"plane_method": "offset"}}}),
    );
    let q = made["feature"].as_str().unwrap().to_owned();
    assert!(near(plane_origin(&mut e, doc, &q), [0.0, 0.0, 22.75]));
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    assert!(listed(&mut e, doc, &q).is_none());
    let t = tree(&mut e, doc);
    assert_eq!(t["part"]["planes"].as_array().unwrap().len(), 4);
}

#[test]
fn a_reference_axis_and_point_follow_the_box_they_are_on() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Axis");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 30.0, 20.0);
    let box_of = |length: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "add", "merge": false}});
    let pad = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": box_of(12.0)}),
    )["feature"]
        .as_str()
        .unwrap()
        .to_owned();
    let top = face(&e, doc, [15.0, 10.0, 12.0], [0.0, 0.0, 1.0]);
    let right = face(&e, doc, [30.0, 10.0, 6.0], [1.0, 0.0, 0.0]);
    let axis = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.axis", "version": 1, "inputs": {"planes": [{"object": "Part", "element": top}, {"object": "Part", "element": right}]}, "options": {"axis_method": "two_planes"}}}),
    );
    // its arrow: a point on it and its direction (FreeCAD's frame)
    assert!(near(v3(&axis["anchor"]), [30.0, 0.0, 12.0]), "{axis}");
    assert!(near(v3(&axis["axis"]), [0.0, -1.0, 0.0]), "{axis}");
    let a = axis["feature"].as_str().unwrap().to_owned();
    let point = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.point", "version": 1, "inputs": {"face": [{"object": "Part", "element": top}]}, "options": {"point_method": "face_centre"}}}),
    );
    let pt = point["feature"].as_str().unwrap().to_owned();
    assert!(near(v3(&point["anchor"]), [15.0, 10.0, 12.0]), "{point}");
    // the box made taller: both follow (the axis on the top's edge, the
    // point on the top's centre)
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": pad, "call": box_of(20.0)}),
    );
    let l = listed(&mut e, doc, &a).unwrap();
    assert!(near(v3(&l["origin"]), [30.0, 0.0, 20.0]), "{l}");
    let l = listed(&mut e, doc, &pt).unwrap();
    assert!(near(v3(&l["at"]), [15.0, 10.0, 20.0]), "{l}");
    // its edit opens on the references named as they are now
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": a}));
    assert_eq!(got["call"]["options"]["axis_method"], "two_planes");
    assert_eq!(
        got["call"]["inputs"]["planes"].as_array().unwrap().len(),
        2,
        "{got}"
    );
    assert!(got["lost"].as_array().is_none_or(Vec::is_empty), "{got}");
    // and an edit of it keeps it where its references are
    let again = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": a, "call": got["call"]}),
    );
    assert!(near(v3(&again["anchor"]), [30.0, 0.0, 20.0]), "{again}");
}

#[test]
fn a_datum_whose_reference_goes_says_so_and_comes_back_with_undo() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Lost");
    let pad = boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 12.0);
    let top = face(&e, doc, [15.0, 10.0, 12.0], [0.0, 0.0, 1.0]);
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": offset(&top, 5.0)}),
    );
    let p = made["feature"].as_str().unwrap().to_owned();
    let s = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": p, "element": ""}}),
    );
    let sketch = s["sketch"].as_str().unwrap().to_owned();
    assert!(near(v3(&s["placement"]["origin"]), [0.0, 0.0, 17.0]));
    call(&mut e, "object.delete", json!({"doc": doc, "object": pad}));
    // the plane fails, its card in the kernel's words; it is still listed
    // where it last was, not silently followed
    let card = plane_card(&mut e, doc, &p);
    assert_eq!(card["state"], "error", "{card}");
    assert_eq!(english(&card["summary"]), "missing geometry");
    assert_eq!(
        english(&card["message"]),
        "A selected face or edge no longer exists."
    );
    assert!(near(plane_origin(&mut e, doc, &p), [0.0, 0.0, 17.0]));
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": p}));
    assert_eq!(got["lost"].as_array().unwrap().len(), 1, "{got}");
    // the sketch on it stays where it was, and says why
    let card = plane_card(&mut e, doc, &sketch);
    assert_eq!(card["state"], "error", "{card}");
    let placed = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": sketch}));
    assert!(near(v3(&placed["placement"]["origin"]), [0.0, 0.0, 17.0]));
    // undone, all is well again
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(plane_card(&mut e, doc, &p)["state"], "ok");
    assert_eq!(plane_card(&mut e, doc, &sketch)["state"], "ok");
}

#[test]
fn a_sketch_on_a_reference_plane_follows_it_and_a_part_opens_as_saved() {
    let dir = scratch("refgeom-files");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sketch on plane");
    boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 12.0);
    let top = face(&e, doc, [15.0, 10.0, 12.0], [0.0, 0.0, 1.0]);
    let edge = {
        // the top's front edge, along x
        let bodies = e.docs[&doc].bodies_at_bar().unwrap();
        let t = &bodies.iter().next().unwrap().shape.topology;
        let i = t
            .edges
            .iter()
            .position(|x| {
                x.curve == 0
                    && (x.start[1]).abs() < 1e-9
                    && (x.end[1]).abs() < 1e-9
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
    let p = tilted["feature"].as_str().unwrap().to_owned();
    let s = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": p, "element": ""}}),
    );
    let sketch = s["sketch"].as_str().unwrap().to_owned();
    let frame = listed(&mut e, doc, &p).unwrap()["frame"].clone();
    for (k, key) in ["origin", "x_axis", "y_axis", "normal"].iter().enumerate() {
        assert!(near(v3(&s["placement"][key]), v3(&frame[k])), "{key}");
    }
    // the angle typed again: the sketch turns with the plane
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": p, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "Part", "element": top}, {"object": "Part", "element": edge}]}, "params": {"angle": 60.0}, "options": {"plane_method": "angle"}}}),
    );
    let placed = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": sketch}));
    let n = v3(&placed["placement"]["normal"]);
    let (s60, c60) = 60f64.to_radians().sin_cos();
    assert!(near(n, [0.0, -s60, c60]), "{n:?}");
    // saved and opened: the same planes and the sketch where it was,
    // nothing built to have them
    let path = dir.join("plane.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": path, "data": {}}),
    );
    let before = (
        tree(&mut e, doc)["part"]["planes"].clone(),
        call(&mut e, "sketch.get", json!({"doc": doc, "sketch": sketch}))["placement"].clone(),
    );
    let mut f = Engine::new(100);
    let info = call(&mut f, "doc.open", json!({"path": path}));
    let opened: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let after = (
        tree(&mut f, opened)["part"]["planes"].clone(),
        call(
            &mut f,
            "sketch.get",
            json!({"doc": opened, "sketch": sketch}),
        )["placement"]
            .clone(),
    );
    assert_eq!(before, after);
}

#[test]
fn a_circular_pattern_turns_about_a_reference_axis_and_follows_it() {
    // the showcase's: an axis taken from a hole's circle, a pattern of the
    // hole about it
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Pattern");
    boss(&mut e, doc, -40.0, -40.0, 80.0, 80.0, 10.0);
    let column = boss(&mut e, doc, 15.0, -5.0, 10.0, 10.0, 25.0);
    let axis = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.axis", "version": 1, "inputs": {"planes": [{"object": "XZ_Plane", "element": ""}, {"object": "YZ_Plane", "element": ""}]}, "options": {"axis_method": "two_planes"}}}),
    );
    let a = axis["feature"].as_str().unwrap().to_owned();
    let body = tree(&mut e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == column.as_str())
        .unwrap()["name"]
        .clone();
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.circular_pattern", "version": 1, "inputs": {"bodies": [{"object": body}], "axis": [{"object": a, "element": ""}]}, "params": {"count": 4, "angle": 360.0}, "options": {"of": "bodies", "equal": true}}}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    // a body of its own each copy: the column and three more about Z
    assert_eq!(
        tree(&mut e, doc)["part"]["bodies"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    // its handle turns about the axis's own line
    let pattern = made["feature"].as_str().unwrap().to_owned();
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": pattern}),
    );
    assert_eq!(
        got["call"]["inputs"]["axis"][0]["object"],
        a.as_str(),
        "{got}"
    );
    assert!(near(v3(&got["pivot"]), [0.0; 3]), "{got}");
    // the axis deleted: the pattern fails, saying so, never turning about
    // where the axis was
    call(&mut e, "object.delete", json!({"doc": doc, "object": a}));
    let card = plane_card(&mut e, doc, &pattern);
    assert_eq!(card["state"], "error", "{card}");
}

#[test]
fn references_that_do_not_fit_are_refused_and_nothing_is_made() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Refused");
    boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 12.0);
    let top = face(&e, doc, [15.0, 10.0, 12.0], [0.0, 0.0, 1.0]);
    let before = tree(&mut e, doc)["part"]["features"]
        .as_array()
        .unwrap()
        .len();
    for (spec, words) in [
        (
            json!({"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "Origin001", "element": ""}]}, "options": {"plane_method": "offset"}}),
            "Select one plane or flat face for Offset",
        ),
        (
            json!({"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "Part", "element": top}, {"object": "Origin001", "element": ""}]}, "options": {"plane_method": "tangent"}}),
            "Select a curved face and a vertex on it for Tangent",
        ),
        (
            json!({"tool": "feature.axis", "version": 1, "inputs": {"planes": [{"object": "XY_Plane", "element": ""}, {"object": "XY_Plane", "element": ""}]}, "options": {"axis_method": "two_planes"}}),
            "Those references do not define a position",
        ),
        (
            json!({"tool": "feature.point", "version": 1, "inputs": {"arc": [{"object": "X_Axis", "element": ""}]}, "options": {"point_method": "arc_centre"}}),
            "A circle or an arc",
        ),
        (
            json!({"tool": "feature.axis", "version": 1, "inputs": {"line": [{"object": "Part", "element": "Edge99"}]}, "options": {"axis_method": "line"}}),
            "That edge no longer exists on the part. Select it again.",
        ),
    ] {
        let why = refused(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
        assert_eq!(why, words, "{spec}");
    }
    assert_eq!(
        tree(&mut e, doc)["part"]["features"]
            .as_array()
            .unwrap()
            .len(),
        before,
        "nothing made"
    );
}

/// A plane Parallel Through a Point made now is set out as the plane it is
/// parallel to; one a file has from before that changed keeps the axes it was
/// made with, rebuilt, edited, its method changed and changed back, undone
/// and redone: what is drawn on it stays where it is.
#[test]
fn a_parallel_planes_axes_are_its_planes_and_an_older_ones_stay() {
    use cad_features::Feature;
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Parallel planes");
    boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 12.0);
    let top = face(&e, doc, [15.0, 10.0, 12.0], [0.0, 0.0, 1.0]);
    let side = face(&e, doc, [30.0, 10.0, 6.0], [1.0, 0.0, 0.0]);
    let through = |plane: Value| {
        json!({"tool": "feature.plane", "version": 1,
               "inputs": {"refs": [plane, {"object": "Part", "element": "Vertex1"}]},
               "params": {}, "options": {"plane_method": "parallel_through"}})
    };
    let object = |name: &str| json!({"object": name, "element": ""});
    let on = |face: &str| json!({"object": "Part", "element": face});
    let axes = |e: &mut Engine, name: &str| {
        let f = listed(e, doc, name).expect("listed")["frame"].clone();
        [v3(&f[1]), v3(&f[2]), v3(&f[3])]
    };
    let alike = |a: [[f64; 3]; 3], b: [[f64; 3]; 3]| (0..3).all(|k| near(a[k], b[k]));
    let make = |e: &mut Engine, c: Value| {
        let r = call(e, "feature.create", json!({"doc": doc, "call": c}));
        assert_eq!(r["recompute"]["ok"], true, "{r}");
        r["feature"].as_str().unwrap().to_owned()
    };
    // beside an offset from the same plane or face: the same axes
    for plane in [
        object("XY_Plane"),
        object("XZ_Plane"),
        object("YZ_Plane"),
        on(&top),
        on(&side),
    ] {
        let a = make(&mut e, through(plane.clone()));
        let mut c = offset("", 10.0);
        c["inputs"]["refs"] = json!([plane]);
        let b = make(&mut e, c);
        assert!(alike(axes(&mut e, &a), axes(&mut e, &b)), "{a} and {b}");
    }

    // one from an older file, which says nothing of its axes
    let old = make(&mut e, through(object("YZ_Plane")));
    {
        let d = e.docs.get_mut(&doc).unwrap();
        let id = d.model.doc.by_name(&old).unwrap().id;
        d.model
            .outside(|m| {
                m.set(id, |o| {
                    if let Feature::Datum(x) = &mut o.data {
                        x.axes = None;
                    }
                })
            })
            .unwrap();
        d.rebuild(&cad_occt::Cancel::new());
    }
    let turned = [[0.0, -1.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]];
    assert!(alike(axes(&mut e, &old), turned));
    let update = |e: &mut Engine, c: Value| {
        let r = call(
            e,
            "feature.update",
            json!({"doc": doc, "feature": old, "call": c}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
    };
    // edited: the same call, then its method changed and changed back
    update(&mut e, through(object("YZ_Plane")));
    assert!(alike(axes(&mut e, &old), turned));
    update(&mut e, offset(&side, 5.0));
    let mut away = turned;
    (away[0], away[1]) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    assert!(alike(axes(&mut e, &old), away));
    update(&mut e, through(object("YZ_Plane")));
    assert!(alike(axes(&mut e, &old), turned));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(alike(axes(&mut e, &old), away));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(alike(axes(&mut e, &old), turned));

    // one placed another way made Parallel Through a Point is set out as its
    // plane
    let other = make(&mut e, offset(&side, 5.0));
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": other, "call": through(object("YZ_Plane"))}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert!(alike(axes(&mut e, &other), away));
}
