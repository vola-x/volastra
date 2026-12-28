//! Rigid sub-assemblies through the protocol: an assembly
//! used as one component of another, in an engine of its own as the app runs
//! them. To the assembly using it, it is one body whose faces are its parts' as
//! they sit in it; a change to anything inside, at any depth, saved or live,
//! reaches every level; and an export keeps the nesting.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Engine numbers apart, as the pool numbers its engines.
const APART: u32 = 100_000;

/// A part left open: its sketch and feature to edit it by, and its file.
struct Part {
    doc: DocId,
    sketch: String,
    feature: String,
    file: PathBuf,
}

/// A box from the origin, saved and left open.
fn boxed(e: &mut Engine, dir: &Path, label: &str, size: [f64; 3]) -> Part {
    let doc = part(e, label);
    let sketch = rectangle(e, doc, 0.0, 0.0, size[0], size[1]);
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": extruded(&sketch, size[2])}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let file = dir.join(format!("{label}.vola"));
    call(e, "doc.save", json!({"doc": doc, "path": file}));
    Part {
        doc,
        sketch,
        feature: r["feature"].as_str().unwrap().to_owned(),
        file,
    }
}

fn extruded(sketch: &str, depth: f64) -> Value {
    json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": depth}, "options": {"end": "blind", "operation": "add", "merge": false}})
}

/// The box `depth` thick now, not saved.
fn thicken(e: &mut Engine, p: &Part, depth: f64) {
    let r = update(e, p.doc, &p.feature, extruded(&p.sketch, depth));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
}

fn assembly(e: &mut Engine, label: &str) -> DocId {
    let v = call(e, "doc.new", json!({"label": label, "assembly": true}));
    serde_json::from_value(v["id"].clone()).unwrap()
}

fn at(t: [f64; 3]) -> Value {
    json!({"translation": t, "rotation": [0.0, 0.0, 0.0, 1.0]})
}

/// `degrees` about Z, then `t`.
fn turned(t: [f64; 3], degrees: f64) -> Value {
    let a = degrees.to_radians() / 2.0;
    json!({"translation": t, "rotation": [0.0, 0.0, a.sin(), a.cos()]})
}

fn insert(e: &mut Engine, doc: DocId, file: &Path, placement: Option<Value>) -> (String, Value) {
    let mut p = json!({"doc": doc, "source": {"path": file}});
    if let Some(placement) = placement {
        p["placement"] = placement;
    }
    let r = call(e, "assembly.insert", p);
    (r["made"].as_str().unwrap().to_owned(), r["tree"].clone())
}

fn comp<'a>(t: &'a Value, name: &str) -> &'a Value {
    t["assembly"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {t}"))
}

fn inner_labels(c: &Value) -> Vec<String> {
    c["sub"]
        .as_array()
        .unwrap_or_else(|| panic!("{c} is no sub-assembly"))
        .iter()
        .map(|i| i["label"].as_str().unwrap().to_owned())
        .collect()
}

fn entity(e: &mut Engine, doc: DocId, component: &str, element: &str) -> Option<Value> {
    let r = e.handle(
        "assembly.entities",
        json!({"doc": doc, "refs": [{"component": component, "element": element}]}),
    );
    r.ok()
        .map(|(v, _)| v["entities"][0].clone())
        .filter(|v| !v.is_null())
}

/// The face of `component` at height `z`, in its own frame, looking up or
/// down: found as a user finds it, never by number.
fn plane(e: &mut Engine, doc: DocId, component: &str, z: f64, up: bool) -> String {
    for i in 1..500 {
        let name = format!("Face{i}");
        let Some(f) = entity(e, doc, component, &name) else {
            break;
        };
        if f["form"] == "plane"
            && (f["origin"][2].as_f64().unwrap() - z).abs() < 1e-6
            && (f["normal"][2].as_f64().unwrap() > 0.5) == up
            && f["normal"][2].as_f64().unwrap().abs() > 0.5
        {
            return name;
        }
    }
    panic!("{component} has no plane at {z}")
}

fn coincident(
    e: &mut Engine,
    doc: DocId,
    first: (&str, &str),
    second: (&str, &str),
    extra: Value,
) -> (String, Value) {
    let mut spec = json!({
        "kind": "coincident",
        "first": {"component": first.0, "element": first.1},
        "second": {"component": second.0, "element": second.1},
    });
    if let Value::Object(more) = extra {
        for (k, v) in more {
            spec[k] = v;
        }
    }
    let r = call(
        e,
        "assembly.mate_create",
        mate_params(json!({"doc": doc, "spec": spec})),
    );
    (r["made"].as_str().unwrap().to_owned(), r["tree"].clone())
}

/// A sub-assembly on a test's bench: a plate 40 x 40 x 10 and a block
/// 10 x 10 x 20 standing on it at (5, 5), held there by a mate: 30 tall.
/// Its parts are in `parts`, open; it is saved and closed.
struct Bench {
    dir: PathBuf,
    parts: Engine,
    plate: Part,
    block: Part,
    sub: PathBuf,
    /// What `sub` calls its block.
    sub_block: String,
}

fn bench(name: &str) -> Bench {
    let dir = scratch(name);
    let mut parts = Engine::new(0);
    let plate = boxed(&mut parts, &dir, "Plate", [40.0, 40.0, 10.0]);
    let block = boxed(&mut parts, &dir, "Block", [10.0, 10.0, 20.0]);
    let mut e = Engine::new(APART * 3);
    let sub = assembly(&mut e, "Sub");
    let (sub_plate, _) = insert(&mut e, sub, &plate.file, None);
    let (sub_block, _) = insert(&mut e, sub, &block.file, Some(at([5.0, 5.0, 50.0])));
    let top = plane(&mut e, sub, &sub_plate, 10.0, true);
    let foot = plane(&mut e, sub, &sub_block, 0.0, false);
    let (_, t) = coincident(
        &mut e,
        sub,
        (&sub_plate, &top),
        (&sub_block, &foot),
        json!({}),
    );
    assert_near(&comp(&t, &sub_block)["placement"]["translation"][2], 10.0);
    let file = dir.join("Sub.vola");
    call(&mut e, "doc.save", json!({"doc": sub, "path": file}));
    Bench {
        dir,
        parts,
        plate,
        block,
        sub: file,
        sub_block,
    }
}

fn box_of(e: &mut Engine, doc: DocId, component: &str) -> [[f64; 3]; 2] {
    bounds(&shape(e, doc, component, "result"))
}

fn z_of(t: &Value, name: &str) -> f64 {
    comp(t, name)["placement"]["translation"][2]
        .as_f64()
        .unwrap()
}

/// A number come out of a solve: never to the last bit.
#[track_caller]
fn assert_near(got: &Value, want: f64) {
    let at = got
        .as_f64()
        .unwrap_or_else(|| panic!("not a number: {got}"));
    assert!((at - want).abs() < 1e-6, "{at}, wanted {want}");
}

fn close_to(got: [[f64; 3]; 2], want: [[f64; 3]; 2]) {
    for (a, b) in got.iter().flatten().zip(want.iter().flatten()) {
        assert!((a - b).abs() < 1e-3, "{got:?}, wanted {want:?}");
    }
}

// ------------------------------------------------------------- one body

/// A saved assembly goes in by its file: one component, named for it, what is
/// in it listed, its bodies as they sit in it in its own frame.
#[test]
fn a_saved_assembly_goes_in_as_one_component() {
    let b = bench("sub-goes-in");
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, t) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 100.0])));
    let c = comp(&t, &name);
    assert_eq!(c["label"], "Sub");
    assert_eq!(c["instance"], 1);
    assert_eq!(c["part"]["path"], json!(b.sub));
    assert_eq!(c["fixed"], true, "the first is fixed");
    assert_eq!(inner_labels(c), ["Plate", "Block"]);
    assert_near(&c["sub"][1]["placement"]["translation"][2], 10.0);
    assert_eq!(c["sub"][1]["bodies"], 1);
    // its own frame: the view places it, one mesh for every instance
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 30.0]],
    );
}

/// Rigid: to the solver a sub-assembly is one body of six freedoms, however
/// many components and freedoms it has inside. Two uses are two bodies.
#[test]
fn a_sub_assembly_counts_as_one_body() {
    let mut b = bench("sub-one-body");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    insert(&mut e, top, &base.file, None);
    let (one, _) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 50.0])));
    let (two, t) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 90.0])));
    assert_eq!(comp(&t, &one)["dof"], 6);
    assert_eq!(comp(&t, &two)["dof"], 6);
    assert_eq!(comp(&t, &two)["instance"], 2);
    assert_eq!(t["assembly"]["definition"]["state"], "under");
    assert_eq!(t["assembly"]["definition"]["dof"], 12);
    // each where it was put: one moved, the other stays
    let r = call(
        &mut e,
        "assembly.move",
        json!({"doc": top, "component": two, "placement": at([60.0, 0.0, 90.0])}),
    );
    assert_near(&comp(&r["tree"], &two)["placement"]["translation"][0], 60.0);
    assert_near(&comp(&r["tree"], &one)["placement"]["translation"][0], 0.0);
}

