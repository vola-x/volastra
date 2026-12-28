//! Configurations in assemblies: a component uses one of
//! its part's configurations (none named: the part's default, whichever
//! the part shows), read from the part's file where the file keeps it and
//! built from the file's model where it does not, or taken from the part
//! open in the same engine; and an assembly's own configurations vary its
//! variables, the components and mates left out, and which configuration
//! of its part each component uses.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A plate 20 by 10 whose thickness is the variable `t`, in two
/// configurations: `Default` (5) and `Thick` (8). The part, the two ids.
fn plate(e: &mut Engine, label: &str) -> (DocId, u64, u64) {
    let doc = part(e, label);
    call(
        e,
        "variable.set",
        json!({"doc": doc, "name": "t", "expression": "5"}),
    );
    let b = boss(e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let got = call(e, "feature.get", json!({"doc": doc, "feature": b}));
    call(
        e,
        "feature.update",
        json!({"doc": doc, "feature": b, "expressions": {"distance": "=t"},
               "call": got["call"]}),
    );
    let t = call(e, "configuration.add", json!({"doc": doc, "name": "Thick"}));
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
    let (default, thick) = (id("Default"), id("Thick"));
    call(
        e,
        "configuration.set_value",
        json!({"doc": doc, "id": thick, "variable": "t", "expression": "8"}),
    );
    (doc, default, thick)
}

fn saved(e: &mut Engine, doc: DocId, dir: &Path, name: &str) -> PathBuf {
    let file = dir.join(format!("{name}.vola"));
    call(e, "doc.save", json!({"doc": doc, "path": file}));
    file
}

fn assembly(e: &mut Engine, label: &str) -> DocId {
    let v = call(e, "doc.new", json!({"label": label, "assembly": true}));
    serde_json::from_value(v["id"].clone()).unwrap()
}

fn insert(e: &mut Engine, doc: DocId, file: &Path) -> String {
    let r = call(
        e,
        "assembly.insert",
        json!({"doc": doc, "source": {"path": file}}),
    );
    r["made"].as_str().unwrap().to_owned()
}

fn component<'a>(tree: &'a Value, name: &str) -> &'a Value {
    tree["assembly"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no component {name} in {tree}"))
}

/// How tall a component's mesh is.
fn height(e: &mut Engine, doc: DocId, component: &str) -> f64 {
    let b = bounds(&shape(e, doc, component, "result"));
    b[1][2] - b[0][2]
}

fn use_of(e: &mut Engine, doc: DocId, component: &str, configuration: Option<u64>) -> Value {
    call(
        e,
        "configuration.set_use",
        json!({"doc": doc, "components": [component], "configuration": configuration}),
    )
}

