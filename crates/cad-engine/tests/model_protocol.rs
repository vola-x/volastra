//! The document model through the protocol: every mutating request an undo
//! step of its name that undoes and redoes whole, sessions and their
//! aborts, requests refused by code and message and leaving nothing, what
//! shows and the unsaved flag, rebuilds forced and not, deletes that ask,
//! documents beside each other in one engine, and the cache that makes an
//! undo build nothing.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::envelope::ErrorCode;
use common::*;
use serde_json::{Value, json};

/// Three bodies, a fillet on the first, a variable, and a sketch (Sketch4)
/// nothing uses yet.
fn base() -> (Engine, DocId) {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Brackets");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    boss(&mut e, doc, 30.0, 0.0, 10.0, 10.0, 8.0);
    boss(&mut e, doc, 60.0, 0.0, 15.0, 5.0, 3.0);
    fillet(&mut e, doc, 20.0, 0.0, 2.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "1"}),
    );
    let spare = rectangle(&mut e, doc, 100.0, 0.0, 5.0, 5.0);
    assert_eq!(spare, "Sketch4");
    (e, doc)
}

fn error_of(e: &mut Engine, method: &str, params: Value) -> cad_protocol::RpcError {
    match e.handle(method, params.clone()) {
        Ok(_) => panic!("{method} {params} was not refused"),
        Err(err) => err,
    }
}

/// What the engine refuses and what does not build go to the app by their
/// ids in the catalogue and their arguments, a message inside another too: the app draws them in its language. Their English goes
/// beside them, for a log, the Terminal and a reader without the id.
#[test]
fn a_refusal_and_a_failure_are_sent_by_id_with_their_arguments() {
    let (mut e, doc) = base();
    let refused = error_of(&mut e, "doc.tree", json!({"doc": 77}));
    let sent = serde_json::to_value(&refused).unwrap();
    assert_eq!(english(&sent["message"]), "That document is not open");
    assert_eq!(sent["text"]["id"], "engine-lib-that-document-is-not-open");
    let read: cad_protocol::RpcError = serde_json::from_value(sent).unwrap();
    assert_eq!(
        read.shown().id(),
        Some("engine-lib-that-document-is-not-open")
    );

    // a radius far too big for the second boss's corner
    let made = fillet(&mut e, doc, 30.0, 0.0, 50.0);
    let failure = &made["recompute"]["failures"][0]["message"];
    assert_eq!(
        failure["id"], "features-dressup-the-radius-mm-does-not-fit",
        "{made}"
    );
    assert_eq!(failure["args"]["radius"], 50.0);
    assert_eq!(failure["args"]["edges"]["id"], "features-dressup-all-of-n");
    assert_eq!(failure["en"], "The 50 mm radius does not fit its edge.");
    let status = status_of(&tree(&mut e, doc), "Fillet001");
    assert_eq!(
        status["summary"]["id"], "features-dressup-the-radius-does-not-fit",
        "{status}"
    );
    let read: cad_core::document::ObjectStatus = serde_json::from_value(status).unwrap();
    let cad_core::document::ObjectStatus::Error { message, .. } = read else {
        panic!("{read:?}")
    };
    assert_eq!(
        message.id(),
        Some("features-dressup-the-radius-mm-does-not-fit")
    );
    assert_eq!(message.english(), "The 50 mm radius does not fit its edge.");
}