/// A mate takes a face of a part inside, where it sits there: the block's top,
/// 30 up in the sub-assembly, lands on the base's top at 5, so the sub-assembly
/// sits at -25, and takes nothing of the sub-assembly's own freedom inside.
#[test]
fn a_mate_takes_a_face_inside_as_it_sits_there() {
    let mut b = bench("sub-mate");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (base_c, _) = insert(&mut e, top, &base.file, None);
    let (sub_c, _) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 50.0])));
    let face = plane(&mut e, top, &sub_c, 30.0, true);
    let deck = plane(&mut e, top, &base_c, 5.0, true);
    let (_, t) = coincident(
        &mut e,
        top,
        (&base_c, &deck),
        (&sub_c, &face),
        json!({"align": "aligned"}),
    );
    assert!((z_of(&t, &sub_c) - -25.0).abs() < 1e-6, "{t}");
    assert_eq!(comp(&t, &sub_c)["dof"], 3, "on a plane: three left");
    // what is inside did not move for it
    assert_near(
        &comp(&t, &sub_c)["sub"][1]["placement"]["translation"][2],
        10.0,
    );
}

/// Sub-assemblies inside sub-assemblies: each level's placement composes, and
/// each level lists what is in it.
#[test]
fn levels_compose() {
    let b = bench("sub-levels");
    let mut mid_engine = Engine::new(APART * 2);
    let mid = assembly(&mut mid_engine, "Mid");
    insert(&mut mid_engine, mid, &b.sub, Some(at([0.0, 0.0, 7.0])));
    let mid_file = b.dir.join("Mid.vola");
    call(
        &mut mid_engine,
        "doc.save",
        json!({"doc": mid, "path": mid_file}),
    );
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, t) = insert(&mut e, top, &mid_file, None);
    let c = comp(&t, &name);
    assert_eq!(inner_labels(c), ["Sub"]);
    assert_eq!(inner_labels(&c["sub"][0]), ["Plate", "Block"]);
    assert_eq!(c["sub"][0]["bodies"], 2);
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 7.0], [40.0, 40.0, 37.0]],
    );
    let face = plane(&mut e, top, &name, 37.0, true);
    assert!(face.starts_with("Face"));
}

/// An assembly with nothing in it yet goes in, shows nothing and mates by its
/// planes; there is nothing to export.
#[test]
fn an_empty_sub_assembly_goes_in() {
    let dir = scratch("sub-empty");
    let mut other = Engine::new(APART * 2);
    let empty = assembly(&mut other, "Empty");
    let file = dir.join("Empty.vola");
    call(&mut other, "doc.save", json!({"doc": empty, "path": file}));
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, t) = insert(&mut e, top, &file, None);
    assert_eq!(inner_labels(comp(&t, &name)), Vec::<String>::new());
    let r = refused(
        &mut e,
        "part.export",
        json!({"doc": top, "path": dir.join("Out.step"), "format": "step"}),
    );
    assert_eq!(r, "The assembly does not have any components to export yet");
}

// ---------------------------------------------------------- changes reach

/// Inside changed and saved: what uses it follows at its next update. Its
/// inner mate still holds, the mate on it is found again, and only what moved
/// is a new version: nothing else is read or meshed again.
#[test]
fn a_saved_change_inside_reaches_what_uses_it() {
    let mut b = bench("sub-saved-change");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (base_c, _) = insert(&mut e, top, &base.file, None);
    let (sub_c, _) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 50.0])));
    let face = plane(&mut e, top, &sub_c, 30.0, true);
    let deck = plane(&mut e, top, &base_c, 5.0, true);
    let (mate, _) = coincident(
        &mut e,
        top,
        (&base_c, &deck),
        (&sub_c, &face),
        json!({"align": "aligned"}),
    );
    let saved = b.dir.join("Top.vola");
    call(&mut e, "doc.save", json!({"doc": top, "path": saved}));
    let held = |e: &mut Engine, top, sub: &Path| {
        call(e, "assembly.part_held", json!({"doc": top, "path": sub}))["versions"].clone()
    };
    let before = held(&mut e, top, &b.sub);
    assert_eq!(before.as_array().unwrap().len(), 2);

    // the block slid along the plate in the sub-assembly's own tab, and saved
    let mut own = Engine::new(APART * 3);
    let opened = call(&mut own, "doc.open", json!({"path": b.sub}));
    let sub: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    call(
        &mut own,
        "assembly.move",
        json!({"doc": sub, "component": b.sub_block, "placement": at([20.0, 5.0, 10.0])}),
    );
    call(&mut own, "doc.save", json!({"doc": sub, "path": b.sub}));

    let r = call(&mut e, "assembly.update", json!({"doc": top}));
    let t = &r["tree"];
    assert_near(
        &comp(t, &sub_c)["sub"][1]["placement"]["translation"][0],
        20.0,
    );
    close_to(
        box_of(&mut e, top, &sub_c),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 30.0]],
    );
    let after = held(&mut e, top, &b.sub);
    assert_eq!(after[0], before[0], "the plate did not move");
    assert_ne!(after[1], before[1], "the block did");
    assert_eq!(t["modified"], false, "nothing the user did here");
    assert_eq!(
        t["assembly"]["mates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == mate.as_str())
            .unwrap()["status"]["state"],
        "ok"
    );
}

/// A part edited and saved two levels down, with no assembly open: the plate
/// thicker, so the block on it rises by its mate and everything above follows.
#[test]
fn a_saved_part_change_reaches_every_level() {
    let mut b = bench("sub-part-change");
    let mut mid_engine = Engine::new(APART * 2);
    let mid = assembly(&mut mid_engine, "Mid");
    insert(&mut mid_engine, mid, &b.sub, None);
    let mid_file = b.dir.join("Mid.vola");
    call(
        &mut mid_engine,
        "doc.save",
        json!({"doc": mid, "path": mid_file}),
    );
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, _) = insert(&mut e, top, &mid_file, None);
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 30.0]],
    );
    let saved = b.dir.join("Top.vola");
    call(&mut e, "doc.save", json!({"doc": top, "path": saved}));
    let bytes = |p: &Path| std::fs::read(p).unwrap();
    let (sub_was, mid_was) = (bytes(&b.sub), bytes(&mid_file));

    thicken(&mut b.parts, &b.plate, 15.0);
    call(&mut b.parts, "doc.save", json!({"doc": b.plate.doc}));

    let r = call(&mut e, "assembly.update", json!({"doc": top}));
    assert_eq!(r["tree"]["modified"], false);
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 35.0]],
    );
    // read and solved here: the sub-assembly's files are its own to save
    assert_eq!(bytes(&b.sub), sub_was, "the file below is not written");
    assert_eq!(bytes(&mid_file), mid_was, "nor the one between");
    // where the block is inside says so too
    let inner = &comp(&r["tree"], &name)["sub"][0]["sub"][1];
    assert_near(&inner["placement"]["translation"][2], 15.0);
}

/// What the app does when something changes in its own tab: asks what is held,
/// asks its engine for the rest, hands it over, updates. How many bodies came
/// with bytes, and the tree after.
fn follow(
    from: &mut Engine,
    source: DocId,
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
            json!({"doc": source, "have": held["versions"]}),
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

/// A part open in its own engine, the sub-assembly using it closed: its unsaved
/// edit goes to the assembly at the top, which holds it at the level that uses
/// it. Its tab closed unsaved, the file's shape comes back.
#[test]
fn a_part_edited_live_reaches_through_a_closed_sub_assembly() {
    let mut b = bench("sub-live-part");
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, _) = insert(&mut e, top, &b.sub, None);
    let saved = b.dir.join("Top.vola");
    call(&mut e, "doc.save", json!({"doc": top, "path": saved}));

    thicken(&mut b.parts, &b.plate, 15.0);
    let file = b.plate.file.clone();
    let (sent, t) = follow(&mut b.parts, b.plate.doc, &mut e, top, &file);
    assert_eq!(sent, 1, "the one body it did not hold");
    assert_eq!(t["modified"], false);
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 35.0]],
    );
    assert_near(
        &comp(&t, &name)["sub"][1]["placement"]["translation"][2],
        15.0,
    );
    // nothing new: nothing sent
    let (sent, _) = follow(&mut b.parts, b.plate.doc, &mut e, top, &file);
    assert_eq!(sent, 0, "it holds that version already");

    // closed without saving: the file's plate again
    call(
        &mut e,
        "assembly.part_closed",
        json!({"doc": top, "path": file}),
    );
    call(&mut e, "assembly.update", json!({"doc": top}));
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 30.0]],
    );
}

