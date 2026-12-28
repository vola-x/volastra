//! The journal through the protocol: a crash after every request of a
//! long script that makes every kind of record (steps, undo, redo, what
//! shows, sessions kept and aborted, deletes that ask, a rename, a file
//! set, saves that start the journal again), recovered in a fresh engine
//! each time; the last write cut in half after each; journals that are
//! stale, damaged, or of another make; generations of crash and work; and
//! a log trimmed by a small budget.

mod common;

use cad_core::ids::DocId;
use cad_engine::{Engine, Options};
use cad_features::Feature;
use cad_model::journal::Journal;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A crash at this moment: the journal as it is, copied, recovered by a
/// fresh engine (its state), or why not.
fn crash(journal: &Path, dir: &Path, k: usize) -> Result<(Engine, DocId), String> {
    let copy = dir.join(format!("crash-{k}.journal"));
    std::fs::copy(journal, &copy).unwrap();
    recovered(&copy, Options::default())
}

/// A long life of a part, a request at a time. After every request the
/// engine is "crashed" and a fresh one recovers the journal: its state is
/// the live one, or, with a session open, the one before the session began
/// (the journal keeps a session when it is kept); and when the request
/// wrote a single entry, the entry cut in half recovers the state before.
#[test]
fn a_crash_after_any_request_of_a_long_life_recovers_the_state_it_had() {
    let dir = scratch("life");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "Life");
    let journal = journal_of(&e, doc, &dir);
    let mut k = 0usize;
    let mut previous = state(&mut e, doc);
    let mut before_session: Option<Value> = None;
    // the journal as it was after the last request
    let mut prev: Vec<u8> = std::fs::read(&journal).unwrap();
    let mut cuts = 0;
    macro_rules! after {
        ($what:expr) => {{
            k += 1;
            let live = state(&mut e, doc);
            let want = before_session.clone().unwrap_or_else(|| live.clone());
            let (mut back, id) =
                crash(&journal, &dir, k).unwrap_or_else(|why| panic!("{}: {why}", $what));
            assert_eq!(state(&mut back, id), want, "after {}", $what);
            // a request that added one entry to the journal, that entry
            // cut in half: the state before it
            let now = std::fs::read(&journal).unwrap();
            if now.len() > prev.len() && now.starts_with(&prev) {
                let a = Journal::<Feature>::from_bytes(&prev).map_or(0, |j| j.entries.len());
                let b = Journal::<Feature>::from_bytes(&now).map_or(0, |j| j.entries.len());
                if b == a + 1 {
                    let half = prev.len() + (now.len() - prev.len()) / 2;
                    let copy = dir.join(format!("cut-{k}.journal"));
                    std::fs::write(&copy, &now[..half]).unwrap();
                    let (mut cutback, cid) = recovered(&copy, Options::default())
                        .unwrap_or_else(|why| panic!("cut after {}: {why}", $what));
                    assert_eq!(
                        state(&mut cutback, cid),
                        before_session.clone().unwrap_or_else(|| previous.clone()),
                        "the last entry of {} cut in half",
                        $what
                    );
                    cuts += 1;
                }
            }
            prev = now;
            previous = live;
        }};
    }
    // 1. a part is made
    let sk = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
    after!("a sketch drawn");
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sk}]}, "params": {"distance": 5.0}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    after!("an extrude");
    boss(&mut e, doc, 30.0, 0.0, 10.0, 10.0, 8.0);
    after!("a second body");
    fillet(&mut e, doc, 20.0, 0.0, 2.0);
    after!("a fillet");
    // 2. undo and redo
    call(&mut e, "doc.undo", json!({"doc": doc}));
    after!("an undo");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    after!("a second undo");
    call(&mut e, "doc.redo", json!({"doc": doc}));
    after!("a redo");
    call(&mut e, "doc.redo", json!({"doc": doc}));
    after!("a second redo");
    // 3. names and what shows
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Plate \u{1} <&>"}),
    );
    after!("a label");
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": "Sketch1", "visible": false}),
    );
    after!("a hide");
    call(
        &mut e,
        "object.set_visible",
        json!({"doc": doc, "object": "Sketch1", "visible": true}),
    );
    after!("a show");
    // 4. variables and a feature bound to one
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "1", "comment": "round"}),
    );
    after!("a variable made");
    let edges = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": "Fillet"}),
    )["call"]["inputs"]["edges"]
        .clone();
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": "Fillet", "expressions": {"radius": "=r"},
               "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": 1.0}, "options": {"type": "fillet"}}}),
    );
    after!("a feature bound");
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "50"}),
    );
    after!("a variable that does not fit");
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "r", "expression": "1.5"}),
    );
    after!("a variable that mends it");
    call(
        &mut e,
        "variable.rename",
        json!({"doc": doc, "from": "r", "to": "radius"}),
    );
    after!("a variable renamed");
    let _ = refused(
        &mut e,
        "variable.delete",
        json!({"doc": doc, "name": "radius"}),
    );
    after!("a delete refused");
    // 5. the timeline
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": "Extrude001"}),
    );
    after!("the bar rolled back");
    call(
        &mut e,
        "feature.set_tip",
        json!({"doc": doc, "feature": "Fillet"}),
    );
    after!("the bar back");
    // 6. a session, kept: the state before it until it is
    before_session = Some(state(&mut e, doc));
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch2"}),
    );
    after!("a session opened");
    resize(&mut e, doc, "Sketch2", 30.0, 0.0, 12.0, 10.0);
    after!("a session's first request");
    resize(&mut e, doc, "Sketch2", 30.0, 0.0, 14.0, 10.0);
    after!("a session's second request");
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    before_session = None;
    after!("a session kept");
    // 7. a session aborted
    before_session = Some(state(&mut e, doc));
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch2"}),
    );
    resize(&mut e, doc, "Sketch2", 30.0, 0.0, 20.0, 20.0);
    after!("a second session's work");
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    before_session = None;
    after!("a session aborted");
    // 8. deletes
    let asked = call(
        &mut e,
        "part.delete_features",
        json!({"doc": doc, "objects": ["Extrude"], "ask": true}),
    );
    assert!(!asked["breaks"].as_array().unwrap().is_empty());
    after!("a delete asked and taken back");
    call(
        &mut e,
        "object.delete",
        json!({"doc": doc, "object": "Fillet"}),
    );
    after!("a delete");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    after!("the delete undone");
    // 9. the document's name, and a refused request
    call(
        &mut e,
        "doc.rename",
        json!({"doc": doc, "name": "Renamed Life"}),
    );
    after!("a rename");
    let _ = refused(
        &mut e,
        "feature.move",
        json!({"doc": doc, "feature": "Extrude", "after": "Fillet"}),
    );
    after!("a move refused");
    // 10. saves start the journal again, twice, with work between
    let file = dir.join("Life.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": file, "keep_name": true}),
    );
    after!("a first save");
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Fillet", "label": "Round"}),
    );
    after!("work after the save");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    after!("an undo of a step from before the save");
    call(&mut e, "doc.save", json!({"doc": doc}));
    after!("a second save");
    call(&mut e, "doc.redo", json!({"doc": doc}));
    after!("a redo after the save");
    call(&mut e, "doc.recompute", json!({"doc": doc}));
    after!("a rebuild");
    let _ = (&prev, &previous);
    // the last state, element by element
    let live_results = results(&e, doc);
    let (back_engine, id) = crash(&journal, &dir, 9999).unwrap();
    assert_eq!(
        results(&back_engine, id),
        live_results,
        "element by element, id by id"
    );
    assert!(
        tree(&mut { back_engine }, id)["modified"]
            .as_bool()
            .unwrap(),
        "work since the save is unsaved"
    );
    assert!(cuts >= 15, "{cuts} requests wrote a single entry to cut");
    let _ = std::fs::remove_dir_all(dir);
}

