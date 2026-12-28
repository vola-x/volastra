//! The surface tools from curves through the protocol as the app drives
//! them: Boundary, Fill,
//! Velar, Knit and Projected Curve made, edited and described; their tree
//! rows and the sketches they use up; the curves the part lists; what the
//! engine cannot build refused in words.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

fn circle(x: f64, y: f64, r: f64) -> Geometry {
    Geometry::Circle {
        center: [x, y],
        radius: r,
    }
}

fn arc(c: [f64; 2], r: f64, from: f64, to: f64) -> Geometry {
    Geometry::Arc {
        center: c,
        radius: r,
        start_angle: from,
        end_angle: to,
    }
}

/// The bodies at the bar: each one's area and volume.
fn measured(e: &Engine, doc: DocId) -> Vec<(f64, f64)> {
    e.docs[&doc]
        .bodies_at_bar()
        .map(|all| {
            all.iter()
                .map(|b| {
                    let m = b.shape.shape.mass_properties().unwrap();
                    (m.area, m.volume)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn curve(sketch: &str, geo: usize) -> Value {
    json!({"object": sketch, "element": format!("Geo{geo}")})
}

fn row(e: &mut Engine, doc: DocId, name: &str) -> (String, String, Vec<String>) {
    let t = tree(e, doc);
    let r = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("no row {name}: {t}"))
        .clone();
    (
        r["label"].as_str().unwrap().to_owned(),
        r["kind"]["kind"].as_str().unwrap().to_owned(),
        r["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().to_owned())
            .collect(),
    )
}

/// A circle r 10 filled by Velar: a flat disc; its sketch used up under
/// Velar1.
#[test]
fn a_velar_inside_a_circle_is_a_disc() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Fill");
    let s = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
    begin(&mut e, doc, "Velar");
    let f = create(
        &mut e,
        doc,
        velar(json!([{"edge": curve(&s, 0)}]), json!([])),
    );
    commit(&mut e, doc);
    let m = measured(&e, doc);
    assert_eq!(m.len(), 1, "{m:?}");
    // Velarium's surface meets the circle within its tolerance, not exactly
    assert!(near(m[0].0, PI * 100.0, 5e-3), "{m:?}");
    let (label, kind, children) = row(&mut e, doc, &f);
    assert_eq!((label.as_str(), kind.as_str()), ("Velar1", "velar_fill"));
    assert_eq!(children, vec![s.clone()]);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["tool"], "feature.velar");
    assert_eq!(got["call"]["inputs"]["edges"][0]["element"], "Geo0");
}

/// A square's four lines, two each way: a patch (GeomFill), its area the
/// square's.
#[test]
fn a_boundary_of_four_lines_is_a_patch() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Boundary");
    let s = sketch_of(&mut e, doc, "XY", rect(0.0, 0.0, 10.0, 10.0));
    begin(&mut e, doc, "Boundary");
    let f = create(
        &mut e,
        doc,
        json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": curve(&s, 0)}, {"curve": curve(&s, 2)}])), "second": row_picks(&json!([{"curve": curve(&s, 1)}, {"curve": curve(&s, 3)}]))}}),
    );
    commit(&mut e, doc);
    let m = measured(&e, doc);
    assert!(near(m[0].0, 100.0, 1e-6), "{m:?}");
    let (label, kind, _) = row(&mut e, doc, &f);
    assert_eq!(
        (label.as_str(), kind.as_str()),
        ("Boundary-Surface1", "boundary")
    );
}

/// Two arcs in sketches 20 apart, one direction: Sections through them.
#[test]
fn a_boundary_one_way_goes_through_its_curves() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sections");
    let a = sketch_of(&mut e, doc, "XY", vec![arc([0.0, 0.0], 10.0, 0.0, PI)]);
    let b = sketch_of(&mut e, doc, "XZ", vec![line([-10.0, 20.0], [10.0, 20.0])]);
    begin(&mut e, doc, "Boundary");
    create(
        &mut e,
        doc,
        json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": curve(&a, 0)}, {"curve": curve(&b, 0)}]))}}),
    );
    commit(&mut e, doc);
    let m = measured(&e, doc);
    assert_eq!(m.len(), 1);
    assert!(m[0].0 > 100.0, "{m:?}");
}

/// A tube (a circle Surface-Extruded 20) capped by Velar, tangent: a half
/// ball, 2 pi r^2 of it.
#[test]
fn velar_caps_a_tube_with_a_half_ball() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Velar");
    let s = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 20.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
    );
    let rim = edge_holding(&e, doc, [0.0, 10.0, 20.0]);
    begin(&mut e, doc, "Velar");
    let f = create(
        &mut e,
        doc,
        json!({"tool": "feature.velar", "version": 1, "inputs": {"edges": edge_picks(&json!([{"edge": {"object": "Part", "element": rim}, "contact": "tangent"}]))}}),
    );
    commit(&mut e, doc);
    let m = measured(&e, doc);
    assert_eq!(m.len(), 2, "{m:?}");
    assert!(near(m[1].0, 2.0 * PI * 100.0, 0.5), "{m:?}");
    let (label, kind, _) = row(&mut e, doc, &f);
    assert_eq!((label.as_str(), kind.as_str()), ("Velar1", "velar_fill"));
}

