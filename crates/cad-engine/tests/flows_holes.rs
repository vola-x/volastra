//! Hole as the app drives it: the depth dragged
//! through where the drill point breaks the far face, the places changed
//! from clicks on a face to a sketch and back, the plate edited under a hole
//! made on its face, a fillet on a counterbore's rim while the hole's size is
//! changed, a sketch's places among construction geometry, and every kind of
//! hole through a save and an open.

mod common;

use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

fn tan31() -> f64 {
    31f64.to_radians().tan()
}

/// What a hole of radius `r` blind to `d` (the point 118 degrees beyond) takes
/// from a plate `t` thick.
fn bore(r: f64, d: f64, t: f64) -> f64 {
    let tip = r * tan31();
    if d >= t {
        PI * r * r * t
    } else if d + tip <= t {
        PI * r * r * (d + tip / 3.0)
    } else {
        PI * r * r * d + PI * r * r * tip / 3.0 * (1.0 - (1.0 - (t - d) / tip).powi(3))
    }
}

fn on_face(face: &str, points: Value, hole: &str, size: &str, end: Value) -> Value {
    hole_call(
        &json!({"object": "Part", "element": face}),
        &points,
        json!({"hole": hole, "size": size}),
        &end,
    )
}

/// The depth dragged to where the point of the drill breaks through the far
/// face of a plate 10 thick (8.01716 for M6) and past it: every step's
/// volume the bore and the point cut off by the far face; what the hole takes
/// (`removed`) reaches the plate's bottom once the point is through and the
/// result has a face less once the point is out of it altogether.
#[test]
fn a_holes_depth_dragged_through_the_far_face_follows_the_drill_point() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Depth");
    boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 10.0);
    let top = face_at(&e, doc, [15.0, 10.0, 10.0]);
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Hole");
    let spec = |d: f64| {
        on_face(
            &top,
            json!([[15.0, 10.0, 10.0]]),
            "simple",
            "M6",
            json!({"end": "blind", "depth": d}),
        )
    };
    let f = create(&mut e, doc, spec(4.0));
    let reach = 10.0 - 3.3 * tan31();
    for d in [
        8.0,
        reach - 1e-4,
        reach + 1e-4,
        8.5,
        9.0,
        9.999,
        10.0,
        12.0,
        3.0,
        8.0,
    ] {
        update(&mut e, doc, &f, spec(d));
        let v = volume(&mut e, doc);
        assert!(near(v, 6000.0 - bore(3.3, d, 10.0), 1e-6), "depth {d}: {v}");
        let removed = bounds(&shape(&mut e, doc, &f, "removed"));
        let bottom = (10.0 - d - 3.3 * tan31()).max(0.0);
        assert!(near(removed[0][2], bottom, 1e-4), "depth {d}: {removed:?}");
        assert!(near(removed[1][2], 10.0, 1e-6), "depth {d}: {removed:?}");
        let n = faces(&shape(&mut e, doc, &f, "result"));
        // the plate's six faces and the hole's wall, and its point unless it is out of the plate
        assert_eq!(n, if d >= 10.0 { 7 } else { 8 }, "depth {d}");
        assert!(near(
            bounds(&shape(&mut e, doc, &f, "before"))[1][2],
            10.0,
            1e-9
        ));
    }
    commit(&mut e, doc);
    let after = bodies(&mut e, doc);
    undo_redo(&mut e, doc, &before, &after);
    assert!(near(
        volume(&mut e, doc),
        6000.0 - bore(3.3, 8.0, 10.0),
        1e-6
    ));
}

