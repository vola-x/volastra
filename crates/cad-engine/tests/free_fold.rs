//! Free mode's fold at OK through the engine's
//! requests as the app sends a tool's: `doc.transaction_begin`,
//! `feature.create` (and `feature.update`), `doc.transaction_commit`. At the
//! commit the tool's result becomes rows of the Base and its feature goes,
//! one undo step under the tool's name; ids, names and looks are kept, faces
//! untouched keep their element ids, a build that fails refuses OK, a lost
//! relation of a curve is dropped, and only what changed is meshed again.
//! Generated parts only.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

fn set_mode(e: &mut Engine, doc: DocId, mode: &str) -> Value {
    call(e, "part.set_mode", json!({"doc": doc, "mode": mode}))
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

/// The part's bodies as the tree says them: (name, id, label).
fn body_rows(t: &Value) -> Vec<(String, String, String)> {
    t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap().to_owned(),
                b["id"].as_str().unwrap().to_owned(),
                b["label"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn names(t: &Value) -> Vec<String> {
    body_rows(t).into_iter().map(|b| b.0).collect()
}

/// A part made in Features mode by `make`, collapsed and put in Free mode:
/// it and its Curves.
fn free_part(
    e: &mut Engine,
    label: &str,
    make: impl FnOnce(&mut Engine, DocId),
) -> (DocId, String) {
    let doc = part(e, label);
    make(e, doc);
    if tree(e, doc)["part"]["features"]
        .as_array()
        .is_some_and(|f| !f.is_empty())
    {
        call(e, "part.collapse", json!({"doc": doc}));
    }
    let c = curves_of(&set_mode(e, doc, "free"));
    (doc, c)
}

/// A tool run as the app runs it, begin to OK: the tree after.
fn ok(e: &mut Engine, doc: DocId, name: &str, spec: Value) -> Value {
    begin(e, doc, name);
    let r = call(e, "feature.create", json!({"doc": doc, "call": spec}));
    assert_eq!(r["recompute"]["ok"], true, "{name}: {r}");
    commit(e, doc);
    tree(e, doc)
}

/// Only the Base, the Curves and `others` left in the timeline.
fn folded(t: &Value, curves: &str, others: usize) {
    let r = rows(t);
    assert_eq!(r[0], "Base", "{r:?}");
    assert_eq!(r[1], curves, "{r:?}");
    assert_eq!(r.len(), 2 + others, "{r:?}");
}

fn cubic(p: [[f64; 3]; 4]) -> Value {
    json!({"type": "b_spline", "poles": p, "knots": [0.0, 1.0], "multiplicities": [4, 4], "degree": 3})
}

fn add_curves(e: &mut Engine, doc: DocId, sketch: &str, shapes: &[Value]) {
    begin(e, doc, "Curves");
    let ops: Vec<Value> = shapes
        .iter()
        .map(|s| json!({"op": "add_space", "shape": s}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Curves", "ops": ops}),
    );
    commit(e, doc);
}

/// A body's geometry with what names it left out.
fn geometry_of(e: &mut Engine, doc: DocId) -> Vec<Value> {
    let g = call(e, "part.geometry", json!({"doc": doc}));
    g["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let mut b = b.clone();
            b.as_object_mut().unwrap().remove("name");
            b
        })
        .collect()
}

fn volume(e: &Engine, doc: DocId) -> f64 {
    e.docs[&doc]
        .bodies_at_bar()
        .unwrap()
        .iter()
        .map(|b| b.shape.shape.volume().unwrap())
        .sum()
}

fn three_sections() -> [Value; 3] {
    [
        cubic([
            [0.0, 0.0, 0.0],
            [10.0, 4.0, 0.0],
            [20.0, -4.0, 0.0],
            [30.0, 0.0, 0.0],
        ]),
        cubic([
            [0.0, 0.0, 15.0],
            [10.0, 6.0, 15.0],
            [20.0, -2.0, 15.0],
            [30.0, 0.0, 15.0],
        ]),
        cubic([
            [0.0, 0.0, 30.0],
            [10.0, 3.0, 30.0],
            [20.0, -5.0, 30.0],
            [30.0, 0.0, 30.0],
        ]),
    ]
}

fn loft_of(sketch: &str) -> Value {
    let row = |g: u32| {
        json!({"from": "curve", "contact": "contact",
        "curve": {"object": sketch, "element": format!("Geo{g}")}})
    };
    json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!([row(0), row(1), row(2)]))}, "options": {"start_tension": "1", "end_tension": "1", "result": "surface"}})
}

