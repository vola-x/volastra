//! The Base and Collapse, through the engine's
//! requests as the app sends them: a part's features folded into the Base,
//! every body kept as it was (its lasting id, its name, its looks, its shape
//! and element ids to the letter), reference geometry fixed where it was,
//! one undo step that builds nothing, saved, opened and recovered the same,
//! and every refusal. Generated parts only.

mod common;

use cad_engine::Engine;
use cad_protocol::methods::drawing as pd;
use common::flows::*;
use common::*;
use serde_json::{Value, json};

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

/// The part's bodies as the tree says them: id, name, label, kind,
/// material, finish.
fn tree_bodies(e: &mut Engine, doc: cad_core::ids::DocId) -> Vec<Value> {
    let t = tree(e, doc);
    t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            json!({"id": b["id"], "label": b["label"], "kind": b["kind"],
                   "material": b["material"], "finish": b["finish"]})
        })
        .collect()
}

/// What the geometry tests compare of every body (`part.geometry`).
fn geometry(e: &mut Engine, doc: cad_core::ids::DocId) -> Value {
    let g = call(e, "part.geometry", json!({"doc": doc}));
    g["bodies"].clone()
}

/// Every element id of the part, in order (faces, edges, vertices of each
/// body), as `part.element_ids` gives them for its elements by number.
fn element_ids(e: &mut Engine, doc: cad_core::ids::DocId) -> Vec<Value> {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let (mut f, mut ed, mut v) = (0, 0, 0);
    for b in bodies.iter() {
        f += b.shape.faces.len();
        ed += b.shape.edges.len();
        v += b.shape.vertices.len();
    }
    let mut names = vec![];
    names.extend((1..=f).map(|k| format!("Face{k}")));
    names.extend((1..=ed).map(|k| format!("Edge{k}")));
    names.extend((1..=v).map(|k| format!("Vertex{k}")));
    let r = call(
        e,
        "part.element_ids",
        json!({"doc": doc, "object": "Part", "elements": names}),
    );
    r["ids"].as_array().unwrap().clone()
}

/// A part of several bodies: a box filleted, a box of its own and its
/// mirror image kept apart, a row of three pins (a pattern's copies), a
/// surface, an imported body; materials on some, a name on one, and a
/// plane offset from a face of the filleted box.
fn many_bodies(e: &mut Engine) -> cad_core::ids::DocId {
    let doc = part(e, "Many");
    boss(e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    let r = fillet(e, doc, 40.0, 30.0, 3.0);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let b = boss(e, doc, 60.0, 0.0, 10.0, 10.0, 10.0);
    create(
        e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": b}], "plane": [{"object": "XZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
    );
    let pin = boss(e, doc, 100.0, 0.0, 6.0, 6.0, 4.0);
    create(
        e,
        doc,
        tool_call(
            "feature.linear_pattern",
            json!({"bodies": [{"object": pin}], "direction": [{"object": "X_Axis", "element": ""}]}),
            json!({"spacing": 10.0, "count": 3}),
            json!({"of": "bodies"}),
        ),
    );
    let s = rectangle(e, doc, 0.0, 60.0, 20.0, 10.0);
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": 15.0}, "options": {"end": "blind", "result": "surface", "operation": "add"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.import", "version": 1, "options": {"file": fixture("step/bracket.step")}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    // looks and a name, by each body's state name
    let names: Vec<String> = tree(e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_owned())
        .collect();
    call(
        e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [names[0]], "change": {"set": "look", "value": {"material": "Steel", "finish": "Polished"}}}),
    );
    call(
        e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [names[1]], "change": {"set": "material", "value": "Aluminium"}}),
    );
    call(
        e,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [names[2]], "change": {"set": "label", "value": "Mirrored Box"}}),
    );
    // a plane 5 mm over the filleted box's top
    let top = face_at(e, doc, [20.0, 15.0, 20.0]);
    call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "Part", "element": top}]}, "params": {"offset": 5.0}, "options": {"plane_method": "offset"}}}),
    );
    doc
}

fn collapse(e: &mut Engine, doc: cad_core::ids::DocId) -> Value {
    call(e, "part.collapse", json!({"doc": doc}))
}