/// The places change from clicks on a face to a sketch's points and back
/// while the tool is open: the same hole each time, its spec read back as
/// the kind of places it has now.
#[test]
fn a_holes_places_change_from_a_face_to_a_sketch_and_back() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Places");
    boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 10.0);
    let top = face_at(&e, doc, [15.0, 10.0, 10.0]);
    // a point on the base plane under the plate: drilled up into it
    let sketch = sketch_of(&mut e, doc, "XY", vec![point(8.0, 6.0), point(22.0, 14.0)]);
    begin(&mut e, doc, "Hole");
    let face_spec = || {
        on_face(
            &top,
            json!([[8.0, 6.0, 10.0], [22.0, 14.0, 10.0]]),
            "counterbore",
            "M5",
            json!({"end": "through_all"}),
        )
    };
    let sketch_spec = || json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": sketch}]}, "options": {"hole": "counterbore", "size": "M5", "end": "through_all"}});
    let f = create(&mut e, doc, face_spec());
    let one = volume(&mut e, doc);
    // M5 counterbore ISO 4762: 10 across, 5.4 deep, over the 5.5 hole
    let cb = PI * (25.0 * 5.4 + 2.75 * 2.75 * 4.6);
    assert!(near(one, 6000.0 - 2.0 * cb, 1e-6), "{one}");
    for _ in 0..2 {
        update(&mut e, doc, &f, sketch_spec());
        // from under the plate the counterbore is at the bottom, the volume the same
        assert!(
            near(volume(&mut e, doc), 6000.0 - 2.0 * cb, 1e-6),
            "{}",
            volume(&mut e, doc)
        );
        let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
        assert!(
            got["call"]["inputs"]["positions"][0]["at"].is_null(),
            "the sketch's points: {got}"
        );
        update(&mut e, doc, &f, face_spec());
        assert!(near(volume(&mut e, doc), 6000.0 - 2.0 * cb, 1e-6));
        let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
        assert!(
            got["call"]["inputs"]["positions"][0]["at"].is_array(),
            "places on the face: {got}"
        );
    }
    commit(&mut e, doc);
}

/// A hole made on a plate's top face moves with the face when the plate is
/// made thicker or thinner with no session open: a blind one starts at the
/// face and takes the same, a through one takes the plate's thickness; the
/// points it reads back are on the face where it is now.
#[test]
fn a_hole_on_a_face_follows_the_plate_when_it_is_edited() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Follow");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 30.0, 20.0);
    let ext = |len: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": len}, "options": {"end": "blind", "operation": "add"}});
    let extrude = create(&mut e, doc, ext(10.0));
    let top = face_at(&e, doc, [15.0, 10.0, 10.0]);
    let blind = create(
        &mut e,
        doc,
        on_face(
            &top,
            json!([[10.0, 10.0, 10.0]]),
            "simple",
            "M6",
            json!({"end": "blind", "depth": 5.0}),
        ),
    );
    let top2 = face_at(&e, doc, [25.0, 5.0, 10.0]);
    let through = create(
        &mut e,
        doc,
        on_face(
            &top2,
            json!([[25.0, 5.0, 10.0]]),
            "simple",
            "M4",
            json!({"end": "through_all"}),
        ),
    );
    let want = |t: f64| 600.0 * t - bore(3.3, 5.0, t) - PI * 2.25 * 2.25 * t;
    assert!(near(volume(&mut e, doc), want(10.0), 1e-6));
    for t in [14.0, 6.0, 9.0, 10.0] {
        update(&mut e, doc, &extrude, ext(t));
        assert!(
            near(volume(&mut e, doc), want(t), 1e-6),
            "plate {t}: {}",
            volume(&mut e, doc)
        );
        for h in [&blind, &through] {
            assert_eq!(status_of(&tree(&mut e, doc), h)["state"], "ok", "plate {t}");
        }
        let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": blind}));
        let p: Vec<[f64; 3]> = got["call"]["inputs"]["positions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| serde_json::from_value(p["at"].clone()).unwrap())
            .collect();
        assert!(
            near(p[0][2], t, 1e-9),
            "plate {t}: the point is on the face now: {p:?}"
        );
    }
    // Undo takes the last edit, then the one before
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(volume(&mut e, doc), want(9.0), 1e-6));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(volume(&mut e, doc), want(6.0), 1e-6));
}