/// A sub-assembly open in a tab of its own, in its own engine: what it does
/// unsaved goes over as a part's would, a body that did not move without bytes;
/// its tab closed unsaved, its file speaks again.
#[test]
fn a_sub_assembly_edited_live_reaches_what_uses_it() {
    let b = bench("sub-live-sub");
    let mut own = Engine::new(APART * 3);
    let opened = call(&mut own, "doc.open", json!({"path": b.sub}));
    let sub: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    // going in while open: its result over first, then in by its file
    let (sent, _) = follow(&mut own, sub, &mut e, top, &b.sub);
    assert_eq!(sent, 2);
    let (name, t) = insert(&mut e, top, &b.sub, None);
    assert_eq!(inner_labels(comp(&t, &name)), ["Plate", "Block"]);

    call(
        &mut own,
        "assembly.move",
        json!({"doc": sub, "component": b.sub_block, "placement": at([25.0, 5.0, 10.0])}),
    );
    let (sent, t) = follow(&mut own, sub, &mut e, top, &b.sub);
    assert_eq!(sent, 1, "the block moved, the plate did not");
    assert_near(
        &comp(&t, &name)["sub"][1]["placement"]["translation"][0],
        25.0,
    );
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 30.0]],
    );

    // the block off the plate's edge, unsaved, then its tab closed
    call(
        &mut own,
        "assembly.move",
        json!({"doc": sub, "component": b.sub_block, "placement": at([90.0, 5.0, 10.0])}),
    );
    let (_, t) = follow(&mut own, sub, &mut e, top, &b.sub);
    assert_near(
        &comp(&t, &name)["sub"][1]["placement"]["translation"][0],
        90.0,
    );
    call(
        &mut e,
        "assembly.part_closed",
        json!({"doc": top, "path": b.sub}),
    );
    let r = call(&mut e, "assembly.update", json!({"doc": top}));
    assert_near(
        &comp(&r["tree"], &name)["sub"][1]["placement"]["translation"][0],
        5.0,
    );
}

/// All in one engine, as a caller without engines apart has it: an open
/// sub-assembly speaks for itself, unsaved.
#[test]
fn a_sub_assembly_open_in_the_same_engine_speaks_for_itself() {
    let dir = scratch("sub-same-engine");
    let mut e = Engine::new(0);
    let plate = boxed(&mut e, &dir, "Plate", [40.0, 40.0, 10.0]);
    let sub = assembly(&mut e, "Sub");
    let (inside, _) = insert(&mut e, sub, &plate.file, None);
    let file = dir.join("Sub.vola");
    call(&mut e, "doc.save", json!({"doc": sub, "path": file}));
    let top = assembly(&mut e, "Top");
    let r = call(
        &mut e,
        "assembly.insert",
        json!({"doc": top, "source": {"part": sub}}),
    );
    let name = r["made"].as_str().unwrap().to_owned();
    assert_eq!(inner_labels(comp(&r["tree"], &name)), ["Plate"]);

    call(
        &mut e,
        "assembly.fix",
        json!({"doc": sub, "components": [inside], "fixed": false}),
    );
    call(
        &mut e,
        "assembly.move",
        json!({"doc": sub, "component": inside, "placement": at([3.0, 0.0, 0.0])}),
    );
    call(&mut e, "assembly.update", json!({"doc": top}));
    close_to(
        box_of(&mut e, top, &name),
        [[3.0, 0.0, 0.0], [43.0, 40.0, 10.0]],
    );
}

/// One part used both directly and inside a sub-assembly: an edit to it reaches
/// both, once.
#[test]
fn a_part_used_at_two_levels_follows_at_both() {
    let mut b = bench("sub-two-levels");
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (plate_c, _) = insert(&mut e, top, &b.plate.file, None);
    let (sub_c, _) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 50.0])));
    thicken(&mut b.parts, &b.plate, 15.0);
    let file = b.plate.file.clone();
    let (sent, _) = follow(&mut b.parts, b.plate.doc, &mut e, top, &file);
    assert_eq!(sent, 1);
    close_to(
        box_of(&mut e, top, &plate_c),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 15.0]],
    );
    close_to(
        box_of(&mut e, top, &sub_c),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 35.0]],
    );
}

// --------------------------------------------------------- mates through it

/// One part placed twice inside: two bodies, each its own. A mate on the second
/// keeps to it though the numbers shift when the first goes.
#[test]
fn a_mate_keeps_to_the_body_it_took_when_the_numbers_shift() {
    let mut b = bench("sub-numbers");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut own = Engine::new(APART * 3);
    let twins = assembly(&mut own, "Twins");
    let (first, _) = insert(&mut own, twins, &b.block.file, None);
    let (second, _) = insert(&mut own, twins, &b.block.file, Some(at([50.0, 0.0, 7.0])));
    let file = b.dir.join("Twins.vola");
    call(&mut own, "doc.save", json!({"doc": twins, "path": file}));

    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (base_c, _) = insert(&mut e, top, &base.file, None);
    let (sub_c, _) = insert(&mut e, top, &file, Some(at([0.0, 0.0, 50.0])));
    // the second's top, at 27 in the sub-assembly: seven faces on from the first's
    let face = plane(&mut e, top, &sub_c, 27.0, true);
    let number: u32 = face.trim_start_matches("Face").parse().unwrap();
    assert!(number > 6, "{face}");
    let deck = plane(&mut e, top, &base_c, 5.0, true);
    let (mate, t) = coincident(
        &mut e,
        top,
        (&base_c, &deck),
        (&sub_c, &face),
        json!({"align": "aligned"}),
    );
    assert!((z_of(&t, &sub_c) - -22.0).abs() < 1e-6, "{t}");

    // the first taken out of the sub-assembly and saved
    call(
        &mut own,
        "object.delete",
        json!({"doc": twins, "object": first}),
    );
    call(&mut own, "doc.save", json!({"doc": twins, "path": file}));
    let r = call(&mut e, "assembly.update", json!({"doc": top}));
    let t = &r["tree"];
    let m = t["assembly"]["mates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == mate.as_str())
        .unwrap();
    assert_eq!(m["status"]["state"], "ok", "{m}");
    let now: u32 = m["second"]["element"]
        .as_str()
        .unwrap()
        .trim_start_matches("Face")
        .parse()
        .unwrap();
    assert!(now <= 6, "its number shifted with the first gone: {m}");
    assert!((z_of(t, &sub_c) - -22.0).abs() < 1e-6, "and held: {t}");
    assert_eq!(inner_labels(comp(t, &sub_c)), ["Block"]);
    assert_eq!(comp(t, &sub_c)["sub"][0]["name"], second.as_str());
}

/// What a mate took gone from inside: the mate says so and takes no other, and
/// it holds again when the part comes back.
#[test]
fn a_mate_on_a_part_gone_from_inside_says_so() {
    let mut b = bench("sub-gone");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (base_c, _) = insert(&mut e, top, &base.file, None);
    let (sub_c, _) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 50.0])));
    let face = plane(&mut e, top, &sub_c, 30.0, true);
    let deck = plane(&mut e, top, &base_c, 5.0, true);
    let (mate, _) = coincident(
        &mut e,
        top,
        (&base_c, &deck),
        (&sub_c, &face),
        json!({"align": "aligned"}),
    );
    let of = |t: &Value| {
        t["assembly"]["mates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == mate.as_str())
            .unwrap()
            .clone()
    };

    let mut own = Engine::new(APART * 3);
    let opened = call(&mut own, "doc.open", json!({"path": b.sub}));
    let sub: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    call(
        &mut own,
        "object.delete",
        json!({"doc": sub, "object": b.sub_block}),
    );
    call(&mut own, "doc.save", json!({"doc": sub, "path": b.sub}));
    let r = call(&mut e, "assembly.update", json!({"doc": top}));
    let m = of(&r["tree"]);
    assert_eq!(m["status"]["state"], "broken", "{m}");
    assert_eq!(
        english(&m["status"]["message"]),
        "the mated geometry no longer exists"
    );
    assert_eq!(inner_labels(comp(&r["tree"], &sub_c)), ["Plate"]);

    call(&mut own, "doc.undo", json!({"doc": sub}));
    call(&mut own, "doc.save", json!({"doc": sub, "path": b.sub}));
    let r = call(&mut e, "assembly.update", json!({"doc": top}));
    assert_eq!(of(&r["tree"])["status"]["state"], "ok");
    assert_eq!(inner_labels(comp(&r["tree"], &sub_c)), ["Plate", "Block"]);
}

