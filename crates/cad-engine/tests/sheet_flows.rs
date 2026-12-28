//! Sheet metal as the app drives it:
//! a Base Flange through a session, the flat asked for and meshed, every shape
//! the app asks for after each step, Undo and Redo, a save and an open with no
//! rebuild; and looking at the flat changing nothing of the part.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::FRAC_PI_2;

const EXACT: f64 = 1e-6;

fn flange(sketch: &str, thickness: f64, radius: f64, k: f64, depth: f64) -> Value {
    json!({"tool": "feature.base_flange", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"sheet_thickness": thickness, "radius": radius, "k": k, "depth": depth}, "options": {"sheet_side": "one"}})
}

/// An L: 60 along x, 40 up y, the sheet inside the corner.
fn an_l(e: &mut Engine, doc: DocId) -> String {
    sketch_of(
        e,
        doc,
        "XY",
        vec![
            line([0.0, 0.0], [60.0, 0.0]),
            line([60.0, 0.0], [60.0, 40.0]),
        ],
    )
}

fn flat(e: &mut Engine, doc: DocId) -> Value {
    call(e, "part.flat", json!({"doc": doc}))
}

/// The closed form for that L at thickness 2, radius 3.
fn l_length(k: f64) -> f64 {
    55.0 + FRAC_PI_2 * (3.0 + k * 2.0) + 35.0
}

#[test]
fn a_base_flange_makes_a_solid_that_is_a_sheet_and_lies_flat() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = an_l(&mut e, doc);
    begin(&mut e, doc, "Base Flange");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": flange(&s, 2.0, 3.0, 0.4, 30.0)}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
    commit(&mut e, doc);

    // a solid to everything that asks, and a sheet too
    let t = tree(&mut e, doc);
    let body = &t["part"]["bodies"][0];
    assert_eq!(body["kind"], "solid");
    assert_eq!(body["sheet"]["thickness"], 2.0);
    assert_eq!(body["sheet"]["bends"], 1);
    assert_eq!(body["label"], "Base-Flange1");

    // folded and flat, each as the app asks for it
    let folded = shape(&mut e, doc, "Part", "result");
    let [lo, hi] = bounds(&folded);
    assert!(near(hi[0] - lo[0], 60.0, EXACT), "{lo:?} {hi:?}");
    assert!(near(hi[1] - lo[1], 40.0, EXACT));
    // level with the Top plane, though no panel of the L is
    let laid = shape(&mut e, doc, "Part", "flat");
    let [lo, hi] = bounds(&laid);
    assert!(near(hi[0] - lo[0], l_length(0.4), EXACT), "{lo:?} {hi:?}");
    assert!(near(hi[1] - lo[1], 30.0, EXACT));
    assert!(near(hi[2] - lo[2], 2.0, EXACT));

    // what the view and a panel are told of it
    let f = flat(&mut e, doc);
    let one = &f["bodies"][0];
    assert!(one.get("refused").is_none(), "{one}");
    assert_eq!(one["thickness"], 2.0);
    let bend = &one["bends"][0];
    assert_eq!(bend["up"], true);
    assert!(near(bend["k"].as_f64().unwrap(), 0.4, 1e-9));
    assert!(near(bend["angle"].as_f64().unwrap(), 90.0, 1e-9));
    assert!(near(bend["radius"].as_f64().unwrap(), 3.0, 1e-9));
    assert!(near(
        bend["allowance"].as_f64().unwrap(),
        FRAC_PI_2 * 3.8,
        1e-9
    ));
}

#[test]
fn looking_at_the_flat_changes_nothing_of_the_part() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = an_l(&mut e, doc);
    create(&mut e, doc, flange(&s, 2.0, 3.0, 0.4, 30.0));
    let before = results(&e, doc);
    let tree_before = tree(&mut e, doc);
    let state_before = state(&mut e, doc);
    for _ in 0..3 {
        shape(&mut e, doc, "Part", "flat");
        flat(&mut e, doc);
    }
    // to the last bit: laying a sheet out once wrote to the body's vertices
    assert_eq!(results(&e, doc), before, "the body is untouched");
    assert_eq!(tree(&mut e, doc), tree_before);
    assert_eq!(state(&mut e, doc), state_before);
    // the folded part is as it was, whatever was asked in between
    let [lo, hi] = bounds(&shape(&mut e, doc, "Part", "result"));
    assert!(near(hi[1] - lo[1], 40.0, EXACT));
}

#[test]
fn an_edit_shows_in_the_flat_and_undo_takes_it_back() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = an_l(&mut e, doc);
    let f = create(&mut e, doc, flange(&s, 2.0, 3.0, 0.4, 30.0));
    let was = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(was[1][0] - was[0][0], l_length(0.4), EXACT));

    // the K alone: the flat moves, the folded shape does not
    let folded = bounds(&shape(&mut e, doc, "Part", "result"));
    begin(&mut e, doc, "Edit");
    let r = update(&mut e, doc, &f, flange(&s, 2.0, 3.0, 0.5, 30.0));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    commit(&mut e, doc);
    let now = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(now[1][0] - now[0][0], l_length(0.5), EXACT));
    let same = bounds(&shape(&mut e, doc, "Part", "result"));
    for side in 0..2 {
        for k in 0..3 {
            assert!(
                near(same[side][k], folded[side][k], EXACT),
                "{same:?} {folded:?}"
            );
        }
    }

    call(&mut e, "doc.undo", json!({"doc": doc}));
    let back = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(back[1][0] - back[0][0], l_length(0.4), EXACT));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    let again = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(again[1][0] - again[0][0], l_length(0.5), EXACT));
}

#[test]
fn a_saved_part_is_still_a_sheet_with_no_rebuild() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = an_l(&mut e, doc);
    create(&mut e, doc, flange(&s, 2.0, 3.0, 0.4, 30.0));
    let laid = flat(&mut e, doc);
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-saved");
    let t = tree(&mut opened, again);
    assert_eq!(t["part"]["bodies"][0]["sheet"]["thickness"], 2.0);
    assert_eq!(t["part"]["bodies"][0]["kind"], "solid");
    assert_eq!(flat(&mut opened, again), laid);
    let [lo, hi] = bounds(&shape(&mut opened, again, "Part", "flat"));
    assert!(near(hi[0] - lo[0], l_length(0.4), EXACT));
}

#[test]
fn a_feature_opened_for_editing_gives_back_what_made_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = an_l(&mut e, doc);
    let f = create(&mut e, doc, flange(&s, 2.0, 3.0, 0.4, 30.0));
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    let c = &got["call"];
    assert_eq!(c["tool"], "feature.base_flange", "{got}");
    assert_eq!(c["params"]["sheet_thickness"], 2.0);
    assert_eq!(c["params"]["radius"], 3.0);
    assert_eq!(c["params"]["k"], 0.4);
    assert_eq!(c["params"]["depth"], 30.0);
}

#[test]
fn a_sheet_that_does_not_lie_flat_says_why_and_stays_folded_in_the_flat_view() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = an_l(&mut e, doc);
    create(&mut e, doc, flange(&s, 2.0, 3.0, 0.4, 30.0));
    // a slot cut straight through the bend, not square to the sheet there
    assert!(flat(&mut e, doc)["bodies"][0].get("refused").is_none());
    let c = sketch_of(&mut e, doc, "XZ", rect(57.0, 10.0, 2.0, 5.0));
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": c}]}, "params": {"distance": 200.0}, "options": {"end": "mid_plane", "operation": "cut"}}),
    );
    let told = flat(&mut e, doc);
    let why = text_of(&told["bodies"][0]["refused"]).unwrap_or_default();
    assert!(
        why.contains("right angles") || why.contains("Normal Cut"),
        "{told}"
    );
    assert!(told["bodies"][0]["at"].is_array(), "it says where: {told}");
    // shown as it is, folded, rather than wrong
    let folded = bounds(&shape(&mut e, doc, "Part", "result"));
    assert_eq!(bounds(&shape(&mut e, doc, "Part", "flat")), folded);
}

#[test]
fn only_the_part_lies_flat() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = an_l(&mut e, doc);
    let f = create(&mut e, doc, flange(&s, 2.0, 3.0, 0.4, 30.0));
    let why = refused(
        &mut e,
        "shape.tessellate",
        json!({
            "doc": doc, "object": f, "linear_deflection": 0.1,
            "angular_deflection": 20.0, "part": "flat"
        }),
    );
    assert!(why.contains("Only a part"), "{why}");
}

#[test]
fn a_plain_solid_has_no_flat_and_its_part_shows_as_it_is() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Solid");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 10.0);
    assert_eq!(flat(&mut e, doc)["bodies"], json!([]));
    let [lo, hi] = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(hi[2] - lo[2], 10.0, EXACT));
}

#[test]
fn the_engine_says_it_has_sheet_metal() {
    let mut e = Engine::new(0);
    let hello = call(&mut e, "kernel.hello", json!({}));
    let caps: Vec<&str> = hello["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    assert!(caps.contains(&"sheet_metal"), "{caps:?}");
}

// ---- Edge Flange ----

/// The edge whose middle is at `p`, as the app names it.
fn edge_near(e: &Engine, doc: DocId, p: [f64; 3]) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut at = 0u32;
    for b in bodies.iter() {
        for (i, edge) in b.shape.topology.edges.iter().enumerate() {
            let off = (0..3).map(|k| (edge.middle[k] - p[k]).abs()).sum::<f64>();
            if off < 1e-6 {
                return format!("Edge{}", at + i as u32 + 1);
            }
        }
        at += b.shape.topology.edges.len() as u32;
    }
    panic!("no edge with its middle at {p:?}");
}

