//! `.vola` through the protocol: a part with failures in it saved and
//! opened with the same failures, Save As and its kin, a file opened
//! twice, autosaves recovered, saves in the middle of an edit session and
//! saves in flight with the journals they leave. Each test names the
//! behaviour.

mod common;

use cad_core::ids::DocId;
use cad_engine::{Engine, Options};
use common::*;
use serde_json::{Value, json};
use std::path::Path;

fn open(e: &mut Engine, path: &Path) -> DocId {
    let info = call(e, "doc.open", json!({"path": path}));
    serde_json::from_value(info["id"].clone()).unwrap()
}

/// Three bodies and a fillet on the first.
fn brackets(e: &mut Engine) -> DocId {
    let doc = part(e, "Brackets");
    boss(e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    boss(e, doc, 30.0, 0.0, 10.0, 10.0, 8.0);
    boss(e, doc, 60.0, 0.0, 15.0, 5.0, 3.0);
    fillet(e, doc, 20.0, 0.0, 2.0);
    doc
}

// ------------------------------------------------- failures in a document

/// Why a feature failed is kept beside the results cache as the part is saved: opened again by the same build of the engine, nothing
/// of it is due, no feature is built, and it is the same part with the same
/// failures, their pictures and words; a change to what the feature is made
/// from tries it again; another build's word for it is not taken.
#[test]
fn a_failure_is_not_worked_out_again_when_its_part_is_opened() {
    let dir = scratch("failures-kept");
    let with_cache = || Options {
        results_cache: Some(dir.join("cache")),
        ..Options::default()
    };
    let mut e = Engine::with_options(0, with_cache());
    let doc = brackets(&mut e);
    let big = fillet(&mut e, doc, 40.0, 0.0, 50.0);
    assert_eq!(big["recompute"]["ok"], false);
    let name = big["feature"].as_str().unwrap().to_owned();
    let mut want = state(&mut e, doc);
    want["undo"] = json!([]);
    want["redo"] = json!([]);
    let file = dir.join("Brackets.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));

    // opened as the app opens it: nothing waits to be built
    let open_later = |e: &mut Engine| {
        let info = call(e, "doc.open", json!({"path": file, "rebuild_later": true}));
        let id: DocId = serde_json::from_value(info["id"].clone()).unwrap();
        (
            id,
            info["rebuild"]["objects"].as_array().map_or(0, Vec::len),
        )
    };
    let mut other = Engine::with_options(0, with_cache());
    let (opened, due) = open_later(&mut other);
    assert_eq!(due, 0, "its failure is known");
    assert_eq!(state(&mut other, opened), want);
    // without the cache it is found out again, and is the same
    let mut plain = Engine::new(0);
    let (opened_plain, due) = open_later(&mut plain);
    assert_eq!(due, 1);
    call(&mut plain, "doc.rebuild", json!({"doc": opened_plain}));
    assert_eq!(state(&mut plain, opened_plain), want);

    // changed so that it builds, it does
    let got = call(
        &mut other,
        "feature.get",
        json!({"doc": opened, "feature": name}),
    );
    let made = call(
        &mut other,
        "feature.update",
        json!({"doc": opened, "feature": name,
               "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": got["call"]["inputs"]["edges"]}, "params": {"radius": 1.0}, "options": {"type": "fillet"}}}),
    );
    assert_eq!(made["recompute"]["ok"], true, "{made}");

    // another build of the engine may build it: its entry is let go
    let entry = std::fs::read_dir(dir.join("cache"))
        .unwrap()
        .flatten()
        .map(|i| i.path())
        .find(|p| p.extension().is_some_and(|x| x == "failures"))
        .expect("the failures kept");
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&entry).unwrap()).unwrap();
    kept["engine"] = json!("0");
    std::fs::write(&entry, kept.to_string()).unwrap();
    let mut later = Engine::with_options(0, with_cache());
    let (_, due) = open_later(&mut later);
    assert_eq!(due, 1);
    assert!(!entry.exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// A feature left out builds nothing, so it holds up no open:
/// one the user suppressed is due nowhere, and one that does not build without
/// it is not tried again where why it is left out is kept.
#[test]
fn a_part_with_features_suppressed_opens_with_nothing_to_build() {
    let dir = scratch("suppressed-kept");
    let with_cache = || Options {
        results_cache: Some(dir.join("cache")),
        ..Options::default()
    };
    let mut e = Engine::with_options(0, with_cache());
    let doc = part(&mut e, "Brackets");
    let first = boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let second = boss(&mut e, doc, 30.0, 0.0, 10.0, 10.0, 8.0);
    fillet(&mut e, doc, 20.0, 0.0, 2.0);
    let left_out = |e: &mut Engine, feature: &str| {
        let on = json!({"doc": doc, "features": [feature], "suppressed": true});
        call(e, "feature.suppress", on);
    };
    let file = dir.join("Brackets.vola");
    let opened = |e: &mut Engine, options: Options| {
        let mut want = state(e, doc);
        want["undo"] = json!([]);
        want["redo"] = json!([]);
        call(e, "doc.save", json!({"doc": doc, "path": file}));
        let mut other = Engine::with_options(0, options);
        let info = call(
            &mut other,
            "doc.open",
            json!({"path": file, "rebuild_later": true}),
        );
        let id: DocId = serde_json::from_value(info["id"].clone()).unwrap();
        let due = info["rebuild"]["objects"].as_array().map_or(0, Vec::len);
        if due > 0 {
            call(&mut other, "doc.rebuild", json!({"doc": id}));
        }
        assert_eq!(state(&mut other, id), want);
        due
    };
    left_out(&mut e, &second);
    assert_eq!(opened(&mut e, Options::default()), 0);
    // the fillet is on the first: it goes with it
    left_out(&mut e, &first);
    assert_eq!(opened(&mut e, with_cache()), 0);
    assert_eq!(opened(&mut e, Options::default()), 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// A part with a fillet too big for its body (made, failing, its body
/// shown as it was before it), a fillet that fails because a variable it
/// follows does not fit, a sketch hidden, labels in every character, the
/// bar rolled back: saved and opened in another engine it is the same part
/// feature by feature, status by status, message by message, body by body;
/// the failures stay failures, the history is empty, and editing it goes
/// on from there.
#[test]
fn a_part_with_failures_in_it_saves_and_opens_with_the_same_failures() {
    let dir = scratch("failures");
    let mut e = Engine::new(0);
    let doc = brackets(&mut e);
    // a fillet too big: made, and failing
    let big = fillet(&mut e, doc, 40.0, 0.0, 50.0);
    assert_eq!(big["recompute"]["ok"], false);
    // a fillet that follows a variable, then a value it does not fit
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "1"}),
    );
    let third = fillet(&mut e, doc, 60.0, 0.0, 1.0);
    let name = third["feature"].as_str().unwrap().to_owned();
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": name}));
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": name, "expressions": {"radius": "=r"},
               "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": got["call"]["inputs"]["edges"]}, "params": {"radius": 1.0}, "options": {"type": "fillet"}}}),
    );
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "40", "comment": "too big"}),
    );
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": "Sketch1", "visible": false}),
    );
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Plate <&> \"one\" \u{1}ä幅"}),
    );
    let before = state(&mut e, doc);
    let kinds: Vec<(String, String)> = before["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["name"].as_str().unwrap().to_owned(),
                f["status"]["state"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        kinds.iter().filter(|(_, s)| s == "error").count(),
        2,
        "{kinds:?}"
    );
    let want_volumes = volumes(&e, doc);
    // saved with the app's sections, closed, opened by another engine
    let file = dir.join("Brackets.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": file, "data": {"view": {"camera": null}, "materials": {"a": [1, 2.5]}}}),
    );
    let mut other = Engine::new(0);
    let opened = open(&mut other, &file);
    let after = state(&mut other, opened);
    let mut want = before.clone();
    want["undo"] = json!([]);
    want["redo"] = json!([]);
    assert_eq!(after, want, "the same part, failures and all; no history");
    assert_eq!(volumes(&other, opened), want_volumes);
    let d = call(&mut other, "doc.data", json!({"doc": opened}));
    assert_eq!(d["sections"]["materials"], json!({"a": [1, 2.5]}));
    // opening built nothing that was built; the failed ones are decided
    // again and fail again
    let cancel = other.cancel.clone();
    let again = other.docs.get_mut(&opened).unwrap().rebuild(&cancel);
    assert!(
        again.built.is_empty() && again.failed.is_empty(),
        "{again:?}"
    );
    // edits go on: the variable mended, the failures mend and build
    let t = call(
        &mut other,
        "variable.set",
        json!({"doc": opened, "name": "r", "expression": "1.5"}),
    );
    for f in t["part"]["features"].as_array().unwrap() {
        if f["name"] == name.as_str() {
            assert_eq!(f["status"]["state"], "ok", "{f}");
        }
    }
    assert_eq!(t["undo"][0], "Edit Variable");
    let t = call(&mut other, "doc.undo", json!({"doc": opened}));
    assert_eq!(status_of(&t, &name)["state"], "error");
    assert_eq!(status_of(&t, &name)["summary"]["en"], "r is not valid here");
    let _ = std::fs::remove_dir_all(dir);
}