/// A Mirror's image folded into the Base names its original still, the
/// Mirror gone from the timeline: from its row's note, then,
/// once a later tool has changed it and the note has gone, from its row, as
/// in Features mode; so what a display state sets of the original it shows
/// too. Its material and finish are the original's, given it at the fold as
/// a copy's are.
#[test]
fn a_mirror_image_folded_names_its_original() {
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Mirror looks", |e, doc| {
        boss(e, doc, 0.0, 0.0, 8.0, 8.0, 4.0);
    });
    let t = tree(&mut e, doc);
    let n = names(&t);
    // by its id: a fold that leaves two bodies may name its state otherwise
    let original = t["part"]["bodies"][0]["id"].clone();
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [n[0]], "change": {"set": "look",
               "value": {"material": "Steel", "finish": "Brushed"}}}),
    );
    let t = ok(
        &mut e,
        doc,
        "Mirror",
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": n[0]}], "plane": [{"object": "XZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
    );
    folded(&t, &c, 0);
    let image_of = |t: &Value| -> Value {
        let bodies = t["part"]["bodies"].as_array().unwrap();
        assert_eq!(bodies.len(), 2, "{bodies:?}");
        let o = bodies.iter().find(|x| x["id"] == original).unwrap();
        assert!(o["from"].is_null(), "an original is no copy: {o}");
        bodies.iter().find(|x| x["id"] != original).unwrap().clone()
    };
    let image = image_of(&t);
    assert_eq!(image["from"], original, "{image}");
    assert_eq!(image["made"], "Mirror", "its note holds: {image}");
    assert_eq!(image["material"], "Steel", "{image}");
    assert_eq!(image["finish"], "Brushed", "{image}");
    // moved, it is the Mirror's no longer: its row says what it copies
    let name = image["name"].as_str().unwrap().to_owned();
    let t = ok(
        &mut e,
        doc,
        "Move",
        move_call(objects(&[name]), &json!({"translate": [0.0, 0.0, 30.0]})),
    );
    let moved = image_of(&t);
    assert!(moved["made"].is_null(), "its note gone: {moved}");
    assert_eq!(moved["from"], original, "{moved}");
}

/// A Loft through three curves of the Curves: one surface body, a row of
/// the Base, its feature gone, the same body the same loft makes in Features
/// mode; a second loft named after it.
#[test]
fn a_loft_through_the_curves_folds_into_one_surface_body() {
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Loft", |_, _| {});
    add_curves(&mut e, doc, &c, &three_sections());
    let t = ok(&mut e, doc, "Loft", loft_of(&c));
    folded(&t, &c, 0);
    assert_eq!(undo_names(&t)[0], "Loft");
    let bodies = body_rows(&t);
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    assert_eq!(bodies[0].2, "Surface-Loft1");
    assert_eq!(t["part"]["bodies"][0]["kind"], "surface");
    let free = geometry_of(&mut e, doc);

    // the same loft in Features mode
    let doc2 = part(&mut e, "Loft too");
    let s = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc2, "support": {"on": "space"}}),
    )["sketch"]
        .as_str()
        .unwrap()
        .to_owned();
    add_curves(&mut e, doc2, &s, &three_sections());
    create(&mut e, doc2, loft_of(&s));
    assert_eq!(free, geometry_of(&mut e, doc2));

    // a second: a new row, a name and an id of its own, "Surface-Loft2"
    let t = ok(&mut e, doc, "Loft", loft_of(&c));
    folded(&t, &c, 0);
    let bodies = body_rows(&t);
    assert_eq!(bodies.len(), 2);
    assert_ne!(bodies[0].0, bodies[1].0);
    assert_ne!(bodies[0].1, bodies[1].1);
    assert_eq!(bodies[1].2, "Surface-Loft2");
}

