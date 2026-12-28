//! Cut and the surface tools on bodies as the app drives them:
//! a Cut session by a
//! sketch, its pieces and the ones deleted (what `removed` shows faint), a
//! piece found again after an edit before it, Mutual; Offset Surface,
//! Delete Face and its options, Thicken and Extend Surface each through a
//! session: built, what the app is told, every shape it asks for after each
//! step, Undo and Redo, a save and an open.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

/// A 45 x 27 x 10 box from (-20, -12) (the flows' box) and its body's id.
fn box_part(e: &mut Engine, label: &str) -> (DocId, String) {
    let doc = part(e, label);
    let b = boss(e, doc, -20.0, -12.0, 45.0, 27.0, 10.0);
    (doc, b)
}

fn cut(tool: &str, bodies: &[&str], delete: &[[f64; 3]]) -> Value {
    json!({"tool": "feature.cut_bodies", "version": 1, "inputs": {"tool": [{"object": tool, "element": ""}], "bodies": objects(&bodies), "pieces": pieces(&delete)}, "options": {"mode": "standard"}})
}

fn result(e: &mut Engine, doc: DocId, f: &str, spec: Value) -> Value {
    call(
        e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": spec}),
    )
}

/// The Cut session of the app's flow (feature-cut-sketch): a line across
/// the box at x = 2 cuts it in two (each a body, both named after the
/// Cut), its pieces said; the left one clicked: deleted, faint (what it
/// takes away), the box's other piece left; Undo and Redo; a save and an
/// open keep the pieces and what is deleted.
#[test]
fn a_cut_by_a_sketch_makes_two_bodies_and_deletes_the_one_clicked() {
    let mut e = Engine::new(0);
    let (doc, b) = box_part(&mut e, "Cut");
    let line = sketch_of(&mut e, doc, "XY", vec![line([2.0, -25.0], [2.0, 28.0])]);
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Cut");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": cut(&line, &[&b], &[])}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
    let f = r["feature"].as_str().unwrap().to_owned();
    let pieces = r["pieces"].as_array().unwrap();
    assert_eq!(pieces.len(), 2, "{r}");
    assert!(pieces.iter().all(|p| p["body"] == json!(b)));
    assert_eq!(r["refs"][0]["label"], "Boss-Extrude1");
    assert_eq!(bodies(&mut e, doc).len(), 2);
    let t = tree(&mut e, doc);
    let labels: Vec<&str> = t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["label"].as_str().unwrap())
        .collect();
    // a feature that leaves several bodies numbers them (36872c54)
    assert_eq!(labels, ["Cut1[1]", "Cut1[2]"]);
    // the pieces' objects are what their faces say they are
    let shown = shape(&mut e, doc, &f, "result");
    let named: Vec<&str> = shown["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["body"].as_str().unwrap())
        .collect();
    for p in pieces {
        assert!(named.contains(&p["object"].as_str().unwrap()), "{p}");
    }
    assert!(!refused(&mut e, "shape.tessellate", json!({"doc": doc, "object": f, "part": "removed", "linear_deflection": 0.1, "angular_deflection": 15.0})).is_empty());
    // the left piece clicked
    let r = result(&mut e, doc, &f, cut(&line, &[&b], &[[-10.0, 0.0, 10.0]]));
    assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
    let pieces = r["pieces"].as_array().unwrap();
    let clicked = |p: &&Value| p["points"] == json!([[-10.0, 0.0, 10.0]]);
    let left = pieces.iter().find(clicked).expect("the piece clicked");
    assert!(pieces.iter().any(|p| p["points"].is_null()));
    assert_eq!(bodies(&mut e, doc).len(), 1);
    assert!(near(volume(&mut e, doc), 23.0 * 27.0 * 10.0, 1e-6));
    let removed = shape(&mut e, doc, &f, "removed");
    let gone = bounds(&removed);
    assert!(
        near(gone[0][0], -20.0, 1e-6) && near(gone[1][0], 2.0, 1e-6),
        "{gone:?}"
    );
    // a click on the faint piece names it as the app was told
    assert_eq!(removed["faces"][0]["body"], left["object"]);
    commit(&mut e, doc);
    let after = bodies(&mut e, doc);
    // the kept piece keeps the box's id
    assert_eq!(after[0].1, b);
    undo_redo(&mut e, doc, &before, &after);
    let g = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    let pieces = g["call"]["inputs"]["pieces"].as_array().unwrap().clone();
    assert_eq!(pieces.len(), 1, "{g}");
    assert_eq!(pieces[0]["at"], json!([-10.0, 0.0, 10.0]));
    assert_eq!(g["call"]["inputs"]["tool"][0]["object"], json!(line));
    assert_eq!(g["pieces"].as_array().unwrap().len(), 2);
    let (mut again, opened) = saved_and_opened(&mut e, doc, "cut-sketch");
    assert_eq!(bodies(&mut again, opened), after);
    let g = call(
        &mut again,
        "feature.get",
        json!({"doc": opened, "feature": f}),
    );
    assert_eq!(g["pieces"].as_array().unwrap().len(), 2, "{g}");
    let removed = shape(&mut again, opened, &f, "removed");
    assert!(faces(&removed) >= 6);
}