/// The bar rolled back is saved where it was: what is under it is not built
/// in the file, and the part opens with the bar there and builds the rest
/// when it is moved, to the volumes it had.
#[test]
fn a_part_saved_with_the_bar_rolled_back_opens_there_and_builds_the_rest_on_demand() {
    let dir = scratch("bar");
    let mut e = Engine::new(0);
    let doc = brackets(&mut e);
    let full = volumes(&e, doc);
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": "Extrude001"}),
    );
    let rolled = volumes(&e, doc);
    assert_eq!(rolled.len(), 2);
    let file = dir.join("Bar.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut other = Engine::new(0);
    let opened = open(&mut other, &file);
    assert_eq!(volumes(&other, opened), rolled);
    assert_eq!(tree(&mut other, opened)["part"]["tip"], "Extrude001");
    // the bar back to the end: the rest is built
    call(
        &mut other,
        "feature.set_tip",
        json!({"doc": opened, "feature": "Fillet"}),
    );
    let now = volumes(&other, opened);
    assert_eq!(
        now.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>(),
        full.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A part with nothing in it, and one with only a sketch, save and open.
#[test]
fn an_empty_part_and_a_part_of_one_sketch_round_trip() {
    let dir = scratch("empty");
    let mut e = Engine::new(0);
    let empty = part(&mut e, "Empty");
    let sketched = part(&mut e, "Sketched");
    rectangle(&mut e, sketched, 0.0, 0.0, 5.0, 5.0);
    for (doc, name) in [(empty, "Empty"), (sketched, "Sketched")] {
        let file = dir.join(format!("{name}.vola"));
        call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
        let mut other = Engine::new(0);
        let back = open(&mut other, &file);
        let (a, b) = (state(&mut e, doc), state(&mut other, back));
        assert_eq!(a["part"], b["part"], "{name}");
        assert_eq!(a["objects"], b["objects"], "{name}");
        assert_eq!(b["undo"], json!([]));
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A body no later feature changes is written once in the features'
/// results. After `brackets` two Delete Bodies each
/// hold every body they keep: the first the filleted body and the second
/// body as the Fillet and the second Extrude left them, the second the
/// filleted body; so of the seven body entries the six features hold,
/// three point back at the entry that wrote the same body before. Opened
/// in another engine every feature's result is the same, element by
/// element and id by id, and an edit before them builds the same in both.
#[test]
fn a_body_no_feature_changes_is_written_once() {
    let dir = scratch("written-once");
    let mut e = Engine::new(0);
    let doc = brackets(&mut e);
    for body in ["Extrude002", "Extrude001"] {
        let r = call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": tool_call("feature.delete_body", json!({"bodies": wholes(&[body])}), json!({}), json!({}))}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
    }
    let file = dir.join("Brackets.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let f = cad_files::read(&file).unwrap();
    let (_, index) = f.features.as_ref().expect("the features' results");
    let index: Vec<Value> = serde_json::from_slice(&index.0).unwrap();
    let bodies: Vec<(usize, &Value)> = index
        .iter()
        .enumerate()
        .filter(|(_, x)| x["role"] == "body")
        .collect();
    let pointing: Vec<(usize, u64)> = bodies
        .iter()
        .filter_map(|(k, x)| x["same_as"].as_u64().map(|at| (*k, at)))
        .collect();
    assert_eq!((bodies.len(), pointing.len()), (7, 3), "{index:?}");
    for (k, at) in pointing {
        let to = &index[at as usize];
        assert!(at < k as u64 && to["same_as"].is_null(), "{k} -> {at}");
        assert_eq!(to["body"], index[k]["body"], "{k} -> {at}");
    }
    let mut other = Engine::new(0);
    let back = open(&mut other, &file);
    assert_eq!(results(&other, back), results(&e, doc));
    for (e, doc) in [(&mut e, doc), (&mut other, back)] {
        resize(e, doc, "Sketch1", 0.0, 0.0, 22.0, 10.0);
    }
    assert_eq!(results(&other, back), results(&e, doc));
    let _ = std::fs::remove_dir_all(dir);
}

// ----------------------------------------------------------- Save and kin

/// Save, Save As, a save that keeps the name, a copy: what each does to
/// the document's file, name, uid and unsaved flag, and to the file it
/// writes.
#[test]
fn save_as_keep_name_and_copy_do_what_the_protocol_says() {
    let dir = scratch("saveas");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Untitled");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let uid = e.docs[&doc].uid.clone();
    // no file yet
    let why = refused(&mut e, "doc.save", json!({"doc": doc}));
    assert_eq!(
        why,
        "This document has not been saved yet. Use Save As… to choose a file."
    );
    assert!(tree(&mut e, doc)["modified"].as_bool().unwrap());
    // a copy needs no file of its own: the document stays as it was
    let copy = dir.join("copies").join("Copy.vola");
    let info = call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": copy, "copy": true}),
    );
    assert_eq!(
        (
            info["label"].clone(),
            info["path"].clone(),
            info["modified"].clone()
        ),
        (json!("Untitled"), Value::Null, json!(true))
    );
    assert!(copy.is_file());
    // Save As takes the file's name, and is saved
    let a = dir.join("deep").join("er").join("Alpha.vola");
    let info = call(&mut e, "doc.save", json!({"doc": doc, "path": a}));
    assert_eq!(
        (info["label"].clone(), info["modified"].clone()),
        (json!("Alpha"), json!(false))
    );
    assert_eq!(info["path"], json!(a));
    assert_eq!(tree(&mut e, doc)["part"]["label"], "Alpha");
    // saved in place: the same file
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Plate"}),
    );
    assert!(tree(&mut e, doc)["modified"].as_bool().unwrap());
    let info = call(&mut e, "doc.save", json!({"doc": doc}));
    assert_eq!(
        (info["path"].clone(), info["modified"].clone()),
        (json!(a), json!(false))
    );
    // what shows, a document's rename, a section: nothing is unsaved
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": "Sketch1", "visible": false}),
    );
    call(&mut e, "doc.rename", json!({"doc": doc, "name": "Renamed"}));
    assert!(!tree(&mut e, doc)["modified"].as_bool().unwrap());
    // Save As that keeps the name
    let b = dir.join("Beta.vola");
    let info = call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": b, "keep_name": true}),
    );
    assert_eq!(
        (info["label"].clone(), info["path"].clone()),
        (json!("Renamed"), json!(b))
    );
    // a copy leaves file, name and unsaved flag
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Plate2"}),
    );
    let c = dir.join("Gamma.vola");
    let info = call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": c, "copy": true}),
    );
    assert_eq!(
        (
            info["label"].clone(),
            info["path"].clone(),
            info["modified"].clone()
        ),
        (json!("Renamed"), json!(b), json!(true))
    );
    // every file is the document, its uid kept
    for (f, label) in [
        (&copy, "Extrude"),
        (&a, "Plate"),
        (&b, "Plate"),
        (&c, "Plate2"),
    ] {
        let mut other = Engine::new(0);
        let back = open(&mut other, f);
        assert_eq!(other.docs[&back].uid, uid, "{f:?}");
        assert_eq!(
            tree(&mut other, back)["part"]["features"][0]["label"],
            json!(label)
                .as_str()
                .map(|l| if l == "Extrude" { "Boss-Extrude1" } else { l })
                .unwrap(),
            "{f:?}"
        );
    }
    // not this engine's file, or not a file name (its own in any case,
    // `x.VOLA`, is one)
    for bad in ["x.FCStd", "x", "x.vola.txt"] {
        let why = refused(
            &mut e,
            "doc.save",
            json!({"doc": doc, "path": dir.join(bad)}),
        );
        assert!(why.contains(".vola"), "{bad}: {why}");
        assert!(!dir.join(bad).exists());
    }
    assert_eq!(
        tree(&mut e, doc)["path"],
        json!(b),
        "refused saves change nothing"
    );
    // nothing is left beside the files
    for d in [dir.join("deep").join("er"), dir.clone(), dir.join("copies")] {
        for f in std::fs::read_dir(d).unwrap() {
            let n = f.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!n.ends_with(".tmp"), "{n}");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A file that names itself in its `file` section (the PDM's `item.vola`, its
/// name its title) opens by that name, not its file's; a name of spaces
/// is none; an autosave by the name it is recovered as.
#[test]
fn a_file_that_names_itself_opens_by_that_name() {
    let dir = scratch("named");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Pump Housing");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let item = dir.join("branch").join("item.vola");
    let named = |name: &str| json!({"file": {"kind": "part", "version": 2, "name": name}});
    let info = call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": item, "keep_name": true, "data": named("Pump Housing")}),
    );
    assert_eq!(info["label"], "Pump Housing");
    let mut other = Engine::new(0);
    let back = open(&mut other, &item);
    let t = tree(&mut other, back);
    assert_eq!(
        (t["label"].clone(), t["part"]["label"].clone()),
        (json!("Pump Housing"), json!("Pump Housing"))
    );
    // no name of its own: its file's
    let blank = dir.join("blank").join("item.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": blank, "copy": true, "data": named("  ")}),
    );
    let mut third = Engine::new(0);
    let back = open(&mut third, &blank);
    assert_eq!(tree(&mut third, back)["label"], "item");
    // recovered, by the name asked
    let mut fourth = Engine::new(0);
    let info = call(
        &mut fourth,
        "doc.open",
        json!({"path": item, "recovered": {"file": null, "label": "Part3"}}),
    );
    assert_eq!(info["label"], "Part3");
    let _ = std::fs::remove_dir_all(dir);
}