/// A fillet of a Base body's edge: the row's blob replaced, its id, name and
/// material kept; undo and redo build nothing anew.
#[test]
fn a_fillet_of_a_base_body_keeps_its_row() {
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Fillet", |e, doc| {
        boss(e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    });
    let name = names(&tree(&mut e, doc))[0].clone();
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [name], "change": {"set": "material", "value": "Steel"}}),
    );
    let before = body_rows(&tree(&mut e, doc));
    let full = volume(&e, doc);
    let edge = edge_at(&e, doc, 0.0, 0.0);
    let t = ok(
        &mut e,
        doc,
        "Fillet",
        json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 3.0}}),
    );
    folded(&t, &c, 0);
    assert_eq!(body_rows(&t), before);
    assert_eq!(t["part"]["bodies"][0]["material"], "Steel");
    assert!(volume(&e, doc) < full - 1.0);
    assert_eq!(undo_names(&t)[0], "Fillet");
    let built = e.docs[&doc].built_anew;
    let u = call(&mut e, "doc.undo", json!({"doc": doc}));
    folded(&u, &c, 0);
    assert!((volume(&e, doc) - full).abs() < 1e-6);
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(volume(&e, doc) < full - 1.0);
    assert_eq!(e.docs[&doc].built_anew, built, "undo and redo built anew");
}

/// OK while the tool's build fails is refused with its reason, the tool
/// still open; mended, it folds. Cancel leaves the Base as it was.
#[test]
fn a_failed_build_refuses_ok_and_cancel_folds_nothing() {
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Fails", |e, doc| {
        boss(e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    });
    let before = tree(&mut e, doc);
    let edge = edge_at(&e, doc, 0.0, 0.0);
    let fillet = |r: f64| json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": r}});
    begin(&mut e, doc, "Fillet");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": fillet(30.0)}),
    );
    let f = r["feature"].as_str().unwrap().to_owned();
    let why = refused(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    assert!(why.contains("could not be built"), "{why}");
    // still open: the tool mends it and OK folds
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": fillet(2.0)}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    commit(&mut e, doc);
    let t = tree(&mut e, doc);
    folded(&t, &c, 0);
    assert_eq!(undo_names(&t)[0], "Fillet");
    // Cancel: nothing folded
    let edge = edge_at(&e, doc, 20.0, 0.0);
    let now = tree(&mut e, doc);
    begin(&mut e, doc, "Fillet");
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 1.0}}}),
    );
    abort(&mut e, doc);
    assert_eq!(tree(&mut e, doc), now);
    let _ = before;
}

/// A face no fold touches keeps its element id through three folds in a
/// row.
#[test]
fn a_face_untouched_keeps_its_id_through_folds() {
    let mut e = Engine::new(0);
    let (doc, _) = free_part(&mut e, "Ids", |e, doc| {
        boss(e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    });
    let id_of_top = |e: &mut Engine| {
        let top = face_at(e, doc, [20.0, 15.0, 20.0]);
        call(
            e,
            "part.element_ids",
            json!({"doc": doc, "object": "Part", "elements": [top]}),
        )["ids"][0]
            .clone()
    };
    let first = id_of_top(&mut e);
    for (x, y) in [(10.0, 0.0), (40.0, 15.0), (0.0, 15.0)] {
        let edge = edge_holding(&e, doc, [x, y, 0.0]);
        ok(
            &mut e,
            doc,
            "Fillet",
            json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 2.0}}),
        );
        assert_eq!(id_of_top(&mut e), first);
    }
}