/// The made plane's frame, as the tree lists it.
fn made_plane(e: &mut Engine, doc: cad_core::ids::DocId) -> Value {
    let t = tree(e, doc);
    t["part"]["planes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["standard"] != true)
        .cloned()
        .expect("a made plane")
}

/// Every body as it was: its lasting id, label, kind, material and finish;
/// its geometry to the last digit; its element ids. The timeline is the
/// Base and the plane; the plane where it was.
#[test]
fn a_collapse_keeps_every_body_as_it_was() {
    let mut e = Engine::new(0);
    let doc = many_bodies(&mut e);
    let bodies = tree_bodies(&mut e, doc);
    assert_eq!(bodies.len(), 8, "{bodies:#?}");
    let shapes = geometry(&mut e, doc);
    let ids = element_ids(&mut e, doc);
    let plane = made_plane(&mut e, doc);

    let t = collapse(&mut e, doc);
    let rows: Vec<&str> = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["kind"]["kind"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(rows, ["base", "plane"], "{}", t["part"]["features"]);
    assert_eq!(t["part"]["base"], "Base");
    assert_eq!(
        t["part"]["features"][0]["bodies"].as_array().unwrap().len(),
        8
    );
    assert_eq!(tree_bodies(&mut e, doc), bodies);
    assert_eq!(geometry(&mut e, doc), shapes);
    assert_eq!(element_ids(&mut e, doc), ids);
    assert_eq!(made_plane(&mut e, doc), plane);
    // one step, "Collapse"
    assert_eq!(t["undo"][0], "Collapse", "{}", t["undo"]);
}

/// Undo brings every feature back and Redo the Base again, building
/// nothing either way: the results come from the cache.
#[test]
fn undo_and_redo_of_a_collapse_build_nothing() {
    let mut e = Engine::new(0);
    let doc = many_bodies(&mut e);
    let before = state(&mut e, doc);
    collapse(&mut e, doc);
    let after = state(&mut e, doc);
    let built = e.docs[&doc].built_anew;
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(e.docs[&doc].built_anew, built, "an undo built something");
    let undone = state(&mut e, doc);
    assert_eq!(undone["part"], before["part"]);
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(e.docs[&doc].built_anew, built, "a redo built something");
    assert_eq!(state(&mut e, doc)["part"], after["part"]);
}

/// Saved and opened, the same; killed after the collapse and recovered
/// from the journal, the same.
#[test]
fn a_collapsed_part_saves_opens_and_recovers_the_same() {
    let dir = scratch("collapse-files");
    let mut e = Engine::with_options(0, journaled(&dir));
    let doc = many_bodies(&mut e);
    collapse(&mut e, doc);
    let bodies = tree_bodies(&mut e, doc);
    let shapes = geometry(&mut e, doc);
    let ids = element_ids(&mut e, doc);
    let path = dir.join("many.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": path}));
    let mut again = Engine::new(0);
    let opened: cad_core::ids::DocId =
        serde_json::from_value(call(&mut again, "doc.open", json!({"path": path}))["id"].clone())
            .unwrap();
    assert_eq!(tree_bodies(&mut again, opened), bodies);
    assert_eq!(geometry(&mut again, opened), shapes);
    assert_eq!(element_ids(&mut again, opened), ids);
    assert_eq!(again.docs[&opened].built_anew, 0, "opening built something");

    // a fresh engine from the journal: a part collapsed since its save
    let mut e2 = Engine::with_options(0, journaled(&dir));
    let doc2 = many_bodies(&mut e2);
    collapse(&mut e2, doc2);
    let journal = journal_of(&e2, doc2, &dir);
    let want = (
        tree_bodies(&mut e2, doc2),
        geometry(&mut e2, doc2),
        element_ids(&mut e2, doc2),
    );
    drop(e2);
    let (mut back, id) = recovered(&journal, journaled(&dir)).expect("recovered");
    assert_eq!(tree_bodies(&mut back, id), want.0);
    assert_eq!(geometry(&mut back, id), want.1);
    assert_eq!(element_ids(&mut back, id), want.2);
    // and its history: Undo brings the features back
    let t = call(&mut back, "doc.undo", json!({"doc": id}));
    assert!(
        t["part"]["features"].as_array().unwrap().len() > 2,
        "{}",
        t["part"]["features"]
    );
}

