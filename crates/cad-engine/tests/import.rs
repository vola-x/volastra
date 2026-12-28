//! Import through the protocol, as the app asks it: a STEP file read into a part,
//! saying how far it is and each body with its mesh as it comes, stopped part way,
//! ticked and unticked, an option changed, read anew (Update from File) with what later
//! features named on its bodies found again, saved and opened with its copy of the
//! file, and the part written back to STEP.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

/// The events a request sends, kept.
fn listening(e: &mut Engine) -> Arc<Mutex<Vec<(String, Value, usize)>>> {
    let heard: Arc<Mutex<Vec<(String, Value, usize)>>> = Arc::default();
    let h = heard.clone();
    e.events = Some(Arc::new(move |event: &str, params, attachments: Vec<_>| {
        h.lock()
            .unwrap()
            .push((event.to_owned(), params, attachments.len()));
    }));
    heard
}

/// An Import of the file at `path`, every body kept, saying how far it is.
fn import(e: &mut Engine, doc: DocId, path: &std::path::Path) -> Value {
    call(
        e,
        "feature.create",
        json!({"doc": doc,
               "call": {"tool": "feature.import", "version": 1, "options": {"file": path}},
               "progress": {"linear_deflection": 0.05, "angular_deflection": 12.0}}),
    )
}

/// An Import by its call: made with its file alone,
/// every body kept; `feature.get` answers the call, every body in its box
/// by its lasting name; a body taken out of the box is left out, put back
/// it comes back; its make option changes the read.
#[test]
fn an_import_by_its_call_keeps_the_bodies_its_box_holds() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Glider");
    let path = fixture("step/glider.step");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": tool_call("feature.import", json!({}), json!({}),
                                              json!({"file": path}))}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let import1 = r["feature"].as_str().unwrap().to_owned();
    assert_eq!(volumes(&e, doc).len(), 5);
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": import1}),
    );
    let mut c = got["call"].clone();
    assert_eq!(c["tool"], "feature.import", "{got}");
    assert!(
        c["options"]["file"]
            .as_str()
            .is_some_and(|f| Path::new(f).ends_with("step/glider.step")),
        "where it was read from: {got}"
    );
    let kept = c["inputs"]["bodies"].as_array().unwrap().clone();
    assert_eq!(kept.len(), 5, "every body in its box: {got}");
    // the Fin out: its found row unticked, four bodies
    let fin = got["found"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Fin")
        .map(|b| b["object"].clone())
        .expect("a Fin");
    c["inputs"]["bodies"] = Value::Array(
        kept.iter()
            .filter(|b| b["object"] != fin)
            .cloned()
            .collect(),
    );
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": import1, "call": c}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert_eq!(volumes(&e, doc).len(), 4);
    let fin_row = r["found"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Fin")
        .cloned()
        .unwrap();
    assert_eq!(fin_row["ticked"], false, "{r}");
    // back in the box, back in the part
    c["inputs"]["bodies"] = Value::Array(kept.clone());
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": import1, "call": c}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert_eq!(volumes(&e, doc).len(), 5);
    // made one part: read again so
    c["options"]["make"] = json!("part");
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": import1, "call": c}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": import1}),
    );
    assert_eq!(got["call"]["options"]["make"], "part", "{got}");
}

