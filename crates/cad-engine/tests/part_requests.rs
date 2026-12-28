//! The part requests besides features, as the app makes them
//! (`part.set_bodies`, `part.library_step`, `shape.locate`,
//! `shape.distance`, `part.mass_properties`): what the user gives a body
//! kept by the body through the features after it, its undo, a crash (the
//! journal), a save and an open; library renames on bodies at the bar and
//! not; Move/Copy's references where its build takes them; Measure's
//! distances; each body weighed again only once its shape changed.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

fn set(e: &mut Engine, doc: DocId, bodies: &[&str], change: Value) -> Value {
    call(
        e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": bodies, "change": change}),
    )
}

/// The bodies at the bar: (label, material, finish, mass).
fn looks(t: &Value) -> Vec<Value> {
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

fn body_names(t: &Value) -> Vec<String> {
    t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_owned())
        .collect()
}

/// part-materials, part-outliner-rename: a body's
/// name, material, finish and mass are the body's, kept through a fillet
/// on it (a new state of it, another `Body::name`), undone and made again
/// one step at a time, and back after a crash and after a save.
#[test]
fn what_a_body_is_given_stays_with_it() {
    let dir = scratch("body-records");
    let mut e = Engine::with_options(0, journaled(&dir));
    let doc = part(&mut e, "Given");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 20.0, 10.0);
    boss(&mut e, doc, 40.0, 0.0, 10.0, 10.0, 10.0);
    let t = tree(&mut e, doc);
    let names = body_names(&t);
    assert_eq!(names.len(), 2);
    set(
        &mut e,
        doc,
        &[&names[0]],
        json!({"set": "label", "value": "Base"}),
    );
    set(
        &mut e,
        doc,
        &[&names[0], &names[1]],
        json!({"set": "material", "value": "Steel"}),
    );
    set(
        &mut e,
        doc,
        &[&names[1]],
        json!({"set": "finish", "value": "Anodised"}),
    );
    let t = set(
        &mut e,
        doc,
        &[&names[1]],
        json!({"set": "mass", "value": {"mass": 1.5, "centre": [null, 2.0, null]}}),
    );
    assert_eq!(
        looks(&t),
        [
            json!(["Base", "Steel", null, null]),
            json!(["Boss-Extrude2", "Steel", "Anodised", {"mass": 1.5, "centre": [null, 2.0, null]}]),
        ]
    );
    assert_eq!(t["undo"][0], "Override Mass");
    assert_eq!(t["modified"], true);
    // a fillet on the base: a new state of it, its name the fillet's; the
    // base keeps all it was given
    fillet(&mut e, doc, 20.0, 20.0, 2.0);
    let t = tree(&mut e, doc);
    assert_ne!(body_names(&t)[0], names[0], "a new state");
    assert_eq!(looks(&t)[0], json!(["Base", "Steel", null, null]));
    // each step undone in turn
    let mut seen = vec![looks(&t)];
    for _ in 0..5 {
        seen.push(looks(&call(&mut e, "doc.undo", json!({"doc": doc}))));
    }
    assert_eq!(
        seen[1][0],
        json!(["Base", "Steel", null, null]),
        "the fillet undone"
    );
    assert_eq!(seen[2][1][3], Value::Null, "the mass undone");
    assert_eq!(seen[3][1][2], Value::Null, "the finish undone");
    assert_eq!(seen[4][0][1], Value::Null, "the material undone");
    assert_eq!(seen[5][0][0], "Boss-Extrude1", "the name undone");
    for _ in 0..5 {
        call(&mut e, "doc.redo", json!({"doc": doc}));
    }
    let t = tree(&mut e, doc);
    assert_eq!(looks(&t), seen[0], "all made again");
    // a crash: the journal brings it all back
    let journal = journal_of(&e, doc, &dir);
    drop(e);
    let (mut back, id) = recovered(&journal, journaled(&dir)).expect("recovered");
    assert_eq!(looks(&tree(&mut back, id)), seen[0], "recovered");
    // saved and opened: kept, nothing to undo
    let (mut opened, id) = saved_and_opened(&mut back, id, "body-records");
    let t = tree(&mut opened, id);
    assert_eq!(looks(&t), seen[0], "saved and opened");
    assert!(t["undo"].as_array().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

/// What the kernel refuses, the engine refuses in its words: a body that
/// is not at the bar, a mass that is none; a name given back by null or
/// an empty one, the default again; a change that changes nothing makes no
/// step.
#[test]
fn a_bodys_changes_refused_and_given_back() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Refused");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 10.0);
    let name = body_names(&tree(&mut e, doc))[0].clone();
    let why = refused(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": ["Nothing"], "change": {"set": "label", "value": "X"}}),
    );
    assert_eq!(why, "That body is no longer in the part");
    let why = refused(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [name], "change": {"set": "mass", "value": {"mass": 0.0}}}),
    );
    assert_eq!(why, "a mass must be more than 0 kg");
    let t = set(
        &mut e,
        doc,
        &[&name],
        json!({"set": "label", "value": "Block"}),
    );
    assert_eq!(looks(&t)[0][0], "Block");
    let steps = t["undo"].as_array().unwrap().len();
    let t = set(
        &mut e,
        doc,
        &[&name],
        json!({"set": "label", "value": "   "}),
    );
    assert_eq!(looks(&t)[0][0], "Boss-Extrude1", "empty: the default");
    let t = set(
        &mut e,
        doc,
        &[&name],
        json!({"set": "label", "value": null}),
    );
    assert_eq!(
        t["undo"].as_array().unwrap().len(),
        steps + 1,
        "nothing changed: no step"
    );
    let t = set(
        &mut e,
        doc,
        &[&name],
        json!({"set": "look", "value": {"material": "Brass", "finish": "Satin"}}),
    );
    assert_eq!(t["undo"][0], "Apply Brass");
    let t = set(
        &mut e,
        doc,
        &[&name],
        json!({"set": "finish", "value": null}),
    );
    assert_eq!(t["undo"][0], "Apply Raw");
    let t = set(
        &mut e,
        doc,
        &[&name],
        json!({"set": "material", "value": null}),
    );
    assert_eq!(t["undo"][0], "Remove Material");
    assert_eq!(looks(&t)[0], json!(["Boss-Extrude1", null, null, null]));
}

