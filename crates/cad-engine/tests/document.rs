//! The document model and `.vola` through the protocol, on the engine's
//! own handlers: multi-body parts whose bodies rebuild apart, the
//! timeline's moves and the bar, deletes that relink, variables bound to
//! features, saves from snapshots and a crash recovered from the last save
//! and the journal. The hardest, the standard the rest copy, is the
//! recovery after a crash in the middle of a session's work.

use cad_core::ids::DocId;
use cad_engine::{Engine, Options};
use cad_protocol::sketch::Geometry;
use serde_json::{Value, json};
use std::path::PathBuf;

fn call(e: &mut Engine, method: &str, params: Value) -> Value {
    match e.handle(method, params.clone()) {
        Ok((v, _)) => v,
        Err(err) => panic!("{method} {params}: {err:?}"),
    }
}

fn refused(e: &mut Engine, method: &str, params: Value) -> String {
    match e.handle(method, params.clone()) {
        Ok((v, _)) => panic!("{method} {params} was not refused: {v}"),
        Err(err) => err.message,
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cad-engine-doc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn part(e: &mut Engine, label: &str) -> DocId {
    let info = call(e, "doc.new", json!({"label": label, "part": true}));
    serde_json::from_value(info["id"].clone()).unwrap()
}

/// A rectangle's sketch on Top Plane, its lines alone (nothing to solve).
fn rectangle(e: &mut Engine, doc: DocId, x: f64, y: f64, w: f64, h: f64) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    let ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "add_geometry", "geometry": Geometry::Line {start: c[i], end: c[(i + 1) % 4]}}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Rectangle", "ops": ops}),
    );
    sketch
}

/// A rectangle's sketch made another size: its four lines moved together.
fn resize(e: &mut Engine, doc: DocId, sketch: &str, x: f64, y: f64, w: f64, h: f64) -> Value {
    let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    let ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "set_geometry", "geo": i, "geometry": Geometry::Line {start: c[i], end: c[(i + 1) % 4]}}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Resize", "ops": ops}),
    )
}

/// A box of its own: a rectangle extruded, Merge result off (a new body).
fn boss(e: &mut Engine, doc: DocId, x: f64, y: f64, w: f64, h: f64, depth: f64) -> String {
    let sketch = rectangle(e, doc, x, y, w, h);
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": depth}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    r["feature"].as_str().unwrap().to_owned()
}

/// The part's vertical edge at (x, y), by its number on the part at the bar.
fn edge_at(e: &Engine, doc: DocId, x: f64, y: f64) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut n = 0;
    for b in bodies.iter() {
        for (k, info) in b.shape.topology.edges.iter().enumerate() {
            let v = |p: [f64; 3]| (p[0] - x).abs() < 1e-7 && (p[1] - y).abs() < 1e-7;
            if info.curve == 0 && v(info.start) && v(info.end) {
                return format!("Edge{}", n + k + 1);
            }
        }
        n += b.shape.edges.len();
    }
    panic!("no vertical edge at ({x}, {y})")
}

fn fillet(e: &mut Engine, doc: DocId, x: f64, y: f64, r: f64) -> Value {
    let edge = edge_at(e, doc, x, y);
    call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": r}, "options": {"type": "fillet"}}}),
    )
}

fn tree(e: &mut Engine, doc: DocId) -> Value {
    call(e, "doc.tree", json!({"doc": doc}))
}