/// A feature built on a collapsed body by an edge picked before the
/// collapse, by its id: a fillet builds on it, and a second collapse folds
/// it in too.
#[test]
fn a_feature_on_a_collapsed_body_builds_and_collapses_again() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Again");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    let edge = edge_at(&e, doc, 0.0, 0.0);
    let ids = call(
        &mut e,
        "part.element_ids",
        json!({"doc": doc, "object": "Part", "elements": [edge]}),
    );
    collapse(&mut e, doc);
    let still = call(
        &mut e,
        "part.element_ids",
        json!({"doc": doc, "object": "Part", "elements": [edge]}),
    );
    assert_eq!(still, ids, "the edge's id changed");
    let before = volume(&mut e, doc);
    let r = fillet(&mut e, doc, 0.0, 0.0, 2.0);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert!(volume(&mut e, doc) < before);
    let filleted = geometry(&mut e, doc);
    let bodies = tree_bodies(&mut e, doc);
    let t = collapse(&mut e, doc);
    assert_eq!(t["part"]["features"].as_array().unwrap().len(), 1);
    assert_eq!(geometry(&mut e, doc), filleted);
    assert_eq!(tree_bodies(&mut e, doc), bodies);
}

/// Every refusal, the document unchanged after each.
#[test]
fn collapse_refuses_what_it_cannot_do() {
    let mut e = Engine::new(0);
    let empty = part(&mut e, "Empty");
    let why = refused(&mut e, "part.collapse", json!({"doc": empty}));
    assert!(why.contains("nothing to collapse"), "{why}");

    let doc = part(&mut e, "Refused");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 10.0);
    boss(&mut e, doc, 20.0, 0.0, 10.0, 10.0, 10.0);
    // the bar not at the end
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": "Extrude"}),
    );
    let before = state(&mut e, doc);
    let why = refused(&mut e, "part.collapse", json!({"doc": doc}));
    assert_eq!(why, "Move the rollback bar to the end first");
    assert_eq!(state(&mut e, doc), before);
    call(&mut e, "feature.set_tip", json!({"doc": doc}));

    // a transaction open
    begin(&mut e, doc, "Something");
    let why = refused(&mut e, "part.collapse", json!({"doc": doc}));
    assert_eq!(why, "Finish what you are doing first");
    abort(&mut e, doc);

    // two configurations
    call(
        &mut e,
        "configuration.add",
        json!({"doc": doc, "name": "Other"}),
    );
    let before = state(&mut e, doc);
    let why = refused(&mut e, "part.collapse", json!({"doc": doc}));
    assert_eq!(why, "Delete the other configurations to use Collapse");
    assert_eq!(state(&mut e, doc), before);

    // an assembly
    let asm: cad_core::ids::DocId = serde_json::from_value(
        call(&mut e, "doc.new", json!({"label": "Asm", "assembly": true}))["id"].clone(),
    )
    .unwrap();
    let why = refused(&mut e, "part.collapse", json!({"doc": asm}));
    assert!(why.contains("only works on a part"), "{why}");
}

/// The Base stays first: it is not moved, nothing goes before it, it is
/// not suppressed, and it is not deleted while a feature uses its bodies;
/// the name a row holds is not given to a later feature.
#[test]
fn the_base_stays_first_and_its_names_stay_taken() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "First");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    collapse(&mut e, doc);
    let r = fillet(&mut e, doc, 0.0, 0.0, 2.0);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let fillet_name = r["feature"].as_str().unwrap().to_owned();
    let why = refused(
        &mut e,
        "feature.move",
        json!({"doc": doc, "feature": "Base", "after": fillet_name}),
    );
    assert!(why.contains("always first"), "{why}");
    let why = refused(
        &mut e,
        "feature.move",
        json!({"doc": doc, "feature": fillet_name}),
    );
    assert!(why.contains("Nothing can be placed before"), "{why}");
    let why = refused(
        &mut e,
        "feature.suppress",
        json!({"doc": doc, "features": ["Base"], "suppressed": true}),
    );
    assert!(why.contains("cannot be suppressed"), "{why}");
    let why = refused(
        &mut e,
        "object.delete",
        json!({"doc": doc, "object": "Base"}),
    );
    assert!(why.contains("Delete those features first"), "{why}");
    // the box's extrude was "Extrude": its body keeps the name, and a new
    // extrude is named after it
    let made = boss(&mut e, doc, 60.0, 0.0, 10.0, 10.0, 10.0);
    assert_ne!(made, "Extrude");
    let ids: Vec<String> = tree(&mut e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap().to_owned())
        .collect();
    assert!(ids.contains(&"Extrude".to_owned()), "{ids:?}");
    assert!(ids.contains(&made), "{ids:?}");
}