/// A fillet on a counterbore's rim, the hole's size changed under it (M6, M8,
/// M5, M6): the fillet keeps the rim, builds each time, and takes what a round
/// takes off a circular edge (Pappus); Undo and Redo step through the sizes.
#[test]
fn a_fillet_on_a_counterbores_rim_follows_the_holes_size() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Rim");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 40.0, 15.0);
    let top = face_at(&e, doc, [5.0, 5.0, 15.0]);
    let spec = |size: &str| {
        on_face(
            &top,
            json!([[20.0, 20.0, 15.0]]),
            "counterbore",
            size,
            json!({"end": "through_all"}),
        )
    };
    let hole = create(&mut e, doc, spec("M6"));
    let rim = edge_holding(&e, doc, [20.0, 25.5, 15.0]);
    let r = 0.5;
    let fillet = create(
        &mut e,
        doc,
        json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": rim}]}, "params": {"radius": r}, "options": {"type": "fillet"}}),
    );
    let want = |cb: f64, depth: f64, hole_d: f64| {
        let (big, small) = (cb / 2.0, hole_d / 2.0);
        let moment =
            (big + r / 2.0) * r * r - (big + r - 4.0 * r / (3.0 * PI)) * (PI * r * r / 4.0);
        24000.0 - PI * (big * big * depth + small * small * (15.0 - depth)) - 2.0 * PI * moment
    };
    assert!(near(volume(&mut e, doc), want(11.0, 6.4, 6.6), 1e-6));
    let sizes = [
        ("M8", 15.0, 8.6, 9.0),
        ("M5", 10.0, 5.4, 5.5),
        ("M6", 11.0, 6.4, 6.6),
    ];
    for (size, cb, depth, d) in sizes {
        update(&mut e, doc, &hole, spec(size));
        assert_eq!(
            status_of(&tree(&mut e, doc), &fillet)["state"],
            "ok",
            "{size}"
        );
        assert!(
            near(volume(&mut e, doc), want(cb, depth, d), 1e-6),
            "{size}: {}",
            volume(&mut e, doc)
        );
    }
    // Undo back through the sizes, Redo forward again
    for (_, cb, depth, d) in [sizes[1], sizes[0]] {
        call(&mut e, "doc.undo", json!({"doc": doc}));
        assert!(near(volume(&mut e, doc), want(cb, depth, d), 1e-6));
    }
    call(&mut e, "doc.redo", json!({"doc": doc}));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(volume(&mut e, doc), want(11.0, 6.4, 6.6), 1e-6));
}

/// A hole of a sketch's places: points and circles are places, a point made
/// construction is not (one hole fewer, the volume up by a bore), a place
/// deleted likewise, and a sketch with none left is a failure that says so.
#[test]
fn a_holes_sketch_gains_and_loses_places_as_it_is_edited() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Places");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 10.0);
    let mut geometry: Vec<cad_protocol::sketch::Geometry> = (0..5)
        .map(|k| point(5.0 + 7.0 * f64::from(k), 6.0))
        .collect();
    geometry.push(cad_protocol::sketch::Geometry::Circle {
        center: [20.0, 14.0],
        radius: 2.0,
    });
    geometry.push(line([0.0, 0.0], [40.0, 20.0]));
    let sketch = sketch_of(&mut e, doc, "XY", geometry);
    let f = create(
        &mut e,
        doc,
        json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": sketch}]}, "options": {"size": "M3", "end": "through_all"}}),
    );
    let one = PI * 1.7 * 1.7 * 10.0;
    assert!(
        near(volume(&mut e, doc), 8000.0 - 6.0 * one, 1e-6),
        "five points and a circle"
    );
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Construction",
                                        "ops": [{"op": "set_construction", "geo": 1, "construction": true}]}),
    );
    assert!(
        near(volume(&mut e, doc), 8000.0 - 5.0 * one, 1e-6),
        "a point made construction is no place"
    );
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Delete",
                                        "ops": [{"op": "delete_geometry", "geo": 0}]}),
    );
    assert!(
        near(volume(&mut e, doc), 8000.0 - 4.0 * one, 1e-6),
        "a place deleted"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(volume(&mut e, doc), 8000.0 - 5.0 * one, 1e-6));
    // every place made construction: the hole says there is nothing to place
    let ops: Vec<Value> = (0..7)
        .map(|g| json!({"op": "set_construction", "geo": g, "construction": true}))
        .collect();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "All construction", "ops": ops}),
    );
    let row = status_of(&tree(&mut e, doc), &f);
    assert_eq!(row["state"], "error", "{row}");
    assert!(
        text_of(&row["message"])
            .unwrap()
            .contains("does not have any points"),
        "{row}"
    );
}