/// A save that cannot be written says so and changes nothing: not the
/// document's file, name or unsaved flag, and an old file at the place is
/// as it was.
#[test]
fn a_save_that_cannot_be_written_changes_nothing_and_leaves_the_old_file() {
    let dir = scratch("cannot");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let old = std::fs::read(&file).unwrap();
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "New"}),
    );
    // a folder in the way of the temporary file
    let tmp = cad_files::temporary(&file);
    std::fs::create_dir_all(&tmp).unwrap();
    let why = refused(&mut e, "doc.save", json!({"doc": doc}));
    assert!(why.contains("P.vola"), "{why}");
    assert_eq!(std::fs::read(&file).unwrap(), old);
    let t = tree(&mut e, doc);
    assert!(t["modified"].as_bool().unwrap());
    assert_eq!(t["path"], json!(file));
    // a file where the folder should be
    let under_file = file.join("inside").join("Q.vola");
    let why = refused(&mut e, "doc.save", json!({"doc": doc, "path": under_file}));
    assert!(why.contains("could not be written"), "{why}");
    assert_eq!(tree(&mut e, doc)["path"], json!(file));
    // mended, the save goes through
    std::fs::remove_dir_all(&tmp).unwrap();
    let info = call(&mut e, "doc.save", json!({"doc": doc}));
    assert_eq!(info["modified"], false);
    let _ = std::fs::remove_dir_all(dir);
}