/// part-materials-own, part-body-properties: a
/// library entry renamed follows on every body naming it, those rolled
/// past too, in the library edit's one step; a deleted one is unset.
#[test]
fn a_library_entry_renamed_follows_on_its_bodies() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Library");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 10.0);
    let second = boss(&mut e, doc, 20.0, 0.0, 10.0, 10.0, 10.0);
    let names = body_names(&tree(&mut e, doc));
    set(
        &mut e,
        doc,
        &[&names[0], &names[1]],
        json!({"set": "material", "value": "Mild Steel"}),
    );
    set(
        &mut e,
        doc,
        &[&names[1]],
        json!({"set": "finish", "value": "Gloss"}),
    );
    // the second body rolled past: renamed all the same
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": second, "before": true}),
    );
    let t = call(
        &mut e,
        "part.library_step",
        json!({"doc": doc, "name": "Rename Material", "step": 4,
               "renames": [{"kind": "material", "from": "Mild Steel", "to": "Hard Steel"},
                           {"kind": "finish", "from": "Gloss", "to": null}]}),
    );
    assert_eq!(t["part"]["library_step"], 4);
    assert_eq!(t["undo"][0], "Rename Material");
    assert_eq!(
        looks(&t),
        [json!(["Boss-Extrude1", "Hard Steel", null, null])]
    );
    // rolled to the end
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": second}),
    );
    let t = tree(&mut e, doc);
    assert_eq!(
        looks(&t),
        [
            json!(["Boss-Extrude1", "Hard Steel", null, null]),
            json!(["Boss-Extrude2", "Hard Steel", null, null]),
        ],
        "the body rolled past renamed too, its deleted finish unset"
    );
    // undone: the names as they were, the number with them
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let t = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(t["part"]["library_step"], Value::Null);
    assert_eq!(looks(&t)[0][1], "Mild Steel");
}