/// Every kind of hole through a save and an open: the same volumes, each
/// feature's spec read back the same, its name the size and the kind.
#[test]
fn every_kind_of_hole_is_saved_and_opened_as_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Kinds");
    boss(&mut e, doc, 0.0, 0.0, 120.0, 30.0, 15.0);
    let mut names = vec![];
    for (k, (kind, size, fit)) in [
        ("simple", "M6", "loose"),
        ("counterbore", "M8", "close"),
        ("countersink", "M5", "normal"),
        ("tapped", "M10", "normal"),
    ]
    .iter()
    .enumerate()
    {
        let x = 15.0 + 30.0 * k as f64;
        let top = face_at(&e, doc, [x, 25.0, 15.0]);
        let mut spec = on_face(
            &top,
            json!([[x, 15.0, 15.0]]),
            kind,
            size,
            json!({"end": "blind", "depth": 9.0}),
        );
        spec["options"]["fit"] = json!(fit);
        names.push(create(&mut e, doc, spec));
    }
    let made = volume(&mut e, doc);
    let specs: Vec<Value> = names
        .iter()
        .map(|f| call(&mut e, "feature.get", json!({"doc": doc, "feature": f}))["call"].clone())
        .collect();
    let labels: Vec<String> = names
        .iter()
        .map(|f| {
            tree(&mut e, doc)["objects"][f.as_str()]["label"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        labels,
        [
            "M6 Clearance Hole1",
            "M8 Counterbore1",
            "M5 Countersink1",
            "M10x1.5 Tapped Hole1"
        ]
    );
    let (mut again, opened) = saved_and_opened(&mut e, doc, "hole-kinds");
    assert!(near(volume(&mut again, opened), made, 1e-9));
    for (f, want) in names.iter().zip(&specs) {
        let got = call(
            &mut again,
            "feature.get",
            json!({"doc": opened, "feature": f}),
        );
        assert_eq!(&got["call"], want, "{f}");
    }
}

/// A Hole placed by clicks on a flat face keeps the points in a sketch of its
/// own, under the hole in the tree, where they can be dimensioned: moved
/// there, the hole follows; an edit keeps the points still wanted; deleted,
/// the hole takes its sketch with it.
#[test]
fn a_hole_placed_on_a_face_has_a_sketch_of_its_own_points_under_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Points");
    boss(&mut e, doc, 0.0, 0.0, 30.0, 20.0, 10.0);
    let top = face_at(&e, doc, [15.0, 10.0, 10.0]);
    let h = create(
        &mut e,
        doc,
        on_face(
            &top,
            json!([[8.0, 10.0, 10.0], [22.0, 10.0, 10.0]]),
            "simple",
            "M6",
            json!({"end": "through_all"}),
        ),
    );
    let t = tree(&mut e, doc);
    let node = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == h)
        .unwrap_or_else(|| panic!("the hole in the tree: {t}"));
    let kids = node["children"].as_array().unwrap();
    assert_eq!(kids.len(), 1, "the sketch of the hole's points: {node}");
    let sketch = kids[0].as_str().unwrap().to_owned();
    // the sketch is on the face, its two points where they were clicked
    let s = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": sketch}));
    assert_eq!(s["placement"]["origin"][2], 10.0, "{s}");
    let points: Vec<Value> = s["state"]["geometry"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["geometry"]["type"] == "point")
        .cloned()
        .collect();
    assert_eq!(points.len(), 2, "{s}");
    // a point moved in the sketch moves its hole: the edit reads it back
    let first = points[0]["id"].clone();
    begin(&mut e, doc, "Edit Sketch");
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Move",
               "ops": [{"op": "set_geometry", "geo": first, "geometry": {"type": "point", "at": [5.0, 5.0]}}]}),
    );
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": h}));
    assert!(
        got["call"]["inputs"]["positions"][0]["at"].is_array(),
        "places on the face: {got}"
    );
    let clicked: Vec<[f64; 3]> = got["call"]["inputs"]["positions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| serde_json::from_value(p["at"].clone()).unwrap())
        .collect();
    assert!(
        clicked
            .iter()
            .any(|p| (p[0] - 5.0).abs() < 1e-9 && (p[1] - 5.0).abs() < 1e-9),
        "{clicked:?}"
    );
    // an edit with a point taken away and one added keeps the other where
    // it is, the same point of the same sketch
    let kept = clicked
        .iter()
        .find(|p| (p[0] - 22.0).abs() < 1e-9)
        .copied()
        .unwrap();
    update(
        &mut e,
        doc,
        &h,
        on_face(
            &top,
            json!([kept, [15.0, 15.0, 10.0]]),
            "simple",
            "M6",
            json!({"end": "through_all"}),
        ),
    );
    let s = call(&mut e, "sketch.get", json!({"doc": doc, "sketch": sketch}));
    let ats: Vec<[f64; 2]> = s["state"]["geometry"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| serde_json::from_value(g["geometry"]["at"].clone()).unwrap())
        .collect();
    assert_eq!(ats.len(), 2, "{s}");
    // deleted, the hole takes its sketch with it
    call(&mut e, "object.delete", json!({"doc": doc, "object": h}));
    let t = tree(&mut e, doc);
    assert!(t["objects"].get(&sketch).is_none(), "{t}");
}

