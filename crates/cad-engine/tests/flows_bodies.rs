//! Delete Body and Move/Copy Bodies as the app drives them: bodies picked and
//! unpicked in a Delete session, what the part lists
//! as removed, a feature that would use a deleted body refused, a Move/Copy
//! session through every way of moving with every kind of pick (a sketch's
//! point, a circle's centre, a face's normal, a round face's axis, a line),
//! the count dragged to the limit, Undo and Redo, a save and an open.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

/// Three bodies of their own along x, each 8 x 8 x 4: their ids.
fn three(e: &mut Engine, label: &str) -> (DocId, [String; 3]) {
    let doc = part(e, label);
    let a = boss(e, doc, 0.0, 0.0, 8.0, 8.0, 4.0);
    let b = boss(e, doc, 12.0, 0.0, 8.0, 8.0, 4.0);
    let c = boss(e, doc, 24.0, 0.0, 8.0, 8.0, 4.0);
    (doc, [a, b, c])
}

fn del(bodies: &[&String]) -> Value {
    tool_call(
        "feature.delete_body",
        json!({"bodies": wholes(bodies)}),
        json!({}),
        json!({}),
    )
}

fn centres(e: &mut Engine, doc: DocId) -> Vec<[f64; 3]> {
    let m = call(e, "part.mass_properties", json!({"doc": doc}));
    m["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| serde_json::from_value(b["centre"].clone()).unwrap())
        .collect()
}

/// The Delete Body tool: one body picked, a second picked, the first
/// unpicked, then all three (nothing is left), back to one; each build's
/// bodies, what is removed (the faint copy of them) and the part's volume
/// are the ones left out. OK; Undo gives them back, Redo takes them again.
#[test]
fn a_delete_session_picks_and_unpicks_bodies_and_shows_what_it_takes() {
    let mut e = Engine::new(0);
    let (doc, [a, b, c]) = three(&mut e, "Delete");
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Delete Body");
    let f = create(&mut e, doc, del(&[&b]));
    assert_eq!(bodies(&mut e, doc).len(), 2);
    let removed = bounds(&shape(&mut e, doc, &f, "removed"));
    assert!(
        near(removed[0][0], 12.0, 1e-9) && near(removed[1][0], 20.0, 1e-9),
        "{removed:?}"
    );
    for (picked, left, volume_left) in [
        (vec![&b, &c], 1usize, 256.0),
        (vec![&c], 2, 512.0),
        (vec![&a, &b, &c], 0, 0.0),
        (vec![&a], 2, 512.0),
    ] {
        update(&mut e, doc, &f, del(&picked));
        assert_eq!(bodies(&mut e, doc).len(), left, "{} picked", picked.len());
        let v = if left == 0 { 0.0 } else { volume(&mut e, doc) };
        assert!(near(v, volume_left, 1e-9), "{v}");
        let removed = shape(&mut e, doc, &f, "removed");
        assert!(
            faces(&removed) >= 6 * picked.len(),
            "what it takes is drawn: {} faces",
            faces(&removed)
        );
        assert!(
            near(bounds(&shape(&mut e, doc, &f, "before"))[1][0], 32.0, 1e-9),
            "the part before it has all three"
        );
    }
    update(&mut e, doc, &f, del(&[&b]));
    commit(&mut e, doc);
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 2);
    let t = tree(&mut e, doc);
    assert_eq!(t["part"]["removed"][0]["by"], f.as_str(), "{t}");
    undo_redo(&mut e, doc, &before, &after);
    let (mut again, opened) = saved_and_opened(&mut e, doc, "delete");
    assert_eq!(bodies(&mut again, opened).len(), 2);
    let got = call(
        &mut again,
        "feature.get",
        json!({"doc": opened, "feature": f}),
    );
    assert_eq!(
        got["call"]["inputs"]["bodies"],
        json!([{"object": b}]),
        "{got}"
    );
}