/// A STEP assembly read into a part: what it says as it goes (the read,
/// the bodies counted, each body with its mesh, in the file's order), its
/// answer (every body the file holds, the copy), the tree (Import1, its
/// bodies listed; the part's bodies named as the file names them).
#[test]
fn an_assembly_reads_into_bodies_saying_how_far_it_is() {
    let mut e = Engine::new(0);
    let heard = listening(&mut e);
    let doc = part(&mut e, "Glider");
    let r = import(&mut e, doc, &fixture("step/glider.step"));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let names: Vec<&str> = r["found"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["Right Wing", "Left Wing", "Fuselage", "Canopy", "Fin"]
    );
    assert_eq!(r["file"]["name"], "glider.step");
    let events = heard.lock().unwrap().clone();
    let phases: Vec<&str> = events
        .iter()
        .map(|(_, p, _)| p["phase"].as_str().unwrap())
        .collect();
    assert_eq!(phases[0], "reading");
    let counted: Vec<&Value> = events
        .iter()
        .map(|(_, p, _)| p)
        .filter(|p| p["phase"] == "bodies" && p.get("body").is_none())
        .collect();
    assert_eq!(counted.len(), 1);
    assert_eq!(
        (counted[0]["done"].as_u64(), counted[0]["total"].as_u64()),
        (Some(0), Some(5))
    );
    let bodies: Vec<(u64, String, usize)> = events
        .iter()
        .filter(|(_, p, _)| p.get("body").is_some())
        .map(|(_, p, n)| {
            (
                p["done"].as_u64().unwrap(),
                p["body"]["name"].as_str().unwrap().to_owned(),
                *n,
            )
        })
        .collect();
    assert_eq!(
        bodies
            .iter()
            .map(|b| (b.0, b.1.as_str()))
            .collect::<Vec<_>>(),
        [
            (1, "Right Wing"),
            (2, "Left Wing"),
            (3, "Fuselage"),
            (4, "Canopy"),
            (5, "Fin")
        ]
    );
    assert!(bodies.iter().all(|b| b.2 == 5), "each body's mesh attached");
    // the fractions climb and stop short of the bodies' share
    let fractions: Vec<f64> = events
        .iter()
        .filter_map(|(_, p, _)| p["fraction"].as_f64())
        .collect();
    assert!(fractions.windows(2).all(|w| w[0] <= w[1]), "{fractions:?}");
    assert!(fractions.iter().all(|f| *f <= 0.9 + 1e-12));
    // the tree
    let tree = call(&mut e, "doc.tree", json!({"doc": doc}));
    let row = &tree["part"]["features"][0];
    assert_eq!(row["label"], "Import1");
    assert_eq!(row["kind"]["kind"], "import");
    let labels: Vec<&str> = tree["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, names);
    let listed: Vec<(&str, bool)> = row["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["label"].as_str().unwrap(), b["ticked"].as_bool().unwrap()))
        .collect();
    assert_eq!(listed.len(), 5);
    assert!(listed.iter().all(|(_, t)| *t));
}

fn copy_of(name: &str, dir: &std::path::Path) -> PathBuf {
    let to = dir.join(std::path::Path::new(name).file_name().unwrap());
    std::fs::copy(fixture(name), &to).unwrap();
    to
}

fn update_from_file(
    e: &mut Engine,
    doc: DocId,
    feature: &str,
    path: Option<&std::path::Path>,
) -> Value {
    let got = call(e, "feature.get", json!({"doc": doc, "feature": feature}));
    let mut spec = got["call"].clone();
    spec["options"]["update_from_file"] = json!(true);
    if let Some(p) = path {
        spec["options"]["file"] = json!(p);
    }
    call(
        e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Update Import1 from File"}),
    );
    let r = e.handle(
        "feature.update",
        json!({"doc": doc, "feature": feature, "call": spec}),
    );
    match r {
        Ok((v, _)) => {
            call(e, "doc.transaction_commit", json!({"doc": doc}));
            v
        }
        Err(err) => {
            call(e, "doc.transaction_abort", json!({"doc": doc}));
            panic!("update from file: {err:?}")
        }
    }
}

fn status(e: &mut Engine, doc: DocId, name: &str) -> Value {
    let tree = call(e, "doc.tree", json!({"doc": doc}));
    tree["objects"][name]["status"].clone()
}

/// The plate's far end face moved out 5 mm under a fillet of its far top
/// edge and the near bottom one: the near edge found again, the far one
/// lost and said so, the fillet failing with the kernel's card, its lost
/// edge listed as missing where it was; one undo takes it all back.
#[test]
fn a_face_moved_under_a_fillet_loses_that_edge_cleanly() {
    let dir = scratch("import-moved");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Bracket");
    let path = copy_of("rematch/bracket.step", &dir);
    let r = import(&mut e, doc, &path);
    let import1 = r["feature"].as_str().unwrap().to_owned();
    let bodies = e.docs[&doc].bodies_at_bar().unwrap();
    let t = &bodies.0[0].shape.topology;
    // the far top edge (x = 80, z = 10, along y) and the near bottom one
    let far = t
        .edges
        .iter()
        .position(|x| {
            x.curve == 0
                && (x.start[0] - 80.0).abs() < 1e-6
                && (x.end[0] - 80.0).abs() < 1e-6
                && (x.start[2] - 10.0).abs() < 1e-6
                && (x.end[2] - 10.0).abs() < 1e-6
        })
        .expect("the far top edge");
    let near = t
        .edges
        .iter()
        .position(|x| {
            x.curve == 0
                && x.start[0].abs() < 1e-6
                && x.end[0].abs() < 1e-6
                && x.start[2].abs() < 1e-6
                && x.end[2].abs() < 1e-6
        })
        .expect("the near bottom edge");
    let fillet = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": format!("Edge{}", far + 1)}, {"object": "Part", "element": format!("Edge{}", near + 1)}]}, "params": {"radius": 1.0}, "options": {"type": "fillet"}}}),
    );
    assert_eq!(fillet["recompute"]["ok"], true, "{fillet}");
    let fillet = fillet["feature"].as_str().unwrap().to_owned();
    // unchanged: both found, nothing moves
    let u = update_from_file(&mut e, doc, &import1, None);
    assert_eq!(u["updated"]["found"], 2, "{}", u["updated"]);
    assert_eq!(u["updated"]["lost"], json!([]));
    assert_eq!(status(&mut e, doc, &fillet)["state"], "ok");
    // moved
    std::fs::copy(fixture("rematch/bracket-moved.step"), &path).unwrap();
    let u = update_from_file(&mut e, doc, &import1, None);
    let up = &u["updated"];
    assert_eq!(
        (up["bodies"].as_u64(), up["found"].as_u64()),
        (Some(1), Some(1)),
        "{up}"
    );
    assert_eq!(up["lost"].as_array().unwrap().len(), 1, "{up}");
    assert_eq!(up["lost"][0]["what"], "edge");
    assert_eq!(up["lost"][0]["body"], "Bracket");
    let s = status(&mut e, doc, &fillet);
    assert_eq!(
        (s["state"].as_str(), text_of(&s["summary"])),
        (Some("error"), Some("a reference no longer exists")),
        "{s}"
    );
    let message = text_of(&s["message"]).unwrap();
    assert!(
        message.contains("The edge it uses on Bracket was not found in the updated file"),
        "{message}"
    );
    assert!(message.contains("select the edge again"), "{message}");
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": fillet}),
    );
    assert_eq!(
        got["call"]["inputs"]["edges"].as_array().unwrap().len(),
        1,
        "{}",
        got["call"]
    );
    assert_eq!(got["missing"].as_array().unwrap().len(), 1);
    assert!(
        got["missing"][0]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| (p[0].as_f64().unwrap() - 80.0).abs() < 1e-6)
    );
    let xmax = e.docs[&doc].bodies_at_bar().unwrap().0[0]
        .shape
        .shape
        .mass_properties()
        .unwrap()
        .high[0];
    assert!((xmax - 85.0).abs() < 1e-6, "{xmax}");
    // one undo takes it all back
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(status(&mut e, doc, &fillet)["state"], "ok");
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": import1}),
    );
    assert_eq!(
        got["file"]["size"].as_u64(),
        Some(
            std::fs::metadata(fixture("rematch/bracket.step"))
                .unwrap()
                .len()
        )
    );
}

