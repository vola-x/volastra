//! Configurations through the protocol: the part is the
//! configuration showing; a change to another builds nothing; showing one
//! builds it at its values with what it leaves out; a feature that does
//! not build in one fails there and nowhere else; the same after a save
//! and an open.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};

fn total(e: &Engine, doc: DocId) -> f64 {
    volumes(e, doc)
        .iter()
        .map(|(_, v)| v.parse::<f64>().unwrap())
        .sum()
}

/// Binds an extrude's depth to `text`.
fn bind_depth(e: &mut Engine, doc: DocId, feature: &str, text: &str) {
    let got = call(e, "feature.get", json!({"doc": doc, "feature": feature}));
    let r = call(
        e,
        "feature.update",
        json!({"doc": doc, "feature": feature, "expressions": {"distance": text},
               "call": got["call"]}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
}

/// The part's configurations as (name, default, showing).
fn listed(tree: &Value) -> Vec<(String, bool, bool)> {
    tree["part"]["configurations"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|c| {
                    (
                        c["name"].as_str().unwrap().to_owned(),
                        c["default"].as_bool().unwrap_or(false),
                        c["showing"].as_bool().unwrap_or(false),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// How configuration `name` stands, as the part's state says it.
fn status(tree: &Value, name: &str) -> String {
    tree["part"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no configuration {name}"))["status"]
        .as_str()
        .unwrap_or("none")
        .to_owned()
}

fn id_of(tree: &Value, name: &str) -> u64 {
    tree["part"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no configuration {name}"))["id"]
        .as_u64()
        .unwrap()
}

fn row(tree: &Value, name: &str) -> Value {
    tree["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("{name} is no row"))
        .clone()
}

/// A plate 20 by 10 whose thickness is the variable `t` (5), and a block
/// beside it, a body of its own (10 by 10 by 5).
fn plate_and_block(e: &mut Engine) -> (DocId, String, String) {
    let doc = part(e, "Plate");
    call(
        e,
        "variable.set",
        json!({"doc": doc, "name": "t", "expression": "5"}),
    );
    let plate = boss(e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    bind_depth(e, doc, &plate, "=t");
    let block = boss(e, doc, 40.0, 0.0, 10.0, 10.0, 5.0);
    (doc, plate, block)
}

/// The whole of it: a second configuration made (a copy, shown, nothing
/// built), a value in the one showing followed, a value and a feature left
/// out in the other changing nothing that is built, then that one shown
/// at its value without the feature; the table; Undo; a save and an open.
#[test]
fn the_part_is_the_configuration_showing_and_another_changed_builds_nothing() {
    let dir = scratch("configurations");
    let mut e = Engine::new(0);
    let (doc, _plate, block) = plate_and_block(&mut e);
    assert_eq!(total(&e, doc), 1000.0 + 500.0);
    assert!(listed(&tree(&mut e, doc)).is_empty(), "one, and unsaid");

    let built = results(&e, doc);
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Thick"}),
    );
    assert_eq!(t["undo"][0], "Add Configuration");
    assert_eq!(
        listed(&t),
        vec![
            ("Default".to_owned(), true, false),
            ("Thick".to_owned(), false, true)
        ]
    );
    assert_eq!(results(&e, doc), built, "a copy: nothing built");
    let (default, thick) = (id_of(&t, "Default"), id_of(&t, "Thick"));

    // in the one showing: followed
    let t = call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": thick, "variable": "t", "expression": "8"}),
    );
    assert_eq!(t["part"]["variables"][0]["varies"], true);
    assert_eq!(t["part"]["variables"][0]["expression"], "8");
    assert_eq!(total(&e, doc), 1600.0 + 500.0);

    // in the other: the table's alone
    let built = results(&e, doc);
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": default, "variable": "t", "expression": "6"}),
    );
    call(
        &mut e,
        "configuration.leave_out",
        json!({"doc": doc, "id": default, "features": [block], "left_out": true}),
    );
    assert_eq!(results(&e, doc), built, "nothing built for another");
    assert_eq!(row(&tree(&mut e, doc), &block)["suppressed"], false);

    let table = call(&mut e, "configuration.table", json!({"doc": doc}));
    assert_eq!(table["configurations"], json!([default, thick]));
    assert_eq!(
        table["variables"],
        json!([{"name": "t", "cells": [{"expression": "6", "value": 6.0},
                                         {"expression": "8", "value": 8.0}]}])
    );
    assert_eq!(table["features"][0]["name"], block.as_str());
    assert_eq!(table["features"][0]["left_out"], json!([true, false]));
    let one = call(
        &mut e,
        "configuration.table",
        json!({"doc": doc, "configurations": [thick]}),
    );
    assert_eq!(one["variables"][0]["cells"].as_array().unwrap().len(), 1);
    assert_eq!(one["features"][0]["left_out"], json!([false]));

    // shown: its value, without the block, which is left out here only
    let t = call(
        &mut e,
        "configuration.show",
        json!({"doc": doc, "id": default}),
    );
    assert_eq!(t["undo"][0], "Show Configuration");
    assert_eq!(total(&e, doc), 1200.0);
    let b = row(&t, &block);
    assert_eq!(b["suppressed"], true);
    assert_eq!(b["status"], json!({"state": "suppressed", "here": true}));
    assert_eq!(t["part"]["variables"][0]["expression"], "6");

    // Undo shows the one before
    let t = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(listed(&t)[1], ("Thick".to_owned(), false, true));
    assert_eq!(total(&e, doc), 1600.0 + 500.0);

    // saved and opened: the list, the one showing, every value
    let file = dir.join("Plate.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut other = Engine::new(0);
    let o = call(&mut other, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let o = tree(&mut other, opened);
    assert_eq!(listed(&o), listed(&t));
    // the file keeps what each came to: both stand built,
    // and showing the other builds nothing
    assert_eq!(status(&o, "Thick"), "built");
    assert_eq!(status(&o, "Default"), "built");
    assert_eq!(total(&other, opened), 1600.0 + 500.0);
    let before = other.docs[&opened].built_anew;
    call(
        &mut other,
        "configuration.show",
        json!({"doc": opened, "id": default}),
    );
    assert_eq!(total(&other, opened), 1200.0);
    assert_eq!(other.docs[&opened].built_anew, before, "read, not built");

    // saved again with the other showing and nothing shown since: what the
    // file kept of Thick is its results now, and Default's carried over
    let again = dir.join("Again.vola");
    call(
        &mut other,
        "doc.save",
        json!({"doc": opened, "path": again}),
    );
    let mut third = Engine::new(0);
    let o = call(&mut third, "doc.open", json!({"path": again}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let o = tree(&mut third, opened);
    assert_eq!(status(&o, "Thick"), "built");
    assert_eq!(status(&o, "Default"), "built");
    // and once more, unread: carried from file to file as it is
    let last = dir.join("Last.vola");
    call(&mut third, "doc.save", json!({"doc": opened, "path": last}));
    let mut fourth = Engine::new(0);
    let o = call(&mut fourth, "doc.open", json!({"path": last}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let before = fourth.docs[&opened].built_anew;
    let o = call(
        &mut fourth,
        "configuration.show",
        json!({"doc": opened, "id": thick}),
    );
    assert_eq!(status(&o, "Default"), "built");
    assert_eq!(total(&fourth, opened), 1600.0 + 500.0);
    assert_eq!(fourth.docs[&opened].built_anew, before, "read, not built");

    // a configuration changed and never built since is not kept
    call(
        &mut fourth,
        "configuration.set_value",
        json!({"doc": opened, "id": default, "variable": "t", "expression": "7"}),
    );
    let stale = dir.join("Stale.vola");
    call(
        &mut fourth,
        "doc.save",
        json!({"doc": opened, "path": stale}),
    );
    let mut fifth = Engine::new(0);
    let o = call(&mut fifth, "doc.open", json!({"path": stale}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let o = tree(&mut fifth, opened);
    assert_eq!(status(&o, "Default"), "out_of_date");
    assert_eq!(status(&o, "Thick"), "built");
}

/// A fillet that fits one configuration and not another fails in the one
/// it does not fit, saying which variable, and builds again in the other.
#[test]
fn a_feature_that_does_not_build_in_a_configuration_fails_there_alone() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plate");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "1"}),
    );
    let made = fillet(&mut e, doc, 0.0, 0.0, 1.0);
    let name = made["feature"].as_str().unwrap().to_owned();
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": name}));
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": name, "expressions": {"radius": "=r"},
               "call": got["call"]}),
    );
    let rounded = total(&e, doc);
    assert!(rounded < 1000.0);
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Big"}),
    );
    let (default, big) = (id_of(&t, "Default"), id_of(&t, "Big"));
    let t = call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": big, "variable": "r", "expression": "50"}),
    );
    assert_eq!(row(&t, &name)["status"]["state"], "error", "{t}");
    assert_eq!(total(&e, doc), 1000.0, "the part without it");
    let t = call(
        &mut e,
        "configuration.show",
        json!({"doc": doc, "id": default}),
    );
    assert_eq!(row(&t, &name)["status"]["state"], "ok");
    assert_eq!(total(&e, doc), rounded);
    assert_eq!(status(&t, "Big"), "fails", "known while another shows");
    assert_eq!(status(&t, "Default"), "built");
    let t = call(&mut e, "configuration.show", json!({"doc": doc, "id": big}));
    assert_eq!(row(&t, &name)["status"]["state"], "error");
    assert_eq!(status(&t, "Big"), "fails");
}

/// Deleting: the default never; the one showing leaves the default
/// showing; down to one nothing varies and what it left out is suppressed.
#[test]
fn deleting_down_to_one_leaves_a_part_with_nothing_varying() {
    let mut e = Engine::new(0);
    let (doc, _plate, block) = plate_and_block(&mut e);
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Thick"}),
    );
    let (default, thick) = (id_of(&t, "Default"), id_of(&t, "Thick"));
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": thick, "variable": "t", "expression": "8"}),
    );
    call(
        &mut e,
        "configuration.leave_out",
        json!({"doc": doc, "id": default, "features": [block], "left_out": true}),
    );
    let why = refused(
        &mut e,
        "configuration.delete",
        json!({"doc": doc, "id": default}),
    );
    assert!(why.contains("default"), "{why}");
    let t = call(
        &mut e,
        "configuration.delete",
        json!({"doc": doc, "id": thick}),
    );
    assert_eq!(listed(&t), vec![("Default".to_owned(), true, true)]);
    assert_eq!(t["part"]["variables"][0]["varies"], Value::Null);
    assert_eq!(t["part"]["variables"][0]["expression"], "5");
    assert_eq!(total(&e, doc), 1000.0);
    assert_eq!(
        row(&t, &block)["status"],
        json!({"state": "suppressed"}),
        "suppressed, no longer only here"
    );
}

/// With one configuration, a variable made to vary makes the second in the same
/// step: a copy, built as the one there was, which still shows.
#[test]
fn varying_a_variable_makes_the_second_configuration() {
    let mut e = Engine::new(0);
    let (doc, _plate, block) = plate_and_block(&mut e);
    call(
        &mut e,
        "feature.suppress",
        json!({"doc": doc, "features": [block], "suppressed": true}),
    );
    let was = total(&e, doc);
    let vary = json!({"doc": doc, "variable": "t", "varies": true});
    let t = call(&mut e, "configuration.vary", vary.clone());
    let both = vec![
        ("Default".to_owned(), true, true),
        ("Configuration 2".to_owned(), false, false),
    ];
    assert_eq!(listed(&t), both);
    assert_eq!(t["part"]["variables"][0]["varies"], true);
    assert_eq!(status(&t, "Configuration 2"), status(&t, "Default"));
    assert_eq!(total(&e, doc), was);
    let second = t["part"]["configurations"][1]["id"].clone();
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": second, "variable": "t", "expression": "10"}),
    );
    assert_eq!(total(&e, doc), was, "the one showing is as it was");
    call(
        &mut e,
        "configuration.show",
        json!({"doc": doc, "id": second}),
    );
    assert_eq!(total(&e, doc), 2.0 * was, "suppressed there too");
    // back to one configuration, in one step
    for _ in 0..3 {
        call(&mut e, "doc.undo", json!({"doc": doc}));
    }
    let t = tree(&mut e, doc);
    assert!(listed(&t).is_empty(), "{t}");
    assert_eq!(t["part"]["variables"][0]["varies"], Value::Null);
    assert_eq!(total(&e, doc), was);
    // one that cannot vary makes nothing
    let mut no = vary;
    no["variable"] = json!("nobody");
    refused(&mut e, "configuration.vary", no);
    assert!(listed(&tree(&mut e, doc)).is_empty());
}

#[test]
fn what_cannot_be_is_refused_saying_why() {
    let mut e = Engine::new(0);
    let (doc, _plate, block) = plate_and_block(&mut e);
    for (method, p, said) in [
        (
            "configuration.leave_out",
            json!({"id": 1, "features": [block], "left_out": true}),
            "Use Suppress",
        ),
        ("configuration.add", json!({"name": "  "}), "needs a name"),
    ] {
        let mut p = p;
        p["doc"] = json!(doc);
        let why = refused(&mut e, method, p);
        assert!(why.contains(said), "{method}: {why}");
    }
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Thick"}),
    );
    let thick = id_of(&t, "Thick");
    for (method, p, said) in [
        (
            "configuration.add",
            json!({"name": "thick"}),
            "There is already a configuration called",
        ),
        (
            "configuration.set_value",
            json!({"id": thick, "variable": "t", "expression": "=t + 1"}),
            "cannot use itself",
        ),
        (
            "configuration.set_value",
            json!({"id": 99, "variable": "t", "expression": "1"}),
            "no longer",
        ),
        (
            "configuration.leave_out",
            json!({"id": thick, "features": ["XY_Plane"], "left_out": true}),
            "every configuration",
        ),
    ] {
        let mut p = p;
        p["doc"] = json!(doc);
        let why = refused(&mut e, method, p);
        assert!(why.contains(said), "{method}: {why}");
    }
}

/// How each configuration stands is read without building it: a copy stands as the one it was copied from; a change to one
/// that is not showing puts that one out of date and no other; building
/// it apart changes nothing of the part and keeps its results, so it is
/// built when shown; a change to what every one is built from puts the
/// others out of date.
#[test]
fn a_configurations_status_is_read_without_building_it() {
    let mut e = Engine::new(0);
    let (doc, _plate, block) = plate_and_block(&mut e);
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Thick"}),
    );
    assert_eq!(status(&t, "Default"), "built", "what Thick is a copy of");
    assert_eq!(status(&t, "Thick"), "built");
    let (default, thick) = (id_of(&t, "Default"), id_of(&t, "Thick"));
    let t = call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": thick, "variable": "t", "expression": "8"}),
    );
    assert_eq!(status(&t, "Thick"), "built", "the one showing follows");
    assert_eq!(status(&t, "Default"), "built", "it is as it was");
    let t = call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": default, "variable": "t", "expression": "6"}),
    );
    assert_eq!(status(&t, "Default"), "out_of_date");
    assert_eq!(status(&t, "Thick"), "built");
    let table = call(&mut e, "configuration.table", json!({"doc": doc}));
    assert_eq!(table["statuses"], json!(["out_of_date", "built"]));

    // built apart: the part, what shows and its history as they were
    let (built, steps) = (results(&e, doc), t["undo"].clone());
    let t = call(
        &mut e,
        "configuration.build",
        json!({"doc": doc, "id": default}),
    );
    assert_eq!(status(&t, "Default"), "built");
    assert_eq!(results(&e, doc), built, "the part as it shows");
    assert_eq!(t["undo"], steps, "no step");
    assert_eq!(total(&e, doc), 1600.0 + 500.0);
    let t = call(
        &mut e,
        "configuration.show",
        json!({"doc": doc, "id": default}),
    );
    assert_eq!(total(&e, doc), 1200.0 + 500.0);
    assert_eq!(status(&t, "Thick"), "built", "kept from when it showed");

    // what every configuration is built from changed: the block deeper
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": block}));
    let mut deeper = got["call"].clone();
    deeper["params"]["distance"] = json!(7.0);
    let t = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": block, "call": deeper}),
    );
    let t = &t["recompute"]["tree"];
    assert_eq!(status(t, "Default"), "built");
    assert_eq!(status(t, "Thick"), "out_of_date");
}