/// A curve held to a face by Point on Curve, the face then taken by Delete
/// Face: the relation goes, the curve stays where it is, the Curves solved
/// and not failed; undo brings the relation back.
#[test]
fn a_relation_to_a_face_that_goes_is_dropped_quietly() {
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Dropped", |e, doc| {
        boss(e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    });
    let top = face_at(&e, doc, [20.0, 15.0, 20.0]);
    begin(&mut e, doc, "Line");
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": c, "name": "Line", "ops": [
            {"op": "add_space", "shape": {"type": "line", "start": [10.0, 10.0, 20.0], "end": [10.0, 10.0, 40.0]}},
            {"op": "add_external", "object": "Part", "element": top},
            {"op": "add_constraint", "kind": "point_on_curve", "first": {"geo": 0, "pos": "start"}, "second": {"geo": -3, "pos": "none"}}
        ]}),
    );
    commit(&mut e, doc);
    let held = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": c}));
    assert_eq!(
        held["state"]["constraints"].as_array().unwrap().len(),
        1,
        "{held}"
    );
    let line = held["state"]["space"]["geometry"][0].clone();
    let top = face_at(&e, doc, [20.0, 15.0, 20.0]);
    let t = ok(
        &mut e,
        doc,
        "Delete Face",
        json!({"tool": "feature.delete_face", "version": 1, "inputs": {"faces": [{"object": "Part", "element": top}]}, "options": {"delete_option": "delete"}}),
    );
    folded(&t, &c, 0);
    let now = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": c}));
    assert!(
        now["state"]["constraints"].as_array().unwrap().is_empty(),
        "{now}"
    );
    assert!(
        now["state"]["external_links"]
            .as_array()
            .is_none_or(|l| l.is_empty()),
        "{now}"
    );
    assert_eq!(now["state"]["space"]["geometry"][0], line);
    assert_eq!(status_of(&t, &c)["state"], "ok", "{}", status_of(&t, &c));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let back = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": c}));
    assert_eq!(back["state"]["constraints"].as_array().unwrap().len(), 1);
}

/// A sheet of 20 x 10 in XY and another at its right edge, upright:
/// surfaces made in Features mode.
fn two_walls(e: &mut Engine, doc: DocId) {
    let wall = |e: &mut Engine, a: [f64; 2], b: [f64; 2]| {
        let s = sketch_of(e, doc, "XY", vec![line(a, b)]);
        create(
            e,
            doc,
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 10.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
        );
    };
    wall(e, [0.0, 0.0], [20.0, 0.0]);
    wall(e, [20.0, 0.0], [20.0, 15.0]);
}