/// Two sketches crossing: a line on XY along x, a line on XZ rising: the
/// curve where they cross, listed in Part.curves.
#[test]
fn a_projected_curve_is_where_two_sketches_cross() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Curve");
    let plan = sketch_of(&mut e, doc, "XY", vec![line([0.0, 0.0], [20.0, 0.0])]);
    let rise = sketch_of(&mut e, doc, "XZ", vec![line([0.0, 0.0], [20.0, 10.0])]);
    begin(&mut e, doc, "Curve");
    let f = create(
        &mut e,
        doc,
        json!({"tool": "feature.projected_curve", "version": 1, "inputs": {"sketches": [{"object": plan}, {"object": rise}]}}),
    );
    commit(&mut e, doc);
    let t = tree(&mut e, doc);
    assert_eq!(t["part"]["curves"][0]["name"], f.as_str(), "{}", t["part"]);
    let mesh = shape(&mut e, doc, &f, "tool");
    let b = bounds(&mesh);
    assert!(
        near(b[1][0], 20.0, 1e-6) && near(b[1][2], 10.0, 1e-6),
        "{b:?}"
    );
}

/// A tube's rim edge, away from its seam: the part's `EdgeN` there.
fn tube(e: &mut Engine, doc: DocId) -> String {
    let s = sketch_of(e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
    create(
        e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 20.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
    );
    edge_holding(e, doc, [0.0, 10.0, 20.0])
}

fn velar(edges: Value, guides: Value) -> Value {
    json!({"tool": "feature.velar", "version": 1, "inputs": {"edges": edge_picks(&json!(edges)), "guides": guides}})
}

/// A Velar's edit opens as it was made (its rim, Tangent, Velarium's), the
/// rim lit along the circle; asked Curvature, the preview is built again
/// (its mesh the new build's).
#[test]
fn a_velar_edits_in_place() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Velar");
    let rim = tube(&mut e, doc);
    let rim_ref = json!({"object": "Part", "element": rim});
    begin(&mut e, doc, "Velar");
    let f = create(
        &mut e,
        doc,
        velar(json!([{"edge": rim_ref, "contact": "tangent"}]), json!([])),
    );
    let first = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(
        near(first[1][2], 30.0, 0.1),
        "a half ball on the rim: {first:?}"
    );
    let r = update(
        &mut e,
        doc,
        &f,
        velar(
            json!([{"edge": rim_ref, "contact": "curvature"}]),
            json!([]),
        ),
    );
    assert_eq!(r["refs"].as_array().unwrap().len(), 1, "{r}");
    let lit = r["refs"][0]["points"].as_array().unwrap();
    assert!(lit.len() >= 12, "{r}");
    for p in lit {
        let p: [f64; 3] = serde_json::from_value(p.clone()).unwrap();
        assert!(near((p[0] * p[0] + p[1] * p[1]).sqrt(), 10.0, 1e-6) && near(p[2], 20.0, 1e-6));
    }
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["tool"], "feature.velar", "{got}");
    assert_eq!(
        got["call"]["inputs"]["edges"][0]["choice"], "curvature",
        "{got}"
    );
}