/// Sections stored unread: a value replaces its section, null removes it,
/// one not named stays; they are in the file and come back; a section of
/// any name, any JSON.
#[test]
fn sections_merge_replace_and_remove_and_come_back_from_the_file() {
    let dir = scratch("sections");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "S");
    let file = dir.join("S.vola");
    let odd = json!({"deep": {"x": [1, 2.5e-9, -0.0, 1e300], "t": "ü\u{1}\"", "n": null}});
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": file, "data": {"view": {"a": 1}, "drawing": odd, "a/b": 3, "../x": 4, "": 5, "x.json": 6, "x": 7}}),
    );
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "data": {"view": {"a": 2}, "drawing": null, "extra": true}}),
    );
    let mut other = Engine::new(0);
    let back = open(&mut other, &file);
    let d = call(&mut other, "doc.data", json!({"doc": back}));
    assert_eq!(
        d["sections"],
        json!({"view": {"a": 2}, "extra": true, "a/b": 3, "../x": 4, "": 5, "x.json": 6, "x": 7})
    );
    let read = cad_files::read(&file).unwrap();
    assert!(read.app.contains_key("../x") && read.app.contains_key(""));
    let _ = std::fs::remove_dir_all(dir);
}

/// A refused save leaves the sections as they were: a request refused
/// changes nothing.
#[test]
fn a_refused_save_changes_no_section() {
    let dir = scratch("sections-refused");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "S");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": dir.join("S.vola"), "data": {"view": {"a": 1}}}),
    );
    let before = call(&mut e, "doc.data", json!({"doc": doc}));
    let _ = refused(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": dir.join("no.txt"), "data": {"later": 1, "view": null}}),
    );
    assert_eq!(call(&mut e, "doc.data", json!({"doc": doc})), before);
    // nor does one whose file cannot be written (a folder in the way)
    std::fs::create_dir_all(cad_files::temporary(&dir.join("S.vola"))).unwrap();
    let _ = refused(
        &mut e,
        "doc.save",
        json!({"doc": doc, "data": {"later": 1, "view": null}}),
    );
    assert_eq!(call(&mut e, "doc.data", json!({"doc": doc})), before);
    let _ = std::fs::remove_dir_all(dir);
}