/// The same through a level between: two parts made alike have alike ids, and
/// the one left inside the middle level is still not the one the mate took.
#[test]
fn a_mate_on_a_part_gone_two_levels_down_says_so() {
    let mut b = bench("sub-gone-deep");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut mid_engine = Engine::new(APART * 2);
    let mid = assembly(&mut mid_engine, "Mid");
    insert(&mut mid_engine, mid, &b.sub, None);
    let mid_file = b.dir.join("Mid.vola");
    call(
        &mut mid_engine,
        "doc.save",
        json!({"doc": mid, "path": mid_file}),
    );
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (base_c, _) = insert(&mut e, top, &base.file, None);
    let (mid_c, _) = insert(&mut e, top, &mid_file, Some(at([0.0, 0.0, 50.0])));
    let face = plane(&mut e, top, &mid_c, 30.0, true);
    let deck = plane(&mut e, top, &base_c, 5.0, true);
    let (mate, _) = coincident(
        &mut e,
        top,
        (&base_c, &deck),
        (&mid_c, &face),
        json!({"align": "aligned"}),
    );
    let mut own = Engine::new(APART * 3);
    let opened = call(&mut own, "doc.open", json!({"path": b.sub}));
    let sub: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    call(
        &mut own,
        "object.delete",
        json!({"doc": sub, "object": b.sub_block}),
    );
    call(&mut own, "doc.save", json!({"doc": sub, "path": b.sub}));
    let r = call(&mut e, "assembly.update", json!({"doc": top}));
    let m = r["tree"]["assembly"]["mates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == mate.as_str())
        .unwrap();
    assert_eq!(m["status"]["state"], "broken", "{m}");
}

/// Insert, undo, redo: one step each, the sub-assembly back as it was.
#[test]
fn inserting_one_is_one_undo_step() {
    let b = bench("sub-undo");
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, _) = insert(&mut e, top, &b.sub, None);
    assert_eq!(tree(&mut e, top)["undo"], json!(["Insert Sub"]));
    call(&mut e, "doc.undo", json!({"doc": top}));
    assert!(
        tree(&mut e, top)["assembly"]["components"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    call(&mut e, "doc.redo", json!({"doc": top}));
    let t = tree(&mut e, top);
    assert_eq!(inner_labels(comp(&t, &name)), ["Plate", "Block"]);
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 30.0]],
    );
}

/// `assembly.replace` points a component at another sub-assembly.
#[test]
fn a_component_is_pointed_at_another_sub_assembly() {
    let mut b = bench("sub-replace");
    let other_part = boxed(&mut b.parts, &b.dir, "Other", [8.0, 8.0, 8.0]);
    let mut own = Engine::new(APART * 2);
    let other = assembly(&mut own, "OtherSub");
    insert(&mut own, other, &other_part.file, None);
    let file = b.dir.join("OtherSub.vola");
    call(&mut own, "doc.save", json!({"doc": other, "path": file}));
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, _) = insert(&mut e, top, &b.sub, None);
    let r = call(
        &mut e,
        "assembly.replace",
        json!({"doc": top, "components": [name], "source": {"path": file}}),
    );
    assert_eq!(inner_labels(comp(&r["tree"], &name)), ["Other"]);
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 0.0], [8.0, 8.0, 8.0]],
    );
}

// ---------------------------------------------------------------- its file

/// Saved and opened in a fresh engine: all of it back, read from the files, the
/// mate through it holding, nothing made unsaved.
#[test]
fn saved_and_opened_it_is_as_it_was() {
    let mut b = bench("sub-reopen");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (base_c, _) = insert(&mut e, top, &base.file, None);
    let (sub_c, _) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 50.0])));
    let face = plane(&mut e, top, &sub_c, 30.0, true);
    let deck = plane(&mut e, top, &base_c, 5.0, true);
    coincident(
        &mut e,
        top,
        (&base_c, &deck),
        (&sub_c, &face),
        json!({"align": "aligned"}),
    );
    let file = b.dir.join("Top.vola");
    call(&mut e, "doc.save", json!({"doc": top, "path": file}));
    let was = tree(&mut e, top);

    let mut fresh = Engine::new(APART * 2);
    let opened = call(&mut fresh, "doc.open", json!({"path": file}));
    let again: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut fresh, again);
    assert_eq!(t["modified"], false);
    assert_eq!(t["assembly"]["components"], was["assembly"]["components"]);
    assert_eq!(t["assembly"]["mates"], was["assembly"]["mates"]);
    close_to(
        box_of(&mut fresh, again, &sub_c),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 30.0]],
    );
    // and it still takes changes from below
    thicken(&mut b.parts, &b.plate, 15.0);
    call(&mut b.parts, "doc.save", json!({"doc": b.plate.doc}));
    let r = call(&mut fresh, "assembly.update", json!({"doc": again}));
    assert!(
        (z_of(&r["tree"], &sub_c) - -30.0).abs() < 1e-6,
        "the block's top is 5 higher in it now, so it sits 5 lower: {}",
        r["tree"]
    );
}

/// A part inside gone from disk: the sub-assembly stays, what is left of it
/// shows, the row inside says missing, and an export says what it left out.
#[test]
fn a_part_missing_inside_leaves_the_rest() {
    let b = bench("sub-missing");
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    insert(&mut e, top, &b.sub, None);
    let file = b.dir.join("Top.vola");
    call(&mut e, "doc.save", json!({"doc": top, "path": file}));
    std::fs::remove_file(&b.block.file).unwrap();

    let mut fresh = Engine::new(APART * 2);
    let opened = call(&mut fresh, "doc.open", json!({"path": file}));
    let again: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut fresh, again);
    let c = &t["assembly"]["components"][0];
    assert!(c["part"]["missing"].is_null(), "it is there itself: {c}");
    assert_eq!(c["sub"][1]["label"], "Block");
    assert_eq!(c["sub"][1]["part"]["missing"], true);
    assert_eq!(c["sub"][1]["bodies"], 0);
    let name = c["name"].as_str().unwrap().to_owned();
    close_to(
        box_of(&mut fresh, again, &name),
        [[0.0, 0.0, 0.0], [40.0, 40.0, 10.0]],
    );
    let out = b.dir.join("Top.step");
    let r = call(
        &mut fresh,
        "part.export",
        json!({"doc": again, "path": out, "format": "step"}),
    );
    assert_eq!(r["bodies"], 1);
    assert_eq!(r["skipped"], json!(["Block<1>"]));
}

/// A sub-assembly's own file gone: the component is missing as a part's is.
#[test]
fn a_sub_assembly_missing_is_missing() {
    let b = bench("sub-file-missing");
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    insert(&mut e, top, &b.sub, None);
    let file = b.dir.join("Top.vola");
    call(&mut e, "doc.save", json!({"doc": top, "path": file}));
    std::fs::remove_file(&b.sub).unwrap();
    let mut fresh = Engine::new(APART * 2);
    let opened = call(&mut fresh, "doc.open", json!({"path": file}));
    let again: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut fresh, again);
    let c = &t["assembly"]["components"][0];
    assert_eq!(c["part"]["missing"], true);
    assert!(c["sub"].is_null());
}

// ------------------------------------------------------------------ loops

/// An assembly never goes inside itself, directly or through what it uses, by
/// its tab or its file.
#[test]
fn an_assembly_does_not_go_inside_itself() {
    let b = bench("sub-loop");
    let mut e = Engine::new(0);
    let top = assembly(&mut e, "Top");
    let (_, _) = insert(&mut e, top, &b.sub, None);
    let file = b.dir.join("Top.vola");
    call(&mut e, "doc.save", json!({"doc": top, "path": file}));
    let said = "An assembly cannot contain itself";
    assert_eq!(
        refused(
            &mut e,
            "assembly.insert",
            json!({"doc": top, "source": {"part": top}})
        ),
        said
    );
    assert_eq!(
        refused(
            &mut e,
            "assembly.insert",
            json!({"doc": top, "source": {"path": file}})
        ),
        said
    );
    // the sub-assembly open, taking what already uses it: by its tab, by its file
    let opened = call(&mut e, "doc.open", json!({"path": b.sub}));
    let sub: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    assert_eq!(
        refused(
            &mut e,
            "assembly.insert",
            json!({"doc": sub, "source": {"part": top}})
        ),
        said
    );
    call(&mut e, "doc.close", json!({"doc": top}));
    assert_eq!(
        refused(
            &mut e,
            "assembly.insert",
            json!({"doc": sub, "source": {"path": file}})
        ),
        said
    );
    let t = tree(&mut e, sub);
    assert_eq!(t["assembly"]["components"].as_array().unwrap().len(), 2);
}

/// Two files using each other, made outside the app: opening either ends, the
/// assembly met again missing where it comes back round.
#[test]
fn a_loop_made_outside_the_app_opens_and_ends() {
    let dir = scratch("sub-file-loop");
    let mut parts = Engine::new(0);
    let plate = boxed(&mut parts, &dir, "Plate", [40.0, 40.0, 10.0]);
    let mut own = Engine::new(APART * 2);
    // Inner, with only the plate; Outer uses it, saved
    let inner = assembly(&mut own, "Inner");
    insert(&mut own, inner, &plate.file, None);
    let inner_file = dir.join("Inner.vola");
    call(
        &mut own,
        "doc.save",
        json!({"doc": inner, "path": inner_file}),
    );
    call(&mut own, "doc.close", json!({"doc": inner}));
    let outer = assembly(&mut own, "Outer");
    insert(&mut own, outer, &inner_file, None);
    let outer_file = dir.join("Outer.vola");
    call(
        &mut own,
        "doc.save",
        json!({"doc": outer, "path": outer_file}),
    );
    call(&mut own, "doc.close", json!({"doc": outer}));
    // Inner's file now a third assembly that uses Outer: the loop, on disk
    let third = assembly(&mut own, "Third");
    insert(&mut own, third, &outer_file, None);
    let spare = dir.join("Spare.vola");
    call(&mut own, "doc.save", json!({"doc": third, "path": spare}));
    call(&mut own, "doc.close", json!({"doc": third}));
    std::fs::copy(&spare, &inner_file).unwrap();

    let mut fresh = Engine::new(APART * 3);
    let opened = call(&mut fresh, "doc.open", json!({"path": outer_file}));
    let again: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut fresh, again);
    // Outer > Inner (found by its name beside it: its uid is another's now) >
    // Outer again, which is missing and read no further
    let c = &t["assembly"]["components"][0];
    assert_eq!(c["label"], "Inner", "{t}");
    let looped = &c["sub"][0];
    assert_eq!(looped["label"], "Outer", "{t}");
    assert_eq!(looped["part"]["missing"], true, "{t}");
    assert_eq!(looped["bodies"], 0);
}