fn plate(e: &mut Engine, doc: DocId, thickness: f64, radius: f64) -> (String, String) {
    let s = sketch_of(e, doc, "XY", rect(0.0, 0.0, 100.0, 60.0));
    let f = create(e, doc, plate_spec(&s, thickness, radius));
    (s, f)
}

fn plate_spec(sketch: &str, thickness: f64, radius: f64) -> Value {
    flange(sketch, thickness, radius, 0.4, 0.0)
}

fn edge_flange(edges: &[String], length: f64) -> Value {
    let edges: Vec<Value> = edges
        .iter()
        .map(|e| json!({"object": "Part", "element": e}))
        .collect();
    json!({"tool": "feature.edge_flange", "version": 1, "inputs": {"edges": edges}, "params": {"length": length, "angle": 90.0, "gap": 1.0}})
}

/// The flat length of a plate 60 deep with a flange of `l` on its far edge.
fn plate_flat(l: f64, t: f64, r: f64, k: f64) -> f64 {
    60.0 - (r + t) + FRAC_PI_2 * (r + k * t) + (l - (r + t))
}

#[test]
fn an_edge_flange_builds_is_named_and_lies_flat() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    begin(&mut e, doc, "Edge Flange");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": edge_flange(&[edge], 25.0)}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert!(r["anchor"].is_array(), "it says where its arrow goes: {r}");
    commit(&mut e, doc);
    let t = tree(&mut e, doc);
    let row = &t["objects"]["EdgeFlange"];
    assert_eq!(row["kind"]["kind"], "edge_flange", "{t}");
    assert_eq!(row["label"], "Edge-Flange1");
    assert_eq!(t["part"]["bodies"][0]["sheet"]["bends"], 1);
    assert_eq!(t["part"]["bodies"][0]["sheet"]["radius"], 3.0);
    let [lo, hi] = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(hi[1] - lo[1], plate_flat(25.0, 2.0, 3.0, 0.4), EXACT));
}

/// Its arrow's dot, at the anchor and the length along the axis, is the wall's top.
#[test]
fn its_arrow_is_read_from_where_the_length_is() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    let f = create(&mut e, doc, edge_flange(&[edge], 25.0));
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    let (a, x) = (&got["anchor"], &got["axis"]);
    let top = a[2].as_f64().unwrap() + 25.0 * x[2].as_f64().unwrap();
    assert!(near(top, 25.0, EXACT), "{got}");
    assert!(
        near(a[1].as_f64().unwrap(), 60.0, EXACT),
        "on the outer sharp: {got}"
    );
}

#[test]
fn a_flange_follows_an_edit_before_it_and_undo_takes_it_back() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (s, base) = plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[edge], 25.0));
    let length = |e: &mut Engine| {
        let [lo, hi] = bounds(&shape(e, doc, "Part", "flat"));
        hi[1] - lo[1]
    };
    assert!(near(length(&mut e), plate_flat(25.0, 2.0, 3.0, 0.4), EXACT));

    // thicker, and a new radius its bend follows: neither was typed on it
    begin(&mut e, doc, "Edit");
    let r = update(&mut e, doc, &base, plate_spec(&s, 3.0, 4.0));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    commit(&mut e, doc);
    assert!(near(length(&mut e), plate_flat(25.0, 3.0, 4.0, 0.4), EXACT));
    let [_, hi] = bounds(&shape(&mut e, doc, "Part", "result"));
    assert!(
        near(hi[2], 25.0, EXACT),
        "the wall's height from its outer sharp"
    );

    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(length(&mut e), plate_flat(25.0, 2.0, 3.0, 0.4), EXACT));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(length(&mut e), plate_flat(25.0, 3.0, 4.0, 0.4), EXACT));
}

#[test]
fn a_tray_saved_is_a_tray_opened_with_no_rebuild() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edges: Vec<String> = [
        [50.0, 60.0, 2.0],
        [100.0, 30.0, 2.0],
        [50.0, 0.0, 2.0],
        [0.0, 30.0, 2.0],
    ]
    .iter()
    .map(|p| edge_near(&e, doc, *p))
    .collect();
    let f = create(&mut e, doc, edge_flange(&edges, 25.0));
    let laid = flat(&mut e, doc);
    assert_eq!(laid["bodies"][0]["bends"].as_array().map(Vec::len), Some(4));
    assert!(laid["bodies"][0].get("refused").is_none(), "{laid}");
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-tray");
    assert_eq!(flat(&mut opened, again), laid);
    // opened for editing, it gives back what made it, its edges named as the
    // part before it has them, and builds again from that
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["tool"], "feature.edge_flange", "{got}");
    assert_eq!(
        got["call"]["inputs"]["edges"].as_array().map(Vec::len),
        Some(4)
    );
    begin(&mut e, doc, "Edit");
    let mut spec = got["call"].clone();
    spec["params"]["length"] = json!(30.0);
    let r = update(&mut e, doc, &f, spec);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    commit(&mut e, doc);
    let [_, hi] = bounds(&shape(&mut e, doc, "Part", "result"));
    assert!(near(hi[2], 30.0, EXACT));
}

#[test]
fn a_flange_on_a_plain_solid_says_what_to_do() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    boss(&mut e, doc, 0.0, 0.0, 100.0, 60.0, 5.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 5.0]);
    begin(&mut e, doc, "Edge Flange");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": edge_flange(&[edge], 25.0)}),
    );
    let why = text_of(&r["recompute"]["failures"][0]["message"]).unwrap_or_default();
    assert!(why.contains("Base Flange"), "{r}");
}

/// The same values sent again rebuild nothing, and still say why they do not
/// build: a value typed, then Tab, lost its reason from the tool's panel.
#[test]
fn a_build_sent_again_still_says_why_it_failed() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    begin(&mut e, doc, "Edge Flange");
    let good = edge_flange(std::slice::from_ref(&edge), 25.0);
    let made = call(&mut e, "feature.create", json!({"doc": doc, "call": good}));
    let f = made["feature"].as_str().unwrap().to_owned();
    let short = edge_flange(&[edge], 3.0);
    for _ in 0..2 {
        let why = failure(&mut e, doc, &f, short.clone());
        assert!(why.contains("too short for its bend"), "{why}");
    }
}

// ---- Normal Cut ----

#[test]
fn a_normal_cut_across_a_bend_lies_flat_as_drawn_and_follows_an_edit() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (s, base) = plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    let flange = create(&mut e, doc, edge_flange(&[edge], 25.0));
    let was = flat(&mut e, doc);
    assert!(was["bodies"][0].get("refused").is_none(), "{was}");
    // on the plate's own face plane, across the bend line
    let c = sketch_of(&mut e, doc, "XY", rect(40.0, 45.0, 10.0, 20.0));
    let cut = create(
        &mut e,
        doc,
        json!({"tool": "feature.normal_cut", "version": 1, "inputs": {"profile": [{"object": c}]}}),
    );
    let t = tree(&mut e, doc);
    assert_eq!(t["objects"][cut.as_str()]["label"], "Normal-Cut1", "{t}");
    let told = flat(&mut e, doc);
    assert!(told["bodies"][0].get("refused").is_none(), "{told}");
    // it opens for editing as it was made
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": cut}));
    assert_eq!(got["call"]["tool"], "feature.normal_cut", "{got}");
    assert_eq!(got["call"]["inputs"]["profile"][0]["object"], c.as_str());
    // what is before it changes, and it builds again on that
    begin(&mut e, doc, "Edit");
    let r = update(&mut e, doc, &base, plate_spec(&s, 3.0, 4.0));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    commit(&mut e, doc);
    assert_eq!(status_of(&tree(&mut e, doc), &cut)["state"], "ok");
    assert_eq!(status_of(&tree(&mut e, doc), &flange)["state"], "ok");
    let now = flat(&mut e, doc);
    assert!(now["bodies"][0].get("refused").is_none(), "{now}");
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-normal-cut");
    assert_eq!(flat(&mut opened, again), now);
}

/// A round hole wherever it falls in the flat, wholly on a bend or up the wall past it,
/// from a sketch on the plate: it took the end of the wall standing
/// over the bend for its panel, and nicked that.
#[test]
fn a_small_hole_on_a_bend_or_past_it_lies_flat() {
    // the bend runs from 55 to 60.97 in the flat
    let radii = 25.0 - 9.0;
    for (y, r) in [
        (57.985, 1.0),
        (59.0, 1.0),
        (57.0, 2.5),
        (62.0, 2.5),
        (65.0, 2.0),
    ] {
        let mut e = Engine::new(0);
        let doc = part(&mut e, "Sheet");
        plate(&mut e, doc, 2.0, 3.0);
        let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
        create(&mut e, doc, edge_flange(&[edge], 25.0));
        let volume = |e: &mut Engine| {
            call(e, "part.mass_properties", json!({"doc": doc}))["bodies"][0]["volume"]
                .as_f64()
                .expect("its volume")
        };
        let whole = volume(&mut e);
        let c = sketch_of(&mut e, doc, "XY", vec![circle(50.0, y, r)]);
        create(
            &mut e,
            doc,
            json!({"tool": "feature.normal_cut", "version": 1, "inputs": {"profile": [{"object": c}]}}),
        );
        let told = flat(&mut e, doc);
        assert!(
            told["bodies"][0].get("refused").is_none(),
            "{y} {r}: {told}"
        );
        // wholly on the bend: its area in the flat round the neutral layer, through
        // the sheet between the bend's radii; elsewhere a round hole's
        let area = std::f64::consts::PI * r * r;
        let took = whole - volume(&mut e);
        if y - r > 55.0 && y + r < 60.96 {
            assert!(
                near(took, area / 3.8 * radii / 2.0, 1e-2),
                "{y} {r}: {took}"
            );
        } else if y - r > 60.97 {
            assert!(near(took, area * 2.0, 1e-3), "{y} {r}: {took}");
        }
    }
}

