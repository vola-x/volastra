//! Assemblies through the protocol: each part in
//! an engine of its own and the assembly in another, as the app runs them,
//! the part's result carried from one to the other as the app carries it
//! (`part.result`, `assembly.part_held`, `assembly.part_result`), or read
//! from the part's file when it is closed.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Engine numbers apart, as the pool numbers its engines.
const APART: u32 = 100_000;

/// A box from (x, y) on the Top Plane, saved: part, its boss, its file.
fn saved_box(
    e: &mut Engine,
    dir: &Path,
    label: &str,
    x: f64,
    y: f64,
    size: [f64; 3],
) -> (DocId, String, PathBuf) {
    let doc = part(e, label);
    let b = boss(e, doc, x, y, size[0], size[1], size[2]);
    let file = dir.join(format!("{label}.vola"));
    call(e, "doc.save", json!({"doc": doc, "path": file}));
    (doc, b, file)
}

fn assembly(e: &mut Engine, label: &str) -> DocId {
    let v = call(e, "doc.new", json!({"label": label, "assembly": true}));
    serde_json::from_value(v["id"].clone()).unwrap()
}

fn insert(e: &mut Engine, doc: DocId, file: &Path) -> (String, Value) {
    let r = call(
        e,
        "assembly.insert",
        json!({"doc": doc, "source": {"path": file}}),
    );
    (r["made"].as_str().unwrap().to_owned(), r["tree"].clone())
}

fn side(component: &str, element: &str) -> Value {
    json!({"component": component, "element": element})
}

fn mate(e: &mut Engine, doc: DocId, kind: &str, a: Value, b: Value) -> Value {
    call(
        e,
        "assembly.mate_create",
        mate_params(json!({"doc": doc, "spec": {"kind": kind, "first": a, "second": b}})),
    )
}

fn assembled(tree: &Value) -> &Value {
    &tree["assembly"]
}

fn component<'a>(tree: &'a Value, name: &str) -> &'a Value {
    assembled(tree)["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no component {name} in {tree}"))
}

fn z_of(tree: &Value, name: &str) -> f64 {
    component(tree, name)["placement"]["translation"][2]
        .as_f64()
        .unwrap()
}