/// Each kind of mutating request: one undo step that has its name, undone
/// to the exact state before (the part, the objects, the history, every
/// result element by element and id by id, built by nothing: they come
/// back from the cache) and redone to the exact state after.
#[test]
fn every_protocol_mutation_is_one_step_that_undoes_and_redoes_whole() {
    type Do = Box<dyn Fn(&mut Engine, DocId)>;
    let cases: Vec<(&str, &str, Do)> = vec![
        (
            "sketch.create",
            "New Sketch",
            Box::new(|e, d| {
                call(
                    e,
                    "sketch.create",
                    json!({"doc": d, "support": {"on": "base_plane", "plane": "XZ"}}),
                );
            }),
        ),
        (
            "sketch.apply",
            "Resize",
            Box::new(|e, d| {
                resize(e, d, "Sketch2", 30.0, 0.0, 14.0, 10.0);
            }),
        ),
        (
            "feature.create (an extrude)",
            "Extrude",
            Box::new(|e, d| {
                call(
                    e,
                    "feature.create",
                    json!({"doc": d, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": "Sketch4"}]}, "params": {"distance": 5.0}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
                );
            }),
        ),
        (
            "feature.create (a fillet)",
            "Fillet",
            Box::new(|e, d| {
                fillet(e, d, 0.0, 10.0, 1.0);
            }),
        ),
        (
            "feature.update",
            "Edit Feature",
            Box::new(|e, d| {
                let got = call(e, "feature.get", json!({"doc": d, "feature": "Fillet"}));
                call(
                    e,
                    "feature.update",
                    json!({"doc": d, "feature": "Fillet",
                "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": got["call"]["inputs"]["edges"]}, "params": {"radius": 1.0}, "options": {"type": "fillet"}}}),
                );
            }),
        ),
        (
            "feature.update (bound)",
            "Edit Feature",
            Box::new(|e, d| {
                let got = call(e, "feature.get", json!({"doc": d, "feature": "Fillet"}));
                call(
                    e,
                    "feature.update",
                    json!({"doc": d, "feature": "Fillet", "expressions": {"radius": "=r"},
                "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": got["call"]["inputs"]["edges"]}, "params": {"radius": 2.0}, "options": {"type": "fillet"}}}),
                );
            }),
        ),
        (
            "object.set_label",
            "Rename",
            Box::new(|e, d| {
                call(
                    e,
                    "object.set_label",
                    json!({"doc": d, "object": "Extrude001", "label": "Web"}),
                );
            }),
        ),
        (
            "object.delete (a fillet)",
            "Delete Fillet1",
            Box::new(|e, d| {
                call(e, "object.delete", json!({"doc": d, "object": "Fillet"}));
            }),
        ),
        (
            "object.delete (a body)",
            "Delete Boss-Extrude2",
            Box::new(|e, d| {
                call(
                    e,
                    "object.delete",
                    json!({"doc": d, "object": "Extrude001"}),
                );
            }),
        ),
        (
            "part.delete_features",
            "Delete 2 items",
            Box::new(|e, d| {
                call(
                    e,
                    "part.delete_features",
                    json!({"doc": d, "objects": ["Extrude002", "Sketch3"]}),
                );
            }),
        ),
        (
            "part.delete_features (named)",
            "Remove the web",
            Box::new(|e, d| {
                call(
                    e,
                    "part.delete_features",
                    json!({"doc": d, "objects": ["Extrude001"], "name": "Remove the web"}),
                );
            }),
        ),
        (
            "variable.set (made)",
            "Add Variable",
            Box::new(|e, d| {
                call(
                    e,
                    "variable.set",
                    json!({"doc": d, "name": "depth", "expression": "=r * 4", "comment": "mm"}),
                );
            }),
        ),
        (
            "variable.set (changed)",
            "Edit Variable",
            Box::new(|e, d| {
                call(
                    e,
                    "variable.set",
                    json!({"doc": d, "name": "r", "expression": "1.5"}),
                );
            }),
        ),
        (
            "variable.rename",
            "Rename Variable",
            Box::new(|e, d| {
                call(
                    e,
                    "variable.rename",
                    json!({"doc": d, "from": "r", "to": "radius"}),
                );
            }),
        ),
        (
            "variable.delete",
            "Delete Variable",
            Box::new(|e, d| {
                call(e, "variable.delete", json!({"doc": d, "name": "r"}));
            }),
        ),
        (
            "feature.move",
            "Reorder Boss-Extrude2",
            Box::new(|e, d| {
                call(
                    e,
                    "feature.move",
                    json!({"doc": d, "feature": "Extrude001", "after": "Extrude002"}),
                );
            }),
        ),
        (
            "feature.set_tip",
            "Roll Back",
            Box::new(|e, d| {
                call(
                    e,
                    "feature.set_tip",
                    json!({"doc": d, "feature": "Extrude001"}),
                );
            }),
        ),
    ];
    for (what, step, change) in cases {
        let (mut e, doc) = base();
        let before = state(&mut e, doc);
        let before_results = results(&e, doc);
        change(&mut e, doc);
        let after = state(&mut e, doc);
        let after_results = results(&e, doc);
        assert_eq!(after["undo"][0], step, "{what}");
        assert_eq!(
            after["undo"].as_array().unwrap().len(),
            before["undo"].as_array().unwrap().len() + 1,
            "{what}: one step"
        );
        assert!(
            after["part"] != before["part"] || after_results != before_results,
            "{what} changed something"
        );
        for round in 0..2 {
            call(&mut e, "doc.undo", json!({"doc": doc}));
            let undone = state(&mut e, doc);
            assert_eq!(undone["part"], before["part"], "{what}: undone ({round})");
            assert_eq!(undone["objects"], before["objects"], "{what}");
            assert_eq!(undone["undo"], before["undo"]);
            assert_eq!(undone["redo"][0], step);
            assert_eq!(
                results(&e, doc),
                before_results,
                "{what}: element by element, id by id"
            );
            let cancel = e.cancel.clone();
            let report = e.docs.get_mut(&doc).unwrap().rebuild(&cancel);
            assert!(
                report.built.is_empty(),
                "{what}: an undo builds nothing: {report:?}"
            );
            call(&mut e, "doc.redo", json!({"doc": doc}));
            let redone = state(&mut e, doc);
            assert_eq!(redone["part"], after["part"], "{what}: redone ({round})");
            assert_eq!(redone["objects"], after["objects"]);
            assert_eq!(redone["undo"], after["undo"]);
            assert_eq!(results(&e, doc), after_results, "{what}");
        }
    }
}