// ----------------------------------------------------------------- export

/// STEP keeps the nesting: products for each level, each part's own frame with
/// its placement, as any reader then finds them. Read back as a part reads a
/// STEP file, every body lands where the levels put it: the sub-assembly turned
/// 90 degrees about Z at (200, 0, 0) within a middle level raised 100.
#[test]
fn an_export_keeps_the_nesting_and_lands_everything_where_it_is() {
    let b = bench("sub-export");
    let mut mid_engine = Engine::new(APART * 2);
    let mid = assembly(&mut mid_engine, "Mid");
    insert(
        &mut mid_engine,
        mid,
        &b.sub,
        Some(turned([200.0, 0.0, 0.0], 90.0)),
    );
    let mid_file = b.dir.join("Mid.vola");
    call(
        &mut mid_engine,
        "doc.save",
        json!({"doc": mid, "path": mid_file}),
    );
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    insert(&mut e, top, &mid_file, Some(at([0.0, 0.0, 100.0])));
    let path = b.dir.join("Top.step");
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": top, "path": path, "format": "step"}),
    );
    assert_eq!(r["bodies"], 2, "{r}");
    assert!(r["skipped"].is_null(), "{r}");
    let text = std::fs::read_to_string(&path).unwrap();
    for name in ["Top", "Mid", "Sub", "Plate", "Block"] {
        assert!(text.contains(&format!("'{name}'")), "no product {name}");
    }
    assert_eq!(
        text.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(),
        4,
        "top to mid, mid to sub, sub to plate and to block"
    );

    let mut back = Engine::new(0);
    let doc = part(&mut back, "Back");
    let made = call(
        &mut back,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.import", "version": 1, "options": {"file": path}}}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");
    let t = tree(&mut back, doc);
    assert_eq!(t["part"]["bodies"].as_array().unwrap().len(), 2);
    let whole = bounds(&shape(&mut back, doc, "Part", "result"));
    close_to(whole, [[160.0, 0.0, 100.0], [200.0, 40.0, 130.0]]);
}

/// A part beside a sub-assembly at the top writes as it always did.
#[test]
fn an_export_takes_parts_and_sub_assemblies_together() {
    let mut b = bench("sub-export-mixed");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    insert(&mut e, top, &base.file, None);
    insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 5.0])));
    let path = b.dir.join("Mixed.step");
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": top, "path": path, "format": "step"}),
    );
    assert_eq!(r["bodies"], 3);
    let mut back = Engine::new(0);
    let doc = part(&mut back, "Back");
    call(
        &mut back,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.import", "version": 1, "options": {"file": path}}}),
    );
    let whole = bounds(&shape(&mut back, doc, "Part", "result"));
    close_to(whole, [[0.0, 0.0, 0.0], [100.0, 100.0, 35.0]]);
}

// ------------------------------------------------------------------- size

/// 500 bodies through three levels: 20 parts in a sub-assembly, 5 of those in
/// another, 5 of that at the top. What goes through every level grows with this,
/// and nothing here may read, move or mesh what did not change: an update with
/// nothing new stays far below what the first one costs, and a change to one
/// part inside reaches the top without the rest being made again.
#[test]
fn a_big_nested_assembly_updates_without_making_things_again() {
    let dir = scratch("sub-big");
    let mut parts = Engine::new(0);
    let brick = boxed(&mut parts, &dir, "Brick", [10.0, 10.0, 10.0]);
    let mut own = Engine::new(APART * 2);
    let lower = assembly(&mut own, "Lower");
    for i in 0..20 {
        insert(
            &mut own,
            lower,
            &brick.file,
            Some(at([12.0 * f64::from(i), 0.0, 0.0])),
        );
    }
    let lower_file = dir.join("Lower.vola");
    call(
        &mut own,
        "doc.save",
        json!({"doc": lower, "path": lower_file}),
    );
    let middle = assembly(&mut own, "Middle");
    for i in 0..5 {
        insert(
            &mut own,
            middle,
            &lower_file,
            Some(at([0.0, 12.0 * f64::from(i), 0.0])),
        );
    }
    let middle_file = dir.join("Middle.vola");
    call(
        &mut own,
        "doc.save",
        json!({"doc": middle, "path": middle_file}),
    );

    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let started = std::time::Instant::now();
    let mut name = String::new();
    for i in 0..5 {
        let (made, _) = insert(
            &mut e,
            top,
            &middle_file,
            Some(at([0.0, 0.0, 12.0 * f64::from(i)])),
        );
        name = made;
    }
    let first = started.elapsed();
    let t = tree(&mut e, top);
    let inner = &comp(&t, &name)["sub"];
    assert_eq!(inner.as_array().unwrap().len(), 5);
    assert_eq!(inner[0]["bodies"], 20);
    let started = std::time::Instant::now();
    let mesh = shape(&mut e, top, &name, "result");
    let meshed = started.elapsed();
    close_to(bounds(&mesh), [[0.0, 0.0, 0.0], [238.0, 58.0, 10.0]]);

    let started = std::time::Instant::now();
    for _ in 0..10 {
        call(&mut e, "assembly.update", json!({"doc": top}));
    }
    let idle = started.elapsed() / 10;
    let started = std::time::Instant::now();
    shape(&mut e, top, &name, "result");
    let meshed_again = started.elapsed();
    let started = std::time::Instant::now();
    tree(&mut e, top);
    let treed = started.elapsed();

    // the part thicker: 100 bodies of the middle's result anew, each level once
    thicken(&mut parts, &brick, 11.0);
    call(&mut parts, "doc.save", json!({"doc": brick.doc}));
    let started = std::time::Instant::now();
    call(&mut e, "assembly.update", json!({"doc": top}));
    let changed = started.elapsed();
    close_to(
        box_of(&mut e, top, &name),
        [[0.0, 0.0, 0.0], [238.0, 58.0, 11.0]],
    );
    println!(
        "500 bodies: in {first:?} (5 uses), meshed {meshed:?}, again {meshed_again:?}, \
         update with nothing new {idle:?}, tree {treed:?}, a part changed {changed:?}"
    );
    // far above what it takes (about 8 ms in release), for a machine under load
    assert!(
        idle < std::time::Duration::from_millis(250),
        "an update with nothing new reads and moves nothing: {idle:?}"
    );
    assert!(
        changed < std::time::Duration::from_millis(500),
        "one part changed makes only what it is in again: {changed:?}"
    );
    assert!(
        meshed_again < meshed,
        "kept by version: {meshed_again:?} against {meshed:?}"
    );
}

// ---------------------------------------------------------------- hiding

/// A part of two bodies, a box at the origin and one at (50, 0), saved and open.
fn two_bodies(e: &mut Engine, dir: &Path, label: &str) -> (DocId, PathBuf) {
    let doc = part(e, label);
    for x in [0.0, 50.0] {
        let sketch = rectangle(e, doc, x, 0.0, 10.0, 10.0);
        let r = call(
            e,
            "feature.create",
            json!({"doc": doc, "call": extruded(&sketch, 10.0)}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
    }
    let file = dir.join(format!("{label}.vola"));
    call(e, "doc.save", json!({"doc": doc, "path": file}));
    (doc, file)
}

fn set_hidden(e: &mut Engine, doc: DocId, component: &str, item: Value, hidden: bool) -> Value {
    call(
        e,
        "assembly.set_hidden",
        json!({"doc": doc, "component": component, "item": item, "hidden": hidden}),
    )["tree"]
        .clone()
}

/// What `shape.tessellate` of a component calls its bodies, in order.
fn mesh_bodies(e: &mut Engine, doc: DocId, component: &str) -> Vec<String> {
    shape(e, doc, component, "result")["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["body"].as_str().unwrap().to_owned())
        .collect()
}

/// A part inside a sub-assembly hides in one use of it and no other: its mesh
/// keeps every body and its numbers, the component saying which to leave out.
/// The sub-assembly's file is not touched, there is no undo step, and a mate on
/// the part hidden holds.
#[test]
fn a_part_inside_hides_in_one_use_alone() {
    let mut b = bench("hide-inner");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (base_c, _) = insert(&mut e, top, &base.file, None);
    let (one, _) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 50.0])));
    let (two, _) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 90.0])));
    let face = plane(&mut e, top, &one, 30.0, true);
    let deck = plane(&mut e, top, &base_c, 5.0, true);
    let (mate, _) = coincident(
        &mut e,
        top,
        (&base_c, &deck),
        (&one, &face),
        json!({"align": "aligned"}),
    );
    let undo = tree(&mut e, top)["undo"].clone();
    let file_was = std::fs::read(&b.sub).unwrap();

    let block = json!({"path": [b.sub_block]});
    let t = set_hidden(&mut e, top, &one, block.clone(), true);
    let c = comp(&t, &one);
    assert_eq!(c["hidden"], json!([block]));
    assert_eq!(c["visible"], true, "the component itself still shows");
    let keys = mesh_bodies(&mut e, top, &one);
    assert_eq!(keys.len(), 2, "its mesh keeps both");
    assert_eq!(
        c["hidden_bodies"],
        json!([keys[1]]),
        "the block's, not the plate's"
    );
    assert!(comp(&t, &two)["hidden"].is_null(), "the other use shows it");
    assert!(comp(&t, &two)["hidden_bodies"].is_null());
    let mut with_hide = undo.as_array().unwrap().clone();
    with_hide.insert(0, json!("Hide"));
    assert_eq!(t["undo"], json!(with_hide), "one undo step");
    assert_eq!(std::fs::read(&b.sub).unwrap(), file_was);
    let m = t["assembly"]["mates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == mate.as_str())
        .unwrap();
    assert_eq!(m["status"]["state"], "ok", "{m}");

    // hiding what is hidden is no step
    let again = set_hidden(&mut e, top, &one, block.clone(), true);
    assert_eq!(again["undo"], json!(with_hide), "nothing changed");

    // undone and redone as any step
    call(&mut e, "doc.undo", json!({"doc": top}));
    let t = tree(&mut e, top);
    assert!(comp(&t, &one)["hidden"].is_null());
    assert_eq!(t["undo"], undo);
    call(&mut e, "doc.redo", json!({"doc": top}));
    let t = tree(&mut e, top);
    assert_eq!(comp(&t, &one)["hidden"], json!([block]));

    let t = set_hidden(&mut e, top, &one, block, false);
    assert!(comp(&t, &one)["hidden"].is_null());
    assert!(comp(&t, &one)["hidden_bodies"].is_null());
    assert_eq!(t["undo"][0], "Show");
}