/// A line that misses the box after an edit before the Cut: the Cut fails,
/// saying which body it does not cut, in the kernel's words.
#[test]
fn a_cut_that_misses_says_it_does_not_cut_the_body() {
    let mut e = Engine::new(0);
    let (doc, b) = box_part(&mut e, "Misses");
    let line = sketch_of(&mut e, doc, "XZ", vec![line([-30.0, 8.0], [35.0, 8.0])]);
    let f = create(&mut e, doc, cut(&line, &[&b], &[]));
    assert_eq!(bodies(&mut e, doc).len(), 2);
    // the box made 5 high: the line at 8 misses it
    let extrude = b.clone();
    let spec = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": extrude}),
    )["call"]
        .clone();
    let mut lower = spec.clone();
    lower["params"]["distance"] = json!(5.0);
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": extrude, "call": lower}),
    );
    assert_eq!(r["recompute"]["ok"], false);
    let t = tree(&mut e, doc);
    let card = status_of(&t, &f);
    assert_eq!(
        english(&card["message"]),
        "The cut does not reach Boss-Extrude1.",
        "{card}"
    );
}

/// A Cut of three boxes by a line that cuts the first only
/// names both it misses in one refusal: one too low for the line, one beside
/// it whose box the line's does not reach.
#[test]
fn a_cut_that_misses_several_bodies_names_them_all() {
    let mut e = Engine::new(0);
    let (doc, b) = box_part(&mut e, "Misses several");
    let low = boss(&mut e, doc, -20.0, 40.0, 45.0, 27.0, 5.0);
    let far = boss(&mut e, doc, 200.0, -12.0, 45.0, 27.0, 10.0);
    let line = sketch_of(&mut e, doc, "XZ", vec![line([-30.0, 8.0], [35.0, 8.0])]);
    let f = create(&mut e, doc, cut(&line, &[&b], &[]));
    let message = failure(&mut e, doc, &f, cut(&line, &[&b, &low, &far], &[]));
    assert_eq!(
        message,
        "The cut does not reach Boss-Extrude2 or Boss-Extrude3."
    );
}