/// A feature that would use a deleted body is refused when it is asked
/// (a body that is not in the part), and a feature before a delete cannot
/// be moved after it when that would fail it; a fillet whose body is deleted
/// is moved back above the delete or left alone, never half built.
#[test]
fn what_would_use_a_deleted_body_is_refused_and_the_timeline_is_not_reordered_into_a_failure() {
    let mut e = Engine::new(0);
    let (doc, [a, b, _]) = three(&mut e, "Refuse");
    let edge = edge_at(&e, doc, 12.0, 0.0);
    let fillet = create(
        &mut e,
        doc,
        json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 1.0}, "options": {"type": "fillet"}}),
    );
    let d = create(&mut e, doc, del(&[&b]));
    // asked now, a body that is gone is not a body
    for spec in [
        json!({"tool": "feature.linear_pattern", "version": 1, "inputs": {"bodies": [{"object": b}], "direction": [{"object": "X_Axis", "element": ""}]}, "params": {"spacing": 30.0, "count": 2}, "options": {"of": "bodies"}}),
        json!({"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": b}]}, "params": {"dx": 0.0, "dy": 20.0, "dz": 0.0}, "options": {"how": "translate"}}),
        tool_call(
            "feature.delete_body",
            json!({"bodies": wholes(&[&b])}),
            json!({}),
            json!({}),
        ),
        json!({"tool": "feature.combine", "version": 1, "inputs": {"main": [{"object": a}], "bodies": [{"object": b}]}, "options": {"combine": "add"}}),
    ] {
        let kind = spec
            .get("kind")
            .unwrap_or(&spec["tool"])
            .as_str()
            .unwrap()
            .to_owned();
        let r = e.handle("feature.create", json!({"doc": doc, "call": spec}));
        match r {
            Err(err) => assert!(err.message.len() > 12, "{kind}: {}", err.message),
            Ok((v, _)) => assert_eq!(v["recompute"]["ok"], false, "{kind} built"),
        }
        assert_eq!(
            bodies(&mut e, doc).len(),
            2,
            "{kind}: the part is as it was"
        );
    }
    // the delete cannot go above the fillet that rounds the body it takes: the move is refused
    let why = refused(
        &mut e,
        "feature.move",
        json!({"doc": doc, "feature": d, "after": a}),
    );
    assert!(why.len() > 12, "{why}");
    assert_eq!(status_of(&tree(&mut e, doc), &fillet)["state"], "ok");
    assert_eq!(bodies(&mut e, doc).len(), 2);
}

/// Each body's label at the bar, by its name.
fn label(e: &mut Engine, doc: DocId, name: &str) -> String {
    tree(e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no body {name}"))["label"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// feature-mirror-lost: a Mirror of two bodies, a Delete Body of one put
/// in above it (rolled back, deleted, rolled forward). The Mirror fails:
/// its body was deleted, the sentence naming the body and the Delete Body,
/// no Details of the engine's; `feature.get` lists the body lost, deleted,
/// by its name, where its spec gives it; an update without it (the box's
/// ×) builds on the other alone. A feature on an element of the deleted
/// body says the same.
#[test]
fn a_feature_on_a_body_a_delete_body_removes_before_it_fails_naming_both_and_lists_it_lost() {
    let mut e = Engine::new(0);
    let (doc, [a, b, c]) = three(&mut e, "Lost");
    let wing = label(&mut e, doc, &b);
    let edge = edge_at(&e, doc, 12.0, 0.0);
    let mirror = create(
        &mut e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": a}, {"object": b}], "plane": [{"object": "XZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
    );
    let fillet = create(
        &mut e,
        doc,
        json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 1.0}, "options": {"type": "fillet"}}),
    );
    call(&mut e, "feature.set_tip", json!({"doc": doc, "feature": c}));
    let d = create(&mut e, doc, del(&[&b]));
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": fillet}),
    );
    let t = tree(&mut e, doc);
    let deleted = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == d.as_str())
        .expect("its row")["label"]
        .as_str()
        .unwrap()
        .to_owned();
    for f in [&mirror, &fillet] {
        let status = status_of(&t, f);
        assert_eq!(status["state"], "error", "{f}: {status}");
        assert_eq!(
            english(&status["summary"]),
            "its body was deleted",
            "{f}: {status}"
        );
        assert_eq!(
            english(&status["message"]),
            format!("This feature uses {wing}, which {deleted} deletes earlier in the tree."),
            "{f}"
        );
        assert!(
            status["detail"].as_str().unwrap_or("").is_empty(),
            "{f}: no Details of the engine's: {status}"
        );
    }
    assert_eq!(status_of(&t, &d)["state"], "ok");
    // its panel: the body it was given, lost, deleted, by its name
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": mirror}),
    );
    let given: Vec<&str> = got["call"]["inputs"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["object"].as_str().unwrap())
        .collect();
    let lost = got["lost"].as_array().expect("lost");
    assert_eq!(lost.len(), 1, "{got}");
    assert_eq!(english(&lost[0]["problem"]), "deleted");
    assert_eq!(lost[0]["label"], wing);
    assert_eq!(lost[0]["element"]["element"], "");
    let object = lost[0]["element"]["object"].as_str().unwrap();
    assert!(given.contains(&object), "where its call gives it: {got}");
    // its verdicts: that one lost, saying a Delete Body
    // took it; the other used
    let said = &got["verdicts"]["bodies"];
    for (k, g) in given.iter().enumerate() {
        let (verdict, says) = if *g == object {
            ("lost", "Deleted")
        } else {
            ("ok", "")
        };
        assert_eq!(said[k]["verdict"], verdict, "{got}");
        assert!(english(&said[k]["reason"]).starts_with(says), "{got}");
    }
    // the ×: built on the other alone, the error gone (the fillet's stays)
    let mut spec = got["call"].clone();
    spec["inputs"]["bodies"] = Value::Array(
        given
            .iter()
            .filter(|g| **g != object)
            .map(|g| json!({ "object": g }))
            .collect(),
    );
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": mirror, "call": spec}),
    );
    let t = tree(&mut e, doc);
    assert_eq!(status_of(&t, &mirror)["state"], "ok");
    assert_eq!(
        english(&status_of(&t, &fillet)["summary"]),
        "its body was deleted"
    );
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": mirror}),
    );
    assert!(got.get("lost").is_none_or(|l| *l == json!([])), "{got}");
}