/// Velar through guides: a point above the cap and one far beside the
/// tube (out of reach: Velarium leaves it out and the fill builds); the
/// build lights each guide in the order picked and says the one out of
/// reach is (`_guide_problem`).
#[test]
fn a_velars_guide_out_of_reach_is_said() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Guides");
    let rim = tube(&mut e, doc);
    let pts = sketch_of(&mut e, doc, "XZ", vec![point(0.0, 34.0), point(60.0, 20.0)]);
    begin(&mut e, doc, "Velar");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": velar(
            json!([{"edge": {"object": "Part", "element": rim}, "contact": "tangent"}]),
            json!([{"object": pts, "element": "Start0"}, {"object": pts, "element": "Start1"}]))}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let refs = r["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 3, "{r}");
    assert_eq!(refs[1]["element"]["element"], "Start0");
    assert!(refs[1].get("problem").is_none(), "{r}");
    assert_eq!(english(&refs[2]["problem"]), "out of reach", "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    let top = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(
        near(top[1][2], 34.0, 0.05),
        "through the point above: {top:?}"
    );
    commit(&mut e, doc);
    // saved and opened, built not again, its guides as its build left them
    let path = scratch("surfaces-guides").join("Guides.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": path}));
    let mut again = Engine::new(0);
    let opened = call(&mut again, "doc.open", json!({"path": path}));
    let d2: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let got = call(&mut again, "feature.get", json!({"doc": d2, "feature": f}));
    assert_eq!(english(&got["refs"][2]["problem"]), "out of reach", "{got}");
    assert_eq!(
        got["call"]["inputs"]["guides"][1]["element"], "Start1",
        "{got}"
    );
}

/// Three of a rectangle's four lines filled by Velar: it
/// runs free across the side left out, and the row of the line before the
/// gap says so and how far; all four say nothing of the kind.
#[test]
fn a_velar_that_runs_free_across_a_missing_side_says_so() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Runs free");
    let s = sketch_of(&mut e, doc, "XY", rect(0.0, 0.0, 100.0, 80.0));
    let free = |r: &Value| -> Vec<String> {
        r["refs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| text_of(&x["met"]))
            .filter(|m| m.starts_with("Not held at its end"))
            .map(str::to_owned)
            .collect()
    };
    begin(&mut e, doc, "Velar");
    let three: Vec<Value> = (0..3).map(|k| json!({"edge": curve(&s, k)})).collect();
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": velar(json!(three), json!([]))}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let said = free(&r);
    assert_eq!(said.len(), 1, "{r}");
    assert!(said[0].ends_with(" mm from the next edge"), "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    let four: Vec<Value> = (0..4).map(|k| json!({"edge": curve(&s, k)})).collect();
    let r = update(&mut e, doc, &f, velar(json!(four), json!([])));
    assert!(free(&r).is_empty(), "{r}");
    commit(&mut e, doc);
}

/// Whether the feature named `f` is a Velar a preview solved coarse.
fn coarse(e: &Engine, doc: DocId, f: &str) -> bool {
    let o = e.docs[&doc].model.doc.by_name(f).unwrap();
    matches!(&o.data, cad_features::Feature::Fill(x) if x.preview)
}

/// A Velar a tool previews (the request's scope its own) is solved
/// coarse, as the kernel's `velarium.coarse` solves it, and in full when
/// the transaction is committed; a part saved mid-preview opens solved in
/// full, as the commit left it.
#[test]
fn a_velar_previewed_is_solved_in_full_on_commit_and_open() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Preview");
    let rim = tube(&mut e, doc);
    let rim_ref = json!({"object": "Part", "element": rim});
    begin(&mut e, doc, "Velar");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "scope": "feature",
               "call": velar(json!([{"edge": rim_ref, "contact": "tangent"}]), json!([]))}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    assert!(coarse(&e, doc, &f));
    let top = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(
        near(top[1][2], 30.0, 0.1),
        "a half ball on the rim: {top:?}"
    );
    let path = scratch("surfaces-preview").join("Preview.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": path}));
    commit(&mut e, doc);
    assert!(!coarse(&e, doc, &f));
    let full = measured(&e, doc);
    assert!(near(full[1].0, 2.0 * PI * 100.0, 0.5), "{full:?}");
    let mut again = Engine::new(0);
    let opened = call(&mut again, "doc.open", json!({"path": path}));
    let d2: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    assert!(!coarse(&again, d2, &f));
    let reopened = measured(&again, d2);
    assert!(
        near(reopened[1].0, full[1].0, 1e-9),
        "{reopened:?} {full:?}"
    );
}