/// A session of several requests is one step, named for it; aborted it
/// leaves the document, its history and its results as they were, and no
/// object id it used is given again.
#[test]
fn a_session_is_one_step_and_an_aborted_one_leaves_nothing_but_the_ids_it_used() {
    let (mut e, doc) = base();
    let before = state(&mut e, doc);
    let before_results = results(&e, doc);
    let next_before = e.docs[&doc].model.doc.next_id();
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Sketch the web"}),
    );
    let web = boss(&mut e, doc, 100.0, 0.0, 5.0, 5.0, 5.0);
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": web, "label": "Web"}),
    );
    resize(&mut e, doc, "Sketch1", 0.0, 0.0, 22.0, 10.0);
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "3"}),
    );
    let inside = state(&mut e, doc);
    assert_eq!(
        inside["undo"], before["undo"],
        "the open step is not in the history yet"
    );
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    assert_eq!(state(&mut e, doc), before);
    assert_eq!(results(&e, doc), before_results);
    assert!(
        e.docs[&doc].model.doc.next_id() > next_before,
        "the ids it used stay used"
    );
    // kept: one step
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Sketch the web"}),
    );
    let web = boss(&mut e, doc, 100.0, 0.0, 5.0, 5.0, 5.0);
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": web, "label": "Web"}),
    );
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    let kept = state(&mut e, doc);
    assert_eq!(kept["undo"][0], "Sketch the web");
    assert_eq!(
        kept["undo"].as_array().unwrap().len(),
        before["undo"].as_array().unwrap().len() + 1
    );
    assert!(
        kept["objects"]
            .as_object()
            .unwrap()
            .keys()
            .any(|k| k.starts_with("Extrude00"))
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(state(&mut e, doc)["part"], before["part"]);
    // a session that changes nothing leaves no step
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Nothing"}),
    );
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    assert_eq!(state(&mut e, doc)["undo"], before["undo"]);
    // a session that changes and changes back leaves none either
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Back and forth"}),
    );
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Temp"}),
    );
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Boss-Extrude1"}),
    );
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    assert_eq!(state(&mut e, doc)["undo"], before["undo"]);
}