/// A drawing's references to the part's edges hold through a collapse,
/// each resolving to the same element where it was.
#[test]
fn a_drawings_references_hold_through_a_collapse() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Drawn");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    fillet(&mut e, doc, 40.0, 30.0, 3.0);
    let edge = edge_holding(&e, doc, [0.0, 0.0, 10.0]);
    let face = face_at(&e, doc, [20.0, 15.0, 20.0]);
    let r = call(
        &mut e,
        "drawing.reference.add",
        json!({"doc": doc, "object": "Part", "holder": "D1", "elements": [edge, face]}),
    );
    let refs: Vec<String> = r["refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect();
    let resolve = |e: &mut Engine| -> pd::ResolveResult {
        serde_json::from_value(call(
            e,
            "drawing.reference.resolve",
            json!({"doc": doc, "refs": refs}),
        ))
        .unwrap()
    };
    let here = resolve(&mut e);
    collapse(&mut e, doc);
    let there = resolve(&mut e);
    assert_eq!(here.results.len(), 2);
    for (a, b) in here.results.iter().zip(&there.results) {
        assert_eq!(a.state, b.state);
        assert_eq!(a.element, b.element);
    }
}

/// A plane offset from a face, the face's feature then gone in a collapse:
/// the plane stays where it was, fixed, and a sketch on it still opens.
#[test]
fn a_plane_on_a_face_stays_where_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plane");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    let top = face_at(&e, doc, [20.0, 15.0, 20.0]);
    let p = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "Part", "element": top}]}, "params": {"offset": 7.5}, "options": {"plane_method": "offset"}}}),
    );
    let plane = p["feature"].as_str().unwrap().to_owned();
    let was = made_plane(&mut e, doc);
    collapse(&mut e, doc);
    assert_eq!(made_plane(&mut e, doc), was);
    let status = status_of(&tree(&mut e, doc), &plane);
    assert_eq!(status["state"], "ok", "{status}");
}