/// A row of slots across a bend, from one: each takes what the first took, and the
/// sheet still lies flat.
#[test]
fn a_normal_cut_is_patterned_across_a_bend() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[edge], 25.0));
    let volume = |e: &mut Engine| {
        call(e, "part.mass_properties", json!({"doc": doc}))["bodies"][0]["volume"]
            .as_f64()
            .expect("its volume")
    };
    let whole = volume(&mut e);
    let c = sketch_of(&mut e, doc, "XY", rect(10.0, 45.0, 6.0, 20.0));
    let cut = create(
        &mut e,
        doc,
        json!({"tool": "feature.normal_cut", "version": 1, "inputs": {"profile": [{"object": c}]}}),
    );
    let one = whole - volume(&mut e);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.linear_pattern", "version": 1,
               "inputs": {"features": [{"object": cut}],
                          "direction": [{"object": "X_Axis", "element": ""}]},
               "params": {"spacing": 12.0, "count": 4}}),
    );
    assert!(near(whole - volume(&mut e), 4.0 * one, 1e-3));
    let told = flat(&mut e, doc);
    assert!(told["bodies"][0].get("refused").is_none(), "{told}");
}

// ---- Bend data ----

fn bends_of(e: &mut Engine, doc: DocId) -> Value {
    call(e, "part.bends", json!({"doc": doc}))
}

/// A plate with a flange on its far edge and one on its near edge: 100 x 60 in the
/// flat's other direction both, so one bend's length shows alone in the flat's run.
fn two_bends(e: &mut Engine, doc: DocId) -> (u64, u64) {
    plate(e, doc, 2.0, 3.0);
    let far = edge_near(e, doc, [50.0, 60.0, 2.0]);
    create(e, doc, edge_flange(&[far], 25.0));
    let near = edge_near(e, doc, [50.0, 0.0, 2.0]);
    create(e, doc, edge_flange(&[near], 25.0));
    let b = bends_of(e, doc);
    let rows = b["bodies"][0]["bends"].as_array().expect("its bends");
    assert_eq!(rows.len(), 2, "{b}");
    (
        rows[0]["id"].as_u64().unwrap(),
        rows[1]["id"].as_u64().unwrap(),
    )
}

fn run_across(e: &mut Engine, doc: DocId) -> f64 {
    let [lo, hi] = bounds(&shape(e, doc, "Part", "flat"));
    hi[1] - lo[1]
}

#[test]
fn every_bend_is_listed_with_what_it_comes_to_and_what_says_so() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (first, _) = two_bends(&mut e, doc);
    let b = bends_of(&mut e, doc);
    let body = &b["bodies"][0];
    assert_eq!(body["thickness"], 2.0);
    assert_eq!(body["rule"]["k"], 0.4, "{body}");
    assert!(body["rule_on"].is_string(), "its Base Flange: {body}");
    let row = &body["bends"][0];
    assert_eq!(row["id"], first);
    assert_eq!(row["made_by"], "Edge-Flange1");
    assert_eq!(row["angle"], 90.0);
    assert_eq!(row["radius"], 3.0);
    assert!(row.get("own").is_none(), "it follows its sheet: {row}");
    let ba = FRAC_PI_2 * (3.0 + 0.4 * 2.0);
    assert!(near(row["length"]["allowance"].as_f64().unwrap(), ba, 1e-9));
    assert!(near(
        row["length"]["deduction"].as_f64().unwrap(),
        10.0 - ba,
        1e-9
    ));
    assert!(near(row["length"]["k"].as_f64().unwrap(), 0.4, 1e-9));
    let faces = row["faces"].as_array().expect("what lights it");
    assert!(!faces.is_empty(), "{row}");
    for f in faces {
        let name = f.as_str().unwrap().to_owned();
        // the far flange's bend, past y 55
        let m = call(
            &mut e,
            "shape.measure",
            json!({"doc": doc, "object": "Part", "elements": [name]}),
        );
        let f = &m["elements"][0];
        assert_eq!(f["form"], "cylinder", "{m}");
        assert!(f["position"][1].as_f64().unwrap() >= 55.0 - 1e-6, "{m}");
    }
}

/// One bend's own rule: only its run in the flat moves, by the closed form, nothing
/// rebuilds, and Undo takes it back.
#[test]
fn a_bend_given_its_own_k_moves_only_its_run_and_rebuilds_nothing() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (first, second) = two_bends(&mut e, doc);
    let was = run_across(&mut e, doc);
    let built = results(&e, doc);
    let folded = bounds(&shape(&mut e, doc, "Part", "result"));

    call(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": first, "rule": {"k": 0.5}}),
    );
    assert_eq!(results(&e, doc), built, "nothing rebuilt");
    assert_eq!(bounds(&shape(&mut e, doc, "Part", "result")), folded);
    let moved = FRAC_PI_2 * 2.0 * (0.5 - 0.4);
    assert!(near(run_across(&mut e, doc), was + moved, EXACT));
    let b = bends_of(&mut e, doc);
    let rows = &b["bodies"][0]["bends"];
    let row = |id: u64| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(row(first)["own"]["k"], 0.5);
    assert!(near(row(first)["length"]["k"].as_f64().unwrap(), 0.5, 1e-9));
    assert!(row(second).get("own").is_none());
    assert!(near(
        row(second)["length"]["k"].as_f64().unwrap(),
        0.4,
        1e-9
    ));
    assert_eq!(state(&mut e, doc)["undo"][0], "Set Bend Rule");

    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(run_across(&mut e, doc), was, EXACT));
    assert!(
        bends_of(&mut e, doc)["bodies"][0]["bends"][0]
            .get("own")
            .is_none()
    );
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(run_across(&mut e, doc), was + moved, EXACT));

    // an allowance and a deduction each lay out as typed
    call(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": first, "rule": {"allowance": 8.0}}),
    );
    let base = was - FRAC_PI_2 * (3.0 + 0.4 * 2.0);
    assert!(near(run_across(&mut e, doc), base + 8.0, EXACT));
    call(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": first, "rule": {"deduction": 4.0}}),
    );
    assert!(near(run_across(&mut e, doc), base + 2.0 * 5.0 - 4.0, EXACT));

    // gone, it follows its sheet again; asked again, nothing to undo
    call(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": first, "rule": null}),
    );
    assert!(near(run_across(&mut e, doc), was, EXACT));
    let n = state(&mut e, doc)["undo"].as_array().unwrap().len();
    call(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": first, "rule": null}),
    );
    assert_eq!(state(&mut e, doc)["undo"].as_array().unwrap().len(), n);
}

#[test]
fn a_bend_rule_that_cannot_be_used_is_refused_and_changes_nothing() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let far = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    let mut spec = edge_flange(&[far], 25.0);
    spec["params"]["angle"] = json!(179.0);
    spec["options"]["flange_from"] = json!("tangent");
    spec["options"]["flange_position"] = json!("bend");
    create(&mut e, doc, spec);
    let b = bends_of(&mut e, doc);
    let row = &b["bodies"][0]["bends"][0];
    assert!(
        row["length"]["deduction"].is_null(),
        "none so near 180: {row}"
    );
    let id = row["id"].as_u64().unwrap();
    let says = |e: &mut Engine, rule: Value, words: &str| {
        let err = refused(
            e,
            "part.set_bend",
            json!({"doc": doc, "bend": id, "rule": rule}),
        );
        assert!(err.contains(words), "{err}");
    };
    says(&mut e, json!({"deduction": 3.0}), "179");
    says(&mut e, json!({"k": 1.5}), "K-factor");
    says(&mut e, json!({"allowance": -1.0}), "more than zero");
    let err = refused(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": 12345, "rule": {"k": 0.4}}),
    );
    assert!(err.contains("no longer"), "{err}");
    assert_eq!(bends_of(&mut e, doc), b);
}

#[test]
fn own_rules_are_saved_with_the_part_and_read_with_no_rebuild() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (first, _) = two_bends(&mut e, doc);
    call(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": first, "rule": {"k": 0.5}}),
    );
    let run = run_across(&mut e, doc);
    let listed = bends_of(&mut e, doc);
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-own-rules");
    assert_eq!(bends_of(&mut opened, again), listed);
    assert!(near(run_across(&mut opened, again), run, EXACT));
}

/// A material's table: the part's own copy, a row changed in it moves the flat, and
/// the sheet's rule goes back with Undo.
#[test]
fn a_table_on_the_sheet_is_the_parts_own_and_a_row_changed_moves_the_flat() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    two_bends(&mut e, doc);
    let body = bends_of(&mut e, doc)["bodies"][0]["body"].clone();
    let was = run_across(&mut e, doc);
    let table = |k: f64| {
        json!({"material": {"name": "A Steel", "table": [
            {"thickness": 2.0, "r_over_t": 1.0, "k": 0.3},
            {"thickness": 2.0, "r_over_t": 2.0, "k": k},
        ]}})
    };
    call(
        &mut e,
        "part.set_sheet_rule",
        json!({"doc": doc, "body": body, "rule": table(0.5)}),
    );
    // r/t 1.5, so half way along its rows, on both bends
    let k = |top: f64| 0.3 + (top - 0.3) / 2.0;
    let run = |top: f64| was + 2.0 * FRAC_PI_2 * 2.0 * (k(top) - 0.4);
    assert!(near(run_across(&mut e, doc), run(0.5), EXACT));
    let b = bends_of(&mut e, doc);
    assert_eq!(b["bodies"][0]["rule"]["material"]["name"], "A Steel");
    assert!(near(
        b["bodies"][0]["bends"][0]["length"]["k"].as_f64().unwrap(),
        k(0.5),
        1e-9
    ));
    // a row changed in the part
    call(
        &mut e,
        "part.set_sheet_rule",
        json!({"doc": doc, "body": body, "rule": table(0.46)}),
    );
    assert!(near(run_across(&mut e, doc), run(0.46), EXACT));
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-table");
    assert!(near(run_across(&mut opened, again), run(0.46), EXACT));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(run_across(&mut e, doc), was, EXACT));
}