// --------------------------------------------------------- opening twice

/// A file already open is answered by the open document, however it is
/// asked for when the path is the same; a closed one opens anew; what is
/// not there, not a file, or not this engine's is refused by name.
#[test]
fn opening_a_file_open_gives_the_open_document_and_what_cannot_open_is_refused_by_name() {
    let dir = scratch("twice");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    // the document is open as that file
    assert_eq!(open(&mut e, &file), doc);
    assert_eq!(
        call(&mut e, "doc.list", json!({}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    call(&mut e, "doc.close", json!({"doc": doc}));
    let again = open(&mut e, &file);
    assert_ne!(
        again, doc,
        "closed, so opened anew with a number of its own"
    );
    assert_eq!(open(&mut e, &file), again);
    // refused, by what is there: never by its name
    for (path, says) in [
        (dir.join("none.vola"), "the file does not exist"),
        (dir.clone(), "could not be read"),
        (dir.join("Other.FCStd"), "the file does not exist"),
    ] {
        let why = refused(&mut e, "doc.open", json!({"path": path}));
        assert!(why.contains(says), "{path:?}: {why}");
    }
    // a folder with the file's name
    let folder = dir.join("Folder.vola");
    std::fs::create_dir_all(&folder).unwrap();
    let why = refused(&mut e, "doc.open", json!({"path": folder}));
    assert!(why.contains("Folder.vola could not be read"), "{why}");
    assert_eq!(
        call(&mut e, "doc.list", json!({}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The same file opened by another spelling of its path is the document
/// open; a copy of the file beside it (the same uid by design) is a second
/// document, with a journal of its own: one's work is recovered whatever
/// the other does, and closing the other does not take it.
#[test]
fn two_documents_of_one_file_keep_journals_of_their_own() {
    let dir = scratch("twodocs");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    call(&mut e, "doc.close", json!({"doc": doc}));
    let a = open(&mut e, &file);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    assert_eq!(
        open(&mut e, &dir.join("sub").join("..").join("P.vola")),
        a,
        "another spelling of the path is the same file"
    );
    let copy = dir.join("Q.vola");
    std::fs::copy(&file, &copy).unwrap();
    let b = open(&mut e, &copy);
    assert_ne!(a, b, "a copy is a document of its own");
    assert_eq!(e.docs[&a].uid, e.docs[&b].uid, "the same uid");
    call(
        &mut e,
        "object.set_label",
        json!({"doc": a, "object": "Extrude", "label": "A's work"}),
    );
    call(
        &mut e,
        "object.set_label",
        json!({"doc": b, "object": "Extrude", "label": "B's work"}),
    );
    assert_ne!(
        journal_of(&e, a, &dir),
        journal_of(&e, b, &dir),
        "a journal of its own"
    );
    call(&mut e, "doc.close", json!({"doc": b}));
    let want = state(&mut e, a);
    let journal = journal_of(&e, a, &dir);
    drop(e);
    let (mut again, back) = recovered(&journal, options).expect("A's work is still in its journal");
    assert_eq!(state(&mut again, back), want);
    let _ = std::fs::remove_dir_all(dir);
}

// ----------------------------------------------------- recovered autosaves

/// An autosave (a copy) opened as the document it copies: its file is the
/// original's, its name and uid the original's, Save writes the original
/// and leaves the autosave alone; one of a document never saved has no
/// file and Save As names one; one of a document already open answers the
/// open document.
#[test]
fn a_recovered_autosave_is_the_document_it_copies_and_saves_to_the_original() {
    let dir = scratch("recover-auto");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Plate");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let original = dir.join("Plate.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": original}));
    let uid = e.docs[&doc].uid.clone();
    // unsaved work, autosaved
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 14.0, 10.0);
    let auto = dir.join("recovery").join("auto-1.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": auto, "copy": true}),
    );
    let auto_bytes = std::fs::read(&auto).unwrap();
    let want_volumes = volumes(&e, doc);
    // the app starts again: another engine, the autosave recovered
    let mut other = Engine::new(0);
    let r = call(
        &mut other,
        "doc.open",
        json!({"path": auto, "recovered": {"file": original, "label": "Plate"}}),
    );
    let back: DocId = serde_json::from_value(r["id"].clone()).unwrap();
    assert_eq!(
        (r["path"].clone(), r["label"].clone()),
        (json!(original), json!("Plate"))
    );
    assert_eq!(other.docs[&back].uid, uid);
    assert_eq!(
        volumes(&other, back),
        want_volumes,
        "the work that was unsaved"
    );
    // Save writes the original, never the autosave
    let before_original = std::fs::read(&original).unwrap();
    call(&mut other, "doc.save", json!({"doc": back}));
    assert_ne!(std::fs::read(&original).unwrap(), before_original);
    assert_eq!(std::fs::read(&auto).unwrap(), auto_bytes);
    // the original now holds the recovered work
    let mut third = Engine::new(0);
    let saved = open(&mut third, &original);
    assert_eq!(volumes(&third, saved), want_volumes);
    // a document already open as that file answers for its autosave
    let again = call(
        &mut other,
        "doc.open",
        json!({"path": auto, "recovered": {"file": original, "label": "Plate"}}),
    );
    assert_eq!(again["id"], r["id"]);
    // an autosave of a document never saved: no file, Save As names one
    let mut fresh = Engine::new(0);
    let r = call(
        &mut fresh,
        "doc.open",
        json!({"path": auto, "recovered": {"file": null, "label": "Untitled 3"}}),
    );
    let nameless: DocId = serde_json::from_value(r["id"].clone()).unwrap();
    assert_eq!(
        (r["path"].clone(), r["label"].clone()),
        (Value::Null, json!("Untitled 3"))
    );
    assert_eq!(
        refused(&mut fresh, "doc.save", json!({"doc": nameless})),
        "This document has not been saved yet. Use Save As… to choose a file."
    );
    let named = dir.join("Named.vola");
    let info = call(
        &mut fresh,
        "doc.save",
        json!({"doc": nameless, "path": named}),
    );
    assert_eq!(info["label"], "Named");
    let _ = std::fs::remove_dir_all(dir);
}

/// An autosave in the middle of an edit session, and at every moment of
/// work, writes a copy and touches nothing of the document or its
/// journal: after any number of them a crash recovers the document.
#[test]
fn autosaves_at_every_moment_leave_the_journal_and_the_document_as_they_were() {
    let dir = scratch("autosaves");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let auto = |e: &mut Engine, k: usize| {
        call(
            e,
            "doc.save",
            json!({"doc": doc, "path": dir.join("auto").join(format!("a{k}.vola")), "copy": true}),
        );
    };
    auto(&mut e, 0);
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch1"}),
    );
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 14.0, 10.0);
    auto(&mut e, 1);
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 16.0, 10.0);
    auto(&mut e, 2);
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    auto(&mut e, 3);
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Plate"}),
    );
    auto(&mut e, 4);
    let want = state(&mut e, doc);
    // the copies are as they were at each moment
    let sizes: Vec<f64> = (0..5)
        .map(|k| {
            let mut o = Engine::new(0);
            let b = open(&mut o, &dir.join("auto").join(format!("a{k}.vola")));
            volumes(&o, b)[0].1.parse::<f64>().unwrap()
        })
        .collect();
    assert_eq!(sizes, vec![500.0, 700.0, 800.0, 800.0, 800.0]);
    let journal = journal_of(&e, doc, &dir);
    drop(e);
    let (mut again, back) =
        recovered(&journal, options).expect("the autosaves left the journal whole");
    assert_eq!(state(&mut again, back), want);
    let _ = std::fs::remove_dir_all(dir);
}