/// A request refused is refused by the code the app acts on, in words that
/// say what, and changes nothing: the state, the history and the
/// results are what they were.
#[test]
fn a_refused_request_has_its_code_and_its_words_and_changes_nothing() {
    let (mut e, doc) = base();
    let before = state(&mut e, doc);
    let before_results = results(&e, doc);
    let cases: Vec<(&str, Value, ErrorCode, &str)> = vec![
        (
            "doc.tree",
            json!({"doc": 77}),
            ErrorCode::DocumentNotFound,
            "That document is not open",
        ),
        (
            "doc.undo",
            json!({"doc": 77}),
            ErrorCode::DocumentNotFound,
            "That document is not open",
        ),
        (
            "variable.set",
            json!({"doc": 77, "name": "a", "expression": "1"}),
            ErrorCode::DocumentNotFound,
            "not open",
        ),
        (
            "object.delete",
            json!({"doc": doc, "object": "Nope"}),
            ErrorCode::ObjectNotFound,
            "no longer exists",
        ),
        (
            "object.set_label",
            json!({"doc": doc, "object": "XY_Plane", "label": "x"}),
            ErrorCode::ObjectNotFound,
            "no longer exists",
        ),
        (
            "object.set_visible",
            json!({"doc": doc, "object": "Nope", "visible": false}),
            ErrorCode::ObjectNotFound,
            "no longer",
        ),
        (
            "feature.set_tip",
            json!({"doc": doc, "feature": "Nope"}),
            ErrorCode::ObjectNotFound,
            "no longer",
        ),
        (
            "feature.move",
            json!({"doc": doc, "feature": "Nope"}),
            ErrorCode::ObjectNotFound,
            "no longer",
        ),
        (
            "part.delete_features",
            json!({"doc": doc, "objects": ["Extrude", "Nope"]}),
            ErrorCode::ObjectNotFound,
            "no longer",
        ),
        (
            "part.delete_features",
            json!({"doc": doc, "objects": []}),
            ErrorCode::InvalidParams,
            "Select what to delete",
        ),
        (
            "doc.undo",
            json!({}),
            ErrorCode::InvalidParams,
            "missing field `doc`",
        ),
        (
            "object.set_label",
            json!({"doc": doc, "object": "Extrude"}),
            ErrorCode::InvalidParams,
            "label",
        ),
        (
            "doc.transaction_commit",
            json!({"doc": doc}),
            ErrorCode::InvalidParams,
            "No transaction is open",
        ),
        (
            "doc.transaction_abort",
            json!({"doc": doc}),
            ErrorCode::InvalidParams,
            "No transaction is open",
        ),
        (
            "doc.rename",
            json!({"doc": doc, "name": "   "}),
            ErrorCode::InvalidParams,
            "Type a name",
        ),
        (
            "doc.set_file",
            json!({"doc": doc, "path": "/nowhere/x.vola"}),
            ErrorCode::InvalidParams,
            "That file does not exist",
        ),
        (
            "doc.frobnicate",
            json!({}),
            ErrorCode::NotImplemented,
            "doc.frobnicate is not supported yet",
        ),
        // a wing's sections of a body not there
        (
            "part.sections",
            json!({"doc": doc, "bodies": ["Nothing"]}),
            ErrorCode::InvalidParams,
            "none of those bodies is in the part",
        ),
    ];
    for (method, params, code, says) in cases {
        let err = error_of(&mut e, method, params.clone());
        assert_eq!(err.code, code, "{method} {params}: {}", err.message);
        assert!(
            err.message.contains(says),
            "{method} {params}: {}",
            err.message
        );
    }
    // the object a request names is said in its data
    let err = error_of(
        &mut e,
        "object.delete",
        json!({"doc": doc, "object": "Nope"}),
    );
    assert_eq!(err.data, Some(json!({"object": "Nope"})));
    assert_eq!(state(&mut e, doc), before);
    assert_eq!(results(&e, doc), before_results);
    // inside a session the undoing, redoing, deleting and moving wait
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Session"}),
    );
    for (m, p) in [
        ("doc.undo", json!({"doc": doc})),
        ("doc.redo", json!({"doc": doc})),
        ("doc.transaction_begin", json!({"doc": doc, "name": "Two"})),
        ("object.delete", json!({"doc": doc, "object": "Extrude"})),
        (
            "part.delete_features",
            json!({"doc": doc, "objects": ["Extrude"]}),
        ),
        ("feature.move", json!({"doc": doc, "feature": "Extrude"})),
    ] {
        let err = error_of(&mut e, m, p);
        assert_eq!(
            (err.code, err.message.as_str()),
            (ErrorCode::InvalidParams, "Finish what you are doing first"),
            "{m}"
        );
    }
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    assert_eq!(state(&mut e, doc), before);
}