/// The showcase's recesses: a bar cut by a surface it was extruded
/// through, then the surface deleted (Delete Body of the cutter by its
/// id): the bar's two pieces are left, each a body.
#[test]
fn a_surface_that_cut_a_bar_is_deleted_after_the_cut() {
    let mut e = Engine::new(0);
    let (doc, bar) = box_part(&mut e, "Recesses");
    let s = sketch_of(&mut e, doc, "XY", vec![line([0.0, -20.0], [0.0, 20.0])]);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 20.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
    );
    let ids: Vec<String> = tree(&mut e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    let cutter = ids.iter().find(|i| **i != bar).unwrap().clone();
    create(
        &mut e,
        doc,
        json!({"tool": "feature.cut_bodies", "version": 1, "inputs": {"tool": [{"object": cutter, "element": ""}], "bodies": [{"object": bar}]}, "options": {"mode": "standard"}}),
    );
    assert_eq!(bodies(&mut e, doc).len(), 3);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": tool_call("feature.delete_body", json!({"bodies": wholes(&[&cutter])}), json!({}), json!({}))}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let left = bodies(&mut e, doc);
    assert_eq!(left.len(), 2);
    // each half meshed alone by its name, as the showcase finds the right
    // one: both are the Cut's, so neither is an object of the part
    let mut sides: Vec<(f64, f64)> = left
        .iter()
        .map(|(name, _)| {
            let b = bounds(&shape(&mut e, doc, name, "result"));
            (b[0][0], b[1][0])
        })
        .collect();
    sides.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(
        near(sides[0].0, -20.0, 1e-6)
            && near(sides[0].1, 0.0, 1e-6)
            && near(sides[1].0, 0.0, 1e-6)
            && near(sides[1].1, 25.0, 1e-6),
        "{sides:?}"
    );
}

fn on_part(elements: &[&str]) -> Vec<Value> {
    elements
        .iter()
        .map(|x| json!({"object": "Part", "element": x}))
        .collect()
}

fn offset_spec(faces: &[&str], distance: f64) -> Value {
    json!({"tool": "feature.offset_surface", "version": 1, "inputs": {"faces": on_part(faces)}, "params": {"distance": distance}})
}

fn thicken_spec(bodies: &[&str], thickness: f64, side: &str, result: &str) -> Value {
    // added and merged, cut, or a new body (`result`, as the spec said it)
    let op = if result == "cut" { "cut" } else { "add" };
    tool_call(
        "feature.thicken",
        json!({ "bodies": objects(&bodies) }),
        json!({ "thickness": thickness }),
        json!({"side": side, "thicken_op": op, "thicken_merge": result == "add"}),
    )
}

fn delete_spec(faces: &[&str], option: &str) -> Value {
    json!({"tool": "feature.delete_face", "version": 1, "inputs": {"faces": on_part(faces)}, "options": {"delete_option": option}})
}

fn extend_spec(edges: &[&str], distance: f64, extension: &str) -> Value {
    json!({"tool": "feature.extend_surface", "version": 1, "inputs": {"edges": on_part(edges)}, "params": {"distance": distance}, "options": {"extension": extension}})
}

/// The body ids at the bar that `before` did not have.
fn new_bodies(e: &mut Engine, doc: DocId, before: &[(String, String)]) -> Vec<String> {
    bodies(e, doc)
        .into_iter()
        .filter(|b| !before.iter().any(|x| x.1 == b.1))
        .map(|b| b.1)
        .collect()
}

/// Offset Surface as the app drives it: the box's top carried up, down
/// and back as the arrow is dragged, the sheet where each step put it
/// (a mesh of each build, not the first's again); a surface body of its
/// own beside the box, named after it; Undo and Redo; a save and an open.
#[test]
fn an_offset_surface_follows_its_distance_as_it_is_dragged() {
    let mut e = Engine::new(0);
    let (doc, _) = box_part(&mut e, "Offset");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Offset Surface");
    let f = create(&mut e, doc, offset_spec(&[&top], 3.0));
    for d in [3.0, 5.5, 0.0, -2.0, 4.0] {
        update(&mut e, doc, &f, offset_spec(&[&top], d));
        let t = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(
            near(t[0][2], 10.0 + d, 1e-6) && near(t[1][2], 10.0 + d, 1e-6),
            "at {d}: {t:?}"
        );
        assert!(near(t[0][0], -20.0, 1e-6) && near(t[1][0], 25.0, 1e-6));
    }
    commit(&mut e, doc);
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 2);
    let t = tree(&mut e, doc);
    let kinds: Vec<&str> = t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["kind"].as_str().unwrap_or("solid"))
        .collect();
    assert_eq!(kinds[1], "surface", "{kinds:?}");
    undo_redo(&mut e, doc, &before, &after);
    let (mut again, opened) = saved_and_opened(&mut e, doc, "offset-surface");
    assert_eq!(bodies(&mut again, opened), after);
}