// ------------------------------------------------ saves in the middle of work

/// A save in the middle of an edit session (a sketch being drawn) writes
/// the document as it is, the session still open; committed it is one step,
/// aborted it is taken back; the file has the sketch as drawn so far.
#[test]
fn a_save_in_the_middle_of_an_edit_session_writes_it_as_drawn_and_leaves_it_open() {
    let dir = scratch("midsession");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch1"}),
    );
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 14.0, 10.0);
    let info = call(&mut e, "doc.save", json!({"doc": doc}));
    assert_eq!(info["modified"], false, "the file is the document as it is");
    // the session is still open: undo is still refused
    assert_eq!(
        refused(&mut e, "doc.undo", json!({"doc": doc})),
        "Finish what you are doing first"
    );
    let mut other = Engine::new(0);
    let back = open(&mut other, &file);
    assert_eq!(
        volumes(&other, back)[0].1,
        format!("{:.9}", 14.0 * 10.0 * 5.0),
        "the sketch as drawn so far"
    );
    // more work, then the commit: one step with all of it
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 16.0, 10.0);
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    let t = tree(&mut e, doc);
    assert_eq!(t["undo"][0], "Edit Sketch1");
    assert!(t["modified"].as_bool().unwrap(), "changed since the save");
    assert_eq!(t["undo"].as_array().unwrap().len(), 4);
    let _ = std::fs::remove_dir_all(dir);
}