/// Stopped while it reads (`kernel.stop` as it says how far it is): the
/// request fails as stopped part way, nothing is made, and the engine
/// reads the next file as if nothing happened.
#[test]
fn an_import_stopped_while_it_reads_makes_nothing() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sailplane");
    let cancel = e.cancel.clone();
    let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
    let h = heard.clone();
    e.events = Some(Arc::new(move |_: &str, params: Value, _| {
        // a little way into the read
        if params["fraction"].as_f64().is_some_and(|x| x > 0.05) {
            cancel.cancel();
        }
        h.lock().unwrap().push(params);
    }));
    let sailplane =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/visual/files/sailplane.step");
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Import"}),
    );
    let err = e
        .handle(
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.import", "version": 1, "options": {"file": sailplane}},
                   "progress": {"linear_deflection": 0.05, "angular_deflection": 12.0}}),
        )
        .expect_err("stopped");
    assert_eq!(
        err.code,
        cad_protocol::envelope::ErrorCode::Stopped,
        "{err:?}"
    );
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    // stopped while it read: no body was counted or sent
    let heard = heard.lock().unwrap().clone();
    assert!(heard.iter().all(|p| p["phase"] == "reading"), "{heard:?}");
    let tree = call(&mut e, "doc.tree", json!({"doc": doc}));
    assert_eq!(tree["part"]["features"], json!([]), "{tree}");
    assert_eq!(tree["part"]["bodies"], json!([]));
    // the next request is not stopped
    e.cancel = cad_occt::Cancel::new();
    e.events = None;
    let r = import(&mut e, doc, &fixture("step/glider.step"));
    assert_eq!(r["recompute"]["ok"], true, "{r}");
}