/// A Delete Body one of whose bodies no feature before it makes any more
/// fails naming it and removes nothing; `feature.get` lists it gone, and
/// the next update, without it, builds. A feature that picked a body no
/// feature makes any more lists it missing.
#[test]
fn a_delete_body_whose_body_is_gone_upstream_fails_naming_it() {
    let mut e = Engine::new(0);
    let (doc, [a, b, c]) = three(&mut e, "Gone");
    let (middle, last) = (label(&mut e, doc, &b), label(&mut e, doc, &c));
    let mirror = create(
        &mut e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": a}, {"object": b}], "plane": [{"object": "XZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
    );
    let d = create(&mut e, doc, del(&[&b, &c]));
    // the middle box's extrude made a cut (of nothing): it no longer makes a body
    let s = call(&mut e, "feature.get", json!({"doc": doc, "feature": b}))["call"].clone();
    let mut cut = s.clone();
    cut["options"]["operation"] = json!("cut");
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": b, "call": cut}),
    );
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    let status = status_of(&tree(&mut e, doc), &d);
    assert_eq!(status["state"], "error", "{status}");
    assert_eq!(
        english(&status["summary"]),
        "a body it deletes no longer exists"
    );
    assert!(
        text_of(&status["message"]).unwrap().contains(&middle),
        "{status}"
    );
    // failing, it removes nothing: the third box is back
    assert!(bodies(&mut e, doc).iter().any(|(n, _)| *n == c));
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": d}));
    let refs: Vec<(String, Value)> = got["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| {
            (
                x["label"].as_str().unwrap().to_owned(),
                x.get("problem").cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
    assert_eq!(
        refs,
        vec![(middle.clone(), json!("gone")), (last, Value::Null)]
    );
    assert!(
        e.handle(
            "feature.update",
            json!({"doc": doc, "feature": d, "call": got["call"]})
        )
        .is_err(),
        "built on a body that is gone"
    );
    // the mirror before it: the middle box missing, by what made it, as
    // that is named now (the kernel's `lostrefs._gone_body`)
    let maker = tree(&mut e, doc)["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == b.as_str())
        .expect("its row")["label"]
        .clone();
    assert_ne!(maker, json!(middle), "named for what it does now");
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": mirror}),
    );
    let lost = got["lost"].as_array().expect("lost");
    assert_eq!(lost.len(), 1, "{got}");
    assert_eq!(english(&lost[0]["problem"]), "missing");
    assert_eq!(lost[0]["label"], maker);
    // taken out of its list, it builds again
    update(&mut e, doc, &d, del(&[&c]));
    assert_eq!(status_of(&tree(&mut e, doc), &d)["state"], "ok");
    assert!(!bodies(&mut e, doc).iter().any(|(n, _)| *n == c));
}

fn motion(extra: Value, bodies: &[&String]) -> Value {
    move_call(objects(&bodies), &extra)
}

/// The Move/Copy tool through every way of moving and every kind of pick for
/// it: the body's centre goes where the pick says.
#[test]
fn a_move_goes_by_a_sketchs_point_a_faces_normal_a_round_faces_axis_and_a_line() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Picks");
    let block = boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 6.0);
    // a sketch beside it: a point, a circle and a line
    let sketch = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            Geometry::Point { at: [40.0, 30.0] },
            Geometry::Circle {
                center: [60.0, 10.0],
                radius: 3.0,
            },
            Geometry::Line {
                start: [40.0, 0.0],
                end: [40.0, 8.0],
            },
        ],
    );
    let top = face_at(&e, doc, [5.0, 5.0, 6.0]);
    let corner = vertex_at(&e, doc, [10.0, 10.0, 6.0]);
    let side_edge = edge_holding(&e, doc, [10.0, 5.0, 0.0]);
    begin(&mut e, doc, "Move/Copy Bodies");
    let f = create(
        &mut e,
        doc,
        motion(
            json!({"how": "translate", "translate": [1.0, 0.0, 0.0]}),
            &[&block],
        ),
    );
    let centre = |e: &mut Engine| centres(e, doc)[0];
    assert!(near(centre(&mut e)[0], 6.0, 1e-9));
    // from a vertex to a sketch's point (its start), then to a circle's centre: the vertex
    // (10, 10, 6) lands on the target's x and y at the sketch's height, 0
    for (to, target) in [("Start0", [40.0, 30.0]), ("Center1", [60.0, 10.0])] {
        update(
            &mut e,
            doc,
            &f,
            motion(
                json!({"how": "point_to_point", "from": {"object": "Part", "element": corner},
                                                "to": {"object": sketch, "element": to}}),
                &[&block],
            ),
        );
        let c = centre(&mut e);
        assert!(
            near(c[0], 5.0 + target[0] - 10.0, 1e-9)
                && near(c[1], 5.0 + target[1] - 10.0, 1e-9)
                && near(c[2], 3.0 - 6.0, 1e-9),
            "{to}: {c:?}"
        );
    }
    // along a face's normal (the top: up), along the sketch's line (up y), along an edge
    update(
        &mut e,
        doc,
        &f,
        motion(
            json!({"how": "along", "along": {"object": "Part", "element": top}, "distance": 7.0}),
            &[&block],
        ),
    );
    assert!(
        near(centre(&mut e)[2], 3.0 + 7.0, 1e-9),
        "{:?}",
        centre(&mut e)
    );
    update(
        &mut e,
        doc,
        &f,
        motion(
            json!({"how": "along", "along": {"object": sketch, "element": "Geo2"}, "distance": 9.0}),
            &[&block],
        ),
    );
    assert!(near(centre(&mut e)[1], 5.0 + 9.0, 1e-9) && near(centre(&mut e)[0], 5.0, 1e-9));
    update(
        &mut e,
        doc,
        &f,
        motion(
            json!({"how": "along", "along": {"object": "Part", "element": side_edge}, "distance": 2.0}),
            &[&block],
        ),
    );
    assert!(near((centre(&mut e)[1] - 5.0).abs(), 2.0, 1e-9));
    // turned about a sketch's line (up y through x = 40), the body goes round it
    update(
        &mut e,
        doc,
        &f,
        motion(
            json!({"how": "rotate", "axis": {"object": sketch, "element": "Geo2"}, "angle": 180.0}),
            &[&block],
        ),
    );
    let c = centre(&mut e);
    assert!(
        near(c[0], 75.0, 1e-9) && near(c[1], 5.0, 1e-9) && near(c[2], -3.0, 1e-9),
        "{c:?}"
    );
    // about the Z axis through a vertex: 90 degrees round (10, 10): (5, 5) goes to (15, 5)
    update(
        &mut e,
        doc,
        &f,
        motion(
            json!({"how": "rotate", "about": "z", "centre": {"object": "Part", "element": corner}, "angle": 90.0}),
            &[&block],
        ),
    );
    let c = centre(&mut e);
    assert!(
        near(c[0], 15.0, 1e-9) && near(c[1], 5.0, 1e-9) && near(c[2], 3.0, 1e-9),
        "{c:?}"
    );
    commit(&mut e, doc);
}