/// A save in the middle of an edit session, then more work and a crash: the
/// journal recovers the document, the session's work in it.
#[test]
fn a_save_in_the_middle_of_an_edit_session_leaves_the_journal_recoverable() {
    let dir = scratch("midsession-crash");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch1"}),
    );
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 14.0, 10.0);
    call(&mut e, "doc.save", json!({"doc": doc}));
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 16.0, 10.0);
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Plate"}),
    );
    let want = state(&mut e, doc);
    let journal = journal_of(&e, doc, &dir);
    drop(e);
    let (mut again, back) = recovered(&journal, options).expect("recovered");
    assert_eq!(state(&mut again, back), want);
    let _ = std::fs::remove_dir_all(dir);
}

/// A session saved in the middle of and then discarded: the document is
/// the one before the session, which is not the file; it is unsaved.
#[test]
fn an_abort_after_a_save_in_the_session_leaves_the_document_unsaved() {
    let dir = scratch("abort-after-save");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch1"}),
    );
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 14.0, 10.0);
    call(&mut e, "doc.save", json!({"doc": doc}));
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    assert_eq!(
        volumes(&e, doc)[0].1,
        format!("{:.9}", 10.0 * 10.0 * 5.0),
        "the edit taken back"
    );
    assert!(
        tree(&mut e, doc)["modified"].as_bool().unwrap(),
        "the document differs from its file, which holds the edit"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A save in flight: the file is the document when it was asked for; work
/// done before it finishes is in the document and the journal; the answer
/// comes after; a crash right after recovers it all. A document closed
/// before its save finishes still has its file written.
#[test]
fn a_save_in_flight_writes_the_document_as_asked_and_the_work_after_it_is_not_lost() {
    let dir = scratch("inflight");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = brackets(&mut e);
    let file = dir.join("B.vola");
    let asked = state(&mut e, doc);
    let finish = save_later(&mut e, json!({"doc": doc, "path": file, "keep_name": true}));
    // work while the file is being written
    resize(&mut e, doc, "Sketch2", 30.0, 0.0, 14.0, 10.0);
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "During"}),
    );
    let info = finish(&mut e).unwrap().0;
    assert_eq!(info["modified"], true, "changed since the snapshot");
    // the file is the document as asked
    let mut other = Engine::new(0);
    let back = open(&mut other, &file);
    let got = state(&mut other, back);
    let mut features = asked["part"]["features"].clone();
    assert_eq!(
        features[0]["label"], "Boss-Extrude1",
        "as asked: before the label During"
    );
    features[0]["label"] = json!("Boss-Extrude1");
    assert_eq!(got["part"]["features"], features);
    assert_eq!(got["undo"], json!([]));
    // more work, a crash: all of it is recovered
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Fillet", "label": "After"}),
    );
    let live = state(&mut e, doc);
    let journal = journal_of(&e, doc, &dir);
    drop(e);
    let (mut again, back) = recovered(&journal, options.clone()).unwrap();
    assert_eq!(state(&mut again, back), live);
    // closed before it finishes: written all the same
    let mut e = Engine::with_options(0, options);
    let doc = part(&mut e, "C");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let other_file = dir.join("C.vola");
    let finish = save_later(&mut e, json!({"doc": doc, "path": other_file}));
    call(&mut e, "doc.close", json!({"doc": doc}));
    let answer = finish(&mut e).unwrap().0;
    assert_eq!(answer["path"], json!(other_file));
    assert!(cad_files::read(&other_file).is_ok());
    let _ = std::fs::remove_dir_all(dir);
}

/// The name a Save As gives is the document's for good: a crash right
/// after recovers the document under it.
#[test]
fn a_save_as_name_survives_a_crash() {
    let dir = scratch("saveas-crash");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "Brackets");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": dir.join("Renamed.vola")}),
    );
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "After"}),
    );
    let want = state(&mut e, doc);
    assert_eq!(want["label"], "Renamed");
    let journal = journal_of(&e, doc, &dir);
    drop(e);
    let (mut again, back) = recovered(&journal, options).expect("recovered");
    assert_eq!(state(&mut again, back), want);
    let _ = std::fs::remove_dir_all(dir);
}

/// The file is renamed into place on the save's worker and the journal is
/// started again on the engine's thread when the request in hand is done;
/// a crash in between (the rebuild of an edit made after the Save) must
/// not leave a journal that follows a file that is no more.
#[test]
fn a_crash_between_the_files_rename_and_the_journals_restart_is_recoverable() {
    let dir = scratch("window");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": file, "keep_name": true}),
    );
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Before"}),
    );
    // the second save is asked; the engine goes on with an edit...
    let work = match e.dispatch("doc.save", json!({"doc": doc})) {
        cad_engine::Reply::Later(work) => work,
        _ => panic!("a save answers later"),
    };
    e.flush_journals();
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "During"}),
    );
    // ...the worker has written the file and renamed it into place...
    let _finish = work();
    let want = state(&mut e, doc);
    let journal = journal_of(&e, doc, &dir);
    // ...and the process dies before the engine's thread finishes the save
    drop(e);
    let (mut again, back) = recovered(&journal, options).expect("the work is in the journal");
    assert_eq!(state(&mut again, back), want);
    let _ = std::fs::remove_dir_all(dir);
}