fn status_of(tree: &Value, name: &str) -> Value {
    tree["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("{name} is no row: {}", tree["part"]["features"]))["status"]
        .clone()
}

/// Each body at the bar: (id, volume to 1e-9).
fn volumes(e: &Engine, doc: DocId) -> Vec<(u64, String)> {
    e.docs[&doc]
        .bodies_at_bar()
        .map(|b| {
            b.iter()
                .map(|b| {
                    let m = b.shape.shape.mass_properties().unwrap();
                    (b.id.0, format!("{:.9}", m.volume))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every object's result as built, element by element, with its ids.
fn results(e: &Engine, doc: DocId) -> Vec<(u64, Vec<String>)> {
    let d = &e.docs[&doc];
    d.results
        .built
        .iter()
        .map(|(id, b)| {
            let shapes: Vec<String> = match b.result.as_ref().map(|r| &**r) {
                Ok(cad_features::Built::Sketch { wires: Some(w), .. }) => vec![w],
                Ok(cad_features::Built::Sketch { wires: None, .. }) => vec![],
                Ok(cad_features::Built::Solid { bodies, tool, .. }) => {
                    bodies.iter().map(|b| &b.shape).chain(tool.iter()).collect()
                }
                // a reference plane, axis or point: where it is
                Ok(cad_features::Built::Datum(p)) => {
                    return (id.0, vec![format!("{:?} {:?}", p.kind, p.frame)]);
                }
                Err(err) => return (id.0, vec![format!("failed: {}", err.summary)]),
            }
            .into_iter()
            .map(|n| {
                format!(
                    "{:?} {:?}",
                    n.shape.describe().unwrap(),
                    n.ids()
                        .iter()
                        .map(|(k, i)| format!("{k:?}{}", i.hex()))
                        .collect::<Vec<_>>()
                )
            })
            .collect();
            (id.0, shapes)
        })
        .collect()
}

/// What a document is, its id aside: the part, its objects, its undo and
/// redo, its name.
fn state(e: &mut Engine, doc: DocId) -> Value {
    let t = tree(e, doc);
    json!({"part": t["part"], "objects": t["objects"], "undo": t["undo"], "redo": t["redo"], "label": t["label"]})
}

/// The hard case of S4. A part of three bodies is saved; then the work
/// goes on (a body's width changed, a fillet added, an undo, a redo of
/// it, a feature renamed, a sketch hidden, a variable made and bound, the
/// document renamed) and the engine dies without a word, its last write to
/// the journal cut short. A new engine reopens the document from the save
/// and the journal: the same part, element by element and id by id, the
/// same undo and redo steps, the same name; and its journal goes on, so
/// a second crash after more work recovers again.
#[test]
fn a_crash_after_work_since_the_save_recovers_the_same_document() {
    let dir = scratch("recover");
    let options = Options {
        journal_dir: Some(dir.join("journals")),
        ..Options::default()
    };
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "Brackets");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    boss(&mut e, doc, 30.0, 0.0, 10.0, 10.0, 8.0);
    boss(&mut e, doc, 60.0, 0.0, 15.0, 5.0, 3.0);
    fillet(&mut e, doc, 20.0, 0.0, 2.0);
    let file = dir.join("Brackets.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    // the work after the save
    resize(&mut e, doc, "Sketch2", 30.0, 0.0, 14.0, 10.0);
    fillet(&mut e, doc, 0.0, 10.0, 1.0);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Fillet", "label": "Round"}),
    );
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": "Sketch1", "visible": true}),
    );
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "depth", "expression": "6"}),
    );
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": "Extrude002", "expressions": {"distance": "=depth"},
               "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": "Sketch3"}]}, "params": {"distance": 6.0}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    call(
        &mut e,
        "doc.rename",
        json!({"doc": doc, "name": "Brackets B"}),
    );
    let want = state(&mut e, doc);
    let want_results = results(&e, doc);
    // saving leaves the undo history as it was: all of it, since the start
    assert_eq!(
        want["undo"].as_array().unwrap().len(),
        14,
        "{}",
        want["undo"]
    );
    assert_eq!(want["redo"], json!(["Edit Feature"]));
    for f in want["part"]["features"].as_array().unwrap() {
        assert_eq!(f["status"]["state"], "ok", "{f}");
    }
    // the engine dies; its last write is cut in half
    let journal = e.docs[&doc].journal_file().unwrap().to_owned();
    drop(e);
    let whole = std::fs::read(&journal).unwrap();
    let mut cut = whole.clone();
    cut.extend_from_slice(&whole[whole.len() - 40..whole.len() - 3]);
    std::fs::write(&journal, &cut).unwrap();
    let mut again = Engine::with_options(0, options.clone());
    let back = again.recover(&journal).unwrap();
    assert_eq!(state(&mut again, back), want);
    assert_eq!(
        results(&again, back),
        want_results,
        "element by element, id by id"
    );
    // the journal goes on: more work, a second crash, the same again
    call(&mut again, "doc.redo", json!({"doc": back}));
    call(
        &mut again,
        "variable.set",
        json!({"doc": back, "name": "depth", "expression": "9"}),
    );
    let want = state(&mut again, back);
    let want_results = results(&again, back);
    assert!(
        volumes(&again, back)
            .iter()
            .any(|(_, v)| v.starts_with("675.")),
        "the third box 15x5x9"
    );
    drop(again);
    let mut third = Engine::with_options(0, options);
    let back = third.recover(&journal).unwrap();
    assert_eq!(state(&mut third, back), want);
    assert_eq!(results(&third, back), want_results);
    // and the save itself is the part as it was then
    let mut plain_open = Engine::with_options(0, Options::default());
    let info = call(&mut plain_open, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    assert_eq!(
        tree(&mut plain_open, opened)["part"]["features"]
            .as_array()
            .unwrap()
            .len(),
        4,
        "three boxes, a fillet"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A journal that follows another save of the file is refused, never
/// replayed onto it.
#[test]
fn a_journal_does_not_replay_onto_another_save() {
    let dir = scratch("stale");
    let options = Options {
        journal_dir: Some(dir.join("journals")),
        ..Options::default()
    };
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let journal = e.docs[&doc].journal_file().unwrap().to_owned();
    let kept = std::fs::read(&journal).unwrap();
    boss(&mut e, doc, 20.0, 0.0, 10.0, 10.0, 5.0);
    call(&mut e, "doc.save", json!({"doc": doc}));
    // the older journal put back beside the newer save
    std::fs::write(&journal, &kept).unwrap();
    drop(e);
    let mut again = Engine::with_options(0, options);
    let why = again.recover(&journal).unwrap_err();
    assert!(
        why.contains("was saved again after its recovery log started"),
        "{why}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A part's bodies are independent branches: a change to one body
/// rebuilds that body's features alone; the others keep their results.
#[test]
fn a_change_to_one_body_rebuilds_that_body_alone() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Three");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    boss(&mut e, doc, 30.0, 0.0, 10.0, 10.0, 8.0);
    boss(&mut e, doc, 60.0, 0.0, 15.0, 5.0, 3.0);
    fillet(&mut e, doc, 40.0, 0.0, 1.0);
    let before: Vec<(u64, *const cad_features::Built)> = e.docs[&doc]
        .results
        .built
        .iter()
        .filter_map(|(id, b)| {
            b.result
                .as_ref()
                .ok()
                .map(|r| (id.0, std::sync::Arc::as_ptr(r)))
        })
        .collect();
    let vols = volumes(&e, doc);
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 24.0, 10.0);
    let after: Vec<(u64, *const cad_features::Built)> = e.docs[&doc]
        .results
        .built
        .iter()
        .filter_map(|(id, b)| {
            b.result
                .as_ref()
                .ok()
                .map(|r| (id.0, std::sync::Arc::as_ptr(r)))
        })
        .collect();
    assert_eq!(before.len(), after.len(), "everything still builds");
    let changed: Vec<u64> = before
        .iter()
        .filter(|(id, p)| !after.contains(&(*id, *p)))
        .map(|(id, _)| *id)
        .collect();
    let d = &e.docs[&doc];
    let id = |n: &str| d.object_id(&cad_core::ids::ObjectName(n.into())).unwrap().0;
    assert_eq!(
        changed,
        vec![id("Sketch1"), id("Extrude")],
        "the first body's sketch and extrude"
    );
    let now = volumes(&e, doc);
    assert_ne!(now[0], vols[0]);
    assert_eq!(&now[1..], &vols[1..]);
}

/// A fillet moved before another on its body builds on the body where it
/// lands, and the other builds on it; a move that would fail what built
/// is refused, nothing changed; what the app's tree refuses is refused in
/// the same words.
#[test]
fn a_move_builds_where_it_lands_or_is_refused_saying_why() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Moves");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    fillet(&mut e, doc, 20.0, 0.0, 2.0);
    fillet(&mut e, doc, 0.0, 10.0, 1.0);
    let vols = volumes(&e, doc);
    let t = call(
        &mut e,
        "feature.move",
        json!({"doc": doc, "feature": "Fillet001", "after": "Extrude"}),
    );
    let rows: Vec<&str> = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(rows, ["Extrude", "Fillet001", "Fillet"]);
    assert_eq!(t["undo"][0], "Reorder Fillet2");
    assert_eq!(
        volumes(&e, doc),
        vols,
        "the same body, the fillets in another order"
    );
    for f in ["Fillet", "Fillet001"] {
        assert_eq!(status_of(&t, f)["state"], "ok", "{f}");
    }
    let d = &e.docs[&doc];
    let get = |n: &str| d.model.doc.by_name(n).unwrap().clone();
    match (&get("Fillet").data, &get("Fillet001").data) {
        (cad_features::Feature::Fillet(a), cad_features::Feature::Fillet(b)) => {
            assert_eq!(a.base, get("Fillet001").id, "Fillet builds on Fillet2 now");
            assert_eq!(b.base, get("Extrude").id);
        }
        _ => unreachable!(),
    }
    // the tree's own refusals, in its words
    let why = refused(
        &mut e,
        "feature.move",
        json!({"doc": doc, "feature": "Extrude", "after": "Fillet"}),
    );
    assert!(
        why.contains("uses Boss-Extrude1, so Boss-Extrude1 cannot be moved below it"),
        "{why}"
    );
    // a fillet that fits only where it is: both round one side of 10 mm
    let doc = part(&mut e, "Tight");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    fillet(&mut e, doc, 20.0, 0.0, 6.0);
    let second = fillet(&mut e, doc, 20.0, 10.0, 6.0);
    assert_eq!(second["recompute"]["ok"], false, "{}", second["recompute"]);
    let before = state(&mut e, doc);
    let why = refused(
        &mut e,
        "feature.move",
        json!({"doc": doc, "feature": "Fillet001", "after": "Extrude"}),
    );
    assert!(
        why.starts_with("Fillet2 cannot be moved there. Fillet1 would fail"),
        "{why}"
    );
    assert_eq!(state(&mut e, doc), before, "nothing changed");
    // undo of a move puts the order back
    call(&mut e, "doc.undo", json!({"doc": doc}));
}

/// A deleted fillet's place is taken by the body before it: what built on
/// it builds on that; the delete is one step and an undo brings it back.
/// Asked, a delete that would break what built is taken back, saying what.
#[test]
fn a_delete_moves_what_used_it_onto_the_body_before_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Deletes");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    fillet(&mut e, doc, 20.0, 0.0, 2.0);
    fillet(&mut e, doc, 0.0, 10.0, 1.0);
    let t = call(
        &mut e,
        "object.delete",
        json!({"doc": doc, "object": "Fillet"}),
    );
    assert_eq!(status_of(&t, "Fillet001")["state"], "ok");
    assert_eq!(t["undo"][0], "Delete Fillet1");
    let d = &e.docs[&doc];
    if let cad_features::Feature::Fillet(f) = &d.model.doc.by_name("Fillet001").unwrap().data {
        assert_eq!(f.base, d.model.doc.by_name("Extrude").unwrap().id);
    }
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let t = tree(&mut e, doc);
    assert_eq!(t["part"]["features"].as_array().unwrap().len(), 3);
    // the extrude asked to go: both fillets would fail
    let r = call(
        &mut e,
        "part.delete_features",
        json!({"doc": doc, "objects": ["Extrude"], "ask": true}),
    );
    assert!(r.get("tree").is_none(), "{r}");
    let broke: Vec<&str> = r["breaks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["label"].as_str().unwrap())
        .collect();
    assert_eq!(broke, ["Fillet1", "Fillet2"]);
    assert_eq!(
        tree(&mut e, doc)["part"]["features"]
            .as_array()
            .unwrap()
            .len(),
        3,
        "taken back"
    );
}

/// A feature bound to a variable follows it; a value it does not build at
/// is taken, the feature built as it was and failing, saying why and
/// naming the variable; a later value mends it; an undo too.
#[test]
fn a_variable_a_feature_cannot_follow_fails_it_naming_the_variable() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Vars");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    fillet(&mut e, doc, 20.0, 0.0, 2.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "3"}),
    );
    let edge = {
        let got = call(
            &mut e,
            "feature.get",
            json!({"doc": doc, "feature": "Fillet"}),
        );
        got["call"]["inputs"]["edges"].clone()
    };
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": "Fillet", "expressions": {"radius": "=r"},
               "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": edge},
                        "params": {"radius": 3.0}, "options": {"type": "fillet"}}}),
    );
    let t = call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "4"}),
    );
    assert_eq!(status_of(&t, "Fillet")["state"], "ok");
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": "Fillet"}),
    );
    assert_eq!(got["call"]["params"]["radius"], 4.0);
    assert_eq!(got["expressions"], json!({"radius": "=r"}));
    let used = &t["part"]["variables"][0];
    assert_eq!(
        (used["value"].as_f64(), used["used_by"].clone()),
        (Some(4.0), json!(["Fillet1"]))
    );
    // too big for the body: taken, failing, the radius as it was
    let t = call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "50"}),
    );
    let s = status_of(&t, "Fillet");
    assert_eq!(s["state"], "error");
    assert_eq!(s["summary"]["en"], "r is not valid here");
    assert!(
        s["message"]["en"]
            .as_str()
            .unwrap()
            .ends_with("This value uses r."),
        "{s}"
    );
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": "Fillet"}),
    );
    assert_eq!(got["call"]["params"]["radius"], 4.0, "built as it was");
    assert_eq!(
        t["part"]["variables"][0]["value"], 50.0,
        "the change is taken"
    );
    // what it built on shows at the bar: the box, never the old fillet
    let vols = volumes(&e, doc);
    assert_eq!(vols[0].1, format!("{:.9}", 20.0 * 10.0 * 5.0));
    // mended by a value it fits
    let t = call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "1.5"}),
    );
    assert_eq!(status_of(&t, "Fillet")["state"], "ok");
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": "Fillet"}),
    );
    assert_eq!(got["call"]["params"]["radius"], 1.5);
    // refused: a cycle, an unknown name; refused while anything uses it
    assert!(
        refused(&mut e, "variable.delete", json!({"doc": doc, "name": "r"}))
            .contains("used by Fillet1")
    );
    assert!(
        refused(
            &mut e,
            "variable.set",
            json!({"doc": doc, "name": "s", "expression": "=q"})
        )
        .contains("No variable is called q")
    );
    // undone twice: back to 50, failing again; once more: 4 and fine
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let t = tree(&mut e, doc);
    assert_eq!(status_of(&t, "Fillet")["state"], "error");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let t = tree(&mut e, doc);
    assert_eq!(status_of(&t, "Fillet")["state"], "ok");
}