/// The one way K reaches the folded shape: a cut drawn as the
/// flat lands past a bend by that bend's length, so its own rule rebuilds the cut, the
/// flat still shows what was drawn, and Undo takes it back.
#[test]
fn a_normal_cut_follows_a_bends_own_rule() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[edge], 25.0));
    let c = sketch_of(&mut e, doc, "XY", rect(40.0, 45.0, 10.0, 20.0));
    create(
        &mut e,
        doc,
        json!({"tool": "feature.normal_cut", "version": 1, "inputs": {"profile": [{"object": c}]}}),
    );
    let id = bends_of(&mut e, doc)["bodies"][0]["bends"][0]["id"]
        .as_u64()
        .unwrap();
    let area = |e: &mut Engine| {
        call(e, "part.mass_properties", json!({"doc": doc}))["bodies"][0]["volume"]
            .as_f64()
            .expect("its volume")
    };
    let volume_was = area(&mut e);
    let built = results(&e, doc);
    call(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": id, "rule": {"k": 0.5}}),
    );
    assert_ne!(results(&e, doc), built, "the cut rebuilt");
    let told = flat(&mut e, doc);
    assert!(told["bodies"][0].get("refused").is_none(), "{told}");
    // it takes less of the flange's wall, past the bend: the bend is longer in the flat
    assert!(area(&mut e) != volume_was);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(area(&mut e), volume_was, 1e-6));
}

// ---- The flat as a DXF to cut from ----

fn circle(x: f64, y: f64, r: f64) -> Geometry {
    Geometry::Circle {
        center: [x, y],
        radius: r,
    }
}

/// What a reader of the file finds: the file read back as a shop's software reads it.
#[derive(Debug, Default)]
struct Read {
    kinds: std::collections::BTreeSet<String>,
    /// (layer, a, b)
    lines: Vec<(String, [f64; 2], [f64; 2])>,
    /// (layer, centre, radius, from, to)
    arcs: Vec<(String, [f64; 2], f64, f64, f64)>,
    circles: Vec<(String, [f64; 2], f64)>,
    layers: Vec<String>,
    version: String,
}

fn read_dxf(text: &str) -> Read {
    let pairs: Vec<(i32, &str)> = text
        .lines()
        .collect::<Vec<_>>()
        .chunks_exact(2)
        .map(|c| (c[0].trim().parse().expect("a group code"), c[1].trim()))
        .collect();
    let mut out = Read::default();
    let mut i = 0;
    let (mut section, mut table) = ("", "");
    while i < pairs.len() {
        let (code, value) = pairs[i];
        if code == 9 && value == "$ACADVER" {
            out.version = pairs[i + 1].1.to_owned();
        }
        if code == 2 && pairs[i - 1] == (0, "SECTION") {
            section = value;
        }
        if code == 2 && pairs[i - 1] == (0, "TABLE") {
            table = value;
        }
        if code == 2 && table == "LAYER" && pairs[i - 1] == (0, "LAYER") {
            out.layers.push(value.to_owned());
        }
        if code == 0 && section == "ENTITIES" && value != "ENDSEC" && value != "EOF" {
            let kind = value.to_owned();
            let mut fields = std::collections::HashMap::new();
            let mut layer = String::new();
            i += 1;
            while pairs[i].0 != 0 {
                if pairs[i].0 == 8 {
                    layer = pairs[i].1.to_owned();
                } else {
                    fields.insert(pairs[i].0, pairs[i].1.parse::<f64>().unwrap_or(0.0));
                }
                i += 1;
            }
            let f = |c: i32| fields.get(&c).copied().expect("its field");
            match kind.as_str() {
                "LINE" => out.lines.push((layer, [f(10), f(20)], [f(11), f(21)])),
                "ARC" => out.arcs.push((layer, [f(10), f(20)], f(40), f(50), f(51))),
                "CIRCLE" => out.circles.push((layer, [f(10), f(20)], f(40))),
                _ => {}
            }
            out.kinds.insert(kind);
            continue;
        }
        i += 1;
    }
    out
}

fn export_dxf(e: &mut Engine, doc: DocId, name: &str) -> (Read, Value) {
    let path = scratch(name).join("flat.dxf");
    let r = call(
        e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "flat_dxf", "replace": true}),
    );
    let text = std::fs::read_to_string(&path).expect("it wrote the file");
    (read_dxf(&text), r)
}

/// The box round what is cut.
fn cut_box(r: &Read) -> ([f64; 2], [f64; 2]) {
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    let mut take = |p: [f64; 2]| {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    };
    for (layer, a, b) in &r.lines {
        if layer == "CUT" {
            take(*a);
            take(*b);
        }
    }
    for (_, c, radius) in &r.circles {
        take([c[0] - radius, c[1] - radius]);
        take([c[0] + radius, c[1] + radius]);
    }
    (lo, hi)
}

/// Each end of each cut line and arc meets another: a closed path a laser can follow.
fn closed(r: &Read) -> bool {
    let mut ends: Vec<[f64; 2]> = vec![];
    for (layer, a, b) in &r.lines {
        if layer == "CUT" {
            ends.push(*a);
            ends.push(*b);
        }
    }
    for (_, c, radius, from, to) in &r.arcs {
        for deg in [*from, *to] {
            let a = deg.to_radians();
            ends.push([c[0] + radius * a.cos(), c[1] + radius * a.sin()]);
        }
    }
    ends.iter().enumerate().all(|(i, p)| {
        ends.iter()
            .enumerate()
            .filter(|(k, q)| *k != i && (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-3)
            .count()
            % 2
            == 1
    })
}

#[test]
fn a_flat_is_written_true_to_size_in_lines_arcs_and_circles() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let far = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    let near_edge = edge_near(&e, doc, [50.0, 0.0, 2.0]);
    create(&mut e, doc, edge_flange(&[far, near_edge], 15.0));
    // a round hole in the plate, on no bend
    let c = sketch_of(&mut e, doc, "XY", vec![circle(30.0, 30.0, 6.0)]);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.normal_cut", "version": 1, "inputs": {"profile": [{"object": c}]}}),
    );
    let (r, answer) = export_dxf(&mut e, doc, "sheet-dxf");
    assert_eq!(answer["bodies"], 1, "{answer}");
    assert_eq!(r.version, "AC1009");
    assert_eq!(r.layers, ["CUT", "BEND_UP", "BEND_DOWN", "MARK"]);
    for kind in &r.kinds {
        assert!(
            ["LINE", "ARC", "CIRCLE"].contains(&kind.as_str()),
            "no polylines or splines: {kind}"
        );
    }
    assert!(closed(&r), "{r:?}");
    // the plate 100 long, the run across it: legs and each bend's allowance, by hand
    let ba = FRAC_PI_2 * (3.0 + 0.4 * 2.0);
    let wall = 15.0 - 5.0;
    let run = 2.0 * wall + 2.0 * ba + (60.0 - 2.0 * 5.0);
    let (lo, hi) = cut_box(&r);
    assert!(near(lo[0], 0.0, 1e-5) && near(lo[1], 0.0, 1e-5), "{lo:?}");
    assert!(near(hi[0], 100.0, 1e-5), "{hi:?}");
    assert!(near(hi[1], run, 1e-5), "{hi:?} against {run}");
    // true to the part's own flat
    let [a, b] = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(b[1] - a[1], run, 1e-5));
    // the hole, as one circle a shop's software reads as a hole
    assert_eq!(r.circles.len(), 1, "{r:?}");
    assert!(near(r.circles[0].2, 6.0, 1e-6));
    // each bend's line, across the whole of the part, half its length in from the panel
    let bends: Vec<_> = r
        .lines
        .iter()
        .filter(|l| l.0.starts_with("BEND_"))
        .collect();
    assert_eq!(bends.len(), 2, "{r:?}");
    // both walls stand up off the plate, towards whoever looks down on it
    assert!(bends.iter().all(|l| l.0 == "BEND_UP"), "{bends:?}");
    for (_, a, b) in &bends {
        assert!(near((b[0] - a[0]).abs(), 100.0, 1e-5), "{a:?} {b:?}");
        assert!(near(a[1], b[1], 1e-6));
    }
    let mut ys: Vec<f64> = bends.iter().map(|l| l.1[1]).collect();
    ys.sort_by(f64::total_cmp);
    assert!(near(ys[0], wall + ba / 2.0, 1e-5), "{ys:?}");
    assert!(near(ys[1], run - wall - ba / 2.0, 1e-5), "{ys:?}");
}