/// feature-move-bodies-points, -along, -rotate: where
/// Move/Copy's references are, as the engine says before it builds, is
/// where its build takes them: the box moved from its vertex to the
/// origin lands with that vertex on the origin; moved along an edge, by
/// the edge's direction.
#[test]
fn move_copys_references_are_where_its_build_takes_them() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Moved");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 20.0, 10.0);
    boss(&mut e, doc, 40.0, -12.0, 20.0, 27.0, 16.0);
    let tall = body_names(&tree(&mut e, doc))[1].clone();
    let corner = vertex_at(&e, doc, [40.0, -12.0, 0.0]);
    let edge = edge_holding(&e, doc, [10.0, 0.0, 10.0]);
    let t = tree(&mut e, doc);
    let origin = t["part"]["origin"]["point"].as_str().unwrap().to_owned();
    let refs = json!([
        {"object": "Part", "element": corner},
        {"object": origin, "element": ""},
        {"object": "Part", "element": edge},
        {"object": "Z_Axis", "element": ""},
        {"object": "XZ_Plane", "element": ""},
        {"object": tall, "element": ""},
    ]);
    let places = call(&mut e, "shape.locate", json!({"doc": doc, "refs": refs}))["places"].clone();
    assert_eq!(places[0], json!({"point": [40.0, -12.0, 0.0]}), "{places}");
    assert_eq!(places[1], json!({"point": [0.0, 0.0, 0.0]}));
    let line = &places[2]["line"];
    assert_eq!(line["direction"].as_array().unwrap()[1], 0.0, "{line}");
    assert!((line["direction"][0].as_f64().unwrap().abs() - 1.0).abs() < 1e-12);
    assert!(
        places[2].get("point").is_none(),
        "a line's edge is no point"
    );
    assert_eq!(
        places[3],
        json!({"line": {"point": [0.0, 0.0, 0.0], "direction": [0.0, 0.0, 1.0]}})
    );
    assert_eq!(
        places[4],
        json!({"line": {"point": [0.0, 0.0, 0.0], "direction": [0.0, -1.0, 0.0]}})
    );
    assert_eq!(
        english(&places[5]["error"]),
        "Boss-Extrude2 is not an axis or a plane. Select an edge, a face or an axis."
    );
    // point to point: the corner onto the origin
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": tall}], "from": [{"object": "Part", "element": corner}], "to": [{"object": origin, "element": ""}]}, "options": {"how": "point_to_point"}}}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    let moved = e.docs[&doc].bodies_at_bar().unwrap();
    let m = moved.0[1].shape.shape.mass_properties().unwrap();
    for k in 0..3 {
        assert!(
            m.low[k].abs() < 1e-9,
            "its corner on the origin: {:?}",
            m.low
        );
    }
    // along the edge, 30: as far along its direction as the line says
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let d = [
        line["direction"][0].as_f64().unwrap(),
        line["direction"][1].as_f64().unwrap(),
        line["direction"][2].as_f64().unwrap(),
    ];
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": tall}], "along": [{"object": "Part", "element": edge}]}, "params": {"distance": 30.0}, "options": {"how": "along"}}}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    let moved = e.docs[&doc].bodies_at_bar().unwrap();
    let m = moved.0[1].shape.shape.mass_properties().unwrap();
    let want = [40.0 + 30.0 * d[0], -12.0 + 30.0 * d[1], 30.0 * d[2]];
    for k in 0..3 {
        assert!((m.low[k] - want[k]).abs() < 1e-9, "{:?} {want:?}", m.low);
    }
}

/// evaluate-measure: the shortest distance between two
/// picked elements and its ends: two boxes 5 apart face to face, a corner
/// to a face, a face and its own edge (touching), and a refusal in words.
#[test]
fn measure_gives_the_shortest_distance_and_its_ends() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Measured");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 10.0);
    boss(&mut e, doc, 15.0, 0.0, 10.0, 10.0, 10.0);
    let a = face_at(&e, doc, [10.0, 5.0, 5.0]);
    let b = face_at(&e, doc, [15.0, 5.0, 5.0]);
    let r = call(
        &mut e,
        "shape.distance",
        json!({"doc": doc, "object": "Part", "a": a, "b": b}),
    );
    assert!((r["distance"].as_f64().unwrap() - 5.0).abs() < 1e-12, "{r}");
    let p: [[f64; 3]; 2] = serde_json::from_value(r["points"].clone()).unwrap();
    assert!((p[0][0] - 10.0).abs() < 1e-12 && (p[1][0] - 15.0).abs() < 1e-12);
    assert!((p[0][1] - p[1][1]).abs() < 1e-12 && (p[0][2] - p[1][2]).abs() < 1e-12);
    let corner = vertex_at(&e, doc, [0.0, 0.0, 0.0]);
    let r = call(
        &mut e,
        "shape.distance",
        json!({"doc": doc, "object": "Part", "a": corner, "b": b}),
    );
    assert!(
        (r["distance"].as_f64().unwrap() - 15.0).abs() < 1e-12,
        "{r}"
    );
    assert_eq!(r["points"][0], json!([0.0, 0.0, 0.0]));
    let top = face_at(&e, doc, [5.0, 5.0, 10.0]);
    let rim = edge_holding(&e, doc, [5.0, 0.0, 10.0]);
    let r = call(
        &mut e,
        "shape.distance",
        json!({"doc": doc, "object": "Part", "a": top, "b": rim}),
    );
    assert!(
        r["distance"].as_f64().unwrap().abs() < 1e-12,
        "touching: {r}"
    );
    let why = refused(
        &mut e,
        "shape.distance",
        json!({"doc": doc, "object": "Part", "a": top, "b": "Face99"}),
    );
    assert_eq!(why, "That face is no longer on the part. Select it again.");
    let why = refused(
        &mut e,
        "shape.distance",
        json!({"doc": doc, "object": "Part", "a": top, "b": "Wire1"}),
    );
    assert_eq!(why, "Select a face, an edge or a vertex");
}