/// A component is its part's default configuration until it names another;
/// the file keeps the other when it was built, and it is read, not built.
#[test]
fn a_component_uses_the_configuration_it_names_read_from_the_parts_file() {
    let dir = scratch("asm-configurations-file");
    let mut p = Engine::new(0);
    let (doc, default, thick) = plate(&mut p, "Plate");
    // Thick is showing and built; Default stands as it did when Thick was
    // made a copy of it: the file keeps both
    let file = saved(&mut p, doc, &dir, "Plate");

    let mut e = Engine::new(1);
    let asm = assembly(&mut e, "Mount");
    let a = insert(&mut e, asm, &file);
    let t = tree(&mut e, asm);
    assert_eq!(component(&t, &a)["part"].get("configuration"), None);
    // the default, though the file was saved showing the other
    assert_eq!(height(&mut e, asm, &a), 5.0);
    let key = file.display().to_string();
    let linked = &t["assembly"]["parts"][&key];
    assert_eq!(
        linked["configurations"],
        // neither has a part number, and says so
        json!([{"id": default, "name": "Default", "default": true, "status": "built",
                "part_number": ""},
               {"id": thick, "name": "Thick", "status": "built", "part_number": ""}])
    );
    assert_eq!(linked["configuration"], default);

    let t = use_of(&mut e, asm, &a, Some(thick));
    assert_eq!(t["undo"][0], "Use Configuration");
    assert_eq!(component(&t, &a)["part"]["configuration"], thick);
    assert_eq!(height(&mut e, asm, &a), 8.0);
    let used = &t["assembly"]["parts"][format!("{key}#{thick}")];
    assert_eq!(used["configuration"], thick);

    let t = call(&mut e, "doc.undo", json!({"doc": asm}));
    assert_eq!(component(&t, &a)["part"].get("configuration"), None);
    assert_eq!(height(&mut e, asm, &a), 5.0);
    call(&mut e, "doc.redo", json!({"doc": asm}));
    assert_eq!(height(&mut e, asm, &a), 8.0);

    // saved and opened: the use it named
    let file = saved(&mut e, asm, &dir, "Mount");
    let mut other = Engine::new(2);
    let o = call(&mut other, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let t = tree(&mut other, opened);
    assert_eq!(component(&t, &a)["part"]["configuration"], thick);
    assert_eq!(height(&mut other, opened, &a), 8.0);
}

/// A configuration the part's file did not keep (changed and never built
/// before the save) is built from the file's model by what uses it.
#[test]
fn a_configuration_the_file_did_not_keep_is_built_by_what_uses_it() {
    let dir = scratch("asm-configurations-unkept");
    let mut p = Engine::new(0);
    let (doc, default, thick) = plate(&mut p, "Plate");
    // Default changed while Thick shows: out of date, and saved so
    let t = call(
        &mut p,
        "configuration.set_value",
        json!({"doc": doc, "id": default, "variable": "t", "expression": "3"}),
    );
    assert_eq!(t["part"]["configurations"][0]["status"], "out_of_date");
    let file = saved(&mut p, doc, &dir, "Plate");

    let mut e = Engine::new(1);
    let asm = assembly(&mut e, "Mount");
    let a = insert(&mut e, asm, &file);
    assert_eq!(height(&mut e, asm, &a), 3.0, "the default, built");
    use_of(&mut e, asm, &a, Some(thick));
    assert_eq!(height(&mut e, asm, &a), 8.0, "the one showing, read");
    // one the part no longer has reads as its default
    use_of(&mut e, asm, &a, Some(99));
    assert_eq!(height(&mut e, asm, &a), 3.0);
}

/// A part open in the same engine: the component uses the configuration it
/// names whichever the part shows, and follows an edit of it.
#[test]
fn a_component_follows_its_configuration_of_a_part_open_beside_it() {
    let dir = scratch("asm-configurations-open");
    let mut e = Engine::new(0);
    let (doc, default, thick) = plate(&mut e, "Plate");
    let file = saved(&mut e, doc, &dir, "Plate");
    let asm = assembly(&mut e, "Mount");
    let a = insert(&mut e, asm, &file);
    let b = insert(&mut e, asm, &file);
    assert_eq!(
        height(&mut e, asm, &a),
        5.0,
        "the default, not the one showing"
    );
    use_of(&mut e, asm, &b, Some(thick));
    assert_eq!(height(&mut e, asm, &b), 8.0);

    // the part shows the other: nothing here changes
    call(
        &mut e,
        "configuration.show",
        json!({"doc": doc, "id": default}),
    );
    call(&mut e, "assembly.update", json!({"doc": asm}));
    assert_eq!(height(&mut e, asm, &a), 5.0);
    assert_eq!(height(&mut e, asm, &b), 8.0);

    // Thick changed while it does not show: built for what uses it
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": thick, "variable": "t", "expression": "9"}),
    );
    call(&mut e, "assembly.update", json!({"doc": asm}));
    assert_eq!(height(&mut e, asm, &a), 5.0);
    assert_eq!(height(&mut e, asm, &b), 9.0);

    // another made the default: the use that names none follows
    call(
        &mut e,
        "configuration.set_default",
        json!({"doc": doc, "id": thick}),
    );
    call(&mut e, "assembly.update", json!({"doc": asm}));
    assert_eq!(height(&mut e, asm, &a), 9.0);
}