/// `x` turned half round the line through `p` along `d` (a unit vector).
fn half_turn(x: [f64; 3], p: [f64; 3], d: [f64; 3]) -> [f64; 3] {
    let v = [x[0] - p[0], x[1] - p[1], x[2] - p[2]];
    let t = v[0] * d[0] + v[1] * d[1] + v[2] * d[2];
    // the foot on the line, and as far past it again
    std::array::from_fn(|k| 2.0 * (p[k] + t * d[k]) - x[k])
}

fn v3(v: &Value) -> [f64; 3] {
    serde_json::from_value(v.clone()).unwrap()
}

/// Move/Copy turns about every line an axis can be read from, not only a straight one and a round
/// face: a flat face's normal through its centre, a circle's axis (a
/// model edge's, a sketch's), the Top Plane's normal, a reference
/// plane's; and goes along a round face's axis and a circle's. Each
/// built about the line `shape.locate` gives the preview, so OK builds
/// what the preview showed. Revolve turns about a circular model edge
/// too.
#[test]
fn a_move_turns_about_a_faces_normal_a_planes_and_a_circles_axis_as_its_preview_does() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Axes");
    let block = boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 6.0);
    // a post of radius 2 at (30, 0), 5 high, a body of its own
    let post = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::Circle {
            center: [30.0, 0.0],
            radius: 2.0,
        }],
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": post}]}, "params": {"distance": 5.0}, "options": {"end": "blind", "operation": "add", "merge": false}}),
    );
    let plane = create(
        &mut e,
        doc,
        json!({"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "XZ_Plane", "element": ""}]}, "params": {"offset": 4.0}, "options": {"plane_method": "offset"}}),
    );
    let top = face_at(&e, doc, [30.0, 0.0, 5.0]);
    // off the seam, a straight edge at (32, 0)
    let rim = edge_holding(&e, doc, [30.0, 2.0, 5.0]);
    let side = face_at(&e, doc, [32.0, 0.0, 2.5]);
    let at = |object: &str, element: &str| json!({"object": object, "element": element});
    let start = centres(&mut e, doc)[0];
    assert!(near(start[0], 5.0, 1e-9) && near(start[2], 3.0, 1e-9));
    begin(&mut e, doc, "Move/Copy Bodies");
    let f = create(
        &mut e,
        doc,
        motion(
            json!({"how": "translate", "translate": [1.0, 0.0, 0.0]}),
            &[&block],
        ),
    );
    let locate = |e: &mut Engine, r: &Value| {
        let p = call(
            e,
            "shape.locate",
            json!({"doc": doc, "refs": [r], "before": f}),
        );
        let line = &p["places"][0]["line"];
        assert!(line.is_object(), "{r} has a line: {p}");
        (v3(&line["point"]), v3(&line["direction"]))
    };
    // half round each: the block's centre (5, 5, 3) goes round the line
    for (what, r, want) in [
        ("the post's top", at("Part", &top), [55.0, -5.0, 3.0]),
        ("the post's rim", at("Part", &rim), [55.0, -5.0, 3.0]),
        ("the post's circle", at(&post, "Geo0"), [55.0, -5.0, 3.0]),
        ("the post's side", at("Part", &side), [55.0, -5.0, 3.0]),
        ("the Top Plane", at("XY_Plane", ""), [-5.0, -5.0, 3.0]),
        ("a reference plane", at(&plane, ""), [-5.0, 5.0, -3.0]),
    ] {
        update(
            &mut e,
            doc,
            &f,
            motion(
                json!({"how": "rotate", "axis": r, "angle": 180.0}),
                &[&block],
            ),
        );
        let c = centres(&mut e, doc)[0];
        let (p, d) = locate(&mut e, &r);
        let shown = half_turn(start, p, d);
        assert!(
            (0..3).all(|k| near(c[k], want[k], 1e-9) && near(c[k], shown[k], 1e-9)),
            "about {what}: {c:?}, the preview's {shown:?}, wanted {want:?}"
        );
    }
    // along the post's axis, by its side and by its rim: up or down 7
    for (what, r) in [
        ("the post's side", at("Part", &side)),
        ("the post's rim", at("Part", &rim)),
    ] {
        update(
            &mut e,
            doc,
            &f,
            motion(
                json!({"how": "along", "along": r, "distance": 7.0}),
                &[&block],
            ),
        );
        let c = centres(&mut e, doc)[0];
        let (_, d) = locate(&mut e, &r);
        assert!(
            (0..3).all(|k| near(c[k], start[k] + 7.0 * d[k], 1e-9)) && near(d[2].abs(), 1.0, 1e-12),
            "along {what}: {c:?}"
        );
    }
    commit(&mut e, doc);
    // a revolve about the post's rim: a ring 2 x 2 on the Front Plane whose
    // middle is 5 from the post's axis
    let ring = sketch_of(&mut e, doc, "XZ", rect(34.0, 0.0, 2.0, 2.0));
    let before = volume(&mut e, doc);
    // named on the part as it is now, the block moved
    let rim = edge_holding(&e, doc, [30.0, 2.0, 5.0]);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": ring}], "axis": [at("Part", &rim)]}, "params": {"angle": 360.0}, "options": {"operation": "add", "merge": false}}),
    );
    let ring_volume = 2.0 * std::f64::consts::PI * 5.0 * 4.0;
    assert!(near(volume(&mut e, doc) - before, ring_volume, 1e-6));
}