/// A label empty, or all spaces, or the one it has, makes no step; a label
/// of any characters is kept as it is; a plane is no object to label.
#[test]
fn a_label_that_changes_nothing_makes_no_step_and_any_other_is_kept_exactly() {
    let (mut e, doc) = base();
    let steps = tree(&mut e, doc)["undo"].as_array().unwrap().len();
    for same in ["", "   ", "Boss-Extrude1"] {
        call(
            &mut e,
            "object.set_label",
            json!({"doc": doc, "object": "Extrude", "label": same}),
        );
        assert_eq!(
            tree(&mut e, doc)["undo"].as_array().unwrap().len(),
            steps,
            "{same:?}"
        );
    }
    for label in [
        "Plate <&> \"1\"",
        "名前 😀",
        "a\u{1}b",
        "  padded  ",
        &"long".repeat(2000),
    ] {
        call(
            &mut e,
            "object.set_label",
            json!({"doc": doc, "object": "Extrude", "label": label}),
        );
        assert_eq!(tree(&mut e, doc)["part"]["features"][0]["label"], label);
    }
    // the label of an object is not its name: the name stays
    assert_eq!(tree(&mut e, doc)["part"]["features"][0]["name"], "Extrude");
}

/// What shows is not work: hiding and showing make no step, are not
/// unsaved, are in the tree, and an undo leaves them as they are; a step
/// that changes the object is undone with what shows left alone.
#[test]
fn what_shows_is_no_step_not_unsaved_in_the_tree_and_left_by_undo() {
    let dir = scratch("shows");
    let (mut e, doc) = base();
    let file = dir.join("B.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let steps = tree(&mut e, doc)["undo"].as_array().unwrap().len();
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": "Extrude001", "visible": false}),
    );
    let t = tree(&mut e, doc);
    assert_eq!(t["objects"]["Extrude001"]["visible"], false);
    assert_eq!(t["part"]["features"][1]["visible"], false);
    assert_eq!(t["undo"].as_array().unwrap().len(), steps);
    assert_eq!(t["modified"], false, "looking is not work");
    // a step on the hidden object, undone: still hidden
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude001", "label": "Web"}),
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(tree(&mut e, doc)["objects"]["Extrude001"]["visible"], false);
    assert_eq!(
        tree(&mut e, doc)["part"]["features"][1]["label"],
        "Boss-Extrude2"
    );
    // shown again, saved and opened: the way it was left
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": "Extrude001", "visible": true}),
    );
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": "Sketch2", "visible": true}),
    );
    call(&mut e, "doc.save", json!({"doc": doc}));
    let mut other = Engine::new(0);
    let back: DocId =
        serde_json::from_value(call(&mut other, "doc.open", json!({"path": file}))["id"].clone())
            .unwrap();
    let t = tree(&mut other, back);
    assert_eq!(t["objects"]["Extrude001"]["visible"], true);
    assert_eq!(t["objects"]["Sketch2"]["visible"], true);
    assert_eq!(
        t["objects"]["Sketch1"]["visible"], false,
        "a sketch hidden by its extrude stays hidden"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The unsaved flag follows the work: new documents are unsaved only once
/// changed, saved ones are clean, an undo makes them unsaved (the file is
/// not the document), a rebuild, a rename and a view are not work.
#[test]
fn the_unsaved_flag_follows_the_work_and_not_the_looking() {
    let dir = scratch("modified");
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Flag");
    let flag = |e: &mut Engine| tree(e, doc)["modified"].as_bool().unwrap();
    assert!(!flag(&mut e), "a new part is not unsaved");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    assert!(flag(&mut e));
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": dir.join("F.vola")}),
    );
    assert!(!flag(&mut e));
    call(&mut e, "doc.recompute", json!({"doc": doc}));
    call(
        &mut e,
        "doc.rename",
        json!({"doc": doc, "name": "Other name"}),
    );
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": "Sketch1", "visible": true}),
    );
    assert!(!flag(&mut e), "a rebuild, a rename and a view are not work");
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Nothing"}),
    );
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    assert!(!flag(&mut e), "a session that changed nothing");
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "x"}),
    );
    assert!(flag(&mut e));
    call(&mut e, "doc.save", json!({"doc": doc}));
    assert!(!flag(&mut e));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(flag(&mut e), "an undo moves the document from its file");
    call(&mut e, "doc.redo", json!({"doc": doc}));
    // refused requests are not work
    call(&mut e, "doc.save", json!({"doc": doc}));
    let _ = refused(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "2x", "expression": "1"}),
    );
    let _ = refused(
        &mut e,
        "object.delete",
        json!({"doc": doc, "object": "Nope"}),
    );
    assert!(!flag(&mut e));
    let _ = std::fs::remove_dir_all(dir);
}