/// Thicken as the app drives it: a sheet 3 mm over the box made a solid,
/// its thickness and side changed as the panel changes them, the solid
/// where each says (Side 1 the way the arrow points); then a copy of the
/// top thickened and added, the box 2 mm taller and still one body.
#[test]
fn a_thicken_follows_its_thickness_and_side_and_adds_where_asked() {
    let mut e = Engine::new(0);
    let (doc, b) = box_part(&mut e, "Thicken");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let before = bodies(&mut e, doc);
    create(&mut e, doc, offset_spec(&[&top], 3.0));
    let sheet = new_bodies(&mut e, doc, &before).remove(0);
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Thicken");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": thicken_spec(&[&sheet], 1.0, "side1", "new_body")}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    let up = r["axis"][2].as_f64().unwrap() > 0.0;
    for (t, side) in [
        (1.0, "side1"),
        (2.5, "side1"),
        (2.0, "side2"),
        (2.0, "both"),
    ] {
        update(
            &mut e,
            doc,
            &f,
            thicken_spec(&[&sheet], t, side, "new_body"),
        );
        let (lo, hi) = match (side, up) {
            ("both", _) => (13.0 - t / 2.0, 13.0 + t / 2.0),
            ("side1", true) | ("side2", false) => (13.0, 13.0 + t),
            _ => (13.0 - t, 13.0),
        };
        let tool = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(
            near(tool[0][2], lo, 1e-6) && near(tool[1][2], hi, 1e-6),
            "{t} {side}: {tool:?}"
        );
    }
    commit(&mut e, doc);
    // the sheet used up: the box and the solid
    let after = bodies(&mut e, doc);
    assert_eq!(after.len(), 2, "{after:?}");
    assert!(near(volume(&mut e, doc), 45.0 * 27.0 * 12.0, 1e-6));
    undo_redo(&mut e, doc, &before, &after);
    // a copy of the top, thickened up and added: one taller box
    let mut e = Engine::new(0);
    let (doc, b2) = box_part(&mut e, "Thicken added");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let before = bodies(&mut e, doc);
    create(&mut e, doc, offset_spec(&[&top], 0.0));
    let sheet = new_bodies(&mut e, doc, &before).remove(0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": thicken_spec(&[&sheet], 2.0, "side1", "add")}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    if r["axis"][2].as_f64().unwrap() < 0.0 {
        update(
            &mut e,
            doc,
            r["feature"].as_str().unwrap(),
            thicken_spec(&[&sheet], 2.0, "side2", "add"),
        );
    }
    let left = bodies(&mut e, doc);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].1, b2);
    assert!(near(volume(&mut e, doc), 45.0 * 27.0 * 12.0, 1e-6));
    let _ = b;
}