/// Each body's `(lasting id, name at the bar, material)`.
fn materials(tree: &Value) -> Vec<(String, String, Value)> {
    tree["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["id"].as_str().unwrap().to_owned(),
                b["name"].as_str().unwrap().to_owned(),
                b.get("material").cloned().unwrap_or(Value::Null),
            )
        })
        .collect()
}

/// A body's material per configuration, never its
/// finish: each starts with the one the body has; one set in a
/// configuration that is not showing leaves the body as it is; shown, the
/// body takes its own; a material applied to the body goes into the one
/// showing; nothing of this builds or puts a configuration out of date;
/// the table lists the body; saved and opened it is the same.
#[test]
fn a_bodys_material_is_the_configuration_showings() {
    let dir = scratch("configuration-materials");
    let mut e = Engine::new(0);
    let (doc, _plate, _block) = plate_and_block(&mut e);
    let t = tree(&mut e, doc);
    let (plate_id, plate_name, _) = materials(&t)[0].clone();
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [plate_name], "change": {"set": "material", "value": "Steel"}}),
    );
    let why = refused(
        &mut e,
        "configuration.vary_material",
        json!({"doc": doc, "body": plate_id, "varies": true}),
    );
    assert!(why.contains("second configuration"), "{why}");
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Brass"}),
    );
    let (default, brass) = (id_of(&t, "Default"), id_of(&t, "Brass"));
    let built = results(&e, doc);
    // in the one showing: the body takes it
    let t = call(
        &mut e,
        "configuration.set_material",
        json!({"doc": doc, "id": brass, "body": plate_id, "material": "Brass"}),
    );
    assert_eq!(t["undo"][0], "Apply Brass");
    assert_eq!(materials(&t)[0].2, "Brass");
    // in the other: the table's alone
    let t = call(
        &mut e,
        "configuration.set_material",
        json!({"doc": doc, "id": default, "body": plate_id}),
    );
    assert_eq!(materials(&t)[0].2, "Brass", "the body as it was");
    let table = call(&mut e, "configuration.table", json!({"doc": doc}));
    assert_eq!(
        table["materials"],
        json!([{"body": plate_id, "label": "Boss-Extrude1", "cells": [null, "Brass"]}])
    );
    // applied to the body: the one showing's
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [plate_name], "change": {"set": "material", "value": "Bronze"}}),
    );
    let table = call(&mut e, "configuration.table", json!({"doc": doc}));
    assert_eq!(table["materials"][0]["cells"], json!([null, "Bronze"]));
    // shown: the body's material is that configuration's
    let t = call(
        &mut e,
        "configuration.show",
        json!({"doc": doc, "id": default}),
    );
    assert_eq!(materials(&t)[0].2, Value::Null, "no material there");
    assert_eq!(results(&e, doc), built, "a material builds nothing");
    assert_eq!(status(&t, "Brass"), "built");
    // saved and opened
    let file = dir.join("Plate.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut other = Engine::new(0);
    let o = call(&mut other, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let t = call(
        &mut other,
        "configuration.show",
        json!({"doc": opened, "id": brass}),
    );
    assert_eq!(materials(&t)[0].2, "Bronze");
    // the same in every one again: the body keeps the one showing
    let t = call(
        &mut other,
        "configuration.vary_material",
        json!({"doc": opened, "body": plate_id, "varies": false}),
    );
    assert_eq!(materials(&t)[0].2, "Bronze");
    let table = call(&mut other, "configuration.table", json!({"doc": opened}));
    assert_eq!(table.get("materials"), None);
}

/// A release bakes each configuration: one that is out
/// of date is built and written to a file of its own beside the part's,
/// whatever uses it reads it there and builds nothing, and one whose
/// features fail is not written and says which.
#[test]
fn a_configuration_is_baked_beside_the_part_and_read_there() {
    let dir = scratch("configurations-baked");
    let mut e = Engine::new(0);
    let (doc, _, _) = plate_and_block(&mut e);
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Thick"}),
    );
    let (default, thick) = (id_of(&t, "Default"), id_of(&t, "Thick"));
    // Thick shows; Default changes where it is not showing: out of date
    let t = call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": default, "variable": "t", "expression": "7"}),
    );
    assert_eq!(status(&t, "Default"), "out_of_date");
    // saved so: the file keeps nothing of Default
    let file = dir.join("Plate.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let as_default = |held: Option<&cad_engine::published::Published>| {
        cad_engine::published::of_file_as(
            &file,
            Some(cad_core::ids::ConfigurationId(default)),
            held,
            false,
        )
        .expect("the file reads")
    };
    assert!(as_default(None).built_from.is_some(), "not kept: built");

    // baked: built now, written beside the part
    let baked = dir.join(cad_files::baked_name(default));
    let r = call(
        &mut e,
        "configuration.bake",
        json!({"doc": doc, "id": default, "path": baked}),
    );
    assert_eq!(r["bodies"], 2, "{r}");
    assert_eq!(r.get("failures"), None);
    assert!(baked.is_file());
    assert_eq!(status(&tree(&mut e, doc), "Default"), "built");
    // read there, nothing built: the plate 7 thick beside the block
    let read = as_default(None);
    assert!(read.built_from.is_none(), "read, not built");
    assert_eq!(read.bodies.len(), 2);
    let tall = read
        .bodies
        .iter()
        .flat_map(|b| b.shape.topology.vertices.iter().map(|v| v[2]))
        .fold(0.0f64, f64::max);
    assert!((tall - 7.0).abs() < 1e-6, "{tall}");

    // of another save it is not this file's: the part saved again
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": default, "variable": "t", "expression": "9"}),
    );
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    assert!(
        as_default(None).built_from.is_some(),
        "the baked file is of the save before"
    );

    // one that fails is not written, and says which feature and why
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "1"}),
    );
    let made = fillet(&mut e, doc, 0.0, 0.0, 1.0);
    let name = made["feature"].as_str().unwrap().to_owned();
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": name}));
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": name, "expressions": {"radius": "=r"},
               "call": got["call"]}),
    );
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": default, "variable": "r", "expression": "50"}),
    );
    let failing = dir.join("failing.vola");
    let r = call(
        &mut e,
        "configuration.bake",
        json!({"doc": doc, "id": default, "path": failing}),
    );
    assert_eq!(r["failures"][0]["feature"], name.as_str(), "{r}");
    assert!(text_of(&r["failures"][0]["message"]).is_some_and(|m| !m.is_empty()));
    assert!(!failing.exists());
    // the one showing bakes as it stands
    let shown = dir.join("shown.vola");
    let r = call(
        &mut e,
        "configuration.bake",
        json!({"doc": doc, "id": thick, "path": shown}),
    );
    assert_eq!(r["bodies"], 2, "{r}");
    assert!(shown.is_file());
}