/// Crash and work, five times over: each generation recovers from the
/// journal the one before left (rewritten whole, the cut tail gone), goes
/// on with more work, and is cut again in its last write.
#[test]
fn generations_of_crash_and_work_recover_each_the_state_of_the_one_before() {
    let dir = scratch("generations");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "Gen");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let mut journal = journal_of(&e, doc, &dir);
    let mut want = state(&mut e, doc);
    for generation in 0..5 {
        drop(e);
        // the last write cut: a bit of the last entry kept
        let whole = std::fs::read(&journal).unwrap();
        let mut cut = whole.clone();
        cut.extend_from_slice(&whole[whole.len() - 30..whole.len() - 4]);
        std::fs::write(&journal, &cut).unwrap();
        let (engine, id) = recovered(&journal, options.clone())
            .unwrap_or_else(|why| panic!("{generation}: {why}"));
        e = engine;
        assert_eq!(state(&mut e, id), want, "generation {generation}");
        assert!(
            !Journal::<Feature>::read(&journal).unwrap().cut,
            "rewritten whole"
        );
        // the document goes on from there
        let g = generation as f64;
        call(
            &mut e,
            "object.set_label",
            json!({"doc": id, "object": "Extrude", "label": format!("G{generation}")}),
        );
        resize(&mut e, id, "Sketch1", 0.0, 0.0, 10.0 + g, 10.0);
        if generation % 2 == 1 {
            call(&mut e, "doc.undo", json!({"doc": id}));
        }
        want = state(&mut e, id);
        journal = journal_of(&e, id, &dir);
        let _: PathBuf = journal.clone();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A small undo budget trims the oldest steps; the trim is journaled, so
/// the recovered document has the same undo list.
#[test]
fn a_trimmed_undo_log_recovers_trimmed_the_same() {
    let dir = scratch("trim");
    let options = Options {
        undo_budget: 6_000,
        ..journaled(&dir)
    };
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "Trim");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    for k in 0..60 {
        call(
            &mut e,
            "object.set_label",
            json!({"doc": doc, "object": "Extrude", "label": format!("L{k}")}),
        );
    }
    let want = state(&mut e, doc);
    let kept = want["undo"].as_array().unwrap().len();
    assert!(kept > 5 && kept < 60, "trimmed: {kept} steps kept");
    let journal = journal_of(&e, doc, &dir);
    drop(e);
    let (mut back, id) = recovered(&journal, options).unwrap();
    assert_eq!(state(&mut back, id), want);
    // and recovered by an engine with another budget: the same steps
    let (mut other, id) = recovered(
        &journal,
        Options {
            undo_budget: 1 << 30,
            ..journaled(&dir)
        },
    )
    .unwrap();
    assert_eq!(
        state(&mut other, id)["undo"],
        want["undo"],
        "the journal decides what was trimmed"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Journals that cannot be used say why and open nothing: not a journal,
/// one cut to nothing, one that starts with something else, one of a
/// document saved again since, one whose file has gone, one whose file is
/// another's.
#[test]
fn a_journal_that_cannot_be_used_is_refused_saying_why() {
    let dir = scratch("stale");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "P");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let file = dir.join("P.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "Work"}),
    );
    let journal = journal_of(&e, doc, &dir);
    let good = std::fs::read(&journal).unwrap();
    let try_it = |bytes: &[u8]| -> String {
        let p = dir.join("try.journal");
        std::fs::write(&p, bytes).unwrap();
        recovered(&p, options.clone()).err().expect("refused")
    };
    assert!(try_it(b"").contains("not a recovery log"));
    assert!(try_it(b"CAD-JOURNAL 2\n").contains("not a recovery log"));
    assert!(try_it(b"{\"json\": true}").contains("not a recovery log"));
    assert!(
        try_it(&good[..cad_model::journal::MAGIC.len()])
            .contains("the recovery log has no document")
    );
    assert!(
        try_it(&good[..cad_model::journal::MAGIC.len() + 5])
            .contains("the recovery log has no document")
    );
    // the file saved again since: the stamp is another
    call(&mut e, "doc.save", json!({"doc": doc}));
    assert!(try_it(&good).contains("was saved again after its recovery log started"));
    // the file gone
    let moved = dir.join("Moved.vola");
    std::fs::rename(&file, &moved).unwrap();
    let why = try_it(&std::fs::read(&journal).unwrap());
    assert!(
        why.contains("P.vola") && why.contains("the file does not exist"),
        "{why}"
    );
    // the file another document's, a stamp that is not its own
    let mut other = Engine::new(0);
    let o = part(&mut other, "Other");
    boss(&mut other, o, 0.0, 0.0, 5.0, 5.0, 5.0);
    call(&mut other, "doc.save", json!({"doc": o, "path": file}));
    let why = try_it(&std::fs::read(&journal).unwrap());
    assert!(
        why.contains("was saved again after its recovery log started"),
        "{why}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The name and the file a document was given by the app's own requests
/// are noted in the journal and come back: a rename, and a file set.
#[test]
fn a_rename_and_a_file_set_come_back_with_the_document() {
    let dir = scratch("notes");
    let options = journaled(&dir);
    let mut e = Engine::with_options(0, options.clone());
    let doc = part(&mut e, "Item");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    // the file the item's working copy is made from
    let seed = dir.join("seed.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": seed, "copy": true}),
    );
    call(
        &mut e,
        "doc.rename",
        json!({"doc": doc, "name": "Bracket (rev B)"}),
    );
    let working = dir.join("Working.vola");
    std::fs::copy(&seed, &working).unwrap();
    call(&mut e, "doc.set_file", json!({"doc": doc, "path": working}));
    let want = tree(&mut e, doc);
    let journal = journal_of(&e, doc, &dir);
    drop(e);
    let (mut back, id) = recovered(&journal, options).unwrap();
    let got = tree(&mut back, id);
    assert_eq!(
        (got["label"].clone(), got["path"].clone()),
        (want["label"].clone(), want["path"].clone())
    );
    assert_eq!(got["label"], "Bracket (rev B)");
    assert_eq!(got["path"], json!(working));
    // a file set that is not there is refused, nothing noted
    let why = refused(
        &mut back,
        "doc.set_file",
        json!({"doc": id, "path": dir.join("nowhere.vola")}),
    );
    assert_eq!(why, "That file does not exist");
    let _ = std::fs::remove_dir_all(dir);
}