/// Delete Face as the app drives it: the box's top taken out (the box a
/// surface, the top lit round its outline in order), filled again (a
/// solid of the box's volume), and Patch refused in words (nothing round
/// the top grows to close it).
#[test]
fn delete_face_opens_the_box_fills_it_again_and_says_why_it_cannot_patch() {
    let mut e = Engine::new(0);
    let (doc, b) = box_part(&mut e, "Delete Face");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    begin(&mut e, doc, "Delete Face");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": delete_spec(&[&top], "delete")}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    let t = tree(&mut e, doc);
    assert_eq!(t["part"]["bodies"][0]["kind"], "surface", "{t}");
    // the top's outline round in order: every point on its rim, no step
    // across it (the rim is 144 mm round, 48 points)
    let points: Vec<[f64; 3]> = serde_json::from_value(r["refs"][0]["points"].clone()).unwrap();
    assert!(points.len() >= 40, "{}", points.len());
    for p in &points {
        let on = near(p[2], 10.0, 1e-6)
            && (near(p[0], -20.0, 1e-6)
                || near(p[0], 25.0, 1e-6)
                || near(p[1], -12.0, 1e-6)
                || near(p[1], 15.0, 1e-6));
        assert!(on, "{p:?} is not on the top's rim");
    }
    for w in points.windows(2) {
        let d = ((w[0][0] - w[1][0]).powi(2) + (w[0][1] - w[1][1]).powi(2)).sqrt();
        assert!(d < 4.0, "a step of {d} mm across the top");
    }
    let r = update(&mut e, doc, &f, delete_spec(&[&top], "fill"));
    assert_eq!(r["recompute"]["ok"], true);
    assert_eq!(tree(&mut e, doc)["part"]["bodies"][0]["kind"], "solid");
    assert!(near(volume(&mut e, doc), 45.0 * 27.0 * 10.0, 1e-6));
    let why = failure(&mut e, doc, &f, delete_spec(&[&top], "patch"));
    assert!(why.contains("grow") || why.contains("close"), "{why}");
    commit(&mut e, doc);
    let _ = b;
}