/// What the app does when a part changes in its own tab: asks the assembly
/// what it holds, asks the part's engine for the rest, hands it over,
/// updates. How many bodies came with bytes, and the tree after.
fn follow(
    from: &mut Engine,
    part: DocId,
    into: &mut Engine,
    asm: DocId,
    file: &Path,
) -> (usize, Value) {
    let held = call(
        into,
        "assembly.part_held",
        json!({"doc": asm, "path": file}),
    );
    let (result, attachments) = from
        .handle(
            "part.result",
            json!({"doc": part, "have": held["versions"]}),
        )
        .unwrap();
    let sent = result["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["sent"] == true)
        .count();
    into.handle_with(
        "assembly.part_result",
        json!({"doc": asm, "result": result}),
        attachments.into_iter().map(|(_, b)| b).collect(),
    )
    .unwrap();
    let r = call(into, "assembly.update", json!({"doc": asm}));
    (sent, r["tree"].clone())
}

/// Two boxes, each from its file, one fixed and one floating; a coincident
/// mate lands the second on the first's top, faces opposed.
#[test]
fn a_component_is_its_parts_file_and_a_mate_places_it() {
    let dir = scratch("assembly-basic");
    let mut parts = Engine::new(0);
    let (plate, _, plate_file) =
        saved_box(&mut parts, &dir, "Plate", -20.0, -20.0, [40.0, 40.0, 10.0]);
    let (block, _, block_file) =
        saved_box(&mut parts, &dir, "Block", -5.0, -5.0, [10.0, 10.0, 25.0]);
    let top = face_at(&parts, plate, [0.0, 0.0, 10.0]);
    let bottom = face_at(&parts, block, [0.0, 0.0, 0.0]);

    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Stack");
    assert_eq!(
        assembled(&tree(&mut e, asm))["definition"]["state"],
        "empty"
    );
    let (a, t) = insert(&mut e, asm, &plate_file);
    assert_eq!(component(&t, &a)["fixed"], true, "the first is fixed");
    assert_eq!(component(&t, &a)["part"]["label"], "Plate");
    assert_eq!(component(&t, &a)["instance"], 1);
    let (b, t) = insert(&mut e, asm, &block_file);
    assert_eq!(component(&t, &b)["fixed"], false, "the rest float");
    assert_eq!(component(&t, &b)["dof"], 6);
    assert_eq!(assembled(&t)["definition"]["state"], "under");
    assert_eq!(t["objects"][&b]["kind"]["kind"], "component");

    // the component shows its part, in the part's own frame
    let plate_mesh = shape(&mut parts, plate, "Part", "result");
    let shown = shape(&mut e, asm, &a, "result");
    assert_eq!(faces(&shown), faces(&plate_mesh));
    assert_eq!(bounds(&shown), bounds(&plate_mesh));

    // what picked elements are, as mates take them
    let r = call(
        &mut e,
        "assembly.entities",
        json!({"doc": asm, "refs": [side(&a, &top)]}),
    );
    assert_eq!(r["entities"][0]["form"], "plane");
    assert_eq!(r["entities"][0]["normal"], json!([0.0, 0.0, 1.0]));

    let r = mate(&mut e, asm, "coincident", side(&a, &top), side(&b, &bottom));
    let t = &r["tree"];
    assert_eq!(assembled(t)["mates"][0]["label"], "Coincident1");
    assert_eq!(assembled(t)["mates"][0]["status"]["state"], "ok");
    assert_eq!(assembled(t)["mates"][0]["align"], "anti_aligned");
    assert!((z_of(t, &b) - 10.0).abs() < 1e-6, "on the plate: {t}");
    assert_eq!(
        component(t, &a)["placement"]["translation"],
        json!([0.0, 0.0, 0.0])
    );
    assert_eq!(
        component(t, &b)["dof"],
        3,
        "it slides and turns on the plate"
    );
    assert_eq!(
        t["undo"],
        json!(["Coincident1", "Insert Block", "Insert Plate"])
    );
}

/// An edit in the part's own engine reaches the assembly: only the body that
/// changed comes with bytes, and the mate finds its face again.
#[test]
fn an_edit_in_the_parts_own_engine_follows_and_its_mates_find_their_elements() {
    let dir = scratch("assembly-follow");
    let mut parts = Engine::new(0);
    let (plate, spec, plate_file) =
        saved_box(&mut parts, &dir, "Plate", -20.0, -20.0, [40.0, 40.0, 10.0]);
    let top = face_at(&parts, plate, [0.0, 0.0, 10.0]);
    let (block, _, block_file) =
        saved_box(&mut parts, &dir, "Block", -5.0, -5.0, [10.0, 10.0, 25.0]);
    let bottom = face_at(&parts, block, [0.0, 0.0, 0.0]);

    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Stack");
    let (a, _) = insert(&mut e, asm, &plate_file);
    let (b, _) = insert(&mut e, asm, &block_file);
    mate(&mut e, asm, "coincident", side(&a, &top), side(&b, &bottom));
    let modified = tree(&mut e, asm)["modified"].clone();

    // nothing changed: what the file held is what the part has, none sent
    let (sent, _) = follow(&mut parts, plate, &mut e, asm, &plate_file);
    assert_eq!(sent, 0, "the file's versions are the part's");

    // the plate made thicker, unsaved, in its own engine
    let got = call(
        &mut parts,
        "feature.get",
        json!({"doc": plate, "feature": spec}),
    );
    let mut new = got["call"].clone();
    new["options"]["end"] = json!("blind");
    new["params"]["distance"] = json!(30.0);
    begin(&mut parts, plate, "Edit");
    update(&mut parts, plate, &spec, new);
    commit(&mut parts, plate);

    let (sent, t) = follow(&mut parts, plate, &mut e, asm, &plate_file);
    assert_eq!(sent, 1);
    assert!(
        (z_of(&t, &b) - 30.0).abs() < 1e-6,
        "it follows the top: {t}"
    );
    assert_eq!(assembled(&t)["mates"][0]["status"]["state"], "ok");
    assert_eq!(
        t["modified"], modified,
        "an update changes nothing of the user's"
    );
    assert_eq!(bounds(&shape(&mut e, asm, &a, "result"))[1][2], 30.0);

    // its tab closed unsaved: its file again
    call(
        &mut e,
        "assembly.part_closed",
        json!({"doc": asm, "path": plate_file}),
    );
    let t = call(&mut e, "assembly.update", json!({"doc": asm}));
    assert!(
        (z_of(&t["tree"], &b) - 10.0).abs() < 1e-6,
        "as saved: {}",
        t["tree"]
    );
}

/// A part's file gone: the component stays where it is, undrawn, its mate
/// broken saying which; the file back, all is as it was.
#[test]
fn a_part_whose_file_is_gone_is_missing_and_comes_back() {
    let dir = scratch("assembly-broken");
    let mut parts = Engine::new(0);
    let (_, _, a_file) = saved_box(&mut parts, &dir, "A", 0.0, 0.0, [10.0, 10.0, 10.0]);
    let (b_doc, _, b_file) = saved_box(&mut parts, &dir, "B", 0.0, 0.0, [10.0, 10.0, 10.0]);
    let top = face_at(&parts, b_doc, [5.0, 5.0, 10.0]);
    let asm_file = dir.join("Both.vola");

    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Both");
    let (a, _) = insert(&mut e, asm, &a_file);
    let (b, _) = insert(&mut e, asm, &b_file);
    mate(&mut e, asm, "coincident", side(&a, &top), side(&b, &top));
    call(&mut e, "doc.save", json!({"doc": asm, "path": asm_file}));

    // the file goes: the part is missing, kept where it is, its mate broken
    let aside = dir.join("B.moved");
    std::fs::rename(&b_file, &aside).unwrap();
    let mut other = Engine::new(APART * 2);
    let opened = call(&mut other, "doc.open", json!({"path": asm_file}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut other, doc);
    assert_eq!(component(&t, &b)["part"]["missing"], true);
    assert_eq!(assembled(&t)["mates"][0]["status"]["state"], "broken");
    assert_eq!(
        english(&assembled(&t)["mates"][0]["status"]["message"]),
        "B is missing"
    );
    assert_eq!(t["objects"][&b]["shape"], false);
    assert_eq!(t["modified"], false, "opening changes nothing");

    // found again, next to the assembly by its name
    std::fs::rename(&aside, &b_file).unwrap();
    let r = call(&mut other, "assembly.update", json!({"doc": doc}));
    assert_eq!(component(&r["tree"], &b)["part"].get("missing"), None);
    assert_eq!(assembled(&r["tree"])["mates"][0]["status"]["state"], "ok");
}

/// An edit that renumbers a part's faces leaves a mate on what it picked,
/// never on whatever now has its number; a face truly gone breaks the mate,
/// in words, and the mate comes back with the face (cad-topo's ids, what
/// FreeCAD's numbering cannot do).
#[test]
fn a_mate_follows_its_face_through_a_renumbering_and_breaks_when_it_is_gone() {
    let dir = scratch("assembly-naming");
    let mut parts = Engine::new(0);
    let (a_doc, _, a_file) = saved_box(&mut parts, &dir, "Base", 0.0, 0.0, [40.0, 40.0, 10.0]);
    let (b_doc, _, b_file) = saved_box(&mut parts, &dir, "Post", 0.0, 0.0, [10.0, 10.0, 20.0]);
    let flat = face_at(&parts, a_doc, [20.0, 20.0, 10.0]);
    let bottom = face_at(&parts, b_doc, [5.0, 5.0, 0.0]);

    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Naming");
    let (a, _) = insert(&mut e, asm, &a_file);
    let (b, _) = insert(&mut e, asm, &b_file);
    let r = mate(
        &mut e,
        asm,
        "coincident",
        side(&a, &flat),
        side(&b, &bottom),
    );
    assert!((z_of(&r["tree"], &b) - 10.0).abs() < 1e-6);

    // a corner of the post rounded: its faces numbered anew
    fillet(&mut parts, b_doc, 10.0, 10.0, 2.0);
    let moved = face_at(&parts, b_doc, [5.0, 5.0, 0.0]);
    let (sent, t) = follow(&mut parts, b_doc, &mut e, asm, &b_file);
    assert_eq!(sent, 1);
    let m = &assembled(&t)["mates"][0];
    assert_eq!(m["status"]["state"], "ok");
    assert_eq!(m["second"]["element"], moved, "it reads as what it is now");
    assert!((z_of(&t, &b) - 10.0).abs() < 1e-6);

    // mated to the round itself, then the round undone: truly gone
    let on_round = 8.0 + 2.0 * 0.5f64.sqrt();
    let round = face_at(&parts, b_doc, [on_round, on_round, 10.0]);
    let r = call(
        &mut e,
        "assembly.mate_create",
        mate_params(
            json!({"doc": asm, "spec": {"kind": "tangent", "first": side(&a, &flat),
               "second": side(&b, &round)}}),
        ),
    );
    assert_eq!(assembled(&r["tree"])["mates"].as_array().unwrap().len(), 2);
    call(&mut parts, "doc.undo", json!({"doc": b_doc}));
    let (_, t) = follow(&mut parts, b_doc, &mut e, asm, &b_file);
    let m = &assembled(&t)["mates"][1];
    assert_eq!(m["status"]["state"], "broken", "{m}");
    assert_eq!(
        english(&m["status"]["message"]),
        "the mated geometry no longer exists"
    );
    assert_eq!(
        assembled(&t)["mates"][0]["status"]["state"],
        "ok",
        "the other holds"
    );
    call(&mut parts, "doc.redo", json!({"doc": b_doc}));
    let (_, t) = follow(&mut parts, b_doc, &mut e, asm, &b_file);
    let m = &assembled(&t)["mates"][1];
    assert_ne!(
        m["status"]["state"], "broken",
        "it found its face again: {m}"
    );
}

/// Undo, redo, Fix and Float, a drag from its begin to its end, cancel.
#[test]
fn undo_fix_and_a_drag_are_steps_of_the_assembly() {
    let dir = scratch("assembly-steps");
    let mut parts = Engine::new(0);
    let (doc, _, file) = saved_box(&mut parts, &dir, "Cube", 0.0, 0.0, [10.0, 10.0, 10.0]);
    let top = face_at(&parts, doc, [5.0, 5.0, 10.0]);
    let bottom = face_at(&parts, doc, [5.0, 5.0, 0.0]);

    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Steps");
    let (a, _) = insert(&mut e, asm, &file);
    let (b, t) = insert(&mut e, asm, &file);
    assert_eq!(
        component(&t, &b)["instance"],
        2,
        "one part, its second instance"
    );
    mate(&mut e, asm, "coincident", side(&a, &top), side(&b, &bottom));

    let undone = call(&mut e, "doc.undo", json!({"doc": asm}));
    assert_eq!(assembled(&undone)["mates"], json!([]));
    assert_eq!(
        component(&undone, &b)["dof"],
        6,
        "worked out again after an undo"
    );
    assert!(z_of(&undone, &b).abs() < 1e-9, "back where it was");
    let redone = call(&mut e, "doc.redo", json!({"doc": asm}));
    assert!((z_of(&redone, &b) - 10.0).abs() < 1e-6);
    assert_eq!(component(&redone, &b)["dof"], 3);

    // a drag: one undo step, its own mate held; cancel puts it back
    let at = |x: f64| json!({"translation": [x, 0.0, 99.0], "rotation": [0.0, 0.0, 0.0, 1.0]});
    let mv = |phase: &str, x: f64| json!({"doc": asm, "component": b, "phase": phase, "placement": at(x)});
    call(&mut e, "assembly.move", mv("begin", 3.0));
    let r = call(&mut e, "assembly.move", mv("update", 7.0));
    let c = component(&r["tree"], &b);
    assert!(
        (c["placement"]["translation"][0].as_f64().unwrap() - 7.0).abs() < 1e-6,
        "{c}"
    );
    assert!(
        (z_of(&r["tree"], &b) - 10.0).abs() < 1e-6,
        "its mate holds it"
    );
    let before = tree(&mut e, asm)["undo"].as_array().unwrap().len();
    let r = call(&mut e, "assembly.move", mv("cancel", 0.0));
    assert_eq!(r["tree"]["undo"].as_array().unwrap().len(), before);
    assert!(
        component(&r["tree"], &b)["placement"]["translation"][0]
            .as_f64()
            .unwrap()
            .abs()
            < 1e-6
    );
    call(&mut e, "assembly.move", mv("begin", 3.0));
    let r = call(&mut e, "assembly.move", mv("end", 0.0));
    assert_eq!(r["tree"]["undo"][0], "Move Component");

    // fix and float
    let r = call(
        &mut e,
        "assembly.fix",
        json!({"doc": asm, "components": [b], "fixed": true}),
    );
    assert_eq!(component(&r["tree"], &b)["dof"], 0);
    let r = call(
        &mut e,
        "assembly.fix",
        json!({"doc": asm, "components": [b], "fixed": false}),
    );
    assert_eq!(component(&r["tree"], &b)["dof"], 3);

    // a component goes with its mates
    let t = call(&mut e, "object.delete", json!({"doc": asm, "object": b}));
    assert_eq!(assembled(&t)["mates"], json!([]));
    assert_eq!(assembled(&t)["components"].as_array().unwrap().len(), 1);
    assert!(t["objects"].get(&b).is_none());
    let t = call(&mut e, "doc.undo", json!({"doc": asm}));
    assert_eq!(assembled(&t)["mates"].as_array().unwrap().len(), 1);

    // several deleted together: the app's one transaction, one undo step
    begin(&mut e, asm, "Delete");
    let t = call(&mut e, "object.delete", json!({"doc": asm, "object": b}));
    assert_eq!(assembled(&t)["components"].as_array().unwrap().len(), 1);
    call(&mut e, "object.delete", json!({"doc": asm, "object": a}));
    commit(&mut e, asm);
    let t = tree(&mut e, asm);
    assert_eq!(assembled(&t)["components"], json!([]));
    assert_eq!(assembled(&t)["definition"]["state"], "empty");
    assert_eq!(t["undo"][0], "Delete");
    let t = call(&mut e, "doc.undo", json!({"doc": asm}));
    assert_eq!(assembled(&t)["components"].as_array().unwrap().len(), 2);
}

/// A distance follows its variable; two mates that cannot both hold say so;
/// an assembly is no part to insert.
#[test]
fn variables_conflicts_and_what_is_refused() {
    let dir = scratch("assembly-rules");
    let mut parts = Engine::new(0);
    let (doc, _, file) = saved_box(&mut parts, &dir, "Cube", 0.0, 0.0, [10.0, 10.0, 10.0]);
    let top = face_at(&parts, doc, [5.0, 5.0, 10.0]);
    let bottom = face_at(&parts, doc, [5.0, 5.0, 0.0]);

    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Rules");
    let (a, _) = insert(&mut e, asm, &file);
    let (b, _) = insert(&mut e, asm, &file);
    call(
        &mut e,
        "variable.set",
        json!({"doc": asm, "name": "gap", "expression": "5"}),
    );
    let r = call(
        &mut e,
        "assembly.mate_create",
        mate_params(
            json!({"doc": asm, "spec": {"kind": "distance", "first": side(&a, &top),
               "second": side(&b, &bottom), "value": 5.0, "expression": "gap"}}),
        ),
    );
    assert!((z_of(&r["tree"], &b) - 15.0).abs() < 1e-6);
    assert_eq!(assembled(&r["tree"])["mates"][0]["expression"], "gap");
    let t = call(
        &mut e,
        "variable.set",
        json!({"doc": asm, "name": "gap", "expression": "8"}),
    );
    assert!((z_of(&t, &b) - 18.0).abs() < 1e-6, "{t}");
    assert_eq!(assembled(&t)["mates"][0]["value"], 8.0);

    // a second distance that cannot hold with the first
    let r = call(
        &mut e,
        "assembly.mate_create",
        mate_params(
            json!({"doc": asm, "spec": {"kind": "distance", "first": side(&a, &top),
               "second": side(&b, &bottom), "value": 40.0}}),
        ),
    );
    let t = &r["tree"];
    assert_eq!(assembled(t)["definition"]["state"], "over");
    assert_eq!(component(t, &b)["over"], true);
    assert_eq!(
        component(t, &a)["over"],
        false,
        "a fixed one is (f) whatever"
    );
    assert_eq!(assembled(t)["mates"][1]["status"]["state"], "conflicting");

    // refused in words
    assert_eq!(
        refused(
            &mut e,
            "assembly.mate_create",
            mate_params(
                json!({"doc": asm, "spec": {"kind": "coincident", "first": side(&a, &top),
                   "second": side(&a, &bottom)}})
            )
        ),
        "Select the second entity on a different component"
    );
    assert_eq!(
        refused(
            &mut e,
            "assembly.mate_create",
            mate_params(json!({"doc": asm, "spec": {"kind": "parallel",
                   "first": side(&a, "Vertex1"), "second": side(&b, "Vertex1")}}))
        ),
        "Parallel cannot mate a vertex and a vertex"
    );
    assert_eq!(
        refused(
            &mut e,
            "assembly.insert",
            json!({"doc": asm, "source": {"path": dir.join("nothing.vola")}})
        ),
        "nothing.vola no longer exists"
    );
}

/// Saved and opened in a fresh engine: its components, mates, variables and
/// their numbers read back, its parts read from their files, nothing built.
#[test]
fn an_assembly_saved_and_opened_is_as_it_was() {
    let dir = scratch("assembly-file");
    let mut parts = Engine::new(0);
    let (doc, _, file) = saved_box(&mut parts, &dir, "Cube", 0.0, 0.0, [10.0, 10.0, 10.0]);
    let top = face_at(&parts, doc, [5.0, 5.0, 10.0]);
    let bottom = face_at(&parts, doc, [5.0, 5.0, 0.0]);
    let asm_file = dir.join("Saved.vola");

    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Saved");
    let (a, _) = insert(&mut e, asm, &file);
    let (b, _) = insert(&mut e, asm, &file);
    mate(&mut e, asm, "coincident", side(&a, &top), side(&b, &bottom));
    let before = tree(&mut e, asm);
    let info = call(&mut e, "doc.save", json!({"doc": asm, "path": asm_file}));
    assert_eq!(info["modified"], false);

    let (meta, bodies) = cad_files::read_meta(&asm_file).unwrap();
    assert_eq!(meta.kind, "assembly");
    assert!(bodies.is_empty(), "it keeps links to its parts, no shapes");

    let mut fresh = Engine::new(APART * 3);
    let opened = call(&mut fresh, "doc.open", json!({"path": asm_file}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let after = tree(&mut fresh, doc);
    assert_eq!(
        assembled(&after)["components"],
        assembled(&before)["components"]
    );
    assert_eq!(assembled(&after)["mates"], assembled(&before)["mates"]);
    assert_eq!(
        assembled(&after)["definition"],
        assembled(&before)["definition"]
    );
    assert_eq!(after["modified"], false);
    assert_eq!(faces(&shape(&mut fresh, doc, &b, "result")), 6);
}

/// A section of an assembly hatches each component it cuts, named for it,
/// and leaves those it is told to whole: a plate and a
/// post beside it cut from the front through their middle; the post left
/// whole has no region and its own edges, not the plane's, outline it.
#[test]
fn a_section_of_an_assembly_leaves_the_components_it_is_told_to_whole() {
    let dir = scratch("assembly-section");
    let mut parts = Engine::new(0);
    let (_, _, plate) = saved_box(&mut parts, &dir, "Plate", 0.0, 0.0, [40.0, 30.0, 20.0]);
    let (_, _, post) = saved_box(&mut parts, &dir, "Post", 50.0, 0.0, [10.0, 30.0, 20.0]);
    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Section");
    let (a, _) = insert(&mut e, asm, &plate);
    let (b, _) = insert(&mut e, asm, &post);
    let project =
        |e: &mut Engine, uncut: Vec<&str>| -> cad_protocol::methods::drawing::ProjectResult {
            let r = call(
                e,
                "drawing.project",
                json!({"doc": asm, "object": "Assembly", "frame":
                   {"toward_viewer": [0.0, -1.0, 0.0], "right": [1.0, 0.0, 0.0]},
                   "section": {"origin": [0.0, 15.0, 0.0], "normal": [0.0, -1.0, 0.0],
                               "uncut": uncut}}),
            );
            serde_json::from_value(r).unwrap()
        };
    let both = project(&mut e, vec![]);
    let mut cut: Vec<&str> = both
        .regions
        .iter()
        .filter_map(|r| r.body.as_ref().map(|b| b.as_str()))
        .collect();
    cut.sort();
    let mut want = vec![a.as_str(), b.as_str()];
    want.sort();
    assert_eq!(cut, want, "each component's region names it");
    // cut, the post's outline toward the viewer is the plane's: none of it
    // the post's own
    let own = |r: &cad_protocol::methods::drawing::ProjectResult| {
        r.curves
            .iter()
            .filter(|c| c.visible && c.component.as_ref().map(|x| x.as_str()) == Some(b.as_str()))
            .count()
    };
    let whole = project(&mut e, vec![b.as_str()]);
    let cut: Vec<&str> = whole
        .regions
        .iter()
        .filter_map(|r| r.body.as_ref().map(|b| b.as_str()))
        .collect();
    assert_eq!(cut, vec![a.as_str()], "the post makes no region");
    assert!(
        own(&whole) > own(&both),
        "whole, the post is outlined by its own edges: {} against {}",
        own(&whole),
        own(&both)
    );
    // asked again without it, the cut comes back (the cache knows them apart)
    assert_eq!(project(&mut e, vec![]), both);
}

/// How finely each component is drawn: Fast set on two
/// at once is one undo step, a copy is drawn as its original, and it is
/// kept through a save and an open; Normal is left out of the tree.
#[test]
fn a_components_mesh_level_is_one_step_copied_and_kept() {
    let dir = scratch("assembly-mesh-level");
    let mut parts = Engine::new(0);
    let (_, _, file) = saved_box(&mut parts, &dir, "Plate", -20.0, -20.0, [40.0, 40.0, 10.0]);
    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Many");
    let (a, _) = insert(&mut e, asm, &file);
    let (b, _) = insert(&mut e, asm, &file);
    let (c, t) = insert(&mut e, asm, &file);
    assert!(
        component(&t, &a).get("mesh").is_none(),
        "Normal is left out"
    );
    let r = call(
        &mut e,
        "assembly.set_mesh",
        json!({"doc": asm, "components": [a, b], "level": "fast"}),
    );
    let t = &r["tree"];
    assert_eq!(component(t, &a)["mesh"], "fast");
    assert_eq!(component(t, &b)["mesh"], "fast");
    assert!(component(t, &c).get("mesh").is_none());
    assert_eq!(t["undo"][0], "Mesh Quality");
    let undone = call(&mut e, "doc.undo", json!({"doc": asm}));
    assert!(
        component(&undone, &a).get("mesh").is_none(),
        "one step for both"
    );
    assert!(component(&undone, &b).get("mesh").is_none());
    call(&mut e, "doc.redo", json!({"doc": asm}));
    let r = call(
        &mut e,
        "assembly.copy",
        json!({"doc": asm, "components": [a]}),
    );
    let copy = r["copies"][0].as_str().unwrap().to_owned();
    assert_eq!(
        component(&r["tree"], &copy)["mesh"],
        "fast",
        "drawn as its original"
    );
    let asm_file = dir.join("Many.vola");
    call(&mut e, "doc.save", json!({"doc": asm, "path": asm_file}));
    let mut other = Engine::new(APART * 2);
    let opened = call(&mut other, "doc.open", json!({"path": asm_file}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut other, doc);
    assert_eq!(component(&t, &a)["mesh"], "fast");
    assert_eq!(component(&t, &copy)["mesh"], "fast");
    assert!(component(&t, &c).get("mesh").is_none());
}

/// The copies a component pattern made, by index: (name, translation).
fn copies_of(tree: &Value, pattern: &str) -> Vec<(u64, String, [f64; 3])> {
    let mut out: Vec<(u64, String, [f64; 3])> = assembled(tree)["components"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["pattern"]["pattern"] == pattern)
        .map(|c| {
            let t = &c["placement"]["translation"];
            (
                c["pattern"]["index"].as_u64().unwrap(),
                c["name"].as_str().unwrap().to_owned(),
                [0, 1, 2].map(|i| t[i].as_f64().unwrap()),
            )
        })
        .collect();
    out.sort_by_key(|c| c.0);
    out
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

/// A component pattern: copies of its seed along the
/// assembly's X axis, each a component placed after it and no freer for it;
/// they follow the seed moved; one alone is not moved; a count raised and
/// lowered keeps its first copies; round the Z axis they go turned; saved
/// and opened it is the same; in another assembly the copies are inside it;
/// deleted, its copies go with it in one step.
#[test]
fn a_component_pattern_places_copies_that_follow_their_seed() {
    let dir = scratch("assembly-pattern");
    let mut parts = Engine::new(0);
    let (_, _, file) = saved_box(&mut parts, &dir, "Post", -5.0, -5.0, [10.0, 10.0, 30.0]);
    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Row");
    insert(&mut e, asm, &file);
    let (seed, t) = insert(&mut e, asm, &file);
    let own = assembled(&t)["name"].as_str().unwrap().to_owned();
    let free = |t: &Value| -> u64 {
        assembled(t)["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["dof"].as_u64().unwrap_or(0))
            .sum()
    };
    let before = free(&t);
    let x_axis = json!({"component": own, "element": "", "datum": "x_axis"});
    let r = call(
        &mut e,
        "assembly.pattern",
        json!({"doc": asm, "seeds": [seed], "how": {"kind": "linear", "spacing": 25.0, "count": 4},
               "along": x_axis}),
    );
    let made = r["made"].as_str().unwrap().to_owned();
    let t = &r["tree"];
    assert_eq!(t["undo"][0], made.as_str());
    let row = copies_of(t, &made);
    assert_eq!(row.len(), 3);
    for (i, _, at) in &row {
        assert!(
            near(*at, [25.0 * *i as f64, 0.0, 0.0]),
            "copy {i} at {at:?}"
        );
    }
    assert_eq!(free(t), before, "the copies free nothing");
    assert_eq!(assembled(t)["patterns"][0]["label"], made.as_str());
    // an object of the tree, as a mate is: selected and renamed by its name
    assert_eq!(
        t["objects"][made.as_str()]["kind"]["kind"],
        "component_pattern"
    );
    // the seed moved: its copies with it
    let r = call(
        &mut e,
        "assembly.move",
        json!({"doc": asm, "component": seed,
               "placement": {"translation": [0.0, 40.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0]}}),
    );
    for (i, _, at) in copies_of(&r["tree"], &made) {
        assert!(near(at, [25.0 * i as f64, 40.0, 0.0]), "copy {i} at {at:?}");
    }
    // dragged by the pointer, in phases: the copies with it at each step,
    // one undo step at its end
    let drag = |e: &mut Engine, phase: &str, y: f64| {
        call(
            e,
            "assembly.move",
            json!({"doc": asm, "component": seed, "phase": phase,
                   "placement": {"translation": [0.0, 40.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0]},
                   "pull": {"point": [5.0, 0.0, 30.0], "origin": [5.0, y, 100.0], "direction": [0.0, 0.0, -1.0]}}),
        )
    };
    drag(&mut e, "begin", 40.0);
    let r = drag(&mut e, "update", 55.0);
    for (i, _, at) in copies_of(&r["tree"], &made) {
        // as near as the drag's solve brings the seed
        let off = (0..3).map(|k| (at[k] - [25.0 * i as f64, 55.0, 0.0][k]).abs());
        assert!(
            off.fold(0.0, f64::max) < 1e-4,
            "copy {i} at {at:?} in the drag"
        );
    }
    let r = drag(&mut e, "end", 55.0);
    assert_eq!(r["tree"]["undo"][0], "Move Component");
    let r = call(&mut e, "doc.undo", json!({"doc": asm}));
    for (i, _, at) in copies_of(&r, &made) {
        assert!(
            near(at, [25.0 * i as f64, 40.0, 0.0]),
            "copy {i} at {at:?} undone"
        );
    }
    // a copy alone is not moved
    let first = row[0].1.clone();
    let refused = e
        .handle(
            "assembly.move",
            json!({"doc": asm, "component": first,
                   "placement": {"translation": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0]}}),
        )
        .unwrap_err();
    assert!(refused.message.contains(&made), "{}", refused.message);
    // a thousand components at the most
    let refused = e
        .handle(
            "assembly.pattern",
            json!({"doc": asm, "pattern": made, "seeds": [seed],
                   "how": {"kind": "linear", "spacing": 25.0, "count": 1001}, "along": x_axis}),
        )
        .unwrap_err();
    assert!(refused.message.contains("1000"), "{}", refused.message);
    // the seed replaced by another part: its copies with it, one step
    let (_, _, peg) = saved_box(&mut parts, &dir, "Peg", -2.0, -2.0, [4.0, 4.0, 12.0]);
    let r = call(
        &mut e,
        "assembly.replace",
        json!({"doc": asm, "components": [seed], "source": {"path": peg}}),
    );
    let part_of = |t: &Value, n: &str| -> String {
        assembled(t)["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .unwrap()["part"]["label"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    for (_, n, _) in copies_of(&r["tree"], &made) {
        assert_eq!(part_of(&r["tree"], &n), "Peg", "{n} follows its seed");
    }
    let r = call(&mut e, "doc.undo", json!({"doc": asm}));
    for (_, n, _) in copies_of(&r, &made) {
        assert_eq!(part_of(&r, &n), "Post", "{n} back with its seed");
    }
    // more, then fewer: the first copies are the same components
    let change = |e: &mut Engine, how: Value| {
        call(
            e,
            "assembly.pattern",
            json!({"doc": asm, "pattern": made, "seeds": [seed], "how": how, "along": x_axis}),
        )
    };
    let r = change(
        &mut e,
        json!({"kind": "linear", "spacing": 25.0, "count": 6}),
    );
    let more = copies_of(&r["tree"], &made);
    assert_eq!(more.len(), 5);
    let r = change(
        &mut e,
        json!({"kind": "linear", "spacing": 25.0, "count": 3}),
    );
    let fewer = copies_of(&r["tree"], &made);
    assert_eq!(
        fewer.iter().map(|c| &c.1).collect::<Vec<_>>(),
        row[..2].iter().map(|c| &c.1).collect::<Vec<_>>(),
        "the first copies kept"
    );
    // round the Z axis through the origin, a quarter apart: the seed at
    // (0, 40, 0) goes to (-40, 0, 0), turned a quarter
    let z_axis = json!({"component": own, "element": "", "datum": "z_axis"});
    let r = call(
        &mut e,
        "assembly.pattern",
        json!({"doc": asm, "pattern": made, "seeds": [seed],
               "how": {"kind": "circular", "angle": 90.0, "count": 4}, "along": z_axis}),
    );
    let ring = copies_of(&r["tree"], &made);
    assert_eq!(ring.len(), 3);
    assert!(near(ring[0].2, [-40.0, 0.0, 0.0]), "{:?}", ring[0].2);
    assert!(near(ring[1].2, [0.0, -40.0, 0.0]), "{:?}", ring[1].2);
    let turned = assembled(&r["tree"])["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == ring[0].1.as_str())
        .unwrap()["placement"]["rotation"]
        .clone();
    let q: Vec<f64> = (0..4).map(|i| turned[i].as_f64().unwrap()).collect();
    let half = std::f64::consts::FRAC_1_SQRT_2;
    assert!(
        (q[2] - half).abs() < 1e-9 && (q[3] - half).abs() < 1e-9,
        "{q:?}"
    );
    // saved and opened: the pattern and its copies
    let asm_file = dir.join("Row.vola");
    call(&mut e, "doc.save", json!({"doc": asm, "path": asm_file}));
    let mut other = Engine::new(APART * 2);
    let opened = call(&mut other, "doc.open", json!({"path": asm_file}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut other, doc);
    assert_eq!(copies_of(&t, &made).len(), 3);
    assert_eq!(assembled(&t)["patterns"][0]["how"]["kind"], "circular");
    // in another assembly: the copies are inside it
    let top = assembly(&mut other, "Top");
    let (sub, t) = insert(&mut other, top, &asm_file);
    assert_eq!(
        component(&t, &sub)["sub"].as_array().map(Vec::len),
        Some(5),
        "the base, the seed and three copies"
    );
    // the pattern deleted: its copies go, one step
    let t = call(&mut e, "object.delete", json!({"doc": asm, "object": made}));
    assert!(copies_of(&t, &made).is_empty());
    assert_eq!(assembled(&t)["components"].as_array().unwrap().len(), 2);
    let back = call(&mut e, "doc.undo", json!({"doc": asm}));
    assert_eq!(copies_of(&back, &made).len(), 3);
}

/// A component pattern along an edge of another component, that one turned
/// a quarter about Z: the direction is the edge as the
/// component is placed, so copies of an edge along its own X go along the
/// assembly's Y.
#[test]
fn a_component_patterns_direction_is_its_edge_as_placed() {
    let dir = scratch("assembly-pattern-edge");
    let mut parts = Engine::new(0);
    let (_, _, file) = saved_box(&mut parts, &dir, "Post", -5.0, -5.0, [10.0, 10.0, 30.0]);
    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Row");
    insert(&mut e, asm, &file);
    let (guide, _) = insert(&mut e, asm, &file);
    let (seed, _) = insert(&mut e, asm, &file);
    let half = std::f64::consts::FRAC_1_SQRT_2;
    call(
        &mut e,
        "assembly.move",
        json!({"doc": asm, "component": guide,
               "placement": {"translation": [100.0, 0.0, 0.0], "rotation": [0.0, 0.0, half, half]}}),
    );
    let refs: Vec<Value> = (1..=12)
        .map(|i| side(&guide, &format!("Edge{i}")))
        .collect();
    let got = call(
        &mut e,
        "assembly.entities",
        json!({"doc": asm, "refs": refs}),
    );
    let k = got["entities"]
        .as_array()
        .unwrap()
        .iter()
        .position(|en| {
            en["form"] == "line" && en["direction"][0].as_f64().is_some_and(|x| x.abs() > 0.99)
        })
        .expect("an edge along the part's X");
    let r = call(
        &mut e,
        "assembly.pattern",
        json!({"doc": asm, "seeds": [seed], "how": {"kind": "linear", "spacing": 20.0, "count": 3},
               "along": side(&guide, &format!("Edge{}", k + 1))}),
    );
    let made = r["made"].as_str().unwrap().to_owned();
    let t = &r["tree"];
    let seat = component(t, &seed)["placement"]["translation"].clone();
    let seat = [0, 1, 2].map(|i| seat[i].as_f64().unwrap());
    let row = copies_of(t, &made);
    assert_eq!(row.len(), 2);
    for (i, _, at) in row {
        let off = [at[0] - seat[0], at[1] - seat[1], at[2] - seat[2]];
        assert!(
            // (the edge's direction as read off the part: a few
            // millionths of a millimetre over the row)
            off[0].abs() < 1e-5
                && (off[1].abs() - 20.0 * i as f64).abs() < 1e-5
                && off[2].abs() < 1e-5,
            "copy {i} off its seed by {off:?}: along the assembly's Y"
        );
    }
}

/// A component pattern skips copies by their place: each
/// index skipped is made for no seed, the rest go where they did; a count
/// lowered drops a skip past its last copy; skipping every copy is refused;
/// saved and opened, the same.
#[test]
fn a_component_pattern_skips_copies_by_their_place() {
    let dir = scratch("assembly-pattern-skip");
    let mut parts = Engine::new(0);
    let (_, _, file) = saved_box(&mut parts, &dir, "Post", -5.0, -5.0, [10.0, 10.0, 30.0]);
    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Row");
    let (a, _) = insert(&mut e, asm, &file);
    let (b, t) = insert(&mut e, asm, &file);
    let own = assembled(&t)["name"].as_str().unwrap().to_owned();
    let x_axis = json!({"component": own, "element": "", "datum": "x_axis"});
    let ask = |pattern: Option<&str>, count: u32, skip: Value| {
        json!({"doc": asm, "pattern": pattern, "seeds": [a, b],
               "how": {"kind": "linear", "spacing": 25.0, "count": count},
               "along": x_axis, "skip": skip})
    };
    // (seed, index) of each copy, in order
    let made_of = |t: &Value| -> Vec<(String, u64)> {
        let mut out: Vec<(String, u64)> = assembled(t)["components"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c.get("pattern").is_some())
            .map(|c| {
                (
                    c["pattern"]["seed"].as_str().unwrap().to_owned(),
                    c["pattern"]["index"].as_u64().unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    };
    let each = |indices: &[u64]| -> Vec<(String, u64)> {
        let mut out: Vec<(String, u64)> = [&a, &b]
            .iter()
            .flat_map(|s| indices.iter().map(|i| ((*s).clone(), *i)))
            .collect();
        out.sort();
        out
    };
    let r = call(&mut e, "assembly.pattern", ask(None, 5, json!([4, 2, 2])));
    let made = r["made"].as_str().unwrap().to_owned();
    assert_eq!(made_of(&r["tree"]), each(&[1, 3]));
    assert_eq!(assembled(&r["tree"])["patterns"][0]["skip"], json!([2, 4]));
    // the third copy where the third place is, as with none skipped
    let seat = |t: &Value, name: &str| {
        component(t, name)["placement"]["translation"][0]
            .as_f64()
            .unwrap()
    };
    let third = assembled(&r["tree"])["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["pattern"]["seed"] == a.as_str() && c["pattern"]["index"] == 3)
        .and_then(|c| c["name"].as_str())
        .unwrap()
        .to_owned();
    assert!((seat(&r["tree"], &third) - seat(&r["tree"], &a) - 75.0).abs() < 1e-6);
    // three instances: the skip past them dropped
    let r = call(
        &mut e,
        "assembly.pattern",
        ask(Some(&made), 3, json!([2, 4])),
    );
    assert_eq!(made_of(&r["tree"]), each(&[1]));
    assert_eq!(assembled(&r["tree"])["patterns"][0]["skip"], json!([2]));
    // every copy skipped: refused, nothing changed
    let why = refused(
        &mut e,
        "assembly.pattern",
        ask(Some(&made), 3, json!([1, 2])),
    );
    assert!(why.contains("Skip fewer instances"), "{why}");
    // saved and opened: the same
    let asm_file = dir.join("Row.vola");
    call(&mut e, "doc.save", json!({"doc": asm, "path": asm_file}));
    let mut other = Engine::new(APART * 2);
    let opened = call(&mut other, "doc.open", json!({"path": asm_file}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut other, doc);
    assert_eq!(assembled(&t)["patterns"][0]["skip"], json!([2]));
    assert_eq!(made_of(&t), each(&[1]));
}

/// A mate on a pattern's copy moves its seed: the third
/// block of a row put on a fixed plate takes the seed down to it, and every
/// copy with it, each still its step past the seed; a mate between the seed
/// and its own copy is refused, saying why; saved and opened, the same.
#[test]
fn a_mate_on_a_patterns_copy_moves_its_seed() {
    let dir = scratch("assembly-pattern-mate");
    let mut parts = Engine::new(0);
    let (plate, _, plate_file) =
        saved_box(&mut parts, &dir, "Plate", -20.0, -20.0, [200.0, 40.0, 10.0]);
    let top = face_at(&parts, plate, [0.0, 0.0, 10.0]);
    let (block, _, block_file) =
        saved_box(&mut parts, &dir, "Block", -5.0, -5.0, [10.0, 10.0, 25.0]);
    let bottom = face_at(&parts, block, [0.0, 0.0, 0.0]);
    let side_face = face_at(&parts, block, [5.0, 0.0, 12.0]);

    let mut e = Engine::new(APART);
    let asm = assembly(&mut e, "Row");
    let (p, _) = insert(&mut e, asm, &plate_file);
    let (seed, t) = insert(&mut e, asm, &block_file);
    let own = assembled(&t)["name"].as_str().unwrap().to_owned();
    // the seed lifted off the plate first
    call(
        &mut e,
        "assembly.move",
        json!({"doc": asm, "component": seed,
               "placement": {"translation": [0.0, 0.0, 40.0], "rotation": [0.0, 0.0, 0.0, 1.0]}}),
    );
    let r = call(
        &mut e,
        "assembly.pattern",
        json!({"doc": asm, "seeds": [seed], "how": {"kind": "linear", "spacing": 30.0, "count": 3},
               "along": {"component": own, "element": "", "datum": "x_axis"}}),
    );
    let made = r["made"].as_str().unwrap().to_owned();
    let row = copies_of(&r["tree"], &made);
    let third = row[1].1.clone();
    assert!(near(row[1].2, [60.0, 0.0, 40.0]), "{:?}", row[1].2);

    // the third block onto the plate: the seed and both copies come down
    let r = mate(
        &mut e,
        asm,
        "coincident",
        side(&p, &top),
        side(&third, &bottom),
    );
    let t = &r["tree"];
    assert_eq!(assembled(t)["mates"][0]["status"]["state"], "ok", "{t}");
    let at = |t: &Value, n: &str| {
        let v = &component(t, n)["placement"]["translation"];
        [0, 1, 2].map(|i| v[i].as_f64().unwrap())
    };
    let s = at(t, &seed);
    assert!((s[2] - 10.0).abs() < 1e-6, "the seed on the plate: {s:?}");
    for (i, _, c) in copies_of(t, &made) {
        let want = [s[0] + 30.0 * i as f64, s[1], s[2]];
        assert!(near(c, want), "copy {i} at {c:?}, wanted {want:?}");
    }
    // between the seed and its own copy: refused
    let params = mate_params(json!({"doc": asm, "spec": {"kind": "coincident",
        "first": side(&seed, &side_face), "second": side(&third, &side_face)}}));
    let why = refused(&mut e, "assembly.mate_create", params);
    assert!(
        why.contains("mate a pattern's copy to a component"),
        "{why}"
    );

    // saved and opened: the mate stands, the copy on the plate
    let file = dir.join("Row.vola");
    call(&mut e, "doc.save", json!({"doc": asm, "path": file}));
    let mut other = Engine::new(APART * 2);
    let opened = call(&mut other, "doc.open", json!({"path": file}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut other, doc);
    assert_eq!(assembled(&t)["mates"][0]["status"]["state"], "ok", "{t}");
    assert!((at(&t, &third)[2] - 10.0).abs() < 1e-6);
}