/// A rebuild that is not forced finds nothing out of date and reports
/// nothing; one that is forced rebuilds every feature, and says the part
/// changed.
#[test]
fn a_rebuild_not_forced_builds_nothing_and_one_forced_builds_everything() {
    let (mut e, doc) = base();
    let pointers = |e: &Engine| -> Vec<(u64, usize)> {
        e.docs[&doc]
            .results
            .built
            .iter()
            .filter_map(|(id, b)| {
                b.result
                    .as_ref()
                    .ok()
                    .map(|r| (id.0, std::sync::Arc::as_ptr(r) as *const u8 as usize))
            })
            .collect()
    };
    let before = pointers(&e);
    let r = call(&mut e, "doc.recompute", json!({"doc": doc, "force": false}));
    assert_eq!(
        (r["ok"].clone(), r["changed"].clone(), r["failures"].clone()),
        (json!(true), json!([]), json!([]))
    );
    assert_eq!(pointers(&e), before, "nothing was built");
    let r = call(&mut e, "doc.recompute", json!({"doc": doc}));
    assert_eq!(r["ok"], true);
    let changed: Vec<&str> = r["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    assert_eq!(changed.last(), Some(&"Part"));
    for name in ["Sketch1", "Extrude", "Extrude001", "Extrude002", "Fillet"] {
        assert!(changed.contains(&name), "{name} in {changed:?}");
    }
    let after = pointers(&e);
    assert_eq!(after.len(), before.len());
    assert!(
        after
            .iter()
            .zip(&before)
            .all(|(a, b)| a.0 == b.0 && a.1 != b.1),
        "every result built again"
    );
    // a forced rebuild is no step and no unsaved
    assert_eq!(tree(&mut e, doc)["undo"][0], "Rectangle");
}

/// Documents in one engine: each its own numbers, objects, history and
/// results; a change to one is nowhere in another; closing one leaves the
/// other.
#[test]
fn two_documents_in_one_engine_are_apart_in_everything() {
    let mut e = Engine::new(0);
    let a = part(&mut e, "A");
    let b = part(&mut e, "B");
    assert_ne!(a, b);
    boss(&mut e, a, 0.0, 0.0, 10.0, 10.0, 5.0);
    boss(&mut e, b, 0.0, 0.0, 20.0, 10.0, 5.0);
    let (ta, tb) = (tree(&mut e, a), tree(&mut e, b));
    assert_eq!(
        ta["part"]["features"][0]["name"], tb["part"]["features"][0]["name"],
        "each numbers its own"
    );
    assert_ne!(ta["uid"], tb["uid"]);
    call(&mut e, "doc.undo", json!({"doc": a}));
    assert_eq!(
        tree(&mut e, a)["part"]["features"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "the sketch is left"
    );
    assert_eq!(tree(&mut e, b), tb, "B is as it was");
    call(
        &mut e,
        "variable.set",
        json!({"doc": b, "name": "w", "expression": "3"}),
    );
    assert_eq!(tree(&mut e, a)["part"]["variables"], Value::Null);
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": a, "name": "Session"}),
    );
    assert_eq!(
        refused(&mut e, "doc.undo", json!({"doc": a})),
        "Finish what you are doing first"
    );
    call(&mut e, "doc.undo", json!({"doc": b}));
    call(&mut e, "doc.transaction_abort", json!({"doc": a}));
    let list = call(&mut e, "doc.list", json!({}));
    assert_eq!(list.as_array().unwrap().len(), 2);
    call(&mut e, "doc.close", json!({"doc": a}));
    assert_eq!(tree(&mut e, b)["part"]["features"][0]["name"], "Extrude");
    assert_eq!(
        refused(&mut e, "doc.tree", json!({"doc": a})),
        "That document is not open"
    );
}

/// A delete that asks says which features would fail that did not before,
/// in the order of the timeline, and changes nothing; the same delete not
/// asked is one step; the feature a delete leaves failing says why.
#[test]
fn a_delete_that_asks_names_what_it_would_break_and_changes_nothing() {
    let (mut e, doc) = base();
    let before = state(&mut e, doc);
    let before_results = results(&e, doc);
    for (objects, breaks) in [
        (vec!["Extrude"], vec!["Fillet1"]),
        (vec!["Extrude", "Extrude001", "Extrude002"], vec!["Fillet1"]),
        (vec!["Fillet"], vec![]),
        (vec!["Extrude001"], vec![]),
        (vec!["Extrude", "Fillet"], vec![]),
    ] {
        let r = call(
            &mut e,
            "part.delete_features",
            json!({"doc": doc, "objects": objects, "ask": true}),
        );
        let got: Vec<&str> = r["breaks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["label"].as_str().unwrap())
            .collect();
        assert_eq!(got, breaks, "{objects:?}");
        if breaks.is_empty() {
            // asked and nothing breaks: done, one step
            assert!(r.get("tree").is_some_and(|t| !t.is_null()), "{objects:?}");
            call(&mut e, "doc.undo", json!({"doc": doc}));
        } else {
            assert!(
                r.get("tree").is_none_or(Value::is_null),
                "{objects:?}: taken back"
            );
        }
        let now = state(&mut e, doc);
        assert_eq!(now["part"], before["part"], "{objects:?}");
        assert_eq!(now["objects"], before["objects"]);
        assert_eq!(results(&e, doc), before_results, "{objects:?}");
    }
    // not asked: done, one step, and what fails says why
    let r = call(
        &mut e,
        "part.delete_features",
        json!({"doc": doc, "objects": ["Extrude"]}),
    );
    assert_eq!(r["breaks"][0]["label"], "Fillet1");
    let t = &r["tree"];
    assert_eq!(t["undo"][0], "Delete Boss-Extrude1");
    let fillet = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "Fillet")
        .unwrap();
    assert_eq!(fillet["status"]["state"], "error");
    assert!(!text_of(&fillet["status"]["message"]).unwrap().is_empty());
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(state(&mut e, doc)["part"], before["part"]);
}

/// A sketch deleted from under the feature that used it: the feature fails
/// saying so, and its row has no child that is not there.
#[test]
fn deleting_a_sketch_leaves_no_ghost_child_under_the_feature_that_used_it() {
    let (mut e, doc) = base();
    let t = call(
        &mut e,
        "object.delete",
        json!({"doc": doc, "object": "Sketch1"}),
    );
    let extrude = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "Extrude")
        .unwrap();
    assert_eq!(extrude["status"]["state"], "error");
    assert_eq!(extrude["children"], json!([]), "{extrude}");
    assert!(t["objects"].get("Sketch1").is_none());
}