/// A component's own Hide and Show: one undo step for all of them, none where
/// nothing changes.
#[test]
fn hiding_components_is_one_undo_step() {
    let mut b = bench("hide-components");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (one, _) = insert(&mut e, top, &base.file, None);
    let (two, _) = insert(&mut e, top, &b.sub, Some(at([0.0, 0.0, 50.0])));
    let steps = |e: &mut Engine| tree(e, top)["undo"].as_array().unwrap().len();
    let before = steps(&mut e);
    let hide = json!({"doc": top, "components": [one, two], "visible": false});
    let r = call(&mut e, "assembly.set_visible", hide.clone());
    assert_eq!(comp(&r["tree"], &one)["visible"], false);
    assert_eq!(comp(&r["tree"], &two)["visible"], false);
    assert_eq!(steps(&mut e), before + 1);
    assert_eq!(tree(&mut e, top)["undo"][0], "Hide");
    call(&mut e, "assembly.set_visible", hide);
    assert_eq!(steps(&mut e), before + 1, "nothing changed");
    call(&mut e, "doc.undo", json!({"doc": top}));
    let t = tree(&mut e, top);
    assert_eq!(comp(&t, &one)["visible"], true);
    assert_eq!(comp(&t, &two)["visible"], true);
}

/// A body of a part hides, at the top of the assembly or inside a sub-assembly;
/// a part of one body lists none, its own eye doing that.
#[test]
fn a_body_of_a_part_hides() {
    let dir = scratch("hide-body");
    let mut parts = Engine::new(0);
    let (_, twin) = two_bodies(&mut parts, &dir, "Twin");
    let plain = boxed(&mut parts, &dir, "Plain", [5.0, 5.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, t) = insert(&mut e, top, &twin, None);
    let (one_body, t2) = insert(&mut e, top, &plain.file, Some(at([0.0, 0.0, 50.0])));
    assert!(
        comp(&t2, &one_body)["own_bodies"].is_null(),
        "one body: its own eye"
    );
    let listed = comp(&t, &name)["own_bodies"].as_array().unwrap().clone();
    assert_eq!(listed.len(), 2, "{t}");
    assert_ne!(listed[0]["name"], listed[1]["name"]);
    assert!(!listed[0]["label"].as_str().unwrap().is_empty());
    let second = listed[1]["name"].clone();
    let t = set_hidden(&mut e, top, &name, json!({"body": second}), true);
    let keys = mesh_bodies(&mut e, top, &name);
    assert_eq!(comp(&t, &name)["hidden_bodies"], json!([keys[1]]));

    // the same part inside a sub-assembly: its body by the way to it
    let mut own = Engine::new(APART * 2);
    let sub = assembly(&mut own, "Sub");
    let (inside, _) = insert(&mut own, sub, &twin, None);
    let (other, _) = insert(&mut own, sub, &plain.file, Some(at([0.0, 0.0, 50.0])));
    let file = dir.join("Sub.vola");
    call(&mut own, "doc.save", json!({"doc": sub, "path": file}));
    let (sub_c, t) = insert(&mut e, top, &file, Some(at([0.0, 0.0, 90.0])));
    let rows = &comp(&t, &sub_c)["sub"];
    assert_eq!(rows[0]["own_bodies"].as_array().unwrap().len(), 2);
    assert!(rows[1]["own_bodies"].is_null());
    let t = set_hidden(
        &mut e,
        top,
        &sub_c,
        json!({"path": [inside], "body": second}),
        true,
    );
    let keys = mesh_bodies(&mut e, top, &sub_c);
    assert_eq!(keys.len(), 3);
    assert_eq!(comp(&t, &sub_c)["hidden_bodies"], json!([keys[1]]));
    // the whole part hides what the body was part of, once
    let t = set_hidden(&mut e, top, &sub_c, json!({"path": [inside]}), true);
    assert_eq!(
        comp(&t, &sub_c)["hidden_bodies"],
        json!([keys[0], keys[1]]),
        "both of its bodies, none of {other}"
    );
}

/// Levels: a part two levels down hides by the way to it; its level hidden hides
/// everything under it.
#[test]
fn hiding_goes_by_the_way_down() {
    let b = bench("hide-levels");
    let mut own = Engine::new(APART * 2);
    let mid = assembly(&mut own, "Mid");
    let (lower, _) = insert(&mut own, mid, &b.sub, None);
    let mid_file = b.dir.join("Mid.vola");
    call(&mut own, "doc.save", json!({"doc": mid, "path": mid_file}));
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, _) = insert(&mut e, top, &mid_file, None);
    let keys = mesh_bodies(&mut e, top, &name);
    let t = set_hidden(
        &mut e,
        top,
        &name,
        json!({"path": [lower, b.sub_block]}),
        true,
    );
    assert_eq!(comp(&t, &name)["hidden_bodies"], json!([keys[1]]));
    let t = set_hidden(&mut e, top, &name, json!({"path": [lower]}), true);
    assert_eq!(comp(&t, &name)["hidden_bodies"], json!([keys[0], keys[1]]));
}

/// Kept in the file of the assembly that did it, and only there. A part it named
/// gone from inside is simply nothing to hide.
#[test]
fn what_is_hidden_is_saved_with_the_assembly() {
    let b = bench("hide-saved");
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, _) = insert(&mut e, top, &b.sub, None);
    let block = json!({"path": [b.sub_block]});
    set_hidden(&mut e, top, &name, block.clone(), true);
    let file = b.dir.join("Top.vola");
    call(&mut e, "doc.save", json!({"doc": top, "path": file}));

    let mut fresh = Engine::new(APART * 2);
    let opened = call(&mut fresh, "doc.open", json!({"path": file}));
    let again: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let t = tree(&mut fresh, again);
    assert_eq!(comp(&t, &name)["hidden"], json!([block]));
    let keys = mesh_bodies(&mut fresh, again, &name);
    assert_eq!(comp(&t, &name)["hidden_bodies"], json!([keys[1]]));

    // the block taken out of the sub-assembly: nothing left to hide, nothing wrong
    let mut own = Engine::new(APART * 3);
    let opened = call(&mut own, "doc.open", json!({"path": b.sub}));
    let sub: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    call(
        &mut own,
        "object.delete",
        json!({"doc": sub, "object": b.sub_block}),
    );
    call(&mut own, "doc.save", json!({"doc": sub, "path": b.sub}));
    let r = call(&mut fresh, "assembly.update", json!({"doc": again}));
    assert!(comp(&r["tree"], &name)["hidden_bodies"].is_null());
    assert_eq!(inner_labels(comp(&r["tree"], &name)), ["Plate"]);
}

/// A STEP file has it all, hidden or not, as it has a component hidden: hiding is
/// what shows, not what the assembly is.
#[test]
fn what_is_hidden_still_exports() {
    let b = bench("hide-export");
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, _) = insert(&mut e, top, &b.sub, None);
    set_hidden(&mut e, top, &name, json!({"path": [b.sub_block]}), true);
    let path = b.dir.join("Top.step");
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": top, "path": path, "format": "step"}),
    );
    assert_eq!(r["bodies"], 2, "{r}");
}