/// Extend Surface as the app drives it: a sheet's edge carried on as its
/// distance is dragged, Linear and Same Surface; the face it grows still
/// the Offset's (what made the face it carries on), so a running Extend
/// does not tint the whole sheet as new (the flow surface-extend).
#[test]
fn an_extended_sheet_grows_past_its_edge_as_it_is_dragged() {
    let mut e = Engine::new(0);
    let (doc, _) = box_part(&mut e, "Extend");
    let top = face_at(&e, doc, [0.0, 0.0, 10.0]);
    let offset = create(&mut e, doc, offset_spec(&[&top], 3.0));
    let edge = edge_holding(&e, doc, [25.0, 0.0, 13.0]);
    begin(&mut e, doc, "Extend Surface");
    let f = create(&mut e, doc, extend_spec(&[&edge], 4.0, "linear"));
    for (d, how) in [
        (4.0, "linear"),
        (6.0, "linear"),
        (1.5, "linear"),
        (1.5, "same_surface"),
        (7.0, "same_surface"),
    ] {
        update(&mut e, doc, &f, extend_spec(&[&edge], d, how));
        let all = shape(&mut e, doc, &f, "result");
        let b = bounds(&all);
        assert!(near(b[1][0], 25.0 + d, 1e-6), "{d} {how}: {b:?}");
        // the faces of the sheet (above the box) and who made them
        let makers: Vec<&str> = all["faces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["body"] != all["faces"][0]["body"])
            .map(|x| x["made_by"].as_str().unwrap_or(""))
            .collect();
        // a flat sheet carried on either way is one face (Linear's strip
        // a plane, as the kernel's ruled surface between two lines is),
        // the sheet grown: the Offset's
        assert_eq!(makers, [offset.as_str()], "{d} {how}");
    }
    commit(&mut e, doc);
}

/// Mutual: two boxes that overlap cut each other, four pieces, each a
/// body, the overlap twice (once of each).
#[test]
fn two_boxes_cut_each_other_into_four_bodies() {
    let mut e = Engine::new(0);
    let (doc, a) = box_part(&mut e, "Mutual");
    let b = boss(&mut e, doc, 10.0, 5.0, 30.0, 20.0, 6.0);
    let f = create(
        &mut e,
        doc,
        json!({"tool": "feature.cut_bodies", "version": 1, "inputs": {"bodies": [{"object": a}, {"object": b}]}, "options": {"mode": "mutual"}}),
    );
    let all = bodies(&mut e, doc);
    assert_eq!(all.len(), 4, "{all:?}");
    let overlap = 15.0 * 10.0 * 6.0;
    let total = 45.0 * 27.0 * 10.0 + 30.0 * 20.0 * 6.0;
    assert!(near(volume(&mut e, doc), total, 1e-6));
    let vols: Vec<f64> = (0..4).map(|i| volume_of(&mut e, doc, i)).collect();
    assert_eq!(
        vols.iter().filter(|v| near(**v, overlap, 1e-6)).count(),
        2,
        "{vols:?}"
    );
    let g = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(g["call"]["options"]["mode"], "mutual");
    assert_eq!(g["pieces"].as_array().unwrap().len(), 4);
}

/// A surface that curves more tightly than it is thickened says so on its row,
/// whether the solid builds or not: an oval's side, whose ends
/// have a radius of 0.4, thickened inwards. Outwards, or by less, it says nothing.
#[test]
fn a_thicken_says_where_its_surface_folds_over() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Oval");
    let oval = Geometry::Ellipse {
        center: [0.0, 0.0],
        major_radius: 10.0,
        minor_radius: 2.0,
        angle: 0.0,
    };
    let s = sketch_of(&mut e, doc, "XY", vec![oval]);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 7.0}, "options": {"end": "blind", "operation": "add"}}),
    );
    let side = face_at(&e, doc, [0.0, 2.0, 3.5]);
    let before = bodies(&mut e, doc);
    create(&mut e, doc, offset_spec(&[&side], 0.0));
    let sheet = new_bodies(&mut e, doc, &before).remove(0);
    begin(&mut e, doc, "Thicken");
    let first = thicken_spec(&[&sheet], 1.0, "side1", "new_body");
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": first}));
    let f = r["feature"].as_str().unwrap().to_owned();
    let mut said = |t: f64, side: &str| {
        let spec = thicken_spec(&[&sheet], t, side, "new_body");
        let to = json!({"doc": doc, "feature": f, "call": spec});
        call(&mut e, "feature.update", to);
        let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
        text_of(&got["refs"][0]["problem"]).map(str::to_owned)
    };
    // side 1 is out of the solid the face was copied from
    assert_eq!(said(1.0, "side1"), None);
    assert_eq!(said(0.3, "side2"), None);
    for (t, side, on_a_side) in [(0.5, "side2", "0.5"), (1.2, "both", "0.6")] {
        let words = said(t, side).expect("it folds over");
        assert!(words.contains("a radius of 0.4 mm"), "{words}");
        assert!(words.contains(&format!("({on_a_side} mm)")), "{words}");
    }
}

/// The surface showcase's lens glass: a lens's front disc copied a little
/// ahead of it, a millimetre wider (Extend Surface, Linear: its round
/// edge carried on straight out across its plane) and thickened into a
/// clear disc of its own.
#[test]
fn a_lens_glass_is_a_disc_copied_widened_and_thickened() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Lens");
    let s = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::Circle {
            center: [0.0, 0.0],
            radius: 7.0,
        }],
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 7.0}, "options": {"end": "blind", "operation": "add"}}),
    );
    let front = face_at(&e, doc, [0.0, 0.0, 7.0]);
    let before = bodies(&mut e, doc);
    create(&mut e, doc, offset_spec(&[&front], 0.5));
    let sheet = new_bodies(&mut e, doc, &before).remove(0);
    let rim = edge_holding(&e, doc, [7.0, 0.0, 7.5]);
    create(&mut e, doc, extend_spec(&[&rim], 1.0, "linear"));
    let before = bodies(&mut e, doc);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": thicken_spec(&[&sheet], 0.8, "side1", "new_body")}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let glass = new_bodies(&mut e, doc, &before);
    assert_eq!(glass.len(), 1, "{glass:?}");
    // a disc of radius 8, 0.8 thick: its rim an interpolated curve
    // through 96 points of the circle (the kernel's Linear strip), a
    // ten-thousandth of a cubic millimetre in
    let v = volume(&mut e, doc) - std::f64::consts::PI * 49.0 * 7.0;
    assert!(
        near(v, std::f64::consts::PI * 64.0 * 0.8, 1e-3),
        "the glass's volume {v}"
    );
}