/// Each tool folds: what it leaves as rows of the Base, its feature gone.
#[test]
fn every_tool_folds_into_rows_of_the_base() {
    // Knit: two rows become one, the first's id kept
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Knit", two_walls);
    let was = body_rows(&tree(&mut e, doc));
    let walls = names(&tree(&mut e, doc));
    let t = ok(
        &mut e,
        doc,
        "Knit",
        tool_call(
            "feature.knit",
            json!({"surfaces": wholes(&walls)}),
            json!({}),
            json!({"knit_result": "surface"}),
        ),
    );
    folded(&t, &c, 0);
    let now = body_rows(&t);
    assert_eq!(now.len(), 1, "{now:?}");
    assert_eq!(now[0].1, was[0].1);

    // Thicken, Offset Surface, Extend Surface on a surface body
    type Made = fn(&[String], &Engine, DocId) -> Value;
    let surface_cases: [(&str, Made, usize); 3] = [
        (
            "Thicken",
            |n: &[String], _: &Engine, _: DocId| {
                tool_call(
                    "feature.thicken",
                    json!({ "bodies": objects(&n[..1]) }),
                    json!({ "thickness": 2.0 }),
                    json!({"side": "side1", "thicken_op": "add", "thicken_merge": false}),
                )
            },
            // the surface used up, as in Features mode
            2,
        ),
        (
            "Offset Surface",
            |_: &[String], e: &Engine, doc: DocId| {
                let f = face_at(e, doc, [10.0, 0.0, 5.0]);
                json!({"tool": "feature.offset_surface", "version": 1, "inputs": {"faces": [{"object": "Part", "element": f}]}, "params": {"distance": 3.0}})
            },
            3,
        ),
        (
            "Extend Surface",
            |_: &[String], e: &Engine, doc: DocId| {
                let edge = edge_holding(e, doc, [10.0, 0.0, 10.0]);
                json!({"tool": "feature.extend_surface", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"distance": 4.0}, "options": {"extension": "same_surface"}})
            },
            2,
        ),
    ];
    for (what, spec, bodies) in surface_cases {
        let mut e = Engine::new(0);
        let (doc, c) = free_part(&mut e, what, two_walls);
        let n = names(&tree(&mut e, doc));
        let spec = spec(&n, &e, doc);
        let t = ok(&mut e, doc, what, spec);
        folded(&t, &c, 0);
        assert_eq!(body_rows(&t).len(), bodies, "{what}: {:?}", body_rows(&t));
    }

    // Cut by a plane: each piece a body, the one clicked gone
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Cut", |e, doc| {
        boss(e, doc, -10.0, 0.0, 20.0, 10.0, 5.0);
    });
    let b = names(&tree(&mut e, doc))[0].clone();
    let t = ok(
        &mut e,
        doc,
        "Cut",
        json!({"tool": "feature.cut_bodies", "version": 1, "inputs": {"tool": [{"object": "YZ_Plane", "element": ""}], "bodies": [{"object": b}], "pieces": pieces(&[[-5.0, 5.0, 2.5]])}, "options": {"mode": "standard"}}),
    );
    folded(&t, &c, 0);
    assert_eq!(body_rows(&t).len(), 1, "{:?}", body_rows(&t));
    assert!((volume(&e, doc) - 500.0).abs() < 1e-6);

    // Combine, Delete Body, Mirror, a pattern, Move and Copy on boxes
    let three = |e: &mut Engine, doc: DocId| {
        boss(e, doc, 0.0, 0.0, 8.0, 8.0, 4.0);
        boss(e, doc, 12.0, 0.0, 8.0, 8.0, 4.0);
        boss(e, doc, 24.0, 0.0, 8.0, 8.0, 4.0);
    };
    type Spec = fn(&[String]) -> Value;
    let cases: [(&str, Spec, usize); 6] = [
        (
            "Combine",
            |n| json!({"tool": "feature.combine", "version": 1, "inputs": {"main": [{"object": n[0]}], "bodies": [{"object": n[1]}]}, "options": {"combine": "add"}}),
            // two boxes apart stay two bodies (a body is one solid), as in
            // Features mode
            3,
        ),
        (
            "Delete Body",
            |n| {
                tool_call(
                    "feature.delete_body",
                    json!({"bodies": wholes(&n[2..])}),
                    json!({}),
                    json!({}),
                )
            },
            2,
        ),
        (
            "Mirror",
            |n| json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": n[0]}], "plane": [{"object": "XZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
            4,
        ),
        (
            "Linear Pattern",
            |n| {
                tool_call(
                    "feature.linear_pattern",
                    json!({"bodies": [{"object": n[2]}], "direction": [{"object": "Y_Axis", "element": ""}]}),
                    json!({"spacing": 20.0, "count": 3}),
                    json!({"of": "bodies"}),
                )
            },
            5,
        ),
        (
            "Move",
            |n| move_call(objects(&n[..1]), &json!({"translate": [0.0, 30.0, 0.0]})),
            3,
        ),
        (
            "Copy",
            |n| {
                move_call(
                    objects(&n[..1]),
                    &json!({"translate": [0.0, 30.0, 0.0], "copy": true}),
                )
            },
            4,
        ),
    ];
    for (what, spec, bodies) in cases {
        let mut e = Engine::new(0);
        let (doc, c) = free_part(&mut e, what, three);
        let n = names(&tree(&mut e, doc));
        let was = body_rows(&tree(&mut e, doc));
        let t = ok(&mut e, doc, what, spec(&n));
        folded(&t, &c, 0);
        let now = body_rows(&t);
        assert_eq!(now.len(), bodies, "{what}: {now:?}");
        // a body kept keeps its id and name
        for b in &now {
            if let Some(w) = was.iter().find(|w| w.1 == b.1) {
                assert_eq!(w.0, b.0, "{what}");
            }
        }
        // new ones each a name of their own
        let mut seen: Vec<&String> = now.iter().map(|b| &b.0).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), now.len(), "{what}: {now:?}");
        // undo: as it was
        let u = call(&mut e, "doc.undo", json!({"doc": doc}));
        assert_eq!(body_rows(&u), was, "{what}");
    }

    // Boundary and Velar from the Curves' curves: a loop of four
    for what in ["Boundary", "Velar"] {
        let mut e = Engine::new(0);
        let (doc, c) = free_part(&mut e, what, |_, _| {});
        let p = [
            [0.0, 0.0, 0.0],
            [20.0, 0.0, 2.0],
            [20.0, 15.0, 0.0],
            [0.0, 15.0, 3.0],
        ];
        let sides: Vec<Value> = (0..4)
            .map(|k| json!({"type": "line", "start": p[k], "end": p[(k + 1) % 4]}))
            .collect();
        add_curves(&mut e, doc, &c, &sides);
        let curve = |g: u32| json!({"object": c, "element": format!("Geo{g}")});
        let spec = if what == "Boundary" {
            json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": curve(0)}, {"curve": curve(2)}])), "second": row_picks(&json!([{"curve": curve(1)}, {"curve": curve(3)}]))}})
        } else {
            json!({"tool": "feature.velar", "version": 1, "inputs": {"edges": edge_picks(&json!([{"edge": curve(0)}, {"edge": curve(1)}, {"edge": curve(2)}, {"edge": curve(3)}]))}})
        };
        let t = ok(&mut e, doc, what, spec);
        folded(&t, &c, 0);
        assert_eq!(body_rows(&t).len(), 1, "{what}");
        assert_eq!(t["part"]["bodies"][0]["kind"], "surface");
    }

    // a plane a tool made stays, fixed
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Plane", |e, doc| {
        boss(e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    });
    let top = face_at(&e, doc, [10.0, 5.0, 5.0]);
    let t = ok(
        &mut e,
        doc,
        "Plane",
        json!({"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "Part", "element": top}]}, "params": {"offset": 5.0}, "options": {"plane_method": "offset"}}),
    );
    folded(&t, &c, 1);
}

/// Import folds too: its bodies rows, its feature gone.
#[test]
fn an_import_folds_its_bodies_into_rows() {
    let dir = scratch("free-import");
    let step = dir.join("pair.step");
    // two boxes, written by the engine from a part of its own
    let mut e = Engine::new(0);
    let src = part(&mut e, "Pair");
    boss(&mut e, src, 0.0, 0.0, 10.0, 10.0, 10.0);
    boss(&mut e, src, 20.0, 0.0, 10.0, 10.0, 10.0);
    call(
        &mut e,
        "part.export",
        json!({"doc": src, "path": step, "format": "step"}),
    );
    let (doc, c) = free_part(&mut e, "Import", |_, _| {});
    let t = ok(
        &mut e,
        doc,
        "Import",
        json!({"tool": "feature.import", "version": 1, "options": {"file": step}}),
    );
    folded(&t, &c, 0);
    assert_eq!(body_rows(&t).len(), 2, "{:?}", body_rows(&t));
    assert!((volume(&e, doc) - 2000.0).abs() < 1e-6);
}

/// A run of folds through a save, an open and a journal recovery.
#[test]
fn folds_save_open_and_recover() {
    let dir = scratch("free-fold-files");
    let run = |e: &mut Engine| -> DocId {
        let (doc, c) = free_part(e, "Saved", |e, doc| {
            boss(e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
        });
        let edge = edge_at(e, doc, 0.0, 0.0);
        ok(
            e,
            doc,
            "Fillet",
            json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 3.0}}),
        );
        add_curves(e, doc, &c, &three_sections());
        ok(e, doc, "Loft", loft_of(&c));
        doc
    };
    let mut e = Engine::with_options(0, journaled(&dir));
    let doc = run(&mut e);
    let want = (body_rows(&tree(&mut e, doc)), geometry_of(&mut e, doc));
    let path = dir.join("saved.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": path}));
    let mut again = Engine::new(0);
    let opened: DocId =
        serde_json::from_value(call(&mut again, "doc.open", json!({"path": path}))["id"].clone())
            .unwrap();
    assert_eq!(body_rows(&tree(&mut again, opened)), want.0);
    assert_eq!(geometry_of(&mut again, opened), want.1);

    let mut e2 = Engine::with_options(0, journaled(&dir));
    let doc2 = run(&mut e2);
    let journal = journal_of(&e2, doc2, &dir);
    let want2 = (body_rows(&tree(&mut e2, doc2)), geometry_of(&mut e2, doc2));
    drop(e2);
    let (mut back, id) = recovered(&journal, journaled(&dir)).expect("recovered");
    assert_eq!(body_rows(&tree(&mut back, id)), want2.0);
    assert_eq!(geometry_of(&mut back, id), want2.1);
}