/// Two walls sharing an edge knitted: one body for the two, a shell open
/// all round but where they meet (each open edge lit); asked a solid,
/// refused in the kernel's words; a box of three surfaces knitted into a
/// solid of the box's volume.
#[test]
fn a_knit_consumes_its_surfaces_and_says_where_it_is_open() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Knit");
    let wall = |e: &mut Engine, a: [f64; 2], b: [f64; 2]| {
        let s = sketch_of(e, doc, "XY", vec![line(a, b)]);
        create(
            e,
            doc,
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 10.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
        )
    };
    let a = wall(&mut e, [0.0, 0.0], [20.0, 0.0]);
    let b = wall(&mut e, [20.0, 0.0], [20.0, 15.0]);
    assert_eq!(bodies(&mut e, doc).len(), 2);
    begin(&mut e, doc, "Knit");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": tool_call("feature.knit", json!({"surfaces": wholes(&[&a, &b])}), json!({}), json!({"knit_result": "surface"}))}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let k = r["feature"].as_str().unwrap().to_owned();
    // the shell's six outer edges are open, the shared one is not
    assert_eq!(r["refs"].as_array().unwrap().len(), 6, "{r}");
    let why = failure(
        &mut e,
        doc,
        &k,
        tool_call(
            "feature.knit",
            json!({"surfaces": wholes(&[&a, &b])}),
            json!({}),
            json!({"knit_result": "solid"}),
        ),
    );
    assert_eq!(
        why,
        "These surfaces do not enclose a volume. 6 edges are open, the first near (0.0, 0.0, 5.0) mm. Close the gap, or set Result to Surface."
    );
    update(
        &mut e,
        doc,
        &k,
        tool_call(
            "feature.knit",
            json!({"surfaces": wholes(&[&a, &b])}),
            json!({}),
            json!({"knit_result": "surface"}),
        ),
    );
    commit(&mut e, doc);
    let all = bodies(&mut e, doc);
    assert_eq!(all.len(), 1, "{all:?}");
    let (label, kind, _) = row(&mut e, doc, &k);
    assert_eq!((label.as_str(), kind.as_str()), ("Surface-Knit1", "knit"));
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": k}));
    assert_eq!(
        got["call"]["inputs"]["surfaces"],
        json!([{"object": a}, {"object": b}]),
        "{got}"
    );
}

/// A box of three surfaces (a rectangle's tube, its top and bottom
/// filled by Velar) knitted into a solid: its volume the box's, the knit's open
/// edges none, and every face the knit's (the kernel's solid keeps no
/// history, so `_made_by` names the Knit: selected, it lights the whole
/// solid, surface-knit-preview).
#[test]
fn a_box_of_surfaces_knits_into_a_solid() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Box");
    let s = sketch_of(&mut e, doc, "XY", rect(0.0, 0.0, 20.0, 10.0));
    let t = create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 5.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}),
    );
    let rim = |e: &mut Engine, z: f64| -> Value {
        let edges: Vec<Value> = [
            [10.0, 0.0, z],
            [20.0, 5.0, z],
            [10.0, 10.0, z],
            [0.0, 5.0, z],
        ]
        .into_iter()
        .map(|p| json!({"edge": {"object": "Part", "element": edge_holding(e, doc, p)}}))
        .collect();
        velar(json!(edges), json!([]))
    };
    let top_spec = rim(&mut e, 5.0);
    let top = create(&mut e, doc, top_spec);
    let bottom_spec = rim(&mut e, 0.0);
    let bottom = create(&mut e, doc, bottom_spec);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": tool_call("feature.knit", json!({"surfaces": wholes(&[&t, &top, &bottom])}), json!({}), json!({"knit_result": "solid"}))}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert!(r["refs"].as_array().unwrap().is_empty(), "{r}");
    let m = measured(&e, doc);
    assert_eq!(m.len(), 1, "{m:?}");
    // its caps Velarium's, flat within its tolerance
    assert!(near(m[0].1, 1000.0, 1e-4), "{m:?}");
    let knit = r["feature"].as_str().unwrap();
    let shape = call(
        &mut e,
        "shape.tessellate",
        json!({"doc": doc, "object": knit, "part": "result",
               "linear_deflection": 0.1, "angular_deflection": 15.0}),
    );
    let makers: Vec<&str> = shape["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["made_by"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(makers, vec![knit; 6], "{makers:?}");
}