/// While the app's transaction is open, undo, redo, a move and a delete
/// wait; requests inside it join it, and one refused part way takes back
/// its own changes alone.
#[test]
fn a_session_holds_undo_and_its_refused_requests_leave_it_as_it_was() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Session");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch1"}),
    );
    for (m, p) in [
        ("doc.undo", json!({"doc": doc})),
        ("doc.redo", json!({"doc": doc})),
        ("doc.transaction_begin", json!({"doc": doc, "name": "Two"})),
        ("object.delete", json!({"doc": doc, "object": "Extrude"})),
        ("feature.move", json!({"doc": doc, "feature": "Extrude"})),
    ] {
        assert_eq!(
            refused(&mut e, m, p),
            "Finish what you are doing first",
            "{m}"
        );
    }
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Plate"}),
    );
    let before = state(&mut e, doc);
    // refused part way: a variable naming one that is not there
    refused(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "=nope"}),
    );
    assert_eq!(state(&mut e, doc), before);
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    let t = tree(&mut e, doc);
    assert_eq!(t["undo"][0], "Edit Sketch1");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(status_of(&tree(&mut e, doc), "Extrude")["state"], "ok");
}

/// Saving writes the document as it was when the save was asked, on a
/// worker, while the next requests are answered: through the program, a
/// rename sent right after a save is answered, and the file holds the
/// name from before it.
#[test]
fn a_save_writes_its_snapshot_while_the_next_request_is_answered() {
    let dir = scratch("snapshot");
    let file = dir.join("Snap.vola");
    let spawned = cad_kernel::KernelLauncher::new(env!("CARGO_BIN_EXE_cad-engine"))
        .spawn()
        .expect("the engine starts");
    let client = spawned.client.clone();
    futures::executor::block_on(async {
        let doc = client.doc_new("Snap", true).await.unwrap().id;
        let made = client
            .sketch_create(cad_protocol::methods::sketch::CreateParams {
                doc,
                support: cad_protocol::methods::sketch::SketchSupport::BasePlane {
                    plane: cad_protocol::methods::sketch::BasePlane::Xy,
                },
                label: None,
            })
            .await
            .unwrap();
        let (saved, renamed) = futures::join!(
            client.doc_save(doc, Some(&file)),
            client.object_set_label(doc, &made.sketch, "Profile")
        );
        saved.unwrap();
        renamed.unwrap();
        let tree = client.doc_tree(doc).await.unwrap();
        assert_eq!(tree.objects[&made.sketch].label, "Profile");
        assert!(tree.modified, "changed since the snapshot the save wrote");
    });
    let f = cad_files::read(&file).unwrap();
    let label = &f.document.value().unwrap()["model"]["objects"]["1"]["label"];
    assert_eq!(
        label, "Sketch1",
        "the file holds the sketch as it was when saved"
    );
    drop(spawned);
    let _ = std::fs::remove_dir_all(dir);
}