/// The part written to STEP (`part.export`): a product each body, named
/// as the part names it, under one named after the part; read in again,
/// the same bodies under the same names with the same volumes. Written
/// over only when asked.
#[test]
fn a_part_written_to_step_reads_back_the_same() {
    let dir = scratch("import-export");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Glider");
    import(&mut e, doc, &fixture("step/glider.step"));
    let path = dir.join("Glider.step");
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "step"}),
    );
    assert_eq!(r["bodies"], 5, "{r}");
    assert_eq!(r["files"], json!([path]));
    let text = std::fs::read_to_string(&path).unwrap();
    for name in [
        "'Glider'",
        "'Right Wing'",
        "'Left Wing'",
        "'Fuselage'",
        "'Canopy'",
        "'Fin'",
    ] {
        assert!(text.contains(name), "{name} is not named in the file");
    }
    let named = |e: &mut Engine, doc: DocId| -> Vec<(String, String)> {
        let tree = call(e, "doc.tree", json!({"doc": doc}));
        let labels: Vec<String> = tree["part"]["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["label"].as_str().unwrap().to_owned())
            .collect();
        let mut out: Vec<(String, String)> = labels
            .into_iter()
            .zip(volumes(e, doc).into_iter().map(|(_, v)| v))
            .collect();
        out.sort();
        out
    };
    let before = named(&mut e, doc);
    let back = part(&mut e, "Back");
    let r = import(&mut e, back, &path);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let after = named(&mut e, back);
    assert_eq!(
        after.iter().map(|(n, _)| n).collect::<Vec<_>>(),
        before.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    // the same solids, to what writing numbers as text keeps
    for ((_, a), (_, b)) in after.iter().zip(&before) {
        let (a, b): (f64, f64) = (a.parse().unwrap(), b.parse().unwrap());
        assert!((a - b).abs() <= 1e-9 * b.abs(), "{a} {b}");
    }
    // again: it asks before writing over it
    let again = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "step"}),
    );
    assert_eq!(again["exists"], json!([path]), "{again}");
    let replaced = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "step", "replace": true}),
    );
    assert_eq!(replaced["files"], json!([path]), "{replaced}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The part keeps its copy of the file (`files/<hash>` in the
/// `.vola`): saved, the file read from deleted, opened in another
/// engine, the Import re-reads its copy for a tick and an option; Update
/// from File then asks for the file, saying where it was looked for.
#[test]
fn the_copy_of_the_file_is_saved_with_the_part() {
    let dir = scratch("import-saved");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Glider");
    let source = copy_of("step/glider.step", &dir);
    let r = import(&mut e, doc, &source);
    let import1 = r["feature"].as_str().unwrap().to_owned();
    let before = volumes(&e, doc);
    let file = dir.join("Glider.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    std::fs::remove_file(&source).unwrap();
    let mut other = Engine::new(0);
    let info = call(&mut other, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    assert_eq!(volumes(&other, opened), before);
    // a tick and an option, both from the copy
    let got = call(
        &mut other,
        "feature.get",
        json!({"doc": opened, "feature": import1}),
    );
    assert_eq!(got["file"]["name"], "glider.step");
    let mut spec = got["call"].clone();
    // the Fin out of its box
    let fin = got["found"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Fin")
        .map(|b| b["object"].clone())
        .expect("a Fin");
    let kept: Vec<Value> = spec["inputs"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["object"] != fin)
        .cloned()
        .collect();
    spec["inputs"]["bodies"] = Value::Array(kept);
    let r = call(
        &mut other,
        "feature.update",
        json!({"doc": opened, "feature": import1, "call": spec}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert_eq!(volumes(&other, opened).len(), 4);
    spec["options"]["make"] = json!("part");
    let r = call(
        &mut other,
        "feature.update",
        json!({"doc": opened, "feature": import1, "call": spec}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    // the file itself is gone: Update from File says where it looked
    spec["options"]["update_from_file"] = json!(true);
    let err = other
        .handle(
            "feature.update",
            json!({"doc": opened, "feature": import1, "call": spec}),
        )
        .expect_err("the file is gone");
    assert!(err.message.contains("glider.step"), "{}", err.message);
    assert!(
        err.data.is_some_and(|d| d.get("missing").is_some()),
        "the app asks for the file"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// An Import of a part keeps that part's bodies alone:
/// the part imported has a history and a STEP file's copy of its own,
/// neither of which the part importing it keeps; its copy is a part's file
/// of the bodies alone, under the hash of the file read, which `feature.get`
/// still gives the size of. The Import builds the same from it saved and
/// opened in another engine, with every feature rebuilt, after a crash from
/// the copy kept beside the journal, and through Update from File reading
/// the whole file again and its undo. A part saved with the whole file as
/// its copy, as before, opens the same and keeps the bodies alone from its
/// next save.
#[test]
fn an_import_of_a_part_keeps_its_bodies_alone() {
    let dir = scratch("import-part");
    // the part imported: a STEP file's bodies and two of its own
    let mut e = Engine::new(0);
    let brackets = part(&mut e, "Brackets");
    import(&mut e, brackets, &copy_of("step/glider.step", &dir));
    boss(&mut e, brackets, 400.0, 0.0, 20.0, 10.0, 5.0);
    boss(&mut e, brackets, 430.0, 0.0, 10.0, 10.0, 8.0);
    let bodies = volumes(&e, brackets).len();
    let source = dir.join("Brackets.vola");
    call(&mut e, "doc.save", json!({"doc": brackets, "path": source}));
    let whole = std::fs::read(&source).unwrap();
    // the part importing it, journaled
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "Frame");
    let r = import(&mut e, doc, &source);
    let import1 = r["feature"].as_str().unwrap().to_owned();
    let want = volumes(&e, doc);
    assert_eq!(want.len(), bodies);
    e.flush_journals();
    // after a crash, from the copy kept beside the journal
    let journal = journal_of(&e, doc, &dir);
    let hash = cad_features::import::hash_of(&whole);
    let beside = std::fs::read(journal.with_extension("files").join(&hash)).unwrap();
    let (mut after, recovered_doc) = recovered(&journal, options).unwrap();
    assert_eq!(volumes(&after, recovered_doc), want);
    call(&mut after, "doc.recompute", json!({"doc": recovered_doc}));
    assert_eq!(volumes(&after, recovered_doc), want);
    let file = dir.join("Frame.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let saved = cad_files::read(&file).unwrap();
    assert_eq!(saved.files.len(), 1);
    let copy = &saved.files[&hash];
    assert_eq!(beside, *copy, "beside the journal the same");
    let kept = cad_files::from_bytes(copy).unwrap();
    let read = cad_files::from_bytes(&whole).unwrap();
    assert_eq!(kept.results.len(), bodies);
    assert_eq!(kept.results, read.results);
    assert_eq!(kept.features, None);
    assert!(kept.files.is_empty(), "no copy of its own");
    assert_eq!(kept.document.0, b"{}");
    // (what it holds: packed, what it leaves out cost the file little)
    let holds = |bytes: &[u8]| -> usize {
        let all = cad_files::every_entry(bytes).unwrap();
        all.values().map(Vec::len).sum()
    };
    let (copied, of) = (holds(copy), holds(&whole));
    assert!(copied * 2 < of, "{copied} of {of}");
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": import1}),
    );
    assert_eq!(got["file"]["size"], whole.len());
    // opened in another engine, and every feature rebuilt from the copy
    let mut other = Engine::new(0);
    let info = call(&mut other, "doc.open", json!({"path": file}));
    let back: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    assert_eq!(volumes(&other, back), want);
    call(&mut other, "doc.recompute", json!({"doc": back}));
    assert_eq!(volumes(&other, back), want);
    // Update from File reads the whole file again, and its undo
    let mut spec = got["call"].clone();
    spec["options"]["update_from_file"] = json!(true);
    let u = call(
        &mut other,
        "feature.update",
        json!({"doc": back, "feature": import1, "call": spec}),
    );
    assert_eq!(u["recompute"]["ok"], true, "{u}");
    assert_eq!(volumes(&other, back), want);
    call(&mut other, "doc.undo", json!({"doc": back}));
    assert_eq!(volumes(&other, back), want);
    // a part saved with the whole file as its copy, as before
    let mut before = saved.clone();
    before.files.insert(hash.clone(), whole.clone());
    let old = dir.join("Frame before.vola");
    cad_files::write(&old, &before).unwrap();
    let mut third = Engine::new(0);
    let info = call(&mut third, "doc.open", json!({"path": old}));
    let opened: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    assert_eq!(volumes(&third, opened), want);
    call(&mut third, "doc.recompute", json!({"doc": opened}));
    assert_eq!(volumes(&third, opened), want);
    let again = dir.join("Frame again.vola");
    call(
        &mut third,
        "doc.save",
        json!({"doc": opened, "path": again}),
    );
    assert_eq!(cad_files::read(&again).unwrap().files[&hash], *copy);
    // files from before packs, the part's and its copy's, the copy whole and
    // its bodies alone: opened and rebuilt the same, the copy as it is until
    // the first save packs it, and that one the same
    let whole_then = of_format_2(&whole);
    let alone_then = cad_files::bodies_only(&whole_then).unwrap().unwrap();
    for (n, kept_then) in [&whole_then, &alone_then].into_iter().enumerate() {
        let mut then = saved.clone();
        then.files.insert(hash.clone(), kept_then.clone());
        let old = dir.join(format!("Frame then {n}.vola"));
        std::fs::write(&old, of_format_2(&cad_files::to_bytes(&then).unwrap())).unwrap();
        let mut e = Engine::new(0);
        let info = call(&mut e, "doc.open", json!({"path": old}));
        let doc: DocId = serde_json::from_value(info["id"].clone()).unwrap();
        assert_eq!(volumes(&e, doc), want);
        let held = || e.docs[&doc].imports.bytes(&hash).unwrap();
        assert_eq!(*held(), alone_then[..], "an open packs nothing");
        let new = dir.join(format!("Frame now {n}.vola"));
        call(&mut e, "doc.save", json!({"doc": doc, "path": new}));
        let held = e.docs[&doc].imports.bytes(&hash).unwrap();
        let written = cad_files::read(&new).unwrap().files[&hash].clone();
        assert_eq!(written, *held, "one save packs it");
        assert!(written.len() < alone_then.len());
        assert_eq!(cad_files::packed(&written).unwrap(), None);
        assert_eq!(cad_files::from_bytes(&written).unwrap(), kept);
        call(&mut e, "doc.recompute", json!({"doc": doc}));
        assert_eq!(volumes(&e, doc), want);
        call(&mut e, "doc.close", json!({"doc": doc}));
        let info = call(&mut e, "doc.open", json!({"path": new}));
        let doc: DocId = serde_json::from_value(info["id"].clone()).unwrap();
        call(&mut e, "doc.recompute", json!({"doc": doc}));
        assert_eq!(volumes(&e, doc), want);
    }
    let _ = std::fs::remove_dir_all(dir);
}