/// What is hidden in a sub-assembly as it goes in starts hidden, at any depth, the
/// sub-assembly's own uses' too. Nothing links them after: shown again there, it
/// stays hidden here; shown here, hidden there, it stays shown.
#[test]
fn what_is_hidden_in_a_sub_assembly_starts_hidden_with_no_link_after() {
    let b = bench("hide-at-insert");
    let mut own = Engine::new(APART * 3);
    let opened = call(&mut own, "doc.open", json!({"path": b.sub}));
    let sub: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let show = |own: &mut Engine, visible: bool| {
        call(
            own,
            "object.set_visible",
            json!({"doc": sub, "object": b.sub_block, "visible": visible}),
        );
        call(own, "doc.save", json!({"doc": sub, "path": b.sub}));
    };
    show(&mut own, false);

    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, t) = insert(&mut e, top, &b.sub, None);
    let block = json!({"path": [b.sub_block]});
    assert_eq!(comp(&t, &name)["hidden"], json!([block]));
    assert_eq!(comp(&t, &name)["sub"][1]["visible"], false);

    // shown there, saved: here it stays hidden
    show(&mut own, true);
    let r = call(&mut e, "assembly.update", json!({"doc": top}));
    assert_eq!(comp(&r["tree"], &name)["hidden"], json!([block]));

    // shown here, hidden there: here it stays shown
    set_hidden(&mut e, top, &name, block.clone(), false);
    show(&mut own, false);
    let r = call(&mut e, "assembly.update", json!({"doc": top}));
    assert!(comp(&r["tree"], &name)["hidden"].is_null());

    // a level up: what its own use hides comes with it, by the way down
    let mut mid_engine = Engine::new(APART * 2);
    let mid = assembly(&mut mid_engine, "Mid");
    let (lower, t) = insert(&mut mid_engine, mid, &b.sub, None);
    assert_eq!(comp(&t, &lower)["hidden"], json!([block]));
    let mid_file = b.dir.join("Mid.vola");
    call(
        &mut mid_engine,
        "doc.save",
        json!({"doc": mid, "path": mid_file}),
    );
    let upper = assembly(&mut e, "Upper");
    let (name, t) = insert(&mut e, upper, &mid_file, None);
    assert_eq!(
        comp(&t, &name)["hidden"],
        json!([{"path": [lower, b.sub_block]}])
    );
}

/// A part's bodies hidden as saved start hidden in a component of it; all of them
/// hide the component itself, so its row's eye brings it back, and Redo keeps that.
/// A part open in a tab: what the app says is hidden there now goes before its file.
#[test]
fn what_is_hidden_in_a_part_starts_hidden() {
    let dir = scratch("hide-part-at-insert");
    let mut parts = Engine::new(0);
    let (twin, file) = two_bodies(&mut parts, &dir, "Twin");
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (name, t) = insert(&mut e, top, &file, None);
    let listed = comp(&t, &name)["own_bodies"].as_array().unwrap().clone();
    let (first, second) = (
        listed[0]["name"].as_str().unwrap().to_owned(),
        listed[1]["name"].as_str().unwrap().to_owned(),
    );
    let save_hiding = |parts: &mut Engine, hidden: Vec<String>| {
        let view: Vec<String> = hidden.iter().map(|b| format!("body:{b}")).collect();
        call(
            parts,
            "doc.save",
            json!({"doc": twin, "path": file, "data": {"view": {"hidden": view}}}),
        );
    };

    save_hiding(&mut parts, vec![second.clone()]);
    let (a, t) = insert(&mut e, top, &file, Some(at([0.0, 0.0, 50.0])));
    assert_eq!(comp(&t, &a)["hidden"], json!([{"body": second}]));
    assert_eq!(comp(&t, &a)["visible"], true);
    assert!(
        comp(&t, &name)["hidden"].is_null(),
        "the use before it: no link"
    );

    save_hiding(&mut parts, vec![first.clone(), second.clone()]);
    let (b, t) = insert(&mut e, top, &file, Some(at([0.0, 0.0, 90.0])));
    assert_eq!(comp(&t, &b)["visible"], false, "all of it: the component");
    assert!(comp(&t, &b)["hidden"].is_null());
    call(&mut e, "doc.undo", json!({"doc": top}));
    call(&mut e, "doc.redo", json!({"doc": top}));
    assert_eq!(
        comp(&tree(&mut e, top), &b)["visible"],
        false,
        "Redo keeps it"
    );

    // open in a tab: the app's word goes before the file's, nothing hidden too
    let r = call(
        &mut e,
        "assembly.insert",
        json!({"doc": top, "source": {"path": file}, "hidden": []}),
    );
    let c = r["made"].as_str().unwrap().to_owned();
    assert_eq!(comp(&r["tree"], &c)["visible"], true);
    assert!(comp(&r["tree"], &c)["hidden"].is_null());
    let r = call(
        &mut e,
        "assembly.insert",
        json!({"doc": top, "source": {"path": file}, "hidden": [first]}),
    );
    let d = r["made"].as_str().unwrap().to_owned();
    assert_eq!(comp(&r["tree"], &d)["hidden"], json!([{"body": first}]));
}

/// A body named by the user reads so in an assembly using the part: from its file
/// and sent live.
#[test]
fn a_body_reads_as_the_part_names_it() {
    let dir = scratch("hide-labels");
    let mut parts = Engine::new(0);
    let (twin, file) = two_bodies(&mut parts, &dir, "Twin");
    let name = |e: &mut Engine| {
        tree(e, twin)["part"]["bodies"][1]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let body = name(&mut parts);
    let state = tree(&mut parts, twin)["part"]["bodies"][1]["name"].clone();
    call(
        &mut parts,
        "part.set_bodies",
        json!({"doc": twin, "bodies": [state],
               "change": {"set": "label", "value": "Lid"}}),
    );
    call(&mut parts, "doc.save", json!({"doc": twin, "path": file}));
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (c, t) = insert(&mut e, top, &file, None);
    let row = &comp(&t, &c)["own_bodies"][1];
    assert_eq!(row["name"], body.as_str());
    assert_eq!(row["label"], "Lid", "from its file");
    let state = tree(&mut parts, twin)["part"]["bodies"][1]["name"].clone();
    call(
        &mut parts,
        "part.set_bodies",
        json!({"doc": twin, "bodies": [state],
               "change": {"set": "label", "value": "Cover"}}),
    );
    let (_, t) = follow(&mut parts, twin, &mut e, top, &file);
    assert_eq!(comp(&t, &c)["own_bodies"][1]["label"], "Cover", "sent live");
}

/// What an assembly shows of a part it uses comes from the
/// part's file: each body's material and finish, its display states and its
/// own materials, unread; a component of a part with display states starts
/// with nothing hidden in it (the app draws the part's default). The app's
/// own edit (its display states) is kept as a part's is (`part.library_step`),
/// in one transaction with what shows: one undo step takes both back.
#[test]
fn an_assembly_takes_its_parts_looks_and_keeps_the_apps_step() {
    let dir = scratch("asm-app-step");
    let mut parts = Engine::new(0);
    let doc = part(&mut parts, "Plate");
    let sketch = rectangle(&mut parts, doc, 0.0, 0.0, 40.0, 40.0);
    let r = call(
        &mut parts,
        "feature.create",
        json!({"doc": doc, "call": extruded(&sketch, 10.0)}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let body = tree(&mut parts, doc)["part"]["bodies"][0].clone();
    call(
        &mut parts,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [body["name"]],
               "change": {"set": "look", "value": {"material": "Steel", "finish": "Gloss Paint"}}}),
    );
    let states = json!({"states": [{"id": 1, "name": "Default"},
                                   {"id": 2, "name": "Lid off", "hidden": [body["id"]]}],
                        "default": 1, "next": 3});
    let looks = json!({"materials": [], "finishes": []});
    let file = dir.join("Plate.vola");
    call(
        &mut parts,
        "doc.save",
        json!({"doc": doc, "path": file,
               "data": {"display_states": states, "materials": looks, "view": {"hidden": [body["name"]]}}}),
    );

    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (c, t) = insert(&mut e, top, &file, None);
    let linked = &t["assembly"]["parts"][file.display().to_string()];
    assert_eq!(linked["display_states"], states);
    assert_eq!(linked["materials"], looks);
    let b = &linked["bodies"][0];
    assert_eq!(b["id"], body["id"]);
    assert_eq!(
        (&b["material"], &b["finish"]),
        (&json!("Steel"), &json!("Gloss Paint"))
    );
    assert!(b["mesh"].is_string());
    assert!(
        comp(&t, &c)["hidden"].is_null(),
        "nothing hidden in this use: the part's default is the app's to draw"
    );

    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": top, "name": "Show Display State"}),
    );
    call(
        &mut e,
        "part.library_step",
        json!({"doc": top, "name": "Show Display State", "step": 7}),
    );
    call(
        &mut e,
        "assembly.set_visible",
        json!({"doc": top, "components": [c], "visible": false}),
    );
    call(&mut e, "doc.transaction_commit", json!({"doc": top}));
    let t = tree(&mut e, top);
    assert_eq!(t["assembly"]["library_step"], 7);
    assert_eq!(comp(&t, &c)["visible"], false);
    assert_eq!(t["undo"][0], "Show Display State", "{}", t["undo"]);
    call(&mut e, "doc.undo", json!({"doc": top}));
    let t = tree(&mut e, top);
    assert!(t["assembly"]["library_step"].is_null(), "{}", t["assembly"]);
    assert_eq!(comp(&t, &c)["visible"], true);
}

