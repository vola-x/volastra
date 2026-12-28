//! `part.geometry`, what the geometry tests compare (`tests/geometry/README.md`): a part's numbers are what it is, a preview in
//! progress with them, and its mesh is the one the view draws, by the same
//! keys, so a mesh kept past its shape's change would show here.

mod common;

use cad_engine::Engine;
use cad_protocol::geometry::{GEOMETRY, differences, problems};
use common::flows::{begin, commit, near};
use common::*;
use serde_json::{Value, json};

fn geometry(e: &mut Engine, doc: cad_core::ids::DocId) -> Value {
    call(e, GEOMETRY, json!({"doc": doc}))
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("no number: {v}"))
}

#[test]
fn a_box_measures_as_a_box_and_its_mesh_closes() {
    let mut e = Engine::default();
    let doc = part(&mut e, "Box");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let g = geometry(&mut e, doc);
    let b = &g["bodies"][0];
    assert_eq!(b["solid"], true);
    assert_eq!(b["valid"], true);
    assert_eq!(b["shells"], 1);
    assert_eq!(b["faces"], 6);
    assert_eq!(b["edges"], 12);
    assert_eq!(b["vertices"], 8);
    assert_eq!(b["surfaces"]["plane"], 6);
    assert!(near(number(&b["volume"]), 1000.0, 1e-6), "{b}");
    assert!(near(number(&b["area"]), 700.0, 1e-6), "{b}");
    assert!(near(number(&b["centre"][0]), 10.0, 1e-6), "{b}");
    assert!(near(number(&b["box"][1][2]), 5.0, 1e-6), "{b}");
    assert!(near(number(&b["mesh"]["area"]), 700.0, 1e-3), "{b}");
    assert!(near(number(&b["mesh"]["volume"]), 1000.0, 1e-3), "{b}");
    assert_eq!(b["mesh"]["open_edges"], 0, "{b}");
    // one row: the extrude, its sketch absorbed (and listed under `sketches`)
    assert_eq!(g["features"].as_array().map(Vec::len), Some(1), "{g}");
    assert_eq!(g["features"][0]["state"], "ok");
    assert_eq!(
        g["sketches"][0]["curves"].as_array().map(Vec::len),
        Some(4),
        "{g}"
    );
    assert_eq!(problems(&g), Vec::<String>::new());
}

#[test]
fn asking_changes_nothing_and_answers_alike() {
    let mut e = Engine::default();
    let doc = part(&mut e, "Box");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let before = state(&mut e, doc);
    let a = geometry(&mut e, doc);
    let b = geometry(&mut e, doc);
    assert_eq!(differences(&a, &b), vec![]);
    assert_eq!(state(&mut e, doc), before);
}

#[test]
fn a_preview_shows_and_its_mesh_follows_each_change_of_it() {
    let mut e = Engine::default();
    let doc = part(&mut e, "Box");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let edge = edge_at(&e, doc, 0.0, 0.0);
    let spec = |radius: f64| json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": radius}, "options": {"type": "fillet"}});
    begin(&mut e, doc, "Fillet");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": spec(1.0)}),
    );
    let name = made["feature"].as_str().unwrap().to_owned();
    let small = geometry(&mut e, doc);
    assert_eq!(small["bodies"][0]["faces"], 7, "{small}");
    assert_eq!(small["bodies"][0]["surfaces"]["cylinder"], 1, "{small}");
    assert_eq!(problems(&small), Vec::<String>::new());
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": name, "call": spec(4.0)}),
    );
    let large = geometry(&mut e, doc);
    commit(&mut e, doc);
    // the shape took less of the box, and the mesh with it
    let (v, m) = (
        number(&large["bodies"][0]["volume"]),
        number(&large["bodies"][0]["mesh"]["volume"]),
    );
    assert!(v < number(&small["bodies"][0]["volume"]) - 1.0, "{large}");
    assert!(near(v, m, v * 1e-3), "the mesh {m} is not the shape's {v}");
    let said = differences(&small, &large);
    assert!(said.iter().any(|d| d.at.ends_with("› volume")), "{said:?}");
}

#[test]
fn a_row_that_failed_is_said_as_such_never_in_its_words() {
    let mut e = Engine::default();
    let doc = part(&mut e, "Box");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let edge = edge_at(&e, doc, 0.0, 0.0);
    // a radius wider than the box
    let _ = e.handle(
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": 50.0}, "options": {"type": "fillet"}}}),
    );
    let g = geometry(&mut e, doc);
    let rows = g["features"].as_array().unwrap();
    assert_eq!(rows.last().unwrap()["state"], "failed", "{g}");
    assert!(rows.iter().all(|r| r.get("message").is_none()), "{g}");
}

#[test]
fn an_empty_assembly_says_so() {
    let mut e = Engine::default();
    let made = call(&mut e, "doc.new", json!({"label": "A", "assembly": true}));
    let g = geometry(&mut e, serde_json::from_value(made["id"].clone()).unwrap());
    assert_eq!(g["definition"], "empty", "{g}");
    assert_eq!(g["bodies"], json!([]), "{g}");
}