/// A curve across a bend comes as arcs within what the flat is held to, on the circle
/// that was drawn.
#[test]
fn a_curve_across_a_bend_comes_as_arcs_on_what_was_drawn() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let far = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[far], 25.0));
    // a circle on the plate's plane, over the bend's start at y 55
    let c = sketch_of(&mut e, doc, "XY", vec![circle(50.0, 52.0, 8.0)]);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.normal_cut", "version": 1, "inputs": {"profile": [{"object": c}]}}),
    );
    let (r, _) = export_dxf(&mut e, doc, "sheet-dxf-curve");
    for kind in &r.kinds {
        assert!(["LINE", "ARC", "CIRCLE"].contains(&kind.as_str()), "{kind}");
    }
    // the drawn circle's own place in the file: as drawn, the plate's corner at the origin
    let at = |p: [f64; 2]| (p[0] - 50.0).hypot(p[1] - 52.0);
    let mut seen = 0;
    for (_, centre, radius, from, to) in &r.arcs {
        let sweep = (to - from).rem_euclid(360.0);
        for i in 0..=16 {
            let a = (from + sweep * f64::from(i) / 16.0).to_radians();
            let p = [centre[0] + radius * a.cos(), centre[1] + radius * a.sin()];
            assert!(
                (at(p) - 8.0).abs() < 0.01,
                "{p:?} is {} from the circle's centre",
                at(p)
            );
            seen += 1;
        }
    }
    assert!(seen > 0, "arcs: {r:?}");
    assert!(closed(&r), "{r:?}");
}

/// Its own rule moves the flat in the file too; side by side; and what is no sheet.
#[test]
fn the_file_follows_the_bend_rules_and_says_what_it_cannot_write() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (first, _) = two_bends(&mut e, doc);
    let (was, _) = export_dxf(&mut e, doc, "sheet-dxf-rules");
    call(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": first, "rule": {"k": 0.5}}),
    );
    let (now, _) = export_dxf(&mut e, doc, "sheet-dxf-rules");
    let moved = FRAC_PI_2 * 2.0 * (0.5 - 0.4);
    let (_, h0) = cut_box(&was);
    let (_, h1) = cut_box(&now);
    // its long side is the run across both bends here
    assert!(near(h1[0], h0[0] + moved, 1e-5), "{h0:?} {h1:?}");

    // a plain solid: nothing to write, and nothing written
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plain");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 10.0);
    let path = scratch("sheet-dxf-plain").join("flat.dxf");
    let said = refused(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "flat_dxf"}),
    );
    assert!(said.contains("sheet metal"), "{said}");
    assert!(!path.exists());
}

// ---- Hem ----

#[test]
fn a_hem_builds_is_named_lies_flat_and_is_saved() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let far = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    let hem = create(
        &mut e,
        doc,
        json!({"tool": "feature.hem", "version": 1, "inputs": {"edges": [{"object": "Part", "element": far}]}, "params": {"length": 15.0, "hem_gap": 2.0}, "options": {"hem_kind": "open"}}),
    );
    let t = tree(&mut e, doc);
    assert_eq!(t["objects"][hem.as_str()]["label"], "Hem1", "{t}");
    // the panel to where the fold starts, its allowance, its straight
    let (r, k, thick) = (1.0, 0.4, 2.0);
    let want = 60.0 - (r + thick) + std::f64::consts::PI * (r + k * thick) + (15.0 - (r + thick));
    let [lo, hi] = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(
        near(hi[1] - lo[1], want, EXACT),
        "{} against {want}",
        hi[1] - lo[1]
    );
    // it opens for editing as it was made
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": hem}));
    assert_eq!(got["call"]["tool"], "feature.hem", "{got}");
    assert_eq!(got["call"]["options"]["hem_kind"], "open");
    assert_eq!(got["call"]["params"]["hem_gap"], 2.0);
    // a deduction means nothing this far round, and is said so in the list
    let listed = bends_of(&mut e, doc);
    let row = &listed["bodies"][0]["bends"][0];
    assert_eq!(row["angle"], 180.0);
    assert_eq!(row["made_by"], "Hem1");
    assert!(row["length"]["deduction"].is_null(), "{row}");
    // an allowance of its own lays out as typed
    let id = row["id"].as_u64().unwrap();
    call(
        &mut e,
        "part.set_bend",
        json!({"doc": doc, "bend": id, "rule": {"allowance": 7.0}}),
    );
    let typed = 60.0 - (r + thick) + 7.0 + (15.0 - (r + thick));
    let [lo, hi] = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(hi[1] - lo[1], typed, EXACT));
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-hem");
    let [lo, hi] = bounds(&shape(&mut opened, again, "Part", "flat"));
    assert!(near(hi[1] - lo[1], typed, EXACT));
}

// ---- Break Corner and Corner Relief ----

/// The short edge across the sheet at (x, y).
fn corner_near(e: &Engine, doc: DocId, x: f64, y: f64, t: f64) -> String {
    edge_near(e, doc, [x, y, t / 2.0])
}

#[test]
fn a_broken_corner_builds_follows_an_edit_and_is_saved() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (s, base) = plate(&mut e, doc, 2.0, 3.0);
    let corner = corner_near(&e, doc, 100.0, 60.0, 2.0);
    let spec = json!({"tool": "feature.break_corner", "version": 1, "inputs": {"edges": [{"object": "Part", "element": corner}]}, "params": {"size": 8.0}, "options": {"corner_kind": "round"}});
    let f = create(&mut e, doc, spec);
    let t = tree(&mut e, doc);
    assert_eq!(t["objects"][f.as_str()]["label"], "Break-Corner1", "{t}");
    assert!(flat(&mut e, doc)["bodies"][0].get("refused").is_none());
    // it opens with what made it, named on the part before it
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["options"]["corner_kind"], "round", "{got}");
    assert_eq!(
        got["call"]["inputs"]["edges"].as_array().map(Vec::len),
        Some(1)
    );
    // a thicker sheet: the same corner, found again
    begin(&mut e, doc, "Edit");
    let r = update(&mut e, doc, &base, plate_spec(&s, 3.0, 3.0));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    commit(&mut e, doc);
    assert_eq!(status_of(&tree(&mut e, doc), &f)["state"], "ok");
    let laid = flat(&mut e, doc);
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-break-corner");
    assert_eq!(flat(&mut opened, again), laid);
}

/// Every size a sheet tool asks for may follow a variable: a tool
/// given one more says how it does, or this fails.
#[test]
fn every_size_of_a_sheet_follows_a_variable() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (_, base) = plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    let wall = create(&mut e, doc, edge_flange(&[edge], 25.0));
    let vars = [("t", 2.0), ("r", 3.0), ("k", 0.4), ("off", 4.0)];
    for (name, v) in vars {
        call(
            &mut e,
            "variable.set",
            json!({"doc": doc, "name": name, "expression": v.to_string()}),
        );
    }
    let bind = |e: &mut Engine, f: &str, to: Value| {
        let got = call(e, "feature.get", json!({"doc": doc, "feature": f}));
        let r = call(
            e,
            "feature.update",
            json!({"doc": doc, "feature": f, "expressions": to, "call": got["call"]}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
    };
    bind(
        &mut e,
        &base,
        json!({"sheet_thickness": "=t", "radius": "=r", "k": "=k"}),
    );
    bind(
        &mut e,
        &wall,
        json!({"start_offset": "=off", "end_offset": "=off", "relief_width": "=t",
               "relief_depth": "=t", "gap": "=t / 2"}),
    );
    let long = |e: &mut Engine| {
        let f = flat(e, doc);
        let b = &f["bodies"][0];
        b["high"][1].as_f64().unwrap() - b["low"][1].as_f64().unwrap()
    };
    assert!(near(long(&mut e), plate_flat(25.0, 2.0, 3.0, 0.4), EXACT));
    for (name, v) in [("t", 1.5), ("r", 2.0), ("k", 0.3)] {
        call(
            &mut e,
            "variable.set",
            json!({"doc": doc, "name": name, "expression": v.to_string()}),
        );
    }
    assert!(near(long(&mut e), plate_flat(25.0, 1.5, 2.0, 0.3), EXACT));
}

#[test]
fn a_corner_relief_wraps_round_its_bends_and_is_saved() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edges = vec![
        edge_near(&e, doc, [50.0, 60.0, 2.0]),
        edge_near(&e, doc, [100.0, 30.0, 2.0]),
    ];
    create(&mut e, doc, edge_flange(&edges, 25.0));
    // the notch's own corner: bends stop a thickness short, s + t in
    let corner = corner_near(&e, doc, 100.0 - 5.0 - 2.0, 60.0 - 5.0 - 2.0, 2.0);
    let f = create(
        &mut e,
        doc,
        json!({"tool": "feature.corner_relief", "version": 1, "inputs": {"corners": [{"object": "Part", "element": corner}]}, "options": {"relief_shape": "circular"}}),
    );
    let t = tree(&mut e, doc);
    assert_eq!(t["objects"][f.as_str()]["label"], "Corner-Relief1", "{t}");
    let laid = flat(&mut e, doc);
    assert!(laid["bodies"][0].get("refused").is_none(), "{laid}");
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["options"]["relief_shape"], "circular", "{got}");
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-corner-relief");
    assert_eq!(flat(&mut opened, again), laid);
}

// ---- Measure on the flat ----

/// The element of the flat with its middle at `p`, as its mesh numbers it: the
/// part has one body here.
fn flat_edge(e: &mut Engine, doc: DocId, p: [f64; 3]) -> String {
    flat(e, doc);
    let d = &e.docs[&doc];
    let bodies = d.bodies_at_bar().expect("bodies");
    let b = bodies.iter().next().expect("a body");
    let f = cad_features::unfold(b, &|_| None, &cad_occt::Cancel::new()).expect("flat");
    for (i, edge) in f.shape.topology.edges.iter().enumerate() {
        if (0..3).map(|k| (edge.middle[k] - p[k]).abs()).sum::<f64>() < 1e-6 {
            return format!("Edge{}", i + 1);
        }
    }
    panic!("no edge of the flat at {p:?}");
}

