//! A model's properties through the protocol: `property.*`
//! and `configuration.set_property`, each one undo step; what each comes
//! to in each configuration, a text naming variables that vary coming to
//! another text in each; the refusals; a variable's rename and delete
//! keeping the texts in step; nothing built for any of it; a save and an
//! open round trip, and a file from before properties.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};

/// The properties a state lists, by key.
fn props(tree: &Value) -> Vec<Value> {
    let at = if tree["part"].is_object() {
        &tree["part"]["properties"]
    } else {
        &tree["assembly"]["properties"]
    };
    at.as_array().cloned().unwrap_or_default()
}

fn prop(tree: &Value, key: &str) -> Value {
    props(tree)
        .into_iter()
        .find(|p| p["key"] == key)
        .unwrap_or_else(|| panic!("no property {key} in {tree}"))
}

fn keys(tree: &Value) -> Vec<String> {
    props(tree)
        .iter()
        .map(|p| p["key"].as_str().unwrap().to_owned())
        .collect()
}

fn config_id(tree: &Value, name: &str) -> u64 {
    tree["part"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap()["id"]
        .as_u64()
        .unwrap()
}

fn undo_names(tree: &Value) -> Vec<String> {
    tree["undo"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

/// A part with the variables `d` (4) and `length` (15).
fn standoff(e: &mut Engine) -> DocId {
    let doc = part(e, "Standoff");
    for (n, t) in [("d", "4"), ("length", "15")] {
        call(
            e,
            "variable.set",
            json!({"doc": doc, "name": n, "expression": t}),
        );
    }
    doc
}

#[test]
fn every_part_lists_the_core_ones_and_says_the_capability() {
    let mut e = Engine::new(1);
    let hello = call(&mut e, "kernel.hello", json!({}));
    assert!(
        hello["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "property"),
        "{hello}"
    );
    let doc = part(&mut e, "Plate");
    let t = tree(&mut e, doc);
    assert_eq!(keys(&t), ["part_number", "description"]);
    assert_eq!(prop(&t, "part_number")["group"], "core");
    assert_eq!(prop(&t, "part_number")["name"], "Part number");
}

#[test]
fn each_change_is_one_undo_step_and_builds_nothing() {
    let mut e = Engine::new(1);
    let doc = part(&mut e, "Plate");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let built = tree(&mut e, doc)["part"]["features"].clone();
    let steps = [
        (
            "property.add",
            json!({"doc": doc, "name": "Lead time", "kind": {"type": "number", "unit": "d"}, "starts": "10"}),
            "Add Property",
        ),
        (
            "property.add",
            json!({"doc": doc, "name": "Finish", "kind": {"type": "choice", "choices": ["Plain", "Anodised"]}, "required": true}),
            "Add Property",
        ),
        (
            "property.set",
            json!({"doc": doc, "key": "finish", "value": "anodised"}),
            "Edit Property",
        ),
        (
            "property.move",
            json!({"doc": doc, "key": "finish", "to": 0}),
            "Move Property",
        ),
        (
            "property.rename",
            json!({"doc": doc, "key": "lead_time", "name": "Delivery"}),
            "Rename Property",
        ),
        (
            "property.set_required",
            json!({"doc": doc, "key": "part_number", "required": true}),
            "Make Property Required",
        ),
        (
            "property.set_kind",
            json!({"doc": doc, "key": "delivery", "kind": {"type": "text"}}),
            "Change Property Kind",
        ),
        (
            "property.delete",
            json!({"doc": doc, "key": "delivery"}),
            "Delete Property",
        ),
    ];
    let mut states = vec![tree(&mut e, doc)];
    for (method, params, step) in &steps {
        let t = call(&mut e, method, params.clone());
        assert_eq!(undo_names(&t)[0], *step, "{method}");
        states.push(t);
    }
    let t = states.last().unwrap();
    assert_eq!(keys(t), ["part_number", "description", "finish"]);
    assert_eq!(prop(t, "finish")["here"], "Anodised");
    assert_eq!(prop(t, "part_number")["required"], true);
    // the delivery as it was before its delete, renamed and its kind text
    let before = &states[states.len() - 2];
    assert_eq!(prop(before, "delivery")["former"], json!(["lead_time"]));
    assert_eq!(prop(before, "delivery")["shown"], "10");
    assert_eq!(prop(&states[1], "lead_time")["shown"], "10 d");
    // nothing built: the features as they were, none out of date
    assert_eq!(t["part"]["features"], built);
    // each undone in turn gives the state before it
    for want in states.iter().rev().skip(1) {
        let t = call(&mut e, "doc.undo", json!({"doc": doc}));
        assert_eq!(props(&t), props(want));
    }
    for want in states.iter().skip(1) {
        let t = call(&mut e, "doc.redo", json!({"doc": doc}));
        assert_eq!(props(&t), props(want));
    }
}

#[test]
fn what_is_refused_says_why_and_changes_nothing() {
    let mut e = Engine::new(1);
    let doc = standoff(&mut e);
    call(
        &mut e,
        "property.add",
        json!({"doc": doc, "name": "Lead time", "kind": {"type": "number"}}),
    );
    call(
        &mut e,
        "property.add",
        json!({"doc": doc, "name": "RoHS", "kind": {"type": "yes_no"}}),
    );
    let before = tree(&mut e, doc);
    for (method, params, says) in [
        (
            "property.add",
            json!({"doc": doc, "name": "lead  TIME"}),
            "Another property",
        ),
        (
            "property.add",
            json!({"doc": doc, "name": "D"}),
            "variable d",
        ),
        (
            "property.add",
            json!({"doc": doc, "name": "Mass"}),
            "already",
        ),
        (
            "property.add",
            json!({"doc": doc, "name": "Title"}),
            "already",
        ),
        (
            "property.add",
            json!({"doc": doc, "name": " "}),
            "needs a name",
        ),
        (
            "property.add",
            json!({"doc": doc, "name": "Grade", "kind": {"type": "choice"}}),
            "needs a list of options",
        ),
        (
            "property.add",
            json!({"doc": doc, "name": "Weight", "kind": {"type": "number"}, "starts": "heavy"}),
            "must be",
        ),
        (
            "property.set",
            json!({"doc": doc, "key": "lead_time", "value": "soon"}),
            "must be",
        ),
        (
            "property.set",
            json!({"doc": doc, "key": "rohs", "value": "perhaps"}),
            "Yes or No",
        ),
        (
            "property.set",
            json!({"doc": doc, "key": "colour", "value": "red"}),
            "does not have a property called colour",
        ),
        (
            "property.rename",
            json!({"doc": doc, "key": "part_number", "name": "Number"}),
            "cannot be renamed",
        ),
        (
            "property.rename",
            json!({"doc": doc, "key": "rohs", "name": "Lead time"}),
            "Another property",
        ),
        (
            "property.delete",
            json!({"doc": doc, "key": "description"}),
            "cannot be deleted",
        ),
        (
            "property.set_kind",
            json!({"doc": doc, "key": "description", "kind": {"type": "number"}}),
            "is always text",
        ),
        (
            "variable.set",
            json!({"doc": doc, "name": "rohs", "expression": "1"}),
            "property RoHS",
        ),
        (
            "variable.rename",
            json!({"doc": doc, "from": "d", "to": "lead_time"}),
            "property Lead time",
        ),
    ] {
        let why = refused(&mut e, method, params);
        assert!(why.contains(says), "{method}: {why}");
    }
    assert_eq!(props(&tree(&mut e, doc)), props(&before));
    assert_eq!(undo_names(&tree(&mut e, doc)), undo_names(&before));
}

#[test]
fn a_configuration_has_its_own_value_or_the_models() {
    let mut e = Engine::new(1);
    let doc = standoff(&mut e);
    call(
        &mut e,
        "property.set",
        json!({"doc": doc, "key": "part_number", "value": "SO-4"}),
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Long"}),
    );
    let (default, long) = (config_id(&t, "Default"), config_id(&t, "Long"));
    let t = call(
        &mut e,
        "configuration.set_property",
        json!({"doc": doc, "id": long, "property": "part_number", "value": "SO-4-L"}),
    );
    assert_eq!(undo_names(&t)[0], "Edit Configuration Properties");
    // Long shows: its own
    let p = prop(&t, "part_number");
    assert_eq!(
        (p["value"].clone(), p["here"].clone()),
        (json!("SO-4"), json!("SO-4-L"))
    );
    assert_eq!(p["varies"], true);
    let table = call(&mut e, "configuration.table", json!({"doc": doc}));
    let row = &table["properties"][0];
    assert_eq!(row["property"], "part_number");
    assert_eq!(row["cells"], json!(["", "SO-4-L"]));
    assert_eq!(row["shown"], json!(["SO-4", "SO-4-L"]));
    // the other shown: the model's
    let t = call(
        &mut e,
        "configuration.show",
        json!({"doc": doc, "id": default}),
    );
    assert_eq!(prop(&t, "part_number")["here"], "SO-4");
    // cleared: the model's again, varying no more
    let t = call(
        &mut e,
        "configuration.set_property",
        json!({"doc": doc, "id": long, "property": "part_number", "value": ""}),
    );
    assert!(prop(&t, "part_number").get("varies").is_none());
    // refused: a property the model does not have, a value its kind does not take
    let why = refused(
        &mut e,
        "configuration.set_property",
        json!({"doc": doc, "id": long, "property": "colour", "value": "red"}),
    );
    assert!(why.contains("colour"), "{why}");
    call(
        &mut e,
        "property.add",
        json!({"doc": doc, "name": "Lead time", "kind": {"type": "number", "unit": "d"}}),
    );
    let why = refused(
        &mut e,
        "configuration.set_property",
        json!({"doc": doc, "id": long, "property": "lead_time", "value": "soon"}),
    );
    assert!(why.contains("must be"), "{why}");
    // a kind change refused where a configuration's value does not fit it
    call(
        &mut e,
        "property.set_kind",
        json!({"doc": doc, "key": "lead_time", "kind": {"type": "text"}}),
    );
    call(
        &mut e,
        "configuration.set_property",
        json!({"doc": doc, "id": long, "property": "lead_time", "value": "soon"}),
    );
    let why = refused(
        &mut e,
        "property.set_kind",
        json!({"doc": doc, "key": "lead_time", "kind": {"type": "number"}}),
    );
    assert!(why.contains("configuration Long"), "{why}");
}

#[test]
fn a_text_naming_variables_that_vary_comes_to_each_configurations_text() {
    let mut e = Engine::new(1);
    let doc = standoff(&mut e);
    call(
        &mut e,
        "property.set",
        json!({"doc": doc, "key": "description", "value": "Hex standoff M{{d}} × {{length}}"}),
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "M6"}),
    );
    let (four, six) = (config_id(&t, "Default"), config_id(&t, "M6"));
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": six, "variable": "d", "expression": "6"}),
    );
    let t = call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": six, "variable": "length", "expression": "=d * 2.5"}),
    );
    assert_eq!(prop(&t, "description")["shown"], "Hex standoff M6 × 15");
    let table = call(&mut e, "configuration.table", json!({"doc": doc}));
    let row = table["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["property"] == "description")
        .unwrap()
        .clone();
    assert_eq!(
        row["shown"],
        json!(["Hex standoff M4 × 15", "Hex standoff M6 × 15"])
    );
    let t = call(
        &mut e,
        "configuration.show",
        json!({"doc": doc, "id": four}),
    );
    assert_eq!(prop(&t, "description")["shown"], "Hex standoff M4 × 15");
    // a name no variable has stays as written, and is said
    let t = call(
        &mut e,
        "property.set",
        json!({"doc": doc, "key": "description", "value": "M{{dia}}"}),
    );
    let p = prop(&t, "description");
    assert_eq!(p["shown"], "M{{dia}}");
    let problems: Vec<String> = p["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(english)
        .collect();
    assert_eq!(problems, ["No variable is called dia"]);
}

#[test]
fn a_variables_rename_and_delete_keep_the_texts_in_step() {
    let mut e = Engine::new(1);
    let doc = standoff(&mut e);
    call(
        &mut e,
        "property.set",
        json!({"doc": doc, "key": "description", "value": "M{{d}}"}),
    );
    let t = tree(&mut e, doc);
    let users = t["part"]["variables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "d")
        .unwrap()["used_by"]
        .clone();
    assert_eq!(users, json!(["Description"]));
    let t = call(
        &mut e,
        "variable.rename",
        json!({"doc": doc, "from": "d", "to": "thread"}),
    );
    assert_eq!(prop(&t, "description")["value"], "M{{thread}}");
    assert_eq!(prop(&t, "description")["shown"], "M4");
    let why = refused(
        &mut e,
        "variable.delete",
        json!({"doc": doc, "name": "thread"}),
    );
    assert!(why.contains("Description"), "{why}");
}

#[test]
fn properties_save_and_open_as_they_were() {
    let dir = scratch("model-properties");
    let mut e = Engine::new(1);
    let doc = standoff(&mut e);
    call(
        &mut e,
        "property.add",
        json!({"doc": doc, "name": "Supplier", "required": true, "starts": "Acme"}),
    );
    call(
        &mut e,
        "property.set",
        json!({"doc": doc, "key": "description", "value": "M{{d}}"}),
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "B"}),
    );
    let b = config_id(&t, "B");
    call(
        &mut e,
        "configuration.set_property",
        json!({"doc": doc, "id": b, "property": "supplier", "value": "Other"}),
    );
    let want = props(&tree(&mut e, doc));
    let file = dir.join("Standoff.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut other = Engine::new(2);
    let o = call(&mut other, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let t = tree(&mut other, opened);
    assert_eq!(props(&t), want);
    assert_eq!(t["modified"], false);
    let table = call(&mut other, "configuration.table", json!({"doc": opened}));
    let row = table["properties"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["property"] == "supplier")
        .unwrap()
        .clone();
    assert_eq!(row["shown"], json!(["Acme", "Other"]));
}

#[test]
fn a_file_from_before_reads_as_it_did() {
    let dir = scratch("model-properties-before");
    let mut e = Engine::new(1);
    let doc = part(&mut e, "Bracket");
    // as the app wrote the PDM's part number and description beside the
    // engine's objects, before a model kept them
    let file = dir.join("Bracket.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": file,
               "data": {"pdm": {"part_number": "BR-7", "description": "A bracket"}}}),
    );
    let mut other = Engine::new(2);
    let o = call(&mut other, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let t = tree(&mut other, opened);
    assert_eq!(prop(&t, "part_number")["value"], "BR-7");
    assert_eq!(prop(&t, "description")["value"], "A bracket");
    // read as the file says it: no change, nothing to undo
    assert_eq!(t["modified"], false);
    assert!(undo_names(&t).is_empty(), "{:?}", undo_names(&t));
    // what the model says wins over the section once it says it
    call(
        &mut other,
        "property.set",
        json!({"doc": opened, "key": "part_number", "value": "BR-8"}),
    );
    call(&mut other, "doc.save", json!({"doc": opened}));
    let mut third = Engine::new(3);
    let o = call(&mut third, "doc.open", json!({"path": file}));
    let again: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    assert_eq!(
        prop(&tree(&mut third, again), "part_number")["value"],
        "BR-8"
    );
}

#[test]
fn an_assembly_has_its_own_properties() {
    let mut e = Engine::new(1);
    let v = call(
        &mut e,
        "doc.new",
        json!({"label": "Mount", "assembly": true}),
    );
    let asm: DocId = serde_json::from_value(v["id"].clone()).unwrap();
    let t = call(
        &mut e,
        "property.add",
        json!({"doc": asm, "name": "Customer ref", "starts": "CR-1"}),
    );
    assert_eq!(keys(&t), ["part_number", "description", "customer_ref"]);
    assert_eq!(prop(&t, "customer_ref")["shown"], "CR-1");
    let t = call(&mut e, "doc.undo", json!({"doc": asm}));
    assert_eq!(keys(&t), ["part_number", "description"]);
    // a template and what is required and not set, as a part's
    let t = call(
        &mut e,
        "property.use_template",
        json!({"doc": asm, "template": {
            "name": "Assembly",
            "properties": [{"name": "Part number", "required": true},
                           {"name": "Drawn by"}]
        }}),
    );
    assert_eq!(t["assembly"]["property_template"]["name"], "Assembly");
    assert_eq!(prop(&t, "drawn_by")["group"], "template");
    assert_eq!(
        t["assembly"]["missing"],
        json!([{"key": "part_number", "name": "Part number"}])
    );
}

/// A template used: its properties are the model's
/// Template ones, starting as it says, a core one required; a model
/// property of its key becomes its, keeping its value; changed, what it no
/// longer has stays where it has a value and goes otherwise; removed, the
/// same; each one undo step, the copy saved and opened with the file.
#[test]
fn a_template_used_changed_and_removed_keeps_values_as_said() {
    let dir = scratch("model-properties-template");
    let mut e = Engine::new(1);
    let doc = standoff(&mut e);
    call(
        &mut e,
        "property.add",
        json!({"doc": doc, "name": "Supplier", "starts": "Acme"}),
    );
    let machined = json!({
        "name": "Machined",
        "from": {"kind": "library", "id": "p1"},
        "properties": [
            {"name": "Part number", "required": true},
            {"name": "Finish", "kind": {"type": "choice", "choices": ["Plain", "Anodised"]},
             "required": true, "starts": "Plain"},
            {"name": "Supplier"},
            {"name": "Coating"}
        ]
    });
    let t = call(
        &mut e,
        "property.use_template",
        json!({"doc": doc, "template": machined}),
    );
    assert_eq!(undo_names(&t)[0], "Use Template");
    assert_eq!(
        keys(&t),
        [
            "part_number",
            "description",
            "finish",
            "supplier",
            "coating"
        ]
    );
    assert_eq!(prop(&t, "finish")["group"], "template");
    assert_eq!(prop(&t, "finish")["value"], "Plain");
    assert_eq!(prop(&t, "supplier")["group"], "template");
    assert_eq!(prop(&t, "supplier")["value"], "Acme", "kept");
    assert_eq!(prop(&t, "part_number")["required"], true);
    assert_eq!(t["part"]["property_template"]["name"], "Machined");
    // the template's own: not deleted here
    let why = refused(
        &mut e,
        "property.delete",
        json!({"doc": doc, "key": "finish"}),
    );
    assert!(why.contains("template"), "{why}");
    // saved and opened: the copy with it
    let file = dir.join("Standoff.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut other = Engine::new(2);
    let o = call(&mut other, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let back = tree(&mut other, opened);
    assert_eq!(back["part"]["property_template"]["name"], "Machined");
    assert_eq!(props(&back), props(&t));
    // changed: Coating (no value) goes, Finish (a value) stays as the model's
    let slimmer = json!({
        "name": "Bought",
        "properties": [{"name": "Supplier", "required": true}]
    });
    let t = call(
        &mut e,
        "property.use_template",
        json!({"doc": doc, "template": slimmer}),
    );
    assert_eq!(
        keys(&t),
        ["part_number", "description", "supplier", "finish"]
    );
    assert_eq!(prop(&t, "finish")["group"], "model");
    assert_eq!(prop(&t, "part_number").get("required"), None);
    // removed: Supplier has a value, stays
    let t = call(&mut e, "property.remove_template", json!({"doc": doc}));
    assert_eq!(undo_names(&t)[0], "Remove Template");
    assert_eq!(prop(&t, "supplier")["group"], "model");
    assert!(t["part"].get("property_template").is_none());
    // one step each, back to Machined
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let t = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(t["part"]["property_template"]["name"], "Machined");
}

/// What is required and not set: the model's, then each
/// configuration where it comes to nothing, a text naming a variable with
/// no value counted as nothing; never a refusal of a save.
#[test]
fn the_state_says_where_a_required_value_is_missing() {
    let dir = scratch("model-properties-missing");
    let mut e = Engine::new(1);
    let doc = standoff(&mut e);
    let t = call(
        &mut e,
        "property.set_required",
        json!({"doc": doc, "key": "part_number", "required": true}),
    );
    assert_eq!(
        t["part"]["missing"],
        json!([{"key": "part_number", "name": "Part number"}]),
        "the model's"
    );
    call(
        &mut e,
        "property.set",
        json!({"doc": doc, "key": "part_number", "value": "SO-4"}),
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Long"}),
    );
    assert!(t["part"].get("missing").is_none(), "the model's fills both");
    let long = config_id(&t, "Long");
    let default = config_id(&t, "Default");
    call(
        &mut e,
        "configuration.set_property",
        json!({"doc": doc, "id": long, "property": "part_number", "value": "SO-L"}),
    );
    let t = call(
        &mut e,
        "property.set",
        json!({"doc": doc, "key": "part_number", "value": ""}),
    );
    assert_eq!(t["part"]["missing"][0]["configurations"], json!([default]));
    // saved all the same
    let file = dir.join("Standoff.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    assert!(file.is_file());
}