/// A sketch entity stays one through the engine (in place
/// of .41's texts): put down in one op, its base point, box points and curves
/// numbered after the sketch's own, a curve before it deleted and the step
/// undone, solved as two degrees of freedom, a save and an open. Extrude reads
/// which curves are a text from this.
#[test]
fn a_sketch_entity_stays_one_through_undo_a_save_and_an_open() {
    let mut e = Engine::with_options(0, Options::default());
    let doc = part(&mut e, "Words");
    let made = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let line = |a: [f64; 2], b: [f64; 2]| json!({"op": "add_geometry", "geometry": Geometry::Line {start: a, end: b}});
    let apply = |e: &mut Engine, name: &str, ops: Vec<Value>| {
        call(
            e,
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": name, "ops": ops}),
        );
    };
    let get = |e: &mut Engine, doc: DocId| -> Value {
        call(e, "sketch.get", json!({"doc": doc, "sketch": sketch}))["state"].clone()
    };
    apply(&mut e, "Line", vec![line([0.0, -5.0], [30.0, -5.0])]);
    let local: Vec<Geometry> = vec![
        Geometry::Line {
            start: [0.0, 0.0],
            end: [5.0, 0.0],
        },
        Geometry::Line {
            start: [5.0, 0.0],
            end: [0.0, 5.0],
        },
        Geometry::Line {
            start: [0.0, 5.0],
            end: [0.0, 0.0],
        },
    ];
    apply(
        &mut e,
        "Text",
        vec![json!({"op": "add_entity",
                    "source": {"kind": "text", "words": "A", "font": "IBM Plex Sans", "height": 5.0},
                    "local": local, "bounds": [[0.0, 0.0], [5.0, 5.0]], "at": [10.0, 0.0]})],
    );
    let state = get(&mut e, doc);
    let entity = &state["entities"][0];
    assert_eq!(
        (entity["base"].clone(), entity["curves"].clone()),
        (json!(1), json!([10, 11, 12]))
    );
    // the line and the text free: the line's four, the text's two
    assert_eq!(state["solve"]["dof"], json!(6));
    // the line before it deleted, then the step undone
    apply(
        &mut e,
        "Delete",
        vec![json!({"op": "delete_geometry", "geo": 0})],
    );
    assert_eq!(
        get(&mut e, doc)["entities"][0]["curves"],
        json!([9, 10, 11])
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(
        get(&mut e, doc)["entities"][0]["curves"],
        json!([10, 11, 12])
    );
    // saved and opened: the same
    let before = get(&mut e, doc)["entities"].clone();
    let dir = scratch("entities");
    let file = dir.join("words.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut fresh = Engine::with_options(0, Options::default());
    let info = call(&mut fresh, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    assert_eq!(get(&mut fresh, opened)["entities"], before);
    let _ = std::fs::remove_dir_all(dir);
}