/// Copies dragged: 1, then 3, then 50, back to 3, and one past the limit; each
/// a body, the seed where it was, and the failure for a move that moves
/// nothing is a sentence.
#[test]
fn the_copy_count_is_dragged_to_the_limit_and_a_move_of_nothing_fails_in_words() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Copies");
    let pin = boss(&mut e, doc, 0.0, 0.0, 4.0, 4.0, 4.0);
    begin(&mut e, doc, "Move/Copy Bodies");
    let copies = |n: u32| {
        motion(
            json!({"how": "translate", "translate": [6.0, 0.0, 0.0], "copy": true, "count": n}),
            &[&pin],
        )
    };
    let f = create(&mut e, doc, copies(1));
    for n in [1u32, 3, 50, 3, 1] {
        update(&mut e, doc, &f, copies(n));
        let c = centres(&mut e, doc);
        assert_eq!(c.len(), n as usize + 1, "{n}");
        for (k, p) in c.iter().enumerate() {
            assert!(near(p[0], 2.0 + 6.0 * k as f64, 1e-9), "{n}: {k}");
        }
        assert_eq!(bodies(&mut e, doc).len(), n as usize + 1);
    }
    let why = failure(&mut e, doc, &f, copies(10_001));
    assert!(why.contains("most copies allowed is 10000"), "{why}");
    // a move by a value of nothing builds, the body where it was: its
    // variables may bring it there, and the panel is what asks for a
    // distance
    for spec in [
        json!({"how": "translate", "translate": [0.0, 0.0, 0.0]}),
        json!({"how": "rotate", "about": "z", "angle": 0.0}),
        json!({"how": "along", "along": {"object": "X_Axis", "element": ""}, "distance": 0.0}),
    ] {
        update(&mut e, doc, &f, motion(spec, &[&pin]));
        let c = centres(&mut e, doc);
        assert_eq!(c.len(), 1, "{c:?}");
        assert!(near(c[0][0], 2.0, 1e-9), "{c:?}");
    }
    // to a point picked, and that point the one it goes from: refused
    let why = failure(
        &mut e,
        doc,
        &f,
        motion(
            json!({"how": "point_to_point", "from": {"object": "Origin001", "element": ""}, "to": {"object": "Origin001", "element": ""}}),
            &[&pin],
        ),
    );
    assert!(why.contains("two points are in the same place"), "{why}");
    update(&mut e, doc, &f, copies(4));
    commit(&mut e, doc);
    assert_eq!(bodies(&mut e, doc).len(), 5);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(bodies(&mut e, doc).len(), 1);
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(centres(&mut e, doc).len(), 5);
}