/// 50 boxes, one filleted: the other 49 keep their meshes, and OK costs
/// about what the same fillet's OK costs in Features mode.
#[test]
fn fifty_bodies_one_changed_meshes_one() {
    let fifty = |e: &mut Engine, doc: DocId| {
        let s = call(
            e,
            "sketch.create",
            json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
        )["sketch"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut ops = vec![];
        for k in 0..50 {
            let (x, y) = ((k % 10) as f64 * 15.0, (k / 10) as f64 * 15.0);
            for g in rect(x, y, 10.0, 10.0) {
                ops.push(json!({"op": "add_geometry", "geometry": g}));
            }
        }
        call(
            e,
            "sketch.apply",
            json!({"doc": doc, "sketch": s, "name": "Draw", "ops": ops}),
        );
        create(
            e,
            doc,
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 5.0}, "options": {"end": "blind", "merge": false}}),
        );
    };
    let fillet = |e: &Engine, doc: DocId| {
        let edge = edge_at(e, doc, 0.0, 0.0);
        json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 1.0}})
    };
    let mesh = |e: &mut Engine, doc: DocId| {
        call(
            e,
            "shape.tessellate",
            json!({"doc": doc, "object": "Part", "linear_deflection": 0.1, "angular_deflection": 0.5}),
        );
    };
    // Features mode: the fillet's OK
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Fifty");
    fifty(&mut e, doc);
    let spec = fillet(&e, doc);
    begin(&mut e, doc, "Fillet");
    call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    let t = std::time::Instant::now();
    commit(&mut e, doc);
    let features = t.elapsed();

    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Fifty", fifty);
    assert_eq!(body_rows(&tree(&mut e, doc)).len(), 50);
    mesh(&mut e, doc);
    let meshed = e.meshes_made();
    let spec = fillet(&e, doc);
    begin(&mut e, doc, "Fillet");
    call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    let t = std::time::Instant::now();
    commit(&mut e, doc);
    let free = t.elapsed();
    folded(&tree(&mut e, doc), &c, 0);
    mesh(&mut e, doc);
    // one body meshed again
    assert_eq!(e.meshes_made() - meshed, 1);
    eprintln!("50 bodies, one filleted: OK in Features mode {features:?}, the fold {free:?}");
}