#[test]
fn the_flat_is_measured_as_it_lies() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[edge], 25.0));
    let want = plate_flat(25.0, 2.0, 3.0, 0.4);
    let (a, b) = (
        flat_edge(&mut e, doc, [50.0, 0.0, 2.0]),
        flat_edge(&mut e, doc, [50.0, want, 2.0]),
    );
    let got = call(
        &mut e,
        "shape.distance",
        json!({"doc": doc, "object": "Part", "a": a, "b": b, "flat": true}),
    );
    assert!(
        near(got["distance"].as_f64().unwrap(), want, EXACT),
        "{got}"
    );
    // an edge alone says its own length, as it lies flat
    let info = call(
        &mut e,
        "shape.measure",
        json!({"doc": doc, "object": "Part", "elements": [a], "flat": true}),
    );
    assert!(
        near(
            info["elements"][0]["length"].as_f64().unwrap_or(0.0),
            100.0,
            EXACT
        ),
        "{info}"
    );
    // looking changed nothing: the part measures folded as it was
    let [_, hi] = bounds(&shape(&mut e, doc, "Part", "result"));
    assert!(near(hi[2], 25.0, EXACT));
}

// ---- a sheet among the rest of the part ----

#[test]
fn a_pattern_of_a_sheet_leaves_every_copy_a_sheet_that_lies_flat() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[edge], 25.0));
    let body = bodies(&mut e, doc)[0].0.clone();
    create(
        &mut e,
        doc,
        json!({"tool": "feature.linear_pattern", "version": 1, "inputs": {"bodies": [{"object": body}], "direction": [{"object": "X_Axis", "element": ""}]}, "params": {"spacing": 150.0, "count": 3}, "options": {"of": "bodies"}}),
    );
    let t = tree(&mut e, doc);
    let all = t["part"]["bodies"].as_array().expect("bodies");
    assert_eq!(all.len(), 3, "{t}");
    for b in all {
        assert_eq!(b["kind"], "solid");
        assert_eq!(b["sheet"]["thickness"], 2.0, "every copy a sheet: {b}");
        assert_eq!(b["sheet"]["bends"], 1, "{b}");
    }
    let laid = flat(&mut e, doc);
    let flats = laid["bodies"].as_array().expect("flats");
    assert_eq!(flats.len(), 3, "{laid}");
    let want = plate_flat(25.0, 2.0, 3.0, 0.4);
    let mut starts = vec![];
    for f in flats {
        assert!(f.get("refused").is_none(), "{f}");
        let (lo, hi) = (&f["low"], &f["high"]);
        assert!(
            near(
                hi[1].as_f64().unwrap() - lo[1].as_f64().unwrap(),
                want,
                EXACT
            ),
            "{f}"
        );
        starts.push(lo[0].as_f64().unwrap());
    }
    starts.sort_by(f64::total_cmp);
    for (i, x) in starts.iter().enumerate() {
        assert!(
            near(*x, 150.0 * i as f64, EXACT),
            "laid out where it went: {starts:?}"
        );
    }
}

#[test]
fn the_bar_rolled_back_and_on_keeps_the_record_in_step() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (_, base) = plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    let f = create(&mut e, doc, edge_flange(&[edge], 25.0));
    let bends = |e: &mut Engine| tree(e, doc)["part"]["bodies"][0]["sheet"]["bends"].clone();
    assert_eq!(bends(&mut e), 1);
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": base}),
    );
    assert_eq!(bends(&mut e), 0, "before the flange: no bend");
    let [lo, hi] = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(hi[1] - lo[1], 60.0, EXACT), "the flat follows the bar");
    call(&mut e, "feature.set_tip", json!({"doc": doc, "feature": f}));
    assert_eq!(bends(&mut e), 1);
    let [lo, hi] = bounds(&shape(&mut e, doc, "Part", "flat"));
    assert!(near(hi[1] - lo[1], plate_flat(25.0, 2.0, 3.0, 0.4), EXACT));
}

/// Mass and export know nothing of sheets: it is a solid, folded.
#[test]
fn mass_and_export_treat_it_as_the_solid_it_is() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[edge], 25.0));
    // panel, a quarter of a ring, wall: W = 100, s = r + t = 5, h = 25 - 5
    let (t, r) = (2.0f64, 3.0f64);
    let ring = std::f64::consts::FRAC_PI_4 * ((r + t).powi(2) - r.powi(2));
    let want = 100.0 * (55.0 * t + ring + 20.0 * t);
    let m = call(&mut e, "part.mass_properties", json!({"doc": doc}));
    let got = m["bodies"][0]["volume"].as_f64().expect("a volume");
    assert!(near(got, want, 1e-6), "{got} against {want}");
    let dir = scratch("sheet-export");
    for (name, format) in [("sheet.step", "step"), ("sheet.stl", "stl")] {
        let path = dir.join(name);
        let r = call(
            &mut e,
            "part.export",
            json!({"doc": doc, "path": path, "format": format}),
        );
        assert_eq!(r["bodies"], 1, "{r}");
        assert!(
            std::fs::metadata(&path).is_ok_and(|f| f.len() > 0),
            "{name}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

fn checks_of(e: &mut Engine, doc: DocId) -> Value {
    call(e, "part.sheet_checks", json!({"doc": doc}))
}

/// The manufacturing checks as the app asks for them: what they find
/// and hold it to, a limit typed being one undo step that rebuilds nothing, kept by a
/// save, and nothing of the part changed by looking.
#[test]
fn the_sheet_checks_say_what_they_find_and_a_limit_is_one_step() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let top = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[top], 10.0));
    // 4 r is 12: a leg of 10 is short
    let c = checks_of(&mut e, doc);
    let sheet = &c["bodies"][0];
    assert_eq!(sheet["bends"], 1);
    assert_eq!(sheet["holes"], 0);
    assert!(near(
        sheet["used"]["hole_to_bend"].as_f64().unwrap(),
        5.0,
        EXACT
    ));
    assert!(near(
        sheet["used"]["flange"][0].as_f64().unwrap(),
        12.0,
        EXACT
    ));
    let finding = &sheet["findings"][0];
    assert_eq!(finding["kind"], "short_flange", "{c}");
    assert!(
        text_of(&finding["message"]).unwrap().contains("10 mm"),
        "{finding}"
    );
    assert!(finding["line"].is_array(), "what it measured, in the flat");
    let face = finding["faces"][0].as_str().unwrap();
    assert!(face.starts_with("Face"), "something to light: {face}");
    assert_eq!(c["limits"], json!({}), "nothing typed");
    // looking changed nothing
    let tree = call(&mut e, "part.bends", json!({"doc": doc}));
    assert!(tree["bodies"].is_array());
    // a limit typed: quiet, and one step
    call(
        &mut e,
        "part.set_sheet_limits",
        json!({"doc": doc, "limits": {"flange": 9.0}}),
    );
    let c = checks_of(&mut e, doc);
    assert_eq!(c["limits"]["flange"], 9.0);
    assert_eq!(c["bodies"][0]["findings"], json!([]));
    // kept by a save
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-limits");
    let read = checks_of(&mut opened, again);
    assert_eq!(read["limits"]["flange"], 9.0);
    // back with Undo, and the finding with it
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let c = checks_of(&mut e, doc);
    assert_eq!(c["limits"], json!({}));
    assert_eq!(c["bodies"][0]["findings"][0]["kind"], "short_flange");
    // a limit that means nothing is refused
    assert!(
        e.handle(
            "part.set_sheet_limits",
            json!({"doc": doc, "limits": {"flange": -1.0}}),
        )
        .is_err()
    );
}

/// A part with no sheet has nothing to check, and says so rather than failing.
#[test]
fn a_part_with_no_sheet_has_no_checks() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plain");
    assert_eq!(checks_of(&mut e, doc)["bodies"], json!([]));
}