/// The bar and the timeline through the protocol: the bar at a sketch a
/// feature absorbed is between them, the sketch let loose above it, the
/// bar back at the end builds what it uncovered, a feature moved after
/// itself is no move.
#[test]
fn the_bar_and_the_timeline_move_by_name_and_are_undone() {
    let (mut e, doc) = base();
    let t0 = tree(&mut e, doc);
    assert_eq!(t0["part"]["tip"], "Sketch4");
    let t = call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": "Sketch2"}),
    );
    // the bar between the sketch and the feature that absorbed it: the
    // sketch a row of its own above the bar, the feature not built, only
    // the first body is
    assert_eq!(t["part"]["tip"], "Sketch2");
    assert_eq!(t["part"]["bodies"].as_array().unwrap().len(), 1);
    let t = call(&mut e, "feature.set_tip", json!({"doc": doc}));
    assert_eq!(
        t["part"]["bodies"].as_array().unwrap().len(),
        0,
        "before the first: nothing built"
    );
    let t = call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": "Sketch4"}),
    );
    assert_eq!(t["part"]["bodies"], t0["part"]["bodies"]);
    assert_eq!(volumes(&e, doc).len(), 3);
    // undo three bar moves
    for _ in 0..3 {
        call(&mut e, "doc.undo", json!({"doc": doc}));
    }
    assert_eq!(tree(&mut e, doc)["undo"], t0["undo"]);
    // a bar at the feature it is under is no step
    let steps = tree(&mut e, doc)["undo"].as_array().unwrap().len();
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": "Sketch4"}),
    );
    assert_eq!(tree(&mut e, doc)["undo"].as_array().unwrap().len(), steps);
}