/// An assembly's own configurations: a component and its mate left out of
/// one, another component using another configuration of its part there,
/// a variable's value; shown, each is as its configuration has it; the
/// table; a save and an open.
#[test]
fn an_assemblys_configurations_vary_what_is_in_it_and_what_each_part_is() {
    let dir = scratch("asm-configurations-own");
    let mut p = Engine::new(0);
    let (doc, _default, thick) = plate(&mut p, "Plate");
    let file = saved(&mut p, doc, &dir, "Plate");

    let mut e = Engine::new(1);
    let asm = assembly(&mut e, "Mount");
    let a = insert(&mut e, asm, &file);
    let b = insert(&mut e, asm, &file);
    // their Top Planes together
    let m = call(
        &mut e,
        "assembly.mate_create",
        mate_params(json!({"doc": asm, "spec": {"kind": "coincident",
            "first": {"component": a, "element": "", "datum": "top_plane"},
            "second": {"component": b, "element": "", "datum": "top_plane"}}})),
    );
    let mate = m["made"].as_str().unwrap().to_owned();

    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": asm, "name": "Compact"}),
    );
    let ids: Vec<u64> = t["assembly"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    let (standard, compact) = (ids[0], ids[1]);
    assert_eq!(t["assembly"]["configurations"][1]["showing"], true);
    // an assembly's stands as the parts it uses do
    assert_eq!(t["assembly"]["configurations"][0]["status"], "built");

    // in Compact, showing: b left out with its mate, a thick
    let t = call(
        &mut e,
        "configuration.leave_out",
        json!({"doc": asm, "id": compact, "features": [b], "left_out": true}),
    );
    assert_eq!(component(&t, &b)["left_out"], true);
    let mates = t["assembly"]["mates"].as_array().unwrap();
    assert_eq!(mates[0]["name"], mate.as_str());
    assert_eq!(mates[0]["suppressed"], true);
    assert_eq!(mates[0]["left_out"], true);
    let t = use_of(&mut e, asm, &a, Some(thick));
    assert_eq!(component(&t, &a)["part"]["configuration"], thick);
    assert_eq!(height(&mut e, asm, &a), 8.0);

    let table = call(&mut e, "configuration.table", json!({"doc": asm}));
    assert_eq!(table["configurations"], json!([standard, compact]));
    assert_eq!(table["statuses"], json!(["built", "built"]));
    assert_eq!(table["features"][0]["name"], b.as_str());
    assert_eq!(table["features"][0]["label"], "Plate<2>");
    assert_eq!(table["features"][0]["left_out"], json!([false, true]));
    assert_eq!(table["uses"][0]["component"], a.as_str());
    assert_eq!(table["uses"][0]["label"], "Plate<1>");
    assert_eq!(table["uses"][0]["cells"], json!([null, thick]));
    assert_eq!(table["uses"][0]["choices"].as_array().unwrap().len(), 2);

    // the other: all of it, each its part's default
    let t = call(
        &mut e,
        "configuration.show",
        json!({"doc": asm, "id": standard}),
    );
    assert_eq!(component(&t, &b).get("left_out"), None);
    assert_eq!(t["assembly"]["mates"][0]["suppressed"], false);
    assert_eq!(component(&t, &a)["part"].get("configuration"), None);
    assert_eq!(height(&mut e, asm, &a), 5.0);

    // a cell of the one that is not showing: the table's alone
    let t = call(
        &mut e,
        "configuration.set_use",
        json!({"doc": asm, "id": compact, "components": [b], "configuration": thick}),
    );
    assert_eq!(component(&t, &b)["part"].get("configuration"), None);
    assert_eq!(height(&mut e, asm, &b), 5.0);

    // a property of one
    let t = call(
        &mut e,
        "configuration.set_property",
        json!({"doc": asm, "id": compact, "property": "part_number", "value": "MA-201"}),
    );
    assert_eq!(
        t["assembly"]["configurations"][1]["properties"],
        json!({"part_number": "MA-201"})
    );
    // every property the assembly defines, the core ones first: each
    // configuration's own, and what it comes to there
    let table = call(&mut e, "configuration.table", json!({"doc": asm}));
    assert_eq!(
        table["properties"],
        json!([
            {"property": "part_number", "cells": ["", "MA-201"], "shown": ["", "MA-201"]},
            {"property": "description", "cells": ["", ""], "shown": ["", ""]},
        ])
    );
    let why = refused(
        &mut e,
        "configuration.set_property",
        json!({"doc": asm, "id": compact, "property": "colour", "value": "red"}),
    );
    assert!(why.contains("colour"), "{why}");

    // saved and opened, then Compact shown: as it was made
    let file = saved(&mut e, asm, &dir, "Mount");
    let mut other = Engine::new(2);
    let o = call(&mut other, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let t = call(
        &mut other,
        "configuration.show",
        json!({"doc": opened, "id": compact}),
    );
    assert_eq!(t["undo"][0], "Show Configuration");
    assert_eq!(component(&t, &b)["left_out"], true);
    assert_eq!(component(&t, &a)["part"]["configuration"], thick);
    assert_eq!(component(&t, &b)["part"]["configuration"], thick);
    assert_eq!(height(&mut other, opened, &a), 8.0);
    let t = call(&mut other, "doc.undo", json!({"doc": opened}));
    assert_eq!(component(&t, &a)["part"].get("configuration"), None);
    assert_eq!(height(&mut other, opened, &a), 5.0);
}

/// A sub-assembly's component picks among the sub-assembly's own
/// configurations: read from its file as that one, or taken from it open
/// beside, whichever it shows.
#[test]
fn a_sub_assembly_is_used_as_one_of_its_own_configurations() {
    let dir = scratch("asm-configurations-sub");
    let mut p = Engine::new(0);
    let (doc, _default, _thick) = plate(&mut p, "Plate");
    let file = saved(&mut p, doc, &dir, "Plate");

    // Mount: two plates, the second 100 along x; Compact leaves it out
    let mut e = Engine::new(1);
    let sub = assembly(&mut e, "Mount");
    let _a = insert(&mut e, sub, &file);
    let b = insert(&mut e, sub, &file);
    call(
        &mut e,
        "assembly.move",
        json!({"doc": sub, "component": b,
               "placement": {"translation": [100.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0]}}),
    );
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": sub, "name": "Compact"}),
    );
    let ids: Vec<u64> = t["assembly"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    let (standard, compact) = (ids[0], ids[1]);
    call(
        &mut e,
        "configuration.leave_out",
        json!({"doc": sub, "id": compact, "features": [b], "left_out": true}),
    );
    // saved showing Compact; Standard is its default
    let mount = saved(&mut e, sub, &dir, "Mount");

    let width = |e: &mut Engine, doc: DocId, c: &str| {
        let b = bounds(&shape(e, doc, c, "result"));
        (b[1][0] - b[0][0]).round()
    };
    // read from its file, in an engine that has neither open
    let mut top = Engine::new(2);
    let asm = assembly(&mut top, "Top");
    let m = insert(&mut top, asm, &mount);
    let t = tree(&mut top, asm);
    assert_eq!(component(&t, &m)["sub"].as_array().unwrap().len(), 2);
    assert_eq!(width(&mut top, asm, &m), 120.0, "its default: both");
    let t = use_of(&mut top, asm, &m, Some(compact));
    // the one Compact leaves out is still listed, suppressed and with no
    // bodies
    let sub = component(&t, &m)["sub"].as_array().unwrap().clone();
    assert_eq!(sub.len(), 2);
    let out: Vec<bool> = sub.iter().map(|c| c["suppressed"] == true).collect();
    assert_eq!(out, vec![false, true]);
    assert_eq!(width(&mut top, asm, &m), 20.0);
    let key = format!("{}#{compact}", mount.display());
    assert_eq!(t["assembly"]["parts"][&key]["configuration"], compact);
    assert_eq!(
        t["assembly"]["parts"][&key]["configurations"][0]["name"],
        "Default"
    );
    let t = use_of(&mut top, asm, &m, Some(standard));
    assert_eq!(component(&t, &m)["sub"].as_array().unwrap().len(), 2);
    assert_eq!(width(&mut top, asm, &m), 120.0);

    // open beside it, showing Compact: the use is still what it names
    let asm = assembly(&mut e, "Top");
    let m = insert(&mut e, asm, &mount);
    assert_eq!(width(&mut e, asm, &m), 120.0, "its default, not what shows");
    use_of(&mut e, asm, &m, Some(compact));
    assert_eq!(width(&mut e, asm, &m), 20.0);
    use_of(&mut e, asm, &m, None);
    assert_eq!(width(&mut e, asm, &m), 120.0);
}

fn configuration<'a>(tree: &'a Value, name: &str) -> &'a Value {
    tree["assembly"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no configuration {name} in {tree}"))
}