/// A drawing's flat pattern view: the L's flat drawn from
/// the part's own document, laid out as its DXF lays it out (the low corner at
/// the origin, x along its longest side), its outline visible and named in
/// order, its one bend with what it comes to; the same from a drawing's own
/// document the part was sent to with its flats, and from the part's file once
/// it is closed. A part sent without flats, or a body that is no sheet, says so.
#[test]
fn a_drawing_draws_the_flat_from_the_part_its_result_or_its_file() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = an_l(&mut e, doc);
    create(&mut e, doc, flange(&s, 2.0, 3.0, 0.4, 30.0));
    let t = tree(&mut e, doc);
    let body = t["part"]["bodies"][0]["id"].as_str().unwrap().to_owned();
    let top = json!({"toward_viewer": [0.0, 0.0, 1.0], "right": [1.0, 0.0, 0.0]});
    let ask =
        |e: &mut Engine, d: DocId, more: Value| -> cad_protocol::methods::drawing::ProjectResult {
            let mut p = json!({"doc": d, "object": "Part", "frame": top, "flat": body});
            if let (Some(p), Some(m)) = (p.as_object_mut(), more.as_object()) {
                p.extend(m.clone());
            }
            serde_json::from_value(call(e, "drawing.project", p)).unwrap()
        };
    let own = ask(&mut e, doc, json!({}));
    let [lo, hi] = own.bounds;
    assert!(near(lo[0], 0.0, EXACT) && near(lo[1], 0.0, EXACT), "{lo:?}");
    assert!(near(hi[0], l_length(0.4), 1e-3), "{hi:?}");
    assert!(near(hi[1], 30.0, 1e-3), "{hi:?}");
    // named in order, for dimensions
    assert!(own.curves.iter().enumerate().all(|(i, c)| c.visible
        && c.source.as_ref().map(|s| s.as_str().to_owned()) == Some(format!("Edge{}", i + 1))
        && c.component.is_none()));
    assert_eq!(own.bends.len(), 1, "{:?}", own.bends);
    let b = &own.bends[0];
    assert!(near(b.angle, 90.0, 1e-6) && near(b.radius, 3.0, 1e-9) && near(b.k, 0.4, 1e-9));
    // across the strip, in the middle of what the bend comes to
    assert!(near(b.from[0], b.to[0], 1e-6), "{b:?}");
    assert!(near((b.from[1] - b.to[1]).abs(), 30.0, 1e-3), "{b:?}");
    assert!(near(b.from[0], 55.0 + b.allowance / 2.0, 1e-3), "{b:?}");

    // a drawing's own document, the part sent as the app sends it for drawings
    let drawing = {
        let info = call(
            &mut e,
            "doc.new",
            json!({"label": "Drawing", "part": false}),
        );
        serde_json::from_value::<DocId>(info["id"].clone()).unwrap()
    };
    let uid = e.docs[&doc].uid.clone();
    let send = |e: &mut Engine, flats: bool| {
        let (result, attachments) = e
            .handle("part.result", json!({"doc": doc, "flats": flats}))
            .unwrap();
        e.handle_with(
            "drawing.part_result",
            json!({"doc": drawing, "result": result}),
            attachments.into_iter().map(|(_, b)| b).collect(),
        )
        .unwrap();
    };
    send(&mut e, false);
    let held = json!({"part": {"uid": uid}});
    let why = refused(
        &mut e,
        "drawing.project",
        json!({"doc": drawing, "object": "Part", "frame": top, "flat": body, "part": {"uid": uid}}),
    );
    assert!(why.contains("does not contain a flat pattern of"), "{why}");
    send(&mut e, true);
    let sent = ask(&mut e, drawing, held);
    assert_eq!(sent, own);

    // the part closed: read from its file, flat and all
    let dir = scratch("sheet-flat-drawing");
    let file = dir.join("Sheet.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    call(&mut e, "doc.close", json!({"doc": doc}));
    call(
        &mut e,
        "drawing.part_closed",
        json!({"doc": drawing, "path": file, "uid": uid}),
    );
    let read = ask(&mut e, drawing, json!({"part": {"path": file, "uid": uid}}));
    assert_eq!(read, own);
    let _ = std::fs::remove_dir_all(dir);

    // a plain block's body has no flat
    let block = part(&mut e, "Block");
    boss(&mut e, block, 0.0, 0.0, 10.0, 10.0, 10.0);
    let t = tree(&mut e, block);
    let plain = t["part"]["bodies"][0]["id"].as_str().unwrap().to_owned();
    let why = refused(
        &mut e,
        "drawing.project",
        json!({"doc": block, "object": "Part", "frame": top, "flat": plain}),
    );
    assert!(why.contains("not sheet metal"), "{why}");
}

/// Dimensions on a flat pattern view: a line of the flat, a bend line
/// and a corner referenced as the view names them, each kept by what it was laid out
/// from. A cut that renumbers the flat's lines leaves each on its own, the bend the cut
/// parts in two asks which piece, an edit that moves the lines keeps each on its line,
/// and a drawing's own document holding the part answers as the part does.
#[test]
fn dimensions_on_a_flat_keep_to_their_lines_through_edits() {
    use cad_protocol::methods::drawing::{
        Curve2, ElementGeometry, ProjectResult, RefState, Resolved,
    };
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let (s, base) = plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[edge], 25.0));
    let t = tree(&mut e, doc);
    let body = t["part"]["bodies"][0]["id"].as_str().unwrap().to_owned();
    let top = json!({"toward_viewer": [0.0, 0.0, 1.0], "right": [1.0, 0.0, 0.0]});
    let view = |e: &mut Engine, d: DocId, more: Value| -> ProjectResult {
        let mut p = json!({"doc": d, "object": "Part", "frame": top, "flat": body});
        if let (Some(p), Some(m)) = (p.as_object_mut(), more.as_object()) {
            p.extend(m.clone());
        }
        serde_json::from_value(call(e, "drawing.project", p)).unwrap()
    };
    let resolve = |e: &mut Engine, d: DocId, refs: &[String], more: Value| -> Vec<Resolved> {
        let mut p = json!({"doc": d, "refs": refs});
        if let (Some(p), Some(m)) = (p.as_object_mut(), more.as_object()) {
            p.extend(m.clone());
        }
        serde_json::from_value(call(e, "drawing.reference.resolve", p)["results"].clone()).unwrap()
    };
    // the lines right across the flat, parallel to its bend: where each is
    let across = |v: &ProjectResult| -> Vec<(usize, f64)> {
        let width = v.bounds[1][0] - v.bounds[0][0];
        v.curves
            .iter()
            .enumerate()
            .filter_map(|(i, c)| match c.curve {
                Curve2::Line { start, end }
                    if near(start[1], end[1], 1e-6)
                        && near((end[0] - start[0]).abs(), width, 1e-6) =>
                {
                    Some((i, start[1]))
                }
                _ => None,
            })
            .collect()
    };
    // the flange's far edge: the line across it nearer the bend (the plate's is further)
    let far_edge = |v: &ProjectResult| -> (usize, f64) {
        let bend = v.bends[0].from[1];
        across(v)
            .into_iter()
            .min_by(|a, b| (a.1 - bend).abs().total_cmp(&(b.1 - bend).abs()))
            .expect("a line across the flat")
    };
    let line_at = |g: &Option<ElementGeometry>| match g {
        Some(ElementGeometry::Line { start, end }) => {
            assert!(near(start[2], 0.0, 1e-9) && near(end[2], 0.0, 1e-9));
            (start[1] + end[1]) / 2.0
        }
        other => panic!("not a line: {other:?}"),
    };

    let v = view(&mut e, doc, json!({}));
    assert_eq!(v.bends.len(), 1, "{:?}", v.bends);
    assert!(
        v.curves.iter().all(|c| c.source.is_some()),
        "every line named"
    );
    assert!(!v.points.is_empty(), "its corners are points to pick");
    let (far, far_y) = far_edge(&v);
    let far_name = v.curves[far].source.clone().unwrap();
    let bend_name = format!("Edge{}", v.curves.len() + 1);
    let Curve2::Line {
        start: corner_at, ..
    } = v.curves[far].curve
    else {
        unreachable!()
    };
    let corner = v
        .points
        .iter()
        .find(|p| near(p.at[0], corner_at[0], 1e-6) && near(p.at[1], corner_at[1], 1e-6))
        .expect("a corner at the far edge's end");
    let added = call(
        &mut e,
        "drawing.reference.add",
        json!({"doc": doc, "object": "Part", "holder": "D1", "flat": body,
               "elements": [far_name, bend_name, corner.source]}),
    );
    let refs: Vec<String> = serde_json::from_value(added["refs"].clone()).unwrap();
    assert_eq!(added["written"], false);
    assert!(
        refs[0].starts_with("flat:id:") && refs[2].starts_with("flat:id:"),
        "{refs:?}"
    );
    assert!(refs[1].starts_with("flat:bend:"), "{refs:?}");
    let r = resolve(&mut e, doc, &refs, json!({}));
    assert!(r.iter().all(|x| x.state == RefState::Ok), "{r:?}");
    assert_eq!(r[0].element.as_ref(), Some(&far_name));
    assert!(near(line_at(&r[0].geometry), far_y, 1e-9));
    assert!(near(line_at(&r[1].geometry), v.bends[0].from[1], 1e-9));
    assert_eq!(
        r[2].geometry,
        Some(ElementGeometry::Point {
            at: [corner_at[0], corner_at[1], 0.0]
        })
    );

    // a cut across the bend: the flat's lines numbered anew, the bend in two
    let c = sketch_of(&mut e, doc, "XY", rect(40.0, 45.0, 10.0, 20.0));
    create(
        &mut e,
        doc,
        json!({"tool": "feature.normal_cut", "version": 1, "inputs": {"profile": [{"object": c}]}}),
    );
    let cut = view(&mut e, doc, json!({}));
    assert!(cut.curves.len() > v.curves.len(), "the cut's lines");
    assert_eq!(cut.bends.len(), 2, "{:?}", cut.bends);
    let r = resolve(&mut e, doc, &refs, json!({}));
    let (far_now, _) = far_edge(&cut);
    assert_eq!(r[0].state, RefState::Ok, "{r:?}");
    assert_eq!(
        r[0].element, cut.curves[far_now].source,
        "still the far edge"
    );
    assert!(near(line_at(&r[0].geometry), far_y, 1e-6));
    assert_eq!(r[2].state, RefState::Ok, "{r:?}");
    assert_eq!(
        r[2].geometry,
        Some(ElementGeometry::Point {
            at: [corner_at[0], corner_at[1], 0.0]
        })
    );
    assert_eq!(
        r[1].state,
        RefState::Ambiguous,
        "which piece is for the user: {r:?}"
    );
    let n = cut.curves.len();
    // both pieces (in order along the bend)
    let mut names: Vec<String> = r[1]
        .candidates
        .iter()
        .map(|c| c.as_str().to_owned())
        .collect();
    names.sort_unstable();
    let mut want = vec![format!("Edge{}", n + 1), format!("Edge{}", n + 2)];
    want.sort_unstable();
    assert_eq!(names, want);

    // the plate thicker and its bends rounder: every line moves, each ref with its own
    begin(&mut e, doc, "Edit");
    let u = update(&mut e, doc, &base, plate_spec(&s, 3.0, 4.0));
    assert_eq!(u["recompute"]["ok"], true, "{u}");
    commit(&mut e, doc);
    let moved = view(&mut e, doc, json!({}));
    let (far_moved, far_moved_y) = far_edge(&moved);
    assert!(
        !near(far_moved_y, far_y, 1e-3),
        "the flat moved: {far_moved_y} {far_y}"
    );
    let r = resolve(&mut e, doc, &refs, json!({}));
    assert_eq!(r[0].state, RefState::Ok, "{r:?}");
    assert_eq!(r[0].element, moved.curves[far_moved].source);
    assert!(near(line_at(&r[0].geometry), far_moved_y, 1e-9));
    assert_eq!(r[2].state, RefState::Ok, "{r:?}");

    // a drawing's own document holding the part answers as the part does, and takes
    // references there too
    let drawing = {
        let info = call(
            &mut e,
            "doc.new",
            json!({"label": "Drawing", "part": false}),
        );
        serde_json::from_value::<DocId>(info["id"].clone()).unwrap()
    };
    let uid = e.docs[&doc].uid.clone();
    let (result, attachments) = e
        .handle("part.result", json!({"doc": doc, "flats": true}))
        .unwrap();
    e.handle_with(
        "drawing.part_result",
        json!({"doc": drawing, "result": result}),
        attachments.into_iter().map(|(_, b)| b).collect(),
    )
    .unwrap();
    let held = json!({"part": {"uid": uid}});
    assert_eq!(resolve(&mut e, drawing, &refs, held.clone()), r);
    let there = view(&mut e, drawing, held.clone());
    assert_eq!(there, moved);
    let added = call(
        &mut e,
        "drawing.reference.add",
        json!({"doc": drawing, "object": "Part", "holder": "D1", "flat": body,
               "part": {"uid": uid}, "elements": [moved.curves[far_moved].source]}),
    );
    let theirs: Vec<String> = serde_json::from_value(added["refs"].clone()).unwrap();
    let got = resolve(&mut e, drawing, &theirs, held);
    assert_eq!(got[0].state, RefState::Ok, "{got:?}");
    assert_eq!(got[0].geometry, r[0].geometry);
    // nothing of a flat on a plain view: an element past the flat's is refused
    let why = refused(
        &mut e,
        "drawing.reference.add",
        json!({"doc": doc, "object": "Part", "holder": "D1", "flat": body,
               "elements": [format!("Edge{}", moved.curves.len() + moved.bends.len() + 1)]}),
    );
    assert!(
        why.contains("no longer exists on the flat pattern"),
        "{why}"
    );
}