/// A Boundary's curves picked out of order come back in the order picked
/// (the kernel's `SLOTS`), lit; undone and done again; saved and opened,
/// the same surface without a rebuild.
#[test]
fn a_boundary_keeps_its_curves_as_picked_through_undo_save_and_open() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Boundary");
    let s = sketch_of(&mut e, doc, "XY", rect(0.0, 0.0, 10.0, 10.0));
    begin(&mut e, doc, "Boundary");
    let spec = json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": curve(&s, 2)}, {"curve": curve(&s, 0)}])), "second": row_picks(&json!([{"curve": curve(&s, 3)}, {"curve": curve(&s, 1)}]))}});
    let r = call(&mut e, "feature.create", json!({"doc": doc, "call": spec}));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let f = r["feature"].as_str().unwrap().to_owned();
    let picked: Vec<&str> = r["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["element"]["element"].as_str().unwrap())
        .collect();
    assert_eq!(picked, vec!["Geo2", "Geo0", "Geo3", "Geo1"], "{r}");
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(
        got["call"]["inputs"]["first"][0]["element"], "Geo2",
        "{got}"
    );
    let area = measured(&e, doc)[0].0;
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(measured(&e, doc).is_empty());
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(measured(&e, doc)[0].0, area, 1e-9));
    let dir = scratch("surfaces-boundary");
    let path = dir.join("Boundary.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": path}));
    let mut again = Engine::new(0);
    let opened = call(&mut again, "doc.open", json!({"path": path}));
    let d2: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    assert!(near(measured(&again, d2)[0].0, area, 1e-9));
    let (label, kind, children) = row(&mut again, d2, &f);
    assert_eq!(
        (label.as_str(), kind.as_str()),
        ("Boundary-Surface1", "boundary")
    );
    assert_eq!(children, vec![s]);
}

/// A plane `z` above the Top Plane, and a sketch on it.
fn sketch_at(e: &mut Engine, doc: DocId, z: f64, geometry: Vec<Geometry>) -> String {
    let made = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "XY_Plane", "element": ""}]}, "params": {"offset": z}, "options": {"plane_method": "offset"}}}),
    );
    let plane = made["feature"].as_str().unwrap().to_owned();
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": plane, "element": ""}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let ops: Vec<Value> = geometry
        .into_iter()
        .map(|g| json!({"op": "add_geometry", "geometry": g}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": ops}),
    );
    sketch
}

/// A Projected Curve's sketches are under it and hidden; hidden itself,
/// Part.curves says so (the app hides and shows it, as a sketch); a loft
/// follows its edge as a guide and its edit names the
/// curve's edge; sketches on parallel planes are refused in the kernel's
/// words.
#[test]
fn a_projected_curve_hides_guides_a_loft_and_refuses_in_words() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Rail");
    let low = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
    let high = sketch_at(&mut e, doc, 10.0, vec![circle(0.0, 0.0, 6.0)]);
    // the guide from (10, 0, 0) on the low circle to (6, 0, 10) on the high
    let plan = sketch_of(&mut e, doc, "XY", vec![line([10.0, 0.0], [6.0, 0.0])]);
    let rise = sketch_of(&mut e, doc, "XZ", vec![line([10.0, 0.0], [6.0, 10.0])]);
    let pc = create(
        &mut e,
        doc,
        json!({"tool": "feature.projected_curve", "version": 1, "inputs": {"sketches": [{"object": plan}, {"object": rise}]}}),
    );
    let (label, kind, children) = row(&mut e, doc, &pc);
    assert_eq!(
        (label.as_str(), kind.as_str()),
        ("Projected Curve1", "projected_curve")
    );
    assert_eq!(children, vec![plan.clone(), rise.clone()]);
    let rail = shape(&mut e, doc, &pc, "tool");
    let b = bounds(&rail);
    assert!(
        near(b[0][0], 6.0, 1e-6) && near(b[1][2], 10.0, 1e-6),
        "{b:?}"
    );
    let profile = |s: &str| json!({"from": "sketch", "sketch": s});
    let loft = create(
        &mut e,
        doc,
        json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!([profile(&low), profile(&high)])), "guides": [{"object": pc, "element": "Edge1"}]}, "options": {"operation": "add"}}),
    );
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": loft}));
    assert_eq!(
        got["call"]["inputs"]["guides"][0],
        json!({"object": pc, "element": "Edge1"}),
        "{got}"
    );
    assert!(!measured(&e, doc).is_empty());
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": pc, "visible": false}),
    );
    let t = tree(&mut e, doc);
    assert_eq!(t["part"]["curves"][0]["visible"], false, "{}", t["part"]);
    // sketches on parallel planes never cross
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.projected_curve", "version": 1, "inputs": {"sketches": [{"object": low}, {"object": high}]}}}),
    );
    assert_eq!(
        english(&r["recompute"]["failures"][0]["message"]),
        "The two sketches are on parallel planes, so their curves never cross",
        "{r}"
    );
}