/// Every way of moving saved and opened: the specs read back the same, the
/// bodies where they were.
#[test]
fn every_way_of_moving_is_saved_and_opened_as_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Ways");
    let a = boss(&mut e, doc, 0.0, 0.0, 4.0, 4.0, 4.0);
    let b = boss(&mut e, doc, 10.0, 0.0, 4.0, 4.0, 4.0);
    let c = boss(&mut e, doc, 20.0, 0.0, 4.0, 4.0, 4.0);
    let mut made = vec![];
    for (body, extra) in [
        (
            &a,
            json!({"how": "translate", "translate": [0.0, 20.0, 0.0]}),
        ),
        (
            &b,
            json!({"how": "along", "along": {"object": "Y_Axis", "element": ""}, "distance": -15.0}),
        ),
        (
            &c,
            json!({"how": "rotate", "about": "y", "angle": 33.0, "centre": {"object": "Origin001", "element": ""}, "copy": true, "count": 2}),
        ),
    ] {
        made.push(create(&mut e, doc, motion(extra, &[body])));
    }
    let specs: Vec<Value> = made
        .iter()
        .map(|f| call(&mut e, "feature.get", json!({"doc": doc, "feature": f}))["call"].clone())
        .collect();
    let was = centres(&mut e, doc);
    let (mut again, opened) = saved_and_opened(&mut e, doc, "ways");
    let now = centres(&mut again, opened);
    assert_eq!(now.len(), was.len());
    for (x, y) in was.iter().zip(&now) {
        assert!((0..3).all(|k| near(x[k], y[k], 1e-9)), "{x:?} {y:?}");
    }
    for (f, want) in made.iter().zip(&specs) {
        let got = call(
            &mut again,
            "feature.get",
            json!({"doc": opened, "feature": f}),
        );
        assert_eq!(&got["call"], want, "{f}");
    }
}