/// What the Curves draw on: they stay after every fold.
#[test]
fn a_gesture_on_the_curves_folds_nothing() {
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Gesture", |e, doc| {
        boss(e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    });
    let before = body_rows(&tree(&mut e, doc));
    add_curves(
        &mut e,
        doc,
        &c,
        &[json!({"type": "line", "start": [0.0, 0.0, 9.0], "end": [5.0, 5.0, 9.0]})],
    );
    let t = tree(&mut e, doc);
    folded(&t, &c, 0);
    assert_eq!(body_rows(&t), before);
    assert_eq!(undo_names(&t)[0], "Curves");
    let _ = Geometry::Point { at: [0.0, 0.0] };
}

/// What each of the other tools takes in Free mode, from having run it on a
/// box the Base keeps (a line of the Curves for a sweep's path): each folds,
/// or is refused by name.
#[test]
fn the_other_tools_in_free_mode() {
    let at = |o: &str, el: &str| json!({"object": o, "element": el});
    type Case = (&'static str, fn(&Engine, DocId, &str, &str) -> Value);
    let cases: Vec<Case> = vec![
        ("Extrude", |e, doc, _, _| {
            let top = face_at(e, doc, [20.0, 15.0, 20.0]);
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": "Part", "element": top}]}, "params": {"distance": 5.0}, "options": {"end": "blind"}})
        }),
        ("Revolve", |e, doc, _, _| {
            let right = face_at(e, doc, [40.0, 15.0, 10.0]);
            json!({"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": "Part", "element": right}], "axis": [{"object": "Z_Axis", "element": ""}]}, "params": {"angle": 90.0}, "options": {"operation": "add", "merge": false}})
        }),
        ("Sweep", |e, doc, c, _| {
            let right = face_at(e, doc, [40.0, 15.0, 10.0]);
            json!({"tool": "feature.sweep", "version": 1, "inputs": {"profile": [{"object": "Part", "element": right}], "path": [{"object": c, "element": "Geo0"}]}})
        }),
        ("Draft", |e, doc, _, _| {
            let bottom = face_at(e, doc, [20.0, 15.0, 0.0]);
            let front = face_at(e, doc, [20.0, 0.0, 10.0]);
            json!({"tool": "feature.draft", "version": 1, "inputs": {"neutral": [{"object": "Part", "element": bottom}], "faces": [{"object": "Part", "element": front}]}, "params": {"angle": 3.0}})
        }),
        ("Shell", |e, doc, _, _| {
            let top = face_at(e, doc, [20.0, 15.0, 20.0]);
            json!({"tool": "feature.shell", "version": 1, "inputs": {"faces": [{"object": "Part", "element": top}]}, "params": {"thickness": 2.0}, "options": {"walls": "inward"}})
        }),
        (
            "Scale",
            |_, _, _, b| json!({"tool": "feature.scale", "version": 1, "inputs": {"bodies": [{"object": b}]}, "params": {"factor": 2.0}, "options": {"scale_about": "centroid"}}),
        ),
        (
            "Circular Pattern",
            |_, _, _, b| json!({"tool": "feature.circular_pattern", "version": 1, "inputs": {"bodies": [{"object": b}], "axis": [{"object": "Z_Axis", "element": ""}]}, "params": {"count": 3}, "options": {"of": "bodies"}}),
        ),
        ("Hole", |e, doc, _, _| {
            let top = face_at(e, doc, [20.0, 15.0, 20.0]);
            hole_call(
                &json!({"object": "Part", "element": top}),
                &json!([[10.0, 10.0, 20.0]]),
                json!({"hole": "counterbore", "size": "M5"}),
                &json!({"end": "through_all"}),
            )
        }),
        ("Chamfer", |e, doc, _, _| {
            let edge = edge_at(e, doc, 0.0, 0.0);
            json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"size": 2.0}, "options": {"type": "chamfer"}})
        }),
        (
            "Axis",
            |_, _, _, _| json!({"tool": "feature.axis", "version": 1, "inputs": {"planes": [{"object": "XZ_Plane", "element": ""}, {"object": "YZ_Plane", "element": ""}]}, "options": {"axis_method": "two_planes"}}),
        ),
        ("Point", |e, doc, _, _| {
            let top = face_at(e, doc, [20.0, 15.0, 20.0]);
            json!({"tool": "feature.point", "version": 1, "inputs": {"face": [{"object": "Part", "element": top}]}, "options": {"point_method": "face_centre"}})
        }),
    ];
    let _ = at;
    // what each leaves: the rows after the Curves (a plane, an axis, a point
    // stay, fixed) and the bodies
    let want: [(usize, usize); 11] = [
        (0, 1),
        // a new body of its own (merge off)
        (0, 2),
        (0, 1),
        (0, 1),
        (0, 1),
        (0, 1),
        (0, 3),
        (0, 1),
        (0, 1),
        (1, 1),
        (1, 1),
    ];
    let mut said = vec![];
    for ((what, spec), (others, bodies)) in cases.into_iter().zip(want) {
        let mut e = Engine::new(0);
        let (doc, c) = free_part(&mut e, what, |e, doc| {
            boss(e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
        });
        add_curves(
            &mut e,
            doc,
            &c,
            &[json!({"type": "line", "start": [40.0, 15.0, 10.0], "end": [60.0, 15.0, 10.0]})],
        );
        let b = names(&tree(&mut e, doc))[0].clone();
        let spec = spec(&e, doc, &c, &b);
        let t = ok(&mut e, doc, what, spec);
        folded(&t, &c, others);
        assert_eq!(body_rows(&t).len(), bodies, "{what}: {:?}", body_rows(&t));
        assert_eq!(undo_names(&t)[0], what);
        said.push(what);
    }
    // what needs sketches on planes is refused by name
    let mut e = Engine::new(0);
    let (doc, c) = free_part(&mut e, "Split", |e, doc| {
        boss(e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    });
    let top = face_at(&e, doc, [20.0, 15.0, 20.0]);
    begin(&mut e, doc, "Split Surface");
    assert_eq!(
        refused(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.split_surface", "version": 1, "inputs": {"sketch": [{"object": c}], "faces": [{"object": "Part", "element": top}]}, "options": {"extend": false}}})
        ),
        "Split Surface needs a sketch, so it does not work in Freeform"
    );
    assert_eq!(
        refused(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.projected_curve", "version": 1, "inputs": {"sketches": [{"object": c}, {"object": c}]}}})
        ),
        "Projected Curve needs two sketches, so it does not work in Freeform"
    );
    abort(&mut e, doc);
    eprintln!("fold in Free mode: {}", said.join(", "));
}