/// A sweep along a Projected Curve, the whole curve its path
/// (the kernel's path roles, a 3D curve its object
/// alone): a rod of the profile from the curve's start to its end, its
/// path given back as picked.
#[test]
fn a_sweep_follows_a_projected_curve() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Rod");
    let plan = sketch_of(&mut e, doc, "XY", vec![line([0.0, 0.0], [20.0, 0.0])]);
    let rise = sketch_of(&mut e, doc, "XZ", vec![line([0.0, 0.0], [20.0, 10.0])]);
    let pc = create(
        &mut e,
        doc,
        json!({"tool": "feature.projected_curve", "version": 1, "inputs": {"sketches": [{"object": plan}, {"object": rise}]}}),
    );
    let ring = sketch_of(&mut e, doc, "YZ", vec![circle(0.0, 0.0, 1.0)]);
    let sweep = create(
        &mut e,
        doc,
        json!({"tool": "feature.sweep", "version": 1, "inputs": {"profile": [{"object": ring}], "path": [{"object": pc, "element": ""}]}, "options": {"operation": "add"}}),
    );
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": sweep}));
    assert_eq!(
        got["call"]["inputs"]["path"][0],
        json!({"object": pc}),
        "{got}"
    );
    let m = measured(&e, doc);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(m[0].1 > 1.0, "a rod: {m:?}");
    let b = bounds(&shape(&mut e, doc, &sweep, "result"));
    assert!(b[1][0] > 19.0 && b[1][2] > 9.0, "to the curve's end: {b:?}");
}

/// What a fill or a projected curve was given deleted from under it: the
/// feature fails saying so in the kernel's words (`curves_gone`,
/// `sketch_went`), never as a pick to make again.
#[test]
fn a_deleted_sketch_is_said_gone() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Gone");
    let s = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
    let f = create(
        &mut e,
        doc,
        velar(json!([{"edge": curve(&s, 0)}]), json!([])),
    );
    let plan = sketch_of(&mut e, doc, "XY", vec![line([0.0, 0.0], [20.0, 0.0])]);
    let rise = sketch_of(&mut e, doc, "XZ", vec![line([0.0, 0.0], [20.0, 10.0])]);
    let pc = create(
        &mut e,
        doc,
        json!({"tool": "feature.projected_curve", "version": 1, "inputs": {"sketches": [{"object": plan}, {"object": rise}]}}),
    );
    call(&mut e, "object.delete", json!({"doc": doc, "object": s}));
    call(&mut e, "object.delete", json!({"doc": doc, "object": rise}));
    let t = tree(&mut e, doc);
    let fill = status_of(&t, &f);
    assert_eq!(
        english(&fill["message"]),
        "A curve or edge it uses no longer exists.",
        "{fill}"
    );
    let curve = status_of(&t, &pc);
    assert_eq!(
        english(&curve["message"]),
        "A selected face or edge no longer exists.",
        "{curve}"
    );
}

/// Whether the surface named `f` is Velarium's (its skin), not built as it
/// was before Velarium solved its kind.
fn skinned(e: &Engine, doc: DocId, f: &str) -> bool {
    use cad_features::Feature;
    match &e.docs[&doc].model.doc.by_name(f).unwrap().data {
        Feature::Loft(l) => l.skin.is_some(),
        Feature::Boundary(b) => b.skin.is_some(),
        Feature::Fill(x) => x.skin.is_some(),
        other => panic!("{other:?}"),
    }
}