/// The bodies of `configuration.mesh`'s answer as (id, material).
fn meshed(r: &Value) -> Vec<(String, Value)> {
    r["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["id"].as_str().unwrap().to_owned(),
                b.get("material").cloned().unwrap_or(Value::Null),
            )
        })
        .collect()
}

/// A configuration meshed for its thumbnail: one that is
/// not showing comes at its own values and with its own materials, the
/// faces named by the bodies' lasting ids, and nothing of the document
/// changes; the one showing is the part; one of one configuration answers
/// as it is; what cannot be is refused.
#[test]
fn a_configuration_is_meshed_as_it_builds_with_its_materials() {
    let mut e = Engine::new(0);
    let (doc, _, _) = plate_and_block(&mut e);
    let t = tree(&mut e, doc);
    let (plate_id, plate_name, _) = materials(&t)[0].clone();
    let block_id = materials(&t)[1].0.clone();
    call(
        &mut e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [plate_name], "change": {"set": "material", "value": "Steel"}}),
    );
    let mesh = |e: &mut Engine, id: u64| {
        call(
            e,
            "configuration.mesh",
            json!({"doc": doc, "id": id, "linear_deflection": 0.1, "angular_deflection": 20.0}),
        )
    };
    // one configuration: the part as it is
    let one = mesh(&mut e, 0);
    assert_eq!(
        meshed(&one),
        vec![
            (plate_id.clone(), json!("Steel")),
            (block_id.clone(), Value::Null)
        ]
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Thick"}),
    );
    let (default, thick) = (id_of(&t, "Default"), id_of(&t, "Thick"));
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": thick, "variable": "t", "expression": "8"}),
    );
    call(
        &mut e,
        "configuration.set_material",
        json!({"doc": doc, "id": thick, "body": plate_id, "material": "Brass"}),
    );
    let before = (results(&e, doc), tree(&mut e, doc));
    // Default, not showing: 5 thick, in steel
    let d = mesh(&mut e, default);
    assert_eq!(
        meshed(&d),
        vec![
            (plate_id.clone(), json!("Steel")),
            (block_id.clone(), Value::Null)
        ]
    );
    let top = |r: &Value| r["mesh"]["bbox"][1][2].as_f64().unwrap();
    assert!((top(&d) - 5.0).abs() < 1e-6, "{}", d["mesh"]["bbox"]);
    let named: std::collections::BTreeSet<&str> = d["mesh"]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["body"].as_str().unwrap())
        .collect();
    assert_eq!(
        named,
        [plate_id.as_str(), block_id.as_str()].into_iter().collect()
    );
    assert_eq!(
        (results(&e, doc), tree(&mut e, doc)),
        before,
        "nothing of the document changed"
    );
    // Thick, showing: 8 thick, in brass
    let k = mesh(&mut e, thick);
    assert!((top(&k) - 8.0).abs() < 1e-6, "{}", k["mesh"]["bbox"]);
    assert_eq!(meshed(&k)[0].1, json!("Brass"));
    // asked again: the same
    assert_eq!(mesh(&mut e, default)["bodies"], d["bodies"]);
    // refused
    let why = refused(
        &mut e,
        "configuration.mesh",
        json!({"doc": doc, "id": 999, "linear_deflection": 0.1, "angular_deflection": 20.0}),
    );
    assert!(why.contains("no longer"), "{why}");
    let why = refused(
        &mut e,
        "configuration.mesh",
        json!({"doc": doc, "id": default, "linear_deflection": 0.0, "angular_deflection": 20.0}),
    );
    assert!(why.contains("mesh tolerance"), "{why}");
}