/// Each body has its own centre and volume: the combine
/// of two boxes 16 apart (0..8 and 24..32) leaves a body of each, as a body
/// is one solid, centred at 4 and at 28 along x, beside the
/// box between them at 16.
#[test]
fn the_mass_properties_of_a_body_of_two_boxes_are_the_boxes_together() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Two");
    let a = boss(&mut e, doc, 0.0, 0.0, 8.0, 8.0, 4.0);
    let _middle = boss(&mut e, doc, 12.0, 0.0, 8.0, 8.0, 4.0);
    let c = boss(&mut e, doc, 24.0, 0.0, 8.0, 8.0, 4.0);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.combine", "version": 1, "inputs": {"main": [{"object": a}], "bodies": [{"object": c}]}, "options": {"combine": "add"}}),
    );
    let m = call(&mut e, "part.mass_properties", json!({"doc": doc}));
    let mut along: Vec<f64> = m["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            assert!(near(b["volume"].as_f64().unwrap(), 256.0, 1e-9), "{b}");
            let centre: [f64; 3] = serde_json::from_value(b["centre"].clone()).unwrap();
            assert!(
                near(centre[1], 4.0, 1e-9) && near(centre[2], 2.0, 1e-9),
                "{b}"
            );
            centre[0]
        })
        .collect();
    along.sort_by(f64::total_cmp);
    assert_eq!(along.len(), 3, "{along:?}");
    assert!(
        (0..3).all(|i| near(along[i], [4.0, 16.0, 28.0][i], 1e-9)),
        "{along:?}"
    );
}

/// A Move/Copy Bodies' copy given no look shows its original's material
/// and finish, following it until given its own; the original keeps its own.
#[test]
fn a_copy_looks_as_its_original_until_given_a_look_of_its_own() {
    let mut e = Engine::new(0);
    let (doc, [a, _, _]) = three(&mut e, "Looks");
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [a], "change": {"set": "look",
               "value": {"material": "Steel", "finish": "Brushed"}}}),
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": a}]},
               "params": {"dx": 0.0, "dy": 40.0, "dz": 0.0, "count": 1},
               "options": {"how": "translate", "copy": true}}),
    );
    let bodies = |e: &mut Engine| {
        call(e, "doc.tree", json!({"doc": doc}))["part"]["bodies"]
            .as_array()
            .unwrap()
            .clone()
    };
    let now = bodies(&mut e);
    assert_eq!(now.len(), 4, "the copy is a body of its own");
    let copy = now.last().unwrap().clone();
    assert_eq!(copy["material"], "Steel", "{copy}");
    assert_eq!(copy["finish"], "Brushed", "{copy}");
    // the original's changed: the copy follows; given its own, it keeps it
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [a], "change": {"set": "material", "value": "Brass"}}),
    );
    assert_eq!(bodies(&mut e).last().unwrap()["material"], "Brass");
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [copy["name"]], "change": {"set": "finish", "value": "Matte"}}),
    );
    let now = bodies(&mut e);
    assert_eq!(now.last().unwrap()["finish"], "Matte");
    assert_eq!(
        now.last().unwrap()["material"],
        "Brass",
        "its material still its original's"
    );
}

/// Whatever a feature makes out of a body looks as that body until given a
/// look of its own, and says which (`from`): a Cut's piece
/// past the first, a pattern's copies of that piece through
/// it; the original's finish changed, every one of them follows.
#[test]
fn what_a_feature_makes_of_a_body_looks_as_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Made from");
    let a = boss(&mut e, doc, -10.0, 0.0, 20.0, 10.0, 5.0);
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [a], "change": {"set": "look",
               "value": {"material": "Steel", "finish": "Brushed"}}}),
    );
    let bodies = |e: &mut Engine| {
        call(e, "doc.tree", json!({"doc": doc}))["part"]["bodies"]
            .as_array()
            .unwrap()
            .clone()
    };
    let original = bodies(&mut e)[0]["id"].clone();
    // cut in two by the YZ plane, both pieces kept
    create(
        &mut e,
        doc,
        json!({"tool": "feature.cut_bodies", "version": 1, "inputs": {"tool": [{"object": "YZ_Plane", "element": ""}], "bodies": [{"object": a}]}, "options": {"mode": "standard"}}),
    );
    let now = bodies(&mut e);
    assert_eq!(now.len(), 2, "{now:?}");
    let piece = now.iter().find(|x| x["id"] != original).unwrap().clone();
    assert_eq!(piece["from"], original, "{piece}");
    assert_eq!(piece["material"], "Steel", "{piece}");
    assert_eq!(piece["finish"], "Brushed", "{piece}");
    // the piece patterned along Y: two copies of it
    create(
        &mut e,
        doc,
        tool_call(
            "feature.linear_pattern",
            json!({"bodies": [{"object": piece["name"]}], "direction": [{"object": "Y_Axis", "element": ""}]}),
            json!({"spacing": 20.0, "count": 3}),
            json!({"of": "bodies"}),
        ),
    );
    let now = bodies(&mut e);
    let copies: Vec<&Value> = now.iter().filter(|x| x["from"] == piece["id"]).collect();
    assert_eq!(copies.len(), 2, "{now:?}");
    for c in &copies {
        assert_eq!(c["material"], "Steel", "{c}");
        assert_eq!(c["finish"], "Brushed", "{c}");
    }
    // the original's finish changed: the piece and its copies follow
    let name = now.iter().find(|x| x["id"] == original).unwrap()["name"].clone();
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [name], "change": {"set": "finish", "value": "Matte"}}),
    );
    let now = bodies(&mut e);
    assert_eq!(now.len(), 4, "{now:?}");
    for x in &now {
        assert_eq!(x["finish"], "Matte", "{x}");
        assert_eq!(x["material"], "Steel", "{x}");
    }
}