/// A save starts the journal that follows its file beside the journal,
/// puts the file in place, then moves that journal over the old one. A
/// crash after the file is in place and before the move leaves both: the
/// one beside, following the file there, is taken; one beside that does
/// not follow the file (the crash came before the file was in place) is
/// left for the journal.
#[test]
fn a_journal_left_beside_by_a_save_is_taken_when_it_follows_the_file() {
    let dir = scratch("next-journal");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let journal = journal_of(&e, doc, &dir);
    let old = std::fs::read(&journal).unwrap();
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Before"}),
    );
    call(&mut e, "doc.save", json!({"doc": doc}));
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "After"}),
    );
    let want = state(&mut e, doc);
    drop(e);
    // the crash after the file was put in place: the new journal still
    // beside, the old one (following the file before) in its place
    let next = journal.with_extension("journal-next");
    std::fs::rename(&journal, &next).unwrap();
    std::fs::write(&journal, &old).unwrap();
    let (mut again, back) = recovered(&journal, options.clone()).expect("the journal beside");
    assert_eq!(state(&mut again, back), want);
    assert!(!next.exists(), "it took the journal's place");
    // the journal goes on where it was
    call(
        &mut again,
        "object.set_label",
        json!({"doc": back, "object": "Extrude", "label": "Later"}),
    );
    let want = state(&mut again, back);
    drop(again);
    // a crash before the file was in place: the journal beside follows a
    // file that is not there, and the journal is taken
    std::fs::write(&next, &old).unwrap();
    let (mut third, back) = recovered(&journal, options).expect("the journal");
    assert_eq!(state(&mut third, back), want);
    assert!(!next.exists(), "the leftover is gone");
    let _ = std::fs::remove_dir_all(dir);
}

/// Two saves asked before the first finishes: the journal the last leaves
/// has every step since the file it follows, so a crash recovers the same
/// undo list and document.
#[test]
fn two_saves_in_flight_leave_a_journal_that_recovers_every_step() {
    let dir = scratch("twoinflight");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let (f1, f2) = (dir.join("One.vola"), dir.join("Two.vola"));
    let label = |e: &mut Engine, l: &str| {
        call(
            e,
            "object.set_label",
            json!({"doc": doc, "object": "Extrude", "label": l}),
        );
    };
    let finish1 = save_later(&mut e, json!({"doc": doc, "path": f1, "keep_name": true}));
    label(&mut e, "Between");
    let finish2 = save_later(&mut e, json!({"doc": doc, "path": f2, "keep_name": true}));
    label(&mut e, "AfterSecond");
    finish1(&mut e).unwrap();
    label(&mut e, "AfterFirstFinished");
    finish2(&mut e).unwrap();
    label(&mut e, "Last");
    let want = state(&mut e, doc);
    let journal = journal_of(&e, doc, &dir);
    drop(e);
    let (mut again, back) = recovered(&journal, options).expect("recovered");
    assert_eq!(
        state(&mut again, back),
        want,
        "every step: the undo list too"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A journal is the document's while it is open: closed whole, it is gone;
/// an engine that goes without closing it leaves it; a folder for journals
/// that cannot be made leaves the engine working without.
#[test]
fn a_journal_is_removed_by_a_close_kept_by_a_crash_and_missing_it_stops_nothing() {
    let dir = scratch("journals");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let closed = part(&mut e, "Closed");
    let open_one = part(&mut e, "Open");
    boss(&mut e, closed, 0.0, 0.0, 10.0, 10.0, 5.0);
    boss(&mut e, open_one, 0.0, 0.0, 10.0, 10.0, 5.0);
    let (jc, jo) = (journal_of(&e, closed, &dir), journal_of(&e, open_one, &dir));
    assert!(jc.is_file() && jo.is_file());
    call(&mut e, "doc.close", json!({"doc": closed}));
    assert!(!jc.exists(), "closed whole: nothing to recover");
    assert!(jo.is_file());
    drop(e);
    assert!(jo.is_file(), "an engine that went: its journal stays");
    // a folder for journals that is a file
    let blocked = dir.join("blocked");
    std::fs::write(&blocked, b"a file").unwrap();
    let mut e = Engine::with_options(
        0,
        Options {
            journal_dir: Some(blocked.join("in")),
            ..Options::default()
        },
    );
    let doc = part(&mut e, "NoJournal");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": dir.join("N.vola")}),
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(
        tree(&mut e, doc)["part"]["features"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "the sketch is left"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// What each feature's references found when it last built (their last
/// geometry) is kept with its result: saved, and opened
/// in another engine, the fillet reads its edge as it left it, though
/// opening built nothing.
#[test]
fn a_features_references_as_it_last_found_them_are_saved_and_opened() {
    let dir = scratch("refs");
    let mut e = Engine::new(0);
    let doc = brackets(&mut e);
    let refs_of = |e: &Engine, doc: DocId| -> Vec<String> {
        let d = &e.docs[&doc];
        d.model
            .doc
            .order()
            .iter()
            .filter_map(|id| d.results.ok(*id))
            .flat_map(|b| b.refs().to_vec())
            .map(|(made, found)| format!("{made:?} -> {found:?}"))
            .collect()
    };
    let before = refs_of(&e, doc);
    assert_eq!(before.len(), 1, "the fillet's edge: {before:?}");
    let file = dir.join("Refs.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut other = Engine::new(0);
    let opened = open(&mut other, &file);
    assert_eq!(refs_of(&other, opened), before);
}