/// A Cut's slices are made while features before it build, on threads with
/// nothing to do (`cad-features`' `ahead.rs`); with one
/// thread none is. Cuts of boxes each with a surface of its own, two of them
/// of one box, one after a feature that changes its box first: every result
/// and every name the same either way, and after a box before them all is
/// made another size, that undone and done again, the bar rolled back and
/// forward, and a rebuild of everything.
#[test]
fn cuts_sliced_ahead_of_their_turn_make_what_they_make_in_it() {
    let made = |threads: usize| {
        let options = cad_engine::Options {
            threads,
            ..Default::default()
        };
        let mut e = Engine::with_options(0, options);
        let doc = part(&mut e, "Ahead");
        let first = rectangle(&mut e, doc, -20.0, -12.0, 45.0, 27.0);
        let mut boxes = vec![create(
            &mut e,
            doc,
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": first}]}, "params": {"distance": 10.0}, "options": {"end": "blind", "operation": "add", "merge": false}}),
        )];
        for k in 1..5 {
            let y = -12.0 + 40.0 * f64::from(k);
            boxes.push(boss(&mut e, doc, -20.0, y, 45.0, 27.0, 10.0));
        }
        // a surface across each box, and a second one across what the first
        // cut leaves of the first box under its own id
        let mut cutters = vec![];
        for (k, x) in [(0, 0.0), (1, 1.0), (2, 2.0), (3, 3.0), (4, 4.0), (0, 9.0)] {
            let y = 40.0 * f64::from(k);
            let s = sketch_of(&mut e, doc, "XY", vec![line([x, y - 20.0], [x, y + 20.0])]);
            let had = bodies(&mut e, doc);
            create(
                &mut e,
                doc,
                json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 20.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
            );
            let now = bodies(&mut e, doc);
            cutters.push(now.iter().find(|b| !had.contains(b)).unwrap().1.clone());
        }
        // the fourth box is changed before it is cut
        let edge = edge_holding(&e, doc, [-20.0, 108.0, 5.0]);
        create(
            &mut e,
            doc,
            json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 2.0}, "options": {"type": "fillet"}}),
        );
        let mut cuts = vec![];
        for (k, cutter) in cutters.iter().enumerate() {
            let body = &boxes[k % 5];
            cuts.push(create(&mut e, doc, cut(cutter, &[body], &[])));
        }
        let mut out = vec![results(&e, doc)];
        resize(&mut e, doc, &first, -20.0, -12.0, 50.0, 25.0);
        out.push(results(&e, doc));
        call(&mut e, "doc.undo", json!({"doc": doc}));
        out.push(results(&e, doc));
        call(&mut e, "doc.redo", json!({"doc": doc}));
        out.push(results(&e, doc));
        call(
            &mut e,
            "feature.set_tip",
            json!({"doc": doc, "feature": cuts[2]}),
        );
        out.push(results(&e, doc));
        // (to the last: with none named it goes above the first)
        call(
            &mut e,
            "feature.set_tip",
            json!({"doc": doc, "feature": cuts[5]}),
        );
        out.push(results(&e, doc));
        call(&mut e, "doc.recompute", json!({"doc": doc}));
        out.push(results(&e, doc));
        (out, volumes(&e, doc))
    };
    let alone = made(1);
    assert_eq!(alone.0[0].len(), alone.0[1].len());
    assert_eq!(alone.0[1], alone.0[3], "done again");
    assert_eq!(alone.0[1], alone.0[5], "rolled back and forward");
    assert_eq!(alone.0[1], alone.0[6], "all built again");
    assert_eq!(alone, made(8));
}