/// The same requests on an engine that rebuilds on one thread, on two and
/// on eight give the same part element by element and id by id, after the
/// builds, an edit of a body in the middle, an undo and a redo: the
/// scheduler's order never reaches the names.
#[test]
fn the_number_of_threads_never_changes_what_is_built_or_its_ids() {
    let make = |threads: usize| -> (Engine, DocId) {
        let mut e = Engine::with_options(
            0,
            cad_engine::Options {
                threads,
                ..Default::default()
            },
        );
        let doc = part(&mut e, "Threads");
        for k in 0..18 {
            boss(
                &mut e,
                doc,
                15.0 * (k % 6) as f64,
                12.0 * (k / 6) as f64,
                10.0 + (k % 3) as f64,
                8.0,
                3.0 + (k % 5) as f64,
            );
        }
        for k in [0, 4, 9, 13] {
            fillet(
                &mut e,
                doc,
                15.0 * (k % 6) as f64 + 10.0 + (k % 3) as f64,
                12.0 * (k / 6) as f64,
                1.0,
            );
        }
        (e, doc)
    };
    let (mut one, d1) = make(1);
    let want = results(&one, d1);
    for threads in [2usize, 8] {
        let (many, d) = make(threads);
        assert_eq!(results(&many, d), want, "{threads} threads");
    }
    // an edit, an undo, a redo, then a forced rebuild: the same on each
    let steps = |e: &mut Engine, doc: DocId| -> Vec<Vec<(u64, Vec<String>)>> {
        resize(e, doc, "Sketch5", 75.0, 0.0, 13.0, 8.0);
        let edited = results(e, doc);
        call(e, "doc.undo", json!({"doc": doc}));
        let undone = results(e, doc);
        call(e, "doc.redo", json!({"doc": doc}));
        call(e, "doc.recompute", json!({"doc": doc}));
        vec![edited, undone, results(e, doc)]
    };
    let want_steps = steps(&mut one, d1);
    for threads in [2usize, 8] {
        let (mut many, d) = make(threads);
        assert_eq!(
            steps(&mut many, d),
            want_steps,
            "{threads} threads, after edits"
        );
    }
}