/// An assembly builds nothing, so each of its configurations stands as the
/// configurations of its parts it uses do: out of date when showing it
/// would build one, and building it builds that one in the part.
#[test]
fn an_assemblys_configuration_stands_as_the_parts_it_uses_do() {
    let dir = scratch("asm-configurations-status");
    let mut e = Engine::new(0);
    let (doc, default, thick) = plate(&mut e, "Plate");
    let file = saved(&mut e, doc, &dir, "Plate");
    let asm = assembly(&mut e, "Mount");
    let a = insert(&mut e, asm, &file);
    call(
        &mut e,
        "configuration.add",
        json!({"doc": asm, "name": "Heavy"}),
    );
    let t = use_of(&mut e, asm, &a, Some(thick));
    assert_eq!(configuration(&t, "Default")["status"], "built");
    assert_eq!(configuration(&t, "Heavy")["status"], "built");
    let first = configuration(&t, "Default")["id"].as_u64().unwrap();

    // the part's default changes where it is not showing: nothing is built,
    // and the assembly's configuration using it is out of date with it
    call(
        &mut e,
        "configuration.set_value",
        json!({"doc": doc, "id": default, "variable": "t", "expression": "6"}),
    );
    let t = call(&mut e, "assembly.update", json!({"doc": asm}))["tree"].take();
    assert_eq!(configuration(&t, "Default")["status"], "out_of_date");
    assert_eq!(configuration(&t, "Heavy")["status"], "built");
    let table = call(&mut e, "configuration.table", json!({"doc": asm}));
    assert_eq!(table["statuses"], json!(["out_of_date", "built"]));

    // built: in the part, which says so
    let t = call(
        &mut e,
        "configuration.build",
        json!({"doc": asm, "id": first}),
    );
    assert_eq!(configuration(&t, "Default")["status"], "built");
    let part = tree(&mut e, doc);
    let of_part = |name: &str| {
        part["part"]["configurations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()["status"]
            .clone()
    };
    assert_eq!(of_part("Default"), "built");
    // and shown, it is the part as built
    call(
        &mut e,
        "configuration.show",
        json!({"doc": asm, "id": first}),
    );
    assert_eq!(height(&mut e, asm, &a), 6.0);
}

/// A component naming a configuration its part no longer has is the part's
/// default, and says which it was until another is picked.
#[test]
fn a_configuration_the_part_no_longer_has_is_said_on_its_component() {
    let dir = scratch("asm-configurations-missing");
    let mut p = Engine::new(0);
    let (doc, _, thick) = plate(&mut p, "Plate");
    let file = saved(&mut p, doc, &dir, "Plate");

    let mut e = Engine::new(1);
    let asm = assembly(&mut e, "Mount");
    let a = insert(&mut e, asm, &file);
    let t = use_of(&mut e, asm, &a, Some(thick));
    assert_eq!(component(&t, &a).get("missing_configuration"), None);
    assert_eq!(height(&mut e, asm, &a), 8.0);
    let kept = saved(&mut e, asm, &dir, "Mount");

    // the part loses it
    call(
        &mut p,
        "configuration.delete",
        json!({"doc": doc, "id": thick}),
    );
    saved(&mut p, doc, &dir, "Plate");

    let t = call(&mut e, "assembly.update", json!({"doc": asm}))["tree"].take();
    assert_eq!(component(&t, &a)["missing_configuration"], "Thick");
    assert_eq!(component(&t, &a)["part"]["configuration"], thick);
    assert_eq!(height(&mut e, asm, &a), 5.0);
    // nothing the user changed
    assert_eq!(t["modified"], false);

    // an assembly opened after the part lost it says the same: the name was
    // kept with it
    let mut other = Engine::new(2);
    let o = call(&mut other, "doc.open", json!({"path": kept}));
    let other_asm: DocId = serde_json::from_value(o["id"].clone()).unwrap();
    let o = tree(&mut other, other_asm);
    assert_eq!(component(&o, &a)["missing_configuration"], "Thick");

    // picked again: said no more
    let t = use_of(&mut e, asm, &a, None);
    assert_eq!(component(&t, &a).get("missing_configuration"), None);
}

/// What the part's properties come to as the configuration a component
/// uses: its file keeps them for each, and the assembly's
/// linked part says them, a BOM's part number and description among them.
#[test]
fn a_component_reads_its_parts_properties_as_the_configuration_it_uses() {
    let dir = scratch("asm-configurations-properties");
    let mut p = Engine::new(0);
    let (doc, default, thick) = plate(&mut p, "Plate");
    call(
        &mut p,
        "property.set",
        json!({"doc": doc, "key": "description", "value": "Plate {{t}} thick"}),
    );
    for (id, number) in [(default, "PL-5"), (thick, "PL-8")] {
        call(
            &mut p,
            "configuration.set_property",
            json!({"doc": doc, "id": id, "property": "part_number", "value": number}),
        );
    }
    // the state says what each comes to, its own t filled in
    let t = tree(&mut p, doc);
    let shown = |name: &str| {
        t["part"]["configurations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()["shown"]
            .clone()
    };
    assert_eq!(shown("Thick")["description"], "Plate 8 thick");
    assert_eq!(shown("Default")["part_number"], "PL-5");
    let file = saved(&mut p, doc, &dir, "Plate");

    let mut e = Engine::new(1);
    let asm = assembly(&mut e, "Mount");
    let a = insert(&mut e, asm, &file);
    let key = file.display().to_string();
    let linked = |t: &Value, key: &str| t["assembly"]["parts"][key]["properties"].clone();
    let t = tree(&mut e, asm);
    assert_eq!(linked(&t, &key)["part_number"], "PL-5", "the default");
    assert_eq!(linked(&t, &key)["description"], "Plate 5 thick");
    let t = use_of(&mut e, asm, &a, Some(thick));
    let key = t["assembly"]["components"][0]["part"].clone();
    let key = format!("{}#{}", key["path"].as_str().unwrap_or_default(), thick);
    let parts = t["assembly"]["parts"].as_object().unwrap();
    let used = parts
        .iter()
        .find(|(k, _)| k.ends_with(&format!("#{thick}")) || **k == key)
        .map(|(_, v)| v["properties"].clone())
        .unwrap_or_else(|| panic!("no use as Thick in {parts:?}"));
    assert_eq!(used["part_number"], "PL-8");
    assert_eq!(used["description"], "Plate 8 thick");
}

/// A drawing's view of an assembly shows the configuration it names,
/// whichever the assembly shows: its components left out
/// there are not drawn, and each of its parts is the configuration it uses
/// there; the assembly itself, its configuration showing and its history,
/// stays as it was. Before, every view showed what the assembly showed.
#[test]
fn a_drawing_projects_an_assembly_as_the_configuration_its_view_names() {
    use cad_protocol::methods::drawing::{Curve2, ProjectResult};
    let dir = scratch("asm-configurations-drawn");
    let mut p = Engine::new(0);
    let (doc, _default, thick) = plate(&mut p, "Plate");
    let file = saved(&mut p, doc, &dir, "Plate");

    let mut e = Engine::new(1);
    let asm = assembly(&mut e, "Mount");
    let a = insert(&mut e, asm, &file);
    let b = insert(&mut e, asm, &file);
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": asm, "name": "Compact"}),
    );
    let ids: Vec<u64> = t["assembly"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    let (standard, compact) = (ids[0], ids[1]);
    // Compact, showing: b left out, a thick; then Standard shown
    call(
        &mut e,
        "configuration.leave_out",
        json!({"doc": asm, "id": compact, "features": [b], "left_out": true}),
    );
    use_of(&mut e, asm, &a, Some(thick));
    call(
        &mut e,
        "configuration.show",
        json!({"doc": asm, "id": standard}),
    );
    let before = tree(&mut e, asm);

    let project = |e: &mut Engine, configuration: Option<u64>| -> ProjectResult {
        let r = call(
            e,
            "drawing.project",
            json!({"doc": asm, "object": "Assembly", "hidden": true,
                   "frame": {"toward_viewer": [0.0, -1.0, 0.0], "right": [1.0, 0.0, 0.0]},
                   "configuration": configuration}),
        );
        serde_json::from_value(r).unwrap()
    };
    // how many lines of a component, and how tall it is from the front
    let of = |r: &ProjectResult, c: &str| {
        let ys: Vec<f64> = r
            .curves
            .iter()
            .filter(|x| x.component.as_ref().map(|n| n.as_str()) == Some(c))
            .flat_map(|x| match &x.curve {
                Curve2::Line { start, end } => vec![start[1], end[1]],
                _ => vec![],
            })
            .collect();
        let tall = ys.iter().cloned().fold(f64::MIN, f64::max)
            - ys.iter().cloned().fold(f64::MAX, f64::min);
        (ys.len(), tall)
    };
    let shown = project(&mut e, None);
    let (lines, tall) = of(&shown, &b);
    assert!(lines > 0, "b drawn in the default");
    assert!(
        (of(&shown, &a).1 - 5.0).abs() < 1e-6,
        "a as its part's default"
    );
    assert!((tall - 5.0).abs() < 1e-6);
    let compacted = project(&mut e, Some(compact));
    assert_eq!(of(&compacted, &b).0, 0, "b left out of Compact");
    let (_, tall) = of(&compacted, &a);
    assert!((tall - 8.0).abs() < 1e-6, "a thick in Compact: {tall}");
    assert_ne!(compacted.revision, shown.revision);
    // asked again, each as it was (the copy kept, the revisions apart)
    assert_eq!(project(&mut e, None).revision, shown.revision);
    assert_eq!(project(&mut e, Some(compact)).revision, compacted.revision);
    // the assembly is as it was: Standard showing, nothing in its history
    let after = tree(&mut e, asm);
    assert_eq!(after["undo"], before["undo"]);
    assert_eq!(
        after["assembly"]["configurations"],
        before["assembly"]["configurations"]
    );
    assert_eq!(height(&mut e, asm, &a), 5.0);
    assert!(component(&after, &b).get("left_out").is_none());
    // the part's thick configuration changed and saved, in its own engine:
    // drawn as Compact, a is that thick (the copy reads its file again)
    call(
        &mut p,
        "configuration.set_value",
        json!({"doc": doc, "id": thick, "variable": "t", "expression": "12"}),
    );
    call(&mut p, "doc.save", json!({"doc": doc, "path": file}));
    let (_, tall) = of(&project(&mut e, Some(compact)), &a);
    assert!((tall - 12.0).abs() < 1e-6, "a as Thick read again: {tall}");
    // held as Thick from the part's own engine, as the app hands it over
    // (on a save of a part of configurations too): drawn as it was sent
    let hand_over = |p: &mut Engine, e: &mut Engine| {
        let held = call(
            e,
            "assembly.part_held",
            json!({"doc": asm, "path": file, "configuration": thick}),
        );
        let (result, attachments) = p
            .handle(
                "part.result",
                json!({"doc": doc, "configuration": thick, "have": held["versions"]}),
            )
            .unwrap();
        e.handle_with(
            "assembly.part_result",
            json!({"doc": asm, "result": result}),
            attachments.into_iter().map(|(_, b)| b).collect(),
        )
        .unwrap();
        call(e, "assembly.update", json!({"doc": asm}));
    };
    hand_over(&mut p, &mut e);
    call(
        &mut p,
        "configuration.set_value",
        json!({"doc": doc, "id": thick, "variable": "t", "expression": "15"}),
    );
    call(&mut p, "doc.save", json!({"doc": doc, "path": file}));
    hand_over(&mut p, &mut e);
    let (_, tall) = of(&project(&mut e, Some(compact)), &a);
    assert!((tall - 15.0).abs() < 1e-6, "a as Thick sent again: {tall}");
}

/// A component pattern's copies use what their seed uses:
/// Use Configuration of the seed carries its copies in the one step, each as
/// thick as the seed's configuration makes it; a copy alone is refused,
/// naming its pattern; Undo takes the seed and its copies back together.
#[test]
fn a_patterns_copies_use_the_configuration_their_seed_uses() {
    let dir = scratch("asm-configurations-pattern");
    let mut p = Engine::new(0);
    let (doc, _, thick) = plate(&mut p, "Plate");
    let file = saved(&mut p, doc, &dir, "Plate");

    let mut e = Engine::new(1);
    let asm = assembly(&mut e, "Row");
    let seed = insert(&mut e, asm, &file);
    let own = tree(&mut e, asm)["assembly"]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = call(
        &mut e,
        "assembly.pattern",
        json!({"doc": asm, "seeds": [seed],
               "how": {"kind": "linear", "spacing": 30.0, "count": 3},
               "along": {"component": own, "element": "", "datum": "x_axis"}}),
    );
    let made = r["made"].as_str().unwrap().to_owned();
    let copies: Vec<String> = r["tree"]["assembly"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["pattern"]["pattern"] == made.as_str())
        .map(|c| c["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(copies.len(), 2);
    let all: Vec<String> = std::iter::once(seed.clone())
        .chain(copies.clone())
        .collect();
    for c in &all {
        assert_eq!(height(&mut e, asm, c), 5.0, "{c}");
    }

    let t = use_of(&mut e, asm, &seed, Some(thick));
    assert_eq!(t["undo"][0], "Use Configuration");
    for c in &all {
        assert_eq!(component(&t, c)["part"]["configuration"], thick, "{c}");
        assert_eq!(height(&mut e, asm, c), 8.0, "{c}");
    }

    let why = refused(
        &mut e,
        "configuration.set_use",
        json!({"doc": asm, "components": [copies[0]], "configuration": null}),
    );
    assert!(why.contains(&made), "{why}");

    let t = call(&mut e, "doc.undo", json!({"doc": asm}));
    for c in &all {
        assert_eq!(component(&t, c)["part"].get("configuration"), None, "{c}");
        assert_eq!(height(&mut e, asm, c), 5.0, "{c}");
    }
}

/// A component pattern's count and spacing follow the assembly's variables,
/// and so vary by configuration: bound by
/// assembly.pattern's expressions and listed with the pattern; the copies
/// made or taken when a variable changes and when another configuration
/// shows, each at the spacing it says.
#[test]
fn a_patterns_count_and_spacing_follow_variables_and_vary_by_configuration() {
    let dir = scratch("asm-configurations-pattern-vary");
    let mut p = Engine::new(0);
    let (doc, _, _) = plate(&mut p, "Plate");
    let file = saved(&mut p, doc, &dir, "Plate");

    let mut e = Engine::new(1);
    let asm = assembly(&mut e, "Row");
    let seed = insert(&mut e, asm, &file);
    let own = tree(&mut e, asm)["assembly"]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &mut e,
        "variable.set",
        json!({"doc": asm, "name": "n", "expression": "3"}),
    );
    call(
        &mut e,
        "variable.set",
        json!({"doc": asm, "name": "gap", "expression": "30"}),
    );
    let r = call(
        &mut e,
        "assembly.pattern",
        json!({"doc": asm, "seeds": [seed],
               "how": {"kind": "linear", "spacing": 30.0, "count": 3},
               "along": {"component": own, "element": "", "datum": "x_axis"},
               "expressions": {"count": "=n", "spacing": "=gap"}}),
    );
    let made = r["made"].as_str().unwrap().to_owned();
    // each copy's index and its x past the seed's
    let row = |e: &mut Engine| -> Vec<(u64, f64)> {
        let t = tree(e, asm);
        let x = |c: &Value| c["placement"]["translation"][0].as_f64().unwrap();
        let seed_x = x(component(&t, &seed));
        let mut out: Vec<(u64, f64)> = t["assembly"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["pattern"]["pattern"] == made.as_str())
            .map(|c| (c["pattern"]["index"].as_u64().unwrap(), x(c) - seed_x))
            .collect();
        out.sort_by_key(|c| c.0);
        out
    };
    let spaced = |row: &[(u64, f64)], gap: f64| {
        row.iter()
            .all(|(i, dx)| (dx - gap * *i as f64).abs() < 1e-6)
    };
    assert_eq!(
        r["tree"]["assembly"]["patterns"][0]["expressions"],
        json!({"count": "=n", "spacing": "=gap"})
    );
    let now = row(&mut e);
    assert_eq!(now.len(), 2);
    assert!(spaced(&now, 30.0), "{now:?}");

    // the variable changed: the copies follow
    call(
        &mut e,
        "variable.set",
        json!({"doc": asm, "name": "n", "expression": "5"}),
    );
    let now = row(&mut e);
    assert_eq!(now.len(), 4);
    assert!(spaced(&now, 30.0), "{now:?}");

    // a configuration with two instances 50 apart
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": asm, "name": "Short"}),
    );
    let id = |name: &str| {
        t["assembly"]["configurations"]
            .as_array()
            .or_else(|| t["part"]["configurations"].as_array())
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()["id"]
            .as_u64()
            .unwrap()
    };
    let (default, short) = (id("Default"), id("Short"));
    for (variable, value) in [("n", "2"), ("gap", "50")] {
        call(
            &mut e,
            "configuration.set_value",
            json!({"doc": asm, "id": short, "variable": variable, "expression": value}),
        );
    }
    call(
        &mut e,
        "configuration.show",
        json!({"doc": asm, "id": short}),
    );
    let now = row(&mut e);
    assert_eq!(now.len(), 1);
    assert!(spaced(&now, 50.0), "{now:?}");
    call(
        &mut e,
        "configuration.show",
        json!({"doc": asm, "id": default}),
    );
    let now = row(&mut e);
    assert_eq!(now.len(), 4);
    assert!(spaced(&now, 30.0), "{now:?}");
}

/// An assembly is meshed as a configuration it does not show, for its picture: each component as it is there, by its name, a hidden one
/// too, and the assembly left as it was.
#[test]
fn an_assembly_is_meshed_as_a_configuration_it_does_not_show() {
    let dir = scratch("asm-configurations-mesh");
    let mut e = Engine::new(0);
    let (doc, _, thick) = plate(&mut e, "Plate");
    let file = saved(&mut e, doc, &dir, "Plate");
    let asm = assembly(&mut e, "Mount");
    let (a, b) = (insert(&mut e, asm, &file), insert(&mut e, asm, &file));
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": asm, "name": "Tall"}),
    );
    let ids: Vec<u64> = t["assembly"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    let (default, tall) = (ids[0], ids[1]);
    for c in [&a, &b] {
        use_of(&mut e, asm, c, Some(thick));
    }
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": asm, "object": b, "visible": false}),
    );
    let mesh = |e: &mut Engine, id: u64| {
        let r = call(
            e,
            "configuration.mesh",
            json!({"doc": asm, "id": id, "linear_deflection": 0.1, "angular_deflection": 20.0}),
        );
        let top = r["mesh"]["bbox"][1][2].as_f64().unwrap();
        // whose each edge is: a hidden body's goes with it
        for b in r["mesh"]["bodies"].as_array().unwrap() {
            assert_eq!((&b["faces"], &b["edges"]), (&json!(6), &json!(12)), "{b}");
        }
        let of: Vec<String> = (r["bodies"].as_array().unwrap().iter())
            .map(|b| b["component"].as_str().unwrap().to_owned())
            .collect();
        (top, of)
    };
    let before = tree(&mut e, asm);
    let both = vec![a, b];
    assert_eq!(mesh(&mut e, default), (5.0, both.clone()));
    assert_eq!(mesh(&mut e, tall), (8.0, both));
    assert_eq!(tree(&mut e, asm), before, "nothing of it changed");
}