/// Paste and Duplicate: a part and a sub-assembly copied
/// together, as the assembly holds them. Each copy is of the same file, its
/// label its original's and its number the next, hides inside what its original
/// hides, floats, has none of the mates and starts where its original is (or
/// where it is told to go, turn and all); one undo step takes every copy back.
#[test]
fn components_copy_with_what_they_hide_and_no_mates() {
    let mut b = bench("copy-components");
    let base = boxed(&mut b.parts, &b.dir, "Base", [100.0, 100.0, 5.0]);
    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (base_c, _) = insert(&mut e, top, &base.file, None);
    let (sub_c, _) = insert(&mut e, top, &b.sub, Some(turned([0.0, 0.0, 50.0], 30.0)));
    let face = plane(&mut e, top, &sub_c, 30.0, true);
    let deck = plane(&mut e, top, &base_c, 5.0, true);
    coincident(
        &mut e,
        top,
        (&base_c, &deck),
        (&sub_c, &face),
        json!({"align": "aligned"}),
    );
    let block = json!({"path": [b.sub_block]});
    let t = set_hidden(&mut e, top, &sub_c, block.clone(), true);
    let mates = t["assembly"]["mates"].clone();
    let placed = comp(&t, &sub_c)["placement"].clone();
    let undo = t["undo"].as_array().unwrap().len();
    let file_was = std::fs::read(&b.sub).unwrap();

    let r = call(
        &mut e,
        "assembly.copy",
        json!({"doc": top, "components": [sub_c, base_c]}),
    );
    let copies: Vec<String> = r["copies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(copies.len(), 2, "{r}");
    assert_eq!(
        r["made"],
        json!(copies[0]),
        "the first, as an insert names it"
    );
    let t = &r["tree"];
    let (sub2, base2) = (comp(t, &copies[0]), comp(t, &copies[1]));
    assert_ne!(copies[0], sub_c);
    assert_ne!(copies[1], base_c);
    assert_eq!(sub2["part"]["path"], json!(b.sub), "the same file");
    assert_eq!(base2["part"]["path"], json!(base.file));
    assert_eq!(sub2["label"], "Sub");
    assert_eq!(base2["label"], "Base");
    assert_eq!(sub2["instance"], 2);
    assert_eq!(base2["instance"], 2);
    assert_eq!(base2["fixed"], false, "the base is fixed, its copy floats");
    assert_eq!(sub2["dof"], 6, "no mate holds a copy");
    assert_eq!(t["assembly"]["mates"], mates, "the mates are as they were");
    assert_eq!(
        sub2["hidden"],
        json!([block]),
        "hides what its original hides"
    );
    assert_eq!(sub2["hidden_bodies"], comp(t, &sub_c)["hidden_bodies"]);
    assert_eq!(sub2["visible"], true);
    assert_eq!(inner_labels(sub2), ["Plate", "Block"]);
    // where its original is, turn and all
    for (part, n) in [("translation", 3), ("rotation", 4)] {
        for k in 0..n {
            assert_near(
                &sub2["placement"][part][k],
                placed[part][k].as_f64().unwrap(),
            );
        }
    }
    close_to(box_of(&mut e, top, &copies[0]), box_of(&mut e, top, &sub_c));
    assert_eq!(t["undo"].as_array().unwrap().len(), undo + 1, "one step");
    assert_eq!(t["undo"][0], "Paste 2 Components");
    assert_eq!(std::fs::read(&b.sub).unwrap(), file_was, "nothing written");

    // told where to go: there, and the next numbers
    let to = turned([200.0, 0.0, 0.0], 90.0);
    let r = call(
        &mut e,
        "assembly.copy",
        json!({"doc": top, "components": [sub_c, sub_c], "placements": [to, at([0.0, 300.0, 0.0])]}),
    );
    let made = r["copies"].as_array().unwrap();
    assert_eq!(made.len(), 2, "named twice, copied twice");
    let third = comp(&r["tree"], made[0].as_str().unwrap());
    assert_eq!(third["instance"], 3);
    assert_eq!(comp(&r["tree"], made[1].as_str().unwrap())["instance"], 4);
    for k in 0..3 {
        assert_near(
            &third["placement"]["translation"][k],
            to["translation"][k].as_f64().unwrap(),
        );
    }
    assert_near(
        &third["placement"]["rotation"][2],
        to["rotation"][2].as_f64().unwrap(),
    );

    // one step each: undone, the copies go and nothing else changes
    call(&mut e, "doc.undo", json!({"doc": top}));
    let t = call(&mut e, "doc.undo", json!({"doc": top}));
    assert_eq!(t["assembly"]["components"].as_array().unwrap().len(), 2);
    assert_eq!(t["assembly"]["mates"], mates);
    let t = call(&mut e, "doc.redo", json!({"doc": top}));
    assert_eq!(comp(&t, &copies[0])["hidden"], json!([block]));

    // in the app's transaction, one step of its name
    begin(&mut e, top, "Paste Sub");
    call(
        &mut e,
        "assembly.copy",
        json!({"doc": top, "components": [sub_c]}),
    );
    commit(&mut e, top);
    assert_eq!(tree(&mut e, top)["undo"][0], "Paste Sub");

    // what is refused
    let why = refused(
        &mut e,
        "assembly.copy",
        json!({"doc": top, "components": []}),
    );
    assert!(why.contains("components to copy"), "{why}");
    let why = refused(
        &mut e,
        "assembly.copy",
        json!({"doc": top, "components": [sub_c], "placements": [at([0.0; 3]), at([1.0; 3])]}),
    );
    assert!(why.contains("one placement for each"), "{why}");
    let why = refused(
        &mut e,
        "assembly.copy",
        json!({"doc": top, "components": ["Nothing"]}),
    );
    assert!(why.contains("no longer in the assembly"), "{why}");
}

/// A sub-assembly with display states: what uses it is
/// told its states and what it shows of its own parts, their looks and
/// states with them, and a new use of it starts with nothing hidden inside,
/// its default being the app's to draw.
#[test]
fn a_sub_assembly_passes_on_its_states_and_its_parts_looks() {
    let dir = scratch("asm-sub-states");
    let mut parts = Engine::new(0);
    let doc = part(&mut parts, "Plate");
    let sketch = rectangle(&mut parts, doc, 0.0, 0.0, 40.0, 40.0);
    let r = call(
        &mut parts,
        "feature.create",
        json!({"doc": doc, "call": extruded(&sketch, 10.0)}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let body = tree(&mut parts, doc)["part"]["bodies"][0].clone();
    call(
        &mut parts,
        "part.set_bodies",
        json!({"doc": doc, "bodies": [body["name"]],
               "change": {"set": "look", "value": {"material": "Steel", "finish": "Gloss Paint"}}}),
    );
    let plate_states = json!({"states": [{"id": 1, "name": "Default"},
                                         {"id": 2, "name": "Lid off", "hidden": [body["id"]]}],
                              "default": 1, "next": 3});
    let looks = json!({"materials": [], "finishes": []});
    let plate = dir.join("Plate.vola");
    call(
        &mut parts,
        "doc.save",
        json!({"doc": doc, "path": plate,
               "data": {"display_states": plate_states, "materials": looks}}),
    );

    let mut e = Engine::new(APART);
    let mid = assembly(&mut e, "Mid");
    let (c, _) = insert(&mut e, mid, &plate, None);
    call(
        &mut e,
        "assembly.set_visible",
        json!({"doc": mid, "components": [c], "visible": false}),
    );
    let mid_states = json!({"states": [{"id": 1, "name": "Default"},
                                       {"id": 2, "name": "Open", "hidden": [c], "shows": {c.clone(): 2}}],
                            "default": 1, "next": 3});
    let mid_file = dir.join("Mid.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": mid, "path": mid_file, "data": {"display_states": mid_states}}),
    );

    let mut e = Engine::new(APART);
    let top = assembly(&mut e, "Top");
    let (s, t) = insert(&mut e, top, &mid_file, None);
    let linked = &t["assembly"]["parts"][mid_file.display().to_string()];
    assert_eq!(linked["display_states"], mid_states);
    let inside = &linked["parts"][plate.display().to_string()];
    assert_eq!(inside["display_states"], plate_states, "{linked}");
    assert_eq!(inside["materials"], looks);
    assert_eq!(inside["bodies"][0]["id"], body["id"]);
    assert_eq!(inside["bodies"][0]["finish"], "Gloss Paint");
    assert_eq!(linked["bodies"][0]["material"], "Steel");
    assert!(
        comp(&t, &s)["hidden"].is_null(),
        "the plate hidden in Mid as saved, but a new use shows Mid's default: {}",
        comp(&t, &s)
    );
}