/// `f` as a file saved before Velarium solved its kind has it.
fn saved_before(e: &mut Engine, doc: DocId, f: &str) {
    use cad_features::Feature;
    let d = e.docs.get_mut(&doc).unwrap();
    let id = d.model.doc.by_name(f).unwrap().id;
    d.step("As it was saved", |m| {
        m.set(id, |o| match &mut o.data {
            Feature::Loft(l) => l.skin = None,
            Feature::Boundary(b) => b.skin = None,
            Feature::Fill(x) => x.skin = None,
            other => panic!("{other:?}"),
        })
        .unwrap();
        Ok(())
    })
    .unwrap();
    call(e, "doc.recompute", json!({"doc": doc, "force": false}));
    assert!(!skinned(e, doc, f));
}

/// A surface saved before Velarium solved its kind keeps the
/// build it had until it is edited. A dimension changed in its pane is a change
/// of its sketch: the update that follows asks for what the feature already
/// is, and leaves its build as it was, on the sketch as it is now. A change of
/// the feature makes it Velarium's, as it always did.
#[test]
fn a_surface_saved_before_velarium_keeps_its_build_as_its_sketch_changes() {
    // an arc and a line over it: a loft and a boundary through them; a circle
    // filled
    let two = |e: &mut Engine, doc: DocId| {
        let a = sketch_of(e, doc, "XY", vec![arc([0.0, 0.0], 10.0, 0.0, PI)]);
        let b = sketch_of(e, doc, "XZ", vec![line([-10.0, 20.0], [10.0, 20.0])]);
        (a, b)
    };
    for kind in ["loft", "boundary", "velar"] {
        let mut e = Engine::new(0);
        let doc = part(&mut e, kind);
        let (sketch, spec, changed) = match kind {
            "loft" => {
                let (a, b) = two(&mut e, doc);
                let rows =
                    json!([{"from": "sketch", "sketch": a}, {"from": "sketch", "sketch": b}]);
                let spec = json!({"tool": "feature.loft", "version": 1,
                    "inputs": {"profiles": section_picks(&rows)}, "options": {"result": "surface"}});
                let mut changed = spec.clone();
                changed["inputs"]["profiles"] = section_picks(&json!([rows[1], rows[0]]));
                (a, spec, changed)
            }
            "boundary" => {
                let (a, b) = two(&mut e, doc);
                let rows = json!([{"curve": curve(&a, 0)}, {"curve": curve(&b, 0)}]);
                let spec = json!({"tool": "feature.boundary", "version": 1,
                    "inputs": {"first": row_picks(&rows)}});
                let mut changed = spec.clone();
                changed["inputs"]["first"] = row_picks(&json!([rows[1], rows[0]]));
                (a, spec, changed)
            }
            _ => {
                let a = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
                let at = sketch_of(&mut e, doc, "XZ", vec![Geometry::Point { at: [0.0, 3.0] }]);
                let spec = velar(json!([{"edge": curve(&a, 0)}]), json!([]));
                let over = json!([{"object": at, "element": "Start0"}]);
                (
                    a.clone(),
                    spec,
                    velar(json!([{"edge": curve(&a, 0)}]), over),
                )
            }
        };
        let f = create(&mut e, doc, spec);
        assert!(skinned(&e, doc, &f), "{kind}: a new one is Velarium's");
        saved_before(&mut e, doc, &f);
        let area = measured(&e, doc)[0].0;

        // its sketch changed in its pane, twice, and OK
        begin(&mut e, doc, "Edit");
        for r in [11.0, 12.0] {
            let geometry = match kind {
                "velar" => circle(0.0, 0.0, r),
                _ => arc([0.0, 0.0], r, 0.0, PI),
            };
            call(
                &mut e,
                "sketch.apply",
                json!({"doc": doc, "sketch": sketch, "name": "Change", "scope": "feature",
                       "ops": [{"op": "set_geometry", "geo": 0, "geometry": geometry}]}),
            );
            let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
            update(&mut e, doc, &f, got["call"].clone());
            assert!(!skinned(&e, doc, &f), "{kind}: its build is as it was");
        }
        commit(&mut e, doc);
        assert!(!skinned(&e, doc, &f), "{kind}");
        let now = measured(&e, doc)[0].0;
        assert!(
            now > area * 1.05,
            "{kind}: on the sketch as it is: {area} {now}"
        );

        // the feature itself changed
        begin(&mut e, doc, "Edit");
        update(&mut e, doc, &f, changed);
        commit(&mut e, doc);
        assert!(skinned(&e, doc, &f), "{kind}: edited, it is Velarium's");
    }
}