/// A Mirror's image of a body looks as its original as a Move/Copy Bodies'
/// copy does: its material and
/// finish followed until given its own, and it names its original
/// (`from`), so what a display state sets of the original it shows too.
/// A body the Mirror took no image of names none.
#[test]
fn a_mirror_image_looks_as_its_original_until_given_a_look_of_its_own() {
    let mut e = Engine::new(0);
    let (doc, [a, b, _]) = three(&mut e, "Mirror looks");
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [a], "change": {"set": "look",
               "value": {"material": "Steel", "finish": "Brushed"}}}),
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": a}, {"object": b}], "plane": [{"object": "XZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
    );
    let bodies = |e: &mut Engine| {
        call(e, "doc.tree", json!({"doc": doc}))["part"]["bodies"]
            .as_array()
            .unwrap()
            .clone()
    };
    let now = bodies(&mut e);
    assert_eq!(now.len(), 5, "an image of each, a body of its own");
    let of = |name: &String| now.iter().find(|x| &x["name"] == name).unwrap()["id"].clone();
    let (a_id, b_id) = (of(&a), of(&b));
    let image_of = |now: &[Value], id: &Value| {
        now.iter()
            .find(|x| &x["from"] == id)
            .unwrap_or_else(|| panic!("an image of {id}: {now:?}"))
            .clone()
    };
    let image = image_of(&now, &a_id);
    assert_eq!(image["material"], "Steel", "{image}");
    assert_eq!(image["finish"], "Brushed", "{image}");
    let other = image_of(&now, &b_id);
    assert!(
        other["material"].is_null() && other["finish"].is_null(),
        "{other}"
    );
    for x in now.iter().filter(|x| x["id"] == a_id || x["id"] == b_id) {
        assert!(x["from"].is_null(), "an original is no copy: {x}");
    }
    // the original's changed: the image follows; given its own, it keeps it
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [a], "change": {"set": "material", "value": "Brass"}}),
    );
    assert_eq!(image_of(&bodies(&mut e), &a_id)["material"], "Brass");
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [image["name"]], "change": {"set": "finish", "value": "Matte"}}),
    );
    let now = bodies(&mut e);
    assert_eq!(image_of(&now, &a_id)["finish"], "Matte");
    assert_eq!(
        image_of(&now, &a_id)["material"],
        "Brass",
        "its material still its original's"
    );
    // an image a later feature changes still names its original, and
    // follows it
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [b], "change": {"set": "material", "value": "Copper"}}),
    );
    let name = image_of(&bodies(&mut e), &b_id)["name"].clone();
    create(
        &mut e,
        doc,
        move_call(objects(&[&name]), &json!({"translate": [0.0, 0.0, 30.0]})),
    );
    let moved = image_of(&bodies(&mut e), &b_id);
    assert_ne!(moved["name"], name, "the Move changed it: {moved}");
    assert_eq!(moved["from"], b_id, "{moved}");
    assert_eq!(moved["material"], "Copper", "{moved}");
}

/// A Mirror of two features whose images touch nothing
/// makes a body of each, each with an id and a name of its own: the second
/// had the first's, and one name stood for two bodies.
#[test]
fn a_mirror_of_two_features_apart_makes_a_body_of_each() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Images apart");
    boss(&mut e, doc, 0.0, 0.0, 80.0, 40.0, 10.0);
    let a = boss(&mut e, doc, 20.0, 50.0, 10.0, 10.0, 10.0);
    let b = boss(&mut e, doc, 50.0, 50.0, 10.0, 10.0, 10.0);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"features": [{"object": a}, {"object": b}], "plane": [{"object": "YZ_Plane", "element": ""}]}, "options": {"of": "features"}}),
    );
    let all = tree(&mut e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(all.len(), 5, "{all:?}");
    for key in ["id", "label"] {
        let mut seen: Vec<&str> = all.iter().map(|b| b[key].as_str().unwrap()).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 5, "{key}: {all:?}");
    }
}