/// evaluate-mass-*: each body is weighed again only
/// once its shape changed; the one a fillet changed is weighed anew, the
/// other given as it was; an undo gives the first weighing back.
#[test]
fn a_body_is_weighed_again_only_once_it_changed() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Weighed");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 20.0, 10.0);
    boss(&mut e, doc, 40.0, 0.0, 10.0, 10.0, 10.0);
    let first = call(&mut e, "part.mass_properties", json!({"doc": doc}));
    let b = &first["bodies"];
    assert!(
        (b[0]["volume"].as_f64().unwrap() - 4000.0).abs() < 1e-9,
        "{b}"
    );
    assert!(
        (b[0]["area"].as_f64().unwrap() - 1600.0).abs() < 1e-9,
        "{b}"
    );
    let centre: [f64; 3] = serde_json::from_value(b[0]["centre"].clone()).unwrap();
    assert!(
        near(centre[0], 10.0, 1e-9) && near(centre[1], 10.0, 1e-9) && near(centre[2], 5.0, 1e-9)
    );
    // a box's inertia about its centre at unit density: m (b² + c²) / 12
    let ixx = 4000.0 * (20.0 * 20.0 + 10.0 * 10.0) / 12.0;
    assert!(
        (b[0]["inertia"][0][0].as_f64().unwrap() - ixx).abs() < 1e-6,
        "{b}"
    );
    assert!(b[0]["inertia"][0][1].as_f64().unwrap().abs() < 1e-6);
    fillet(&mut e, doc, 20.0, 20.0, 2.0);
    let second = call(&mut e, "part.mass_properties", json!({"doc": doc}));
    assert!(
        second["bodies"][0]["volume"].as_f64().unwrap() < 4000.0,
        "the filleted box weighed anew"
    );
    assert_eq!(
        second["bodies"][1], first["bodies"][1],
        "the other as it was"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let third = call(&mut e, "part.mass_properties", json!({"doc": doc}));
    assert_eq!(third, first, "undone: as first weighed");
}

/// Part Performance: `part.performance` rebuilds the
/// part whole and says each object it built, in the timeline's order, with
/// its time; the part is as it was, its tree (undo, unsaved, bodies and
/// their versions) the same, and its next rebuild builds nothing.
#[test]
fn a_timed_rebuild_times_each_feature_and_changes_nothing() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Timed");
    let a = boss(&mut e, doc, 0.0, 0.0, 20.0, 20.0, 10.0);
    let b = boss(&mut e, doc, 40.0, 0.0, 10.0, 10.0, 10.0);
    let before = tree(&mut e, doc);
    let r = call(&mut e, "part.performance", json!({"doc": doc}));
    let objects = r["objects"].as_array().unwrap();
    let names: Vec<&str> = objects
        .iter()
        .map(|o| o["object"].as_str().unwrap())
        .collect();
    let at = |n: &str| names.iter().position(|x| *x == n);
    let (ia, ib) = (
        at(&a).expect("the first timed"),
        at(&b).expect("the second timed"),
    );
    assert!(ia < ib, "in the timeline's order: {names:?}");
    assert!(
        objects
            .iter()
            .all(|o| o["seconds"].as_f64().unwrap() >= 0.0)
    );
    assert!(r["total"].as_f64().unwrap() > 0.0);
    assert!(r.get("stopped").is_none());
    assert_eq!(tree(&mut e, doc), before, "the part as it was");
    let again = call(&mut e, "doc.recompute", json!({"doc": doc, "force": false}));
    assert!(
        again["changed"].as_array().is_none_or(Vec::is_empty),
        "nothing changed: {}",
        again["changed"]
    );
}