/// An assembly whose component is mated by a face of a part open beside
/// it: the part collapsed, the assembly updated, the mate holds and the
/// component stays where it was.
#[test]
fn a_mate_to_a_face_of_the_part_holds_through_a_collapse() {
    let dir = scratch("collapse-mate");
    let mut e = Engine::new(0);
    let plate = part(&mut e, "Plate");
    boss(&mut e, plate, 0.0, 0.0, 100.0, 60.0, 10.0);
    fillet(&mut e, plate, 100.0, 60.0, 4.0);
    let plate_file = dir.join("Plate.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": plate, "path": plate_file}),
    );
    let pin = part(&mut e, "Pin");
    boss(&mut e, pin, 0.0, 0.0, 8.0, 8.0, 30.0);
    let pin_file = dir.join("Pin.vola");
    call(&mut e, "doc.save", json!({"doc": pin, "path": pin_file}));
    call(&mut e, "doc.close", json!({"doc": pin}));

    let asm: cad_core::ids::DocId = serde_json::from_value(
        call(
            &mut e,
            "doc.new",
            json!({"label": "Mount", "assembly": true}),
        )["id"]
            .clone(),
    )
    .unwrap();
    let insert = |e: &mut Engine, file: &std::path::Path, z: f64| -> String {
        call(
            e,
            "assembly.insert",
            json!({"doc": asm, "source": {"path": file},
                   "placement": {"translation": [20.0, 20.0, z], "rotation": [0.0, 0.0, 0.0, 1.0]}}),
        )["made"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let p = insert(&mut e, &plate_file, 0.0);
    let q = insert(&mut e, &pin_file, 40.0);
    // the plate's top and the pin's foot, as the assembly's entities say them
    let face = |e: &mut Engine, comp: &str, z: f64, up: bool| -> String {
        for i in 1..60 {
            let name = format!("Face{i}");
            let r = e.handle(
                "assembly.entities",
                json!({"doc": asm, "refs": [{"component": comp, "element": name}]}),
            );
            let Ok((v, _)) = r else { break };
            let ent = &v["entities"][0];
            let n = ent["normal"][2].as_f64().unwrap_or(0.0);
            if ent["form"] == "plane"
                && (ent["origin"][2].as_f64().unwrap_or(-1.0) - z).abs() < 1e-6
                && (n > 0.5) == up
                && n.abs() > 0.5
            {
                return name;
            }
        }
        panic!("{comp} has no face at {z}");
    };
    let top = face(&mut e, &p, 10.0, true);
    let foot = face(&mut e, &q, 0.0, false);
    let r = call(
        &mut e,
        "assembly.mate_create",
        mate_params(json!({"doc": asm, "spec": {"kind": "coincident",
            "first": {"component": p, "element": top},
            "second": {"component": q, "element": foot}}})),
    );
    let mate = r["made"].as_str().unwrap().to_owned();
    let placed = |t: &Value, name: &str| -> Value {
        t["assembly"]["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()["placement"]
            .clone()
    };
    let mate_state = |t: &Value| -> Value {
        t["assembly"]["mates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == mate)
            .unwrap()["status"]["state"]
            .clone()
    };
    let t = tree(&mut e, asm);
    assert_eq!(mate_state(&t), "ok", "{}", t["assembly"]["mates"]);
    let was = placed(&t, &q);

    collapse(&mut e, plate);
    let t = call(&mut e, "assembly.update", json!({"doc": asm}))["tree"].clone();
    assert_eq!(mate_state(&t), "ok", "{}", t["assembly"]["mates"]);
    assert_eq!(placed(&t, &q), was);
}

/// The store lets go of blobs no step names: a collapse undone and a new
/// step made in its place drops the Base's blobs.
#[test]
fn blobs_no_step_names_are_freed() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Freed");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    boss(&mut e, doc, 60.0, 0.0, 10.0, 10.0, 10.0);
    let empty = e.docs[&doc].imports.held();
    collapse(&mut e, doc);
    let held = e.docs[&doc].imports.held();
    assert!(held > empty, "the blobs are kept: {held}");
    // undone, the blobs stay: Redo needs them
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(e.docs[&doc].imports.held(), held);
    // a new step drops the redo: nothing names them now
    boss(&mut e, doc, 100.0, 0.0, 5.0, 5.0, 5.0);
    assert_eq!(e.docs[&doc].imports.held(), empty);
}

/// A sheet metal body becomes a plain solid at a collapse (decision 5): the
/// same shape and name, no sheet record; Undo makes it a sheet again.
#[test]
fn a_sheet_metal_body_becomes_a_plain_solid() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sheet");
    let s = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            line([0.0, 0.0], [60.0, 0.0]),
            line([60.0, 0.0], [60.0, 40.0]),
        ],
    );
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.base_flange", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"sheet_thickness": 2.0, "radius": 3.0, "k": 0.4, "depth": 30.0}, "options": {"sheet_side": "one"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
    let body = tree(&mut e, doc)["part"]["bodies"][0].clone();
    assert_eq!(body["sheet"]["bends"], 1);
    let shapes = geometry(&mut e, doc);
    let t = collapse(&mut e, doc);
    let now = &t["part"]["bodies"][0];
    assert!(now.get("sheet").is_none_or(Value::is_null), "{now}");
    assert_eq!(now["kind"], "solid");
    assert_eq!(now["label"], body["label"]);
    assert_eq!(now["id"], body["id"]);
    assert_eq!(geometry(&mut e, doc), shapes);
    let t = call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(t["part"]["bodies"][0]["sheet"]["bends"], 1);
}

/// A sketch and a plane on a face of a body the Base keeps build, in
/// Features mode after a collapse: what reads the model finds the body
/// where the Base holds it.
#[test]
fn a_sketch_and_a_plane_on_a_collapsed_body_build() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "On it");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 30.0, 20.0);
    collapse(&mut e, doc);
    let top = face_at(&e, doc, [20.0, 15.0, 20.0]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "Part", "element": top}]}, "params": {"offset": 5.0}, "options": {"plane_method": "offset"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let s = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": "Part", "element": top}}),
    );
    let sketch = s["sketch"].as_str().unwrap().to_owned();
    let t = tree(&mut e, doc);
    assert_eq!(
        status_of(&t, &sketch)["state"],
        "ok",
        "{}",
        status_of(&t, &sketch)
    );
    assert!(
        (s["placement"]["origin"][2].as_f64().unwrap() - 20.0).abs() < 1e-9,
        "{s}"
    );
}