// ---- Bend Notch ----

/// The face whose recorded point is at `p`, as the app names it.
fn face_near(e: &Engine, doc: DocId, p: [f64; 3]) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut at = 0u32;
    for b in bodies.iter() {
        for (i, f) in b.shape.topology.faces.iter().enumerate() {
            let off = (0..3).map(|k| (f.centre[k] - p[k]).abs()).sum::<f64>();
            if off < 1e-3 {
                return format!("Face{}", at + i as u32 + 1);
            }
        }
        at += b.shape.topology.faces.len() as u32;
    }
    panic!("no face with its point at {p:?}");
}

/// Notched at both ends of its bend's line, saved and opened as it was, edited back.
#[test]
fn a_bend_notch_is_cut_in_the_part_and_the_flat_and_kept() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    create(&mut e, doc, edge_flange(&[edge], 25.0));
    let area = |e: &mut Engine| -> f64 {
        let g = call(e, "part.geometry", json!({"doc": doc}));
        g["flats"][0]["shape"]["volume"].as_f64().unwrap() / 2.0
    };
    let was = area(&mut e);
    // the bend's outer round face, by its recorded point half way round it
    let h = 5.0 * std::f64::consts::FRAC_1_SQRT_2;
    let bend = face_near(&e, doc, [50.0, 55.0 + h, 5.0 - h]);
    let f = create(
        &mut e,
        doc,
        json!({"tool": "feature.bend_notch", "version": 1, "inputs": {"bends": [{"object": "Part", "element": bend}]}, "params": {"notch_depth": 1.5}}),
    );
    let t = tree(&mut e, doc);
    assert_eq!(t["objects"]["BendNotch"]["label"], "Bend-Notch1", "{t}");
    assert!(
        (was - area(&mut e) - 2.0 * 1.5 * 1.5).abs() < 1e-6,
        "two notches of 1.5"
    );
    let laid = flat(&mut e, doc);
    let (mut opened, again) = saved_and_opened(&mut e, doc, "sheet-notch");
    assert_eq!(flat(&mut opened, again), laid);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["tool"], "feature.bend_notch", "{got}");
    begin(&mut e, doc, "Edit");
    let mut spec = got["call"].clone();
    spec["params"]["notch_depth"] = json!(0.5);
    let r = update(&mut e, doc, &f, spec);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    commit(&mut e, doc);
    assert!(
        (was - area(&mut e) - 2.0 * 0.25).abs() < 1e-6,
        "two notches of 0.5"
    );
}

/// How far a flat's outline reaches across its strip (y), from its lines.
fn across(flat: &Value) -> f64 {
    let ys: Vec<f64> = flat["outline"]
        .as_array()
        .expect("an outline")
        .iter()
        .filter(|c| c["kind"] == "line")
        .flat_map(|l| {
            [
                l["start"][1].as_f64().unwrap(),
                l["end"][1].as_f64().unwrap(),
            ]
        })
        .collect();
    let lo = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    hi - lo
}

/// A sheet body has a flat in each configuration: asked
/// for as one that is not showing it is that one's, the file keeps it beside
/// that configuration's body, and it is read from there, nothing built.
#[test]
fn each_configuration_has_a_flat_of_its_own() {
    let dir = scratch("sheet-configurations");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "25"}),
    );
    // a plate 60 deep with a flange on its far edge, as long as `w`
    plate(&mut e, doc, 2.0, 3.0);
    let edge = edge_near(&e, doc, [50.0, 60.0, 2.0]);
    let f = create(&mut e, doc, edge_flange(&[edge], 25.0));
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": f, "expressions": {"length": "=w"}, "call": got["call"]}),
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Wide"}),
    );
    let id = |name: &str| {
        t["part"]["configurations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    };
    let (narrow, wide) = (id("Default"), id("Wide"));
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": wide, "variable": "w", "expression": "40"}),
    );
    let (short, long) = (
        plate_flat(25.0, 2.0, 3.0, 0.4),
        plate_flat(40.0, 2.0, 3.0, 0.4),
    );

    // Wide shows; each asked for is its own flat
    let flat_as = |e: &mut Engine, configuration: Option<u64>| -> Value {
        let (r, _) = e
            .handle(
                "part.result",
                json!({"doc": doc, "flats": true, "configuration": configuration}),
            )
            .unwrap();
        r["bodies"][0]["flat"].clone()
    };
    assert!(near(across(&flat_as(&mut e, Some(wide))), long, EXACT));
    assert!(near(across(&flat_as(&mut e, Some(narrow))), short, EXACT));
    // none named: the default, whichever shows
    assert!(near(across(&flat_as(&mut e, None)), short, EXACT));

    // saved: the file keeps the one not showing's flat with its body
    let file = dir.join("Sheet.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let read = |configuration: u64| {
        let p = cad_engine::published::of_file_as(
            &file,
            Some(cad_core::ids::ConfigurationId(configuration)),
            None,
            true,
        )
        .expect("the file reads");
        assert!(p.built_from.is_none(), "read, not built");
        let flat = p.bodies[0].flat.as_ref().expect("its flat");
        serde_json::to_value(&**flat).unwrap()
    };
    assert!(near(across(&read(narrow)), short, EXACT));
    assert!(near(across(&read(wide)), long, EXACT));
}

/// A flat's faces are split along its bends, two faces of one plane each
/// side of a line: no line is drawn there, though a
/// line a Split Surface draws on a flat face is. The flat
/// of an L is a plate of three pieces (two panels and the bend between):
/// its outline drawn piece by piece; the eight lines where the pieces meet,
/// two across each of its top, its bottom and its two long sides, not.
#[test]
fn a_flat_draws_no_line_along_its_bends() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = an_l(&mut e, doc);
    create(&mut e, doc, flange(&s, 2.0, 3.0, 0.4, 30.0));
    let laid = shape(&mut e, doc, "Part", "flat");
    let drawn = laid["edges"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["count"].as_u64().unwrap_or(0) > 0)
        .count();
    let hidden = laid["edges"].as_array().unwrap().len() - drawn;
    assert_eq!((drawn, hidden), (20, 8), "{}", laid["edges"]);
}

/// A tray, a plate with an Edge Flange on each of its four edges, its lines
/// made by two features: its flat draws none along its bends, folded none is
/// hidden (a line is drawn that a later feature made between two faces
/// of one plane; these are the base's and the flanges' own). The counts are
/// those before that change.
#[test]
fn a_trays_flat_draws_no_line_along_its_bends_either() {
    let count = |laid: &Value| {
        let all = laid["edges"].as_array().unwrap();
        let drawn = all
            .iter()
            .filter(|x| x["count"].as_u64().unwrap_or(0) > 0)
            .count();
        (drawn, all.len() - drawn)
    };
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    plate(&mut e, doc, 2.0, 3.0);
    let edges: Vec<String> = [
        [50.0, 60.0, 2.0],
        [100.0, 30.0, 2.0],
        [50.0, 0.0, 2.0],
        [0.0, 30.0, 2.0],
    ]
    .iter()
    .map(|p| edge_near(&e, doc, *p))
    .collect();
    create(&mut e, doc, edge_flange(&edges, 25.0));
    assert_eq!(count(&shape(&mut e, doc, "Part", "flat")), (100, 24));
    assert_eq!(count(&shape(&mut e, doc, "Part", "result")), (116, 0));
}