/// A dress-up says where a held edge runs, as the view draws
/// it, not only where it ends, so the app knows it again by its place whatever
/// the view names it: a round rim's points lie round the rim.
#[test]
fn a_fillet_says_where_a_curved_edge_it_holds_runs() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Rim");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 40.0, 15.0);
    let top = face_at(&e, doc, [5.0, 5.0, 15.0]);
    create(
        &mut e,
        doc,
        on_face(
            &top,
            json!([[20.0, 20.0, 15.0]]),
            "counterbore",
            "M6",
            json!({"end": "through_all"}),
        ),
    );
    let rim = edge_holding(&e, doc, [20.0, 25.5, 15.0]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call":
            {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": rim}]}, "params": {"radius": 0.5}, "options": {"type": "fillet"}}}),
    );
    let points = r["refs"][0]["points"].as_array().expect("its points");
    assert!(points.len() > 2, "more than its ends: {r}");
    let radius = 5.5;
    let mut farthest = 0.0f64;
    for p in points {
        let (x, y, z) = (
            p[0].as_f64().unwrap(),
            p[1].as_f64().unwrap(),
            p[2].as_f64().unwrap(),
        );
        assert!(near(z, 15.0, 1e-3), "on the rim's plane: {p}");
        let (dx, dy) = (x - 20.0, y - 20.0);
        assert!(
            near((dx * dx + dy * dy).sqrt(), radius, 1e-3),
            "on the rim: {p}"
        );
        farthest = farthest.max(
            ((x - points[0][0].as_f64().unwrap()).powi(2)
                + (y - points[0][1].as_f64().unwrap()).powi(2))
            .sqrt(),
        );
    }
    assert!(
        farthest > radius,
        "round the rim, not at one place: {farthest}"
    );
}
