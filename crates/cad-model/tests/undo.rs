//! Undo and redo for every kind of change and what shows after each, edit
//! sessions and savepoints, steps that end where they began, ids never
//! given twice, the undo budget and its trims, and the memory the log
//! counts held to a count from nothing. FreeCAD's own sequence
//! (`Document.py` `UndoRedoCases.testUndo`) is ported at the end of the
//! first test group; where the app differs (an open step is not listed
//! until it is kept; no cap of 20) the test says so.

mod common;

use cad_model::{Document, History, HistoryError, Model, ObjectId, Record};
use common::{Edit, Toy, apply, cases, edit};
use proptest::prelude::*;

/// Three values and a sum of two of them, in the timeline, the bar under
/// the sum, a variable and an attribute: a document with one of
/// everything a change can touch.
fn base() -> (Model<Toy>, [ObjectId; 4]) {
    let mut m = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Toy::Value(1), Some(0));
    let b = m.add("B", "B", Toy::Value(2), Some(1));
    let c = m.add("C", "C", Toy::Value(3), Some(2));
    let s = m.add("S", "S", Toy::Sum(vec![a, b]), Some(3));
    m.set_tip(Some(s));
    m.set_attr("tag", Some(serde_json::json!(1)));
    m.set_variable("w", Some("4"), None).unwrap();
    m.commit().unwrap();
    (m, [a, b, c, s])
}

type Change = Box<dyn Fn(&mut Model<Toy>, [ObjectId; 4]) -> Vec<ObjectId>>;

/// Each kind of change a step holds, with the objects it touches (in the
/// order it first touches them): the document after undoing it is the one
/// before, after redoing it the one after, and both say what they touched.
#[test]
fn every_kind_of_change_undoes_and_redoes_to_the_exact_state_and_names_what_it_touched() {
    let kinds: Vec<(&str, Change)> = vec![
        (
            "add an object at the bar",
            Box::new(|m, _| {
                let at = m.doc.rollback_index();
                let n = m.add("N", "N", Toy::Value(9), Some(at));
                m.set_tip(Some(n));
                vec![n]
            }),
        ),
        (
            "add an object outside the timeline",
            Box::new(|m, _| vec![m.add("N", "N", Toy::Value(9), None)]),
        ),
        (
            "change an object",
            Box::new(|m, [a, ..]| {
                m.set(a, |o| o.data = Toy::Value(7)).unwrap();
                vec![a]
            }),
        ),
        (
            "change two objects, one twice",
            Box::new(|m, [a, b, ..]| {
                m.set(b, |o| o.label = "Bee".into()).unwrap();
                m.set(a, |o| o.data = Toy::Value(7)).unwrap();
                m.set(b, |o| o.label = "Bee2".into()).unwrap();
                vec![b, a]
            }),
        ),
        (
            "rename an object",
            Box::new(|m, [_, b, ..]| {
                m.set(b, |o| o.name = "Beta".into()).unwrap();
                vec![b]
            }),
        ),
        (
            "remove an object",
            Box::new(|m, [_, _, c, _]| {
                m.remove(c).unwrap();
                vec![c]
            }),
        ),
        (
            "delete an object, relinking its users",
            Box::new(|m, [a, _, _, s]| {
                m.delete(a).unwrap();
                vec![s, a]
            }),
        ),
        (
            "reorder the timeline",
            Box::new(|m, [a, b, c, s]| {
                m.set_order(vec![c, b, a, s]);
                vec![]
            }),
        ),
        (
            "move the bar",
            Box::new(|m, [_, b, ..]| {
                m.set_tip(Some(b));
                vec![]
            }),
        ),
        (
            "set and clear attributes",
            Box::new(|m, _| {
                m.set_attr("tag", Some(serde_json::json!({"deep": [1, 2]})));
                m.set_attr("other", Some(serde_json::json!("x")));
                vec![]
            }),
        ),
        (
            "take an attribute away",
            Box::new(|m, _| {
                m.set_attr("tag", None);
                vec![]
            }),
        ),
        (
            "make a variable",
            Box::new(|m, _| {
                m.set_variable("depth", Some("=w * 2"), Some("twice"))
                    .unwrap();
                vec![]
            }),
        ),
        (
            "bind an object to a variable",
            Box::new(|m, [a, ..]| {
                m.bind(a, "value", Some("=w")).unwrap();
                vec![a]
            }),
        ),
        (
            "change a variable something follows",
            Box::new(|m, [a, ..]| {
                m.bind(a, "value", Some("=w")).unwrap();
                m.set_variable("w", Some("5"), None).unwrap();
                vec![a]
            }),
        ),
        (
            "rename a variable",
            Box::new(|m, [a, ..]| {
                m.bind(a, "value", Some("=w + 1")).unwrap();
                m.rename_variable("w", "width").unwrap();
                vec![a]
            }),
        ),
    ];
    for (name, change) in kinds {
        let (mut m, ids) = base();
        let before = m.doc.clone();
        m.begin(name).unwrap();
        let touched = change(&mut m, ids);
        let got = m.commit().unwrap();
        assert_eq!(got, touched, "{name}: what the step touched");
        let after = m.doc.clone();
        assert_ne!(after, before, "{name}: it changed something");
        assert_eq!(m.undo_names()[0], name);
        assert_eq!(m.undo().unwrap(), Some(touched.clone()), "{name}: undo");
        assert_eq!(m.doc, before, "{name}: undone");
        m.doc.check().unwrap();
        assert_eq!(m.redo_names(), vec![name.to_string()]);
        assert_eq!(m.redo().unwrap(), Some(touched.clone()), "{name}: redo");
        assert_eq!(m.doc, after, "{name}: redone");
        m.doc.check().unwrap();
        // undone twice more and redone: nothing drifts
        for _ in 0..2 {
            m.undo().unwrap();
            assert_eq!(m.doc, before);
            m.redo().unwrap();
            assert_eq!(m.doc, after);
        }
        // nothing to undo further than the first step, nothing to redo
        // past the last
        assert_eq!(m.redo().unwrap(), None);
        m.undo().unwrap();
        m.undo().unwrap();
        assert_eq!(m.undo().unwrap(), None, "{name}: the start of the history");
        assert!(
            m.doc.is_empty(),
            "{name}: every step undone is an empty document"
        );
    }
}

/// FreeCAD's `UndoRedoCases.testUndo`, step for step: the names and counts
/// of the undo and redo lists and the value of an object after every
/// transaction, abort, undo and redo. (FreeCAD lists a transaction as soon
/// as it has changed something; here a step is listed when it is kept, so
/// the open step's name is asserted after its commit or abort.)
#[test]
fn freecads_undo_sequence_gives_the_same_names_counts_and_values() {
    let mut m: Model<Toy> = Model::new();
    m.add("Base", "Base", Toy::Value(0), None);
    let del = m.add("Del", "Del", Toy::Value(2), None);
    m.history.done.clear();
    let names = |m: &Model<Toy>| {
        (
            m.undo_names(),
            m.redo_names(),
            m.undo_count(),
            m.redo_count(),
        )
    };
    let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let value = |m: &Model<Toy>, n: &str| match m.doc.by_name(n).map(|o| o.data.clone()) {
        Some(Toy::Value(v)) => Some(v),
        _ => None,
    };
    assert_eq!(names(&m), (vec![], vec![], 0, 0));
    // first transaction: test1 added and set, Del changed and removed
    m.begin("Transaction1").unwrap();
    let t = m.add("test1", "test1", Toy::Value(1), None);
    m.set(del, |o| o.data = Toy::Value(1)).unwrap();
    m.remove(del).unwrap();
    m.commit().unwrap();
    assert_eq!(names(&m), (list(&["Transaction1"]), vec![], 1, 0));
    // second transaction: opened, nothing changed yet: no change, no step
    m.begin("Transaction2").unwrap();
    assert_eq!(names(&m), (list(&["Transaction1"]), vec![], 1, 0));
    m.set(t, |o| o.data = Toy::Value(2)).unwrap();
    // aborted: back to 1, the list as it was
    m.abort().unwrap();
    assert_eq!(names(&m), (list(&["Transaction1"]), vec![], 1, 0));
    assert_eq!(value(&m, "test1"), Some(1));
    // again, kept; then a third and a fourth
    for (k, v) in [(2, 2), (3, 3), (4, 4)] {
        m.begin(&format!("Transaction{k}")).unwrap();
        m.set(t, |o| o.data = Toy::Value(v)).unwrap();
        m.commit().unwrap();
    }
    assert_eq!(
        names(&m),
        (
            list(&[
                "Transaction4",
                "Transaction3",
                "Transaction2",
                "Transaction1"
            ]),
            vec![],
            4,
            0
        )
    );
    // undo the fourth, third and second
    m.undo().unwrap();
    assert_eq!(value(&m, "test1"), Some(3));
    assert_eq!(
        names(&m),
        (
            list(&["Transaction3", "Transaction2", "Transaction1"]),
            list(&["Transaction4"]),
            3,
            1
        )
    );
    m.undo().unwrap();
    m.undo().unwrap();
    assert_eq!(value(&m, "test1"), Some(1));
    assert_eq!(
        names(&m),
        (
            list(&["Transaction1"]),
            list(&["Transaction2", "Transaction3", "Transaction4"]),
            1,
            3
        )
    );
    // the first: test1 gone, Del back at its value of before
    m.undo().unwrap();
    assert!(value(&m, "test1").is_none());
    assert_eq!(value(&m, "Del"), Some(2));
    assert_eq!(
        names(&m),
        (
            vec![],
            list(&[
                "Transaction1",
                "Transaction2",
                "Transaction3",
                "Transaction4"
            ]),
            0,
            4
        )
    );
    // redo the first and second, undo the second again
    m.redo().unwrap();
    assert_eq!(value(&m, "test1"), Some(1));
    m.redo().unwrap();
    assert_eq!(value(&m, "test1"), Some(2));
    assert_eq!(
        names(&m),
        (
            list(&["Transaction2", "Transaction1"]),
            list(&["Transaction3", "Transaction4"]),
            2,
            2
        )
    );
    m.undo().unwrap();
    assert_eq!(value(&m, "test1"), Some(1));
    // a new transaction clears what could be redone; opened and aborted,
    // the list is as before; opened and kept, it is there
    m.begin("Transaction8").unwrap();
    m.set(t, |o| o.data = Toy::Value(8)).unwrap();
    m.abort().unwrap();
    assert_eq!(
        names(&m),
        (
            list(&["Transaction1"]),
            list(&["Transaction2", "Transaction3", "Transaction4"]),
            1,
            3
        ),
        "an aborted step leaves what could be redone as it was"
    );
    m.begin("Transaction8").unwrap();
    m.set(t, |o| o.data = Toy::Value(8)).unwrap();
    m.commit().unwrap();
    assert_eq!(
        names(&m),
        (list(&["Transaction8", "Transaction1"]), vec![], 2, 0)
    );
    m.begin("Transaction9").unwrap();
    m.set(t, |o| o.data = Toy::Value(9)).unwrap();
    m.commit().unwrap();
    assert_eq!(value(&m, "test1"), Some(9));
    m.undo().unwrap();
    assert_eq!(value(&m, "test1"), Some(8));
    assert_eq!(
        names(&m),
        (
            list(&["Transaction8", "Transaction1"]),
            list(&["Transaction9"]),
            2,
            1
        )
    );
}

/// FreeCAD's `testUndoInList` and `testUndoIssue0003150Part1`: the in-lists
/// follow an undo and a redo of the step that made a link, and a run of
/// undos after steps that regroup objects leaves a document that checks and
/// rebuilds.
#[test]
fn in_lists_follow_undo_and_redo_and_a_regrouping_undone_leaves_a_sound_document() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Box").unwrap();
    let boxed = m.add("Box", "Box", Toy::Value(1), None);
    m.commit().unwrap();
    m.begin("Cylinder").unwrap();
    let cylinder = m.add("Cylinder", "Cylinder", Toy::Value(2), None);
    m.commit().unwrap();
    m.begin("Fuse").unwrap();
    let fuse = m.add("Fuse", "Fuse", Toy::Sum(vec![boxed, cylinder]), None);
    m.commit().unwrap();
    m.undo().unwrap();
    assert!(m.doc.users(boxed).is_empty() && m.doc.users(cylinder).is_empty());
    m.redo().unwrap();
    for target in [boxed, cylinder] {
        let users: Vec<ObjectId> = m.doc.users(target).iter().map(|u| u.id).collect();
        assert_eq!(users, vec![fuse]);
    }
    // the larger sequence: a second fuse of the first, a sphere, then the
    // fuse moved to the front of the timeline, as dragging it into a part
    m.begin("Sphere").unwrap();
    let sphere = m.add("Sphere", "Sphere", Toy::Value(3), Some(0));
    m.commit().unwrap();
    m.begin("Fuse2").unwrap();
    let fuse2 = m.add("Fuse2", "Fuse2", Toy::Sum(vec![fuse, sphere]), Some(1));
    m.set_tip(Some(fuse2));
    m.commit().unwrap();
    m.begin("Drag").unwrap();
    m.move_objects(&[fuse2], None).unwrap();
    m.commit().unwrap();
    for _ in 0..3 {
        m.undo().unwrap();
        m.doc.check().unwrap();
        let mut r = cad_model::Results::default();
        cad_model::rebuild(&m.doc, &common::Adder::default(), &mut r, &|| false);
        assert!(r.failed().next().is_none() || m.doc.len() < 5);
    }
    for _ in 0..3 {
        m.redo().unwrap();
        m.doc.check().unwrap();
    }
}

/// A step that is kept lists each object it touched once, in the order it
/// first touched them; commit and undo and redo all say the same.
#[test]
fn a_step_lists_each_object_it_touched_once_in_the_order_it_first_did() {
    let (mut m, [a, b, c, _]) = base();
    m.begin("Many").unwrap();
    for (who, v) in [(c, 10), (a, 11), (c, 12), (b, 13), (a, 14), (c, 15)] {
        m.set(who, |o| o.data = Toy::Value(v)).unwrap();
    }
    assert_eq!(m.commit().unwrap(), vec![c, a, b]);
    assert_eq!(m.undo().unwrap(), Some(vec![c, a, b]));
    assert_eq!(m.redo().unwrap(), Some(vec![c, a, b]));
}

/// A step that ends where it began is no step, for every kind of change
/// and the ways of coming back: the object, the order, the bar, an
/// attribute, the variables; an object made and removed in one step; a
/// step that ends elsewhere in even one kind is kept.
#[test]
fn a_step_that_ends_where_it_began_is_no_step_in_any_kind_of_change() {
    let (m0, [a, b, c, s]) = base();
    type Case = (&'static str, Box<dyn Fn(&mut Model<Toy>)>, bool);
    let cases: Vec<Case> = vec![
        (
            "an object changed and changed back",
            Box::new(move |m| {
                m.set(a, |o| o.data = Toy::Value(50)).unwrap();
                m.set(a, |o| o.data = Toy::Value(1)).unwrap();
            }),
            false,
        ),
        (
            "an object renamed away and back",
            Box::new(move |m| {
                m.set(a, |o| o.name = "Tmp".into()).unwrap();
                m.set(a, |o| o.name = "A".into()).unwrap();
            }),
            false,
        ),
        (
            "the order swapped and swapped back",
            Box::new(move |m| {
                m.set_order(vec![b, a, c, s]);
                m.set_order(vec![a, b, c, s]);
            }),
            false,
        ),
        (
            "the bar moved and brought back by another way",
            Box::new(move |m| {
                m.set_tip(Some(a));
                m.set_tip(Some(c));
                m.set_tip(Some(s));
            }),
            false,
        ),
        (
            "an attribute set and put back",
            Box::new(|m| {
                m.set_attr("tag", Some(serde_json::json!(2)));
                m.set_attr("tag", Some(serde_json::json!(1)));
            }),
            false,
        ),
        (
            "an attribute made and taken away",
            Box::new(|m| {
                m.set_attr("fresh", Some(serde_json::json!(true)));
                m.set_attr("fresh", None);
            }),
            false,
        ),
        (
            "a variable changed and changed back",
            Box::new(|m| {
                m.set_variable("w", Some("9"), None).unwrap();
                m.set_variable("w", Some("4"), None).unwrap();
            }),
            false,
        ),
        (
            "an object made and removed",
            Box::new(|m| {
                let n = m.add("N", "N", Toy::Value(1), Some(0));
                m.remove(n).unwrap();
            }),
            false,
        ),
        (
            "one kind back, another not",
            Box::new(move |m| {
                m.set(a, |o| o.data = Toy::Value(50)).unwrap();
                m.set(a, |o| o.data = Toy::Value(1)).unwrap();
                m.set_attr("tag", Some(serde_json::json!(3)));
            }),
            true,
        ),
    ];
    for (name, f, kept) in cases {
        let mut m = m0.clone();
        let steps = m.undo_count();
        m.begin(name).unwrap();
        f(&mut m);
        m.commit().unwrap();
        let really_kept = m.undo_count() > steps;
        assert_eq!(really_kept, kept, "{name}");
        // a step kept is one record; one that is not leaves at most the
        // ids it gave (a record of its own, so they are not given again)
        let records = m.take_records();
        if kept {
            assert!(
                matches!(records.as_slice(), [Record::Step { .. }]),
                "{name}: {records:?}"
            );
        } else {
            assert!(
                matches!(records.as_slice(), [] | [Record::Next { .. }]),
                "{name}: {records:?}"
            );
        }
    }
}

/// Ids are never given twice: not after a step aborted, a step that ended
/// where it began, an undo of an add, or a trim of the step that made one.
#[test]
fn an_id_given_is_never_given_again() {
    let mut m: Model<Toy> = Model::new();
    let mut given = vec![];
    // an aborted add
    m.begin("Abort").unwrap();
    given.push(m.add("A", "A", Toy::Value(1), None));
    m.abort().unwrap();
    // an add and remove in one step
    m.begin("Nothing").unwrap();
    let n = m.add("B", "B", Toy::Value(1), None);
    given.push(n);
    m.remove(n).unwrap();
    m.commit().unwrap();
    // an add, kept, undone
    m.begin("Add").unwrap();
    given.push(m.add("C", "C", Toy::Value(1), None));
    m.commit().unwrap();
    m.undo().unwrap();
    // an add, kept, trimmed away
    m.set_budget(0);
    for k in 0..4 {
        m.begin("Add").unwrap();
        given.push(m.add(&format!("D{k}"), "D", Toy::Value(k), None));
        m.commit().unwrap();
    }
    given.push(m.add("E", "E", Toy::Value(1), None));
    let mut sorted = given.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), given.len(), "{given:?}");
    assert!(given.windows(2).all(|w| w[0] < w[1]), "in the order given");
}

// ------------------------------------------------------------ sessions

/// A request refused part way inside an edit session takes back its own
/// changes and no earlier one's, however many nest; a savepoint from a
/// longer session, or from none, does harm to nothing.
#[test]
fn savepoints_nest_and_a_stale_one_changes_nothing() {
    let (mut m, [a, b, c, _]) = base();
    m.begin("Session").unwrap();
    m.set(a, |o| o.data = Toy::Value(10)).unwrap();
    let outer = m.savepoint();
    m.set(b, |o| o.data = Toy::Value(20)).unwrap();
    let after_b = m.doc.clone();
    let inner = m.savepoint();
    let n = m.add("N", "N", Toy::Value(5), Some(0));
    m.set(c, |o| o.data = Toy::Value(30)).unwrap();
    m.remove(a).unwrap();
    m.rollback(inner);
    assert_eq!(m.doc, after_b, "the inner request's changes taken back");
    assert!(m.doc.get(n).is_none());
    // a savepoint past the end of the open step changes nothing
    let late = {
        m.set(c, |o| o.data = Toy::Value(31)).unwrap();
        let s = m.savepoint();
        m.rollback(inner);
        s
    };
    let now = m.doc.clone();
    m.rollback(late);
    assert_eq!(m.doc, now);
    m.rollback(outer);
    assert_eq!(
        m.doc.get(a).unwrap().data,
        Toy::Value(10),
        "the session's own first change stays"
    );
    assert_eq!(m.doc.get(b).unwrap().data, Toy::Value(2));
    m.commit().unwrap();
    assert_eq!(m.undo_count(), 2);
    assert_eq!(m.undo_names()[0], "Session");
    // with no step open: nothing to take back
    let before = m.doc.clone();
    m.rollback(outer);
    m.rollback(inner);
    assert_eq!(m.doc, before);
    m.undo().unwrap();
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(1));
}

/// What a request taken back left in the journal and in the memory the log
/// counts is what it would have left had it never been made.
#[test]
fn a_request_taken_back_leaves_no_trace_in_the_records_or_the_memory() {
    let (mut m, [a, b, ..]) = base();
    m.take_records();
    let before = m.memory();
    m.begin("Session").unwrap();
    m.set(a, |o| o.data = Toy::Value(10)).unwrap();
    let kept_memory = m.memory();
    let at = m.savepoint();
    for k in 0..20 {
        m.set(b, |o| o.data = Toy::Value(100 + k)).unwrap();
        m.set_attr("junk", Some(serde_json::json!(k)));
    }
    m.set_variable("v", Some("1"), None).unwrap();
    assert!(m.memory() > kept_memory);
    m.rollback(at);
    assert_eq!(m.memory(), kept_memory, "the log holds what it held");
    m.commit().unwrap();
    // one step with one change in the journal, of a
    let records = m.take_records();
    assert_eq!(records.len(), 1, "{records:?}");
    match &records[0] {
        Record::Step { changes, name, .. } => {
            assert_eq!(name, "Session");
            assert_eq!(changes.len(), 1);
        }
        other => panic!("{other:?}"),
    }
    assert!(m.memory() > before);
    // and the same step made without the request: the same memory
    let (mut n, [a2, ..]) = base();
    n.begin("Session").unwrap();
    n.set(a2, |o| o.data = Toy::Value(10)).unwrap();
    n.commit().unwrap();
    assert_eq!(n.memory(), m.memory());
}

/// The memory the log counts is what it holds counted from nothing, after
/// any run of steps (kept, aborted, with requests taken back), undos, redos
/// and budgets; and within its budget wherever it can be (the newest step
/// stays whatever it weighs).
#[derive(Clone, Debug)]
enum Op {
    Step(Vec<Edit>, u8),
    Undo,
    Redo,
    Budget(usize),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (proptest::collection::vec(edit(), 1..5), 0u8..4).prop_map(|(e, how)| Op::Step(e, how)),
        3 => Just(Op::Undo),
        2 => Just(Op::Redo),
        1 => (0usize..30_000).prop_map(Op::Budget),
    ]
}

proptest! {
    #![proptest_config(cases(160))]

    #[test]
    fn the_memory_counted_is_the_memory_held_and_stays_within_the_budget(
        ops in proptest::collection::vec(op(), 1..40),
    ) {
        let mut m: Model<Toy> = Model::new();
        for (n, o) in ops.iter().enumerate() {
            match o {
                Op::Step(edits, how) => {
                    m.begin(&format!("Step {n}")).unwrap();
                    for (k, e) in edits.iter().enumerate() {
                        let at = m.savepoint();
                        apply(&mut m, e);
                        if *how == 3 && k % 2 == 1 {
                            m.rollback(at);
                        }
                    }
                    if *how == 2 {
                        m.abort().unwrap();
                    } else {
                        m.commit().unwrap();
                    }
                }
                Op::Undo => { m.undo().unwrap(); }
                Op::Redo => { m.redo().unwrap(); }
                Op::Budget(b) => m.set_budget(*b),
            }
            let recount = Model::with_history(m.doc.clone(), m.history.clone()).memory();
            prop_assert_eq!(m.memory(), recount, "after op {}: {:?}", n, o);
            // within the budget wherever steps are not waiting to be
            // redone (they are held, and counted, but never trimmed)
            let trimmed_now = matches!(o, Op::Step(_, how) if *how != 2)
                || (matches!(o, Op::Budget(_)) && m.redo_count() == 0);
            prop_assert!(
                !trimmed_now || m.memory() <= m.history.budget || m.undo_count() <= 1,
                "{} held of {} with {} steps", m.memory(), m.history.budget, m.undo_count()
            );
        }
    }
}

// ----------------------------------------------------------- the budget

/// The oldest steps go first, and undoing every step that is left gives
/// the document as it was after the last step that went.
#[test]
fn a_trimmed_log_undoes_back_to_the_state_after_the_steps_it_dropped() {
    let mut m: Model<Toy> = Model::new();
    let a = m.add("A", "A", Toy::Value(0), Some(0));
    m.set_tip(Some(a));
    m.history.done.clear();
    let mut states: Vec<Document<Toy>> = vec![m.doc.clone()];
    m.set_budget(12_000);
    for k in 1..=300 {
        m.begin(&format!("Set {k}")).unwrap();
        m.set(a, |o| o.data = Toy::Value(k)).unwrap();
        if k % 7 == 0 {
            let n = m.add(&format!("N{k}"), "N", Toy::Value(k), Some(1));
            m.set(n, |o| o.label = format!("L{k}")).unwrap();
        }
        m.commit().unwrap();
        states.push(m.doc.clone());
    }
    let kept = m.undo_count();
    assert!(kept < 300 && kept > 20, "{kept}");
    assert!(m.memory() <= 12_000);
    for _ in 0..kept {
        m.undo().unwrap();
    }
    assert_eq!(m.undo().unwrap(), None);
    assert_eq!(
        m.doc,
        states[300 - kept],
        "the state after the steps that went"
    );
    assert_eq!(m.undo_count(), 0);
    // and forward again to the last
    for _ in 0..kept {
        m.redo().unwrap();
    }
    assert_eq!(m.doc, states[300]);
}

/// A budget of nothing keeps the newest step, whatever it weighs, and one
/// step more is one step more: an undo of it, and a redo, work; a raised
/// budget brings no step back.
#[test]
fn a_budget_of_nothing_keeps_the_newest_step_and_a_raised_one_brings_none_back() {
    let (mut m, [a, ..]) = base();
    m.set_budget(0);
    assert_eq!(m.undo_count(), 1, "the newest of base's one step stays");
    for k in 0..5 {
        m.begin("Set").unwrap();
        m.set(a, |o| o.data = Toy::Value(40 + k)).unwrap();
        m.commit().unwrap();
        assert_eq!(m.undo_count(), 1);
    }
    m.undo().unwrap();
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(43));
    m.redo().unwrap();
    m.set_budget(1 << 20);
    assert_eq!(m.undo_count(), 1, "what went does not come back");
    for k in 0..30 {
        m.begin("Set").unwrap();
        m.set(a, |o| o.data = Toy::Value(60 + k)).unwrap();
        m.commit().unwrap();
    }
    assert_eq!(m.undo_count(), 31);
}

/// A trim is a record of the journal with the steps it dropped, and a
/// replay drops exactly those whatever the budget in force then.
#[test]
fn a_trim_is_journaled_by_the_steps_it_dropped_and_a_replay_drops_the_same() {
    let (mut m, [a, ..]) = base();
    m.take_records();
    let mut mirror = m.clone();
    m.set_budget(2_000);
    let mut trimmed = 0;
    for k in 0..40 {
        m.begin("Set").unwrap();
        m.set(a, |o| o.data = Toy::Value(k)).unwrap();
        m.commit().unwrap();
        for r in m.take_records() {
            if let Record::Trim { steps } = &r {
                assert!(*steps >= 1);
                trimmed += steps;
            }
            // a mirror with a budget that would never trim, replaying:
            // it drops what the record says and no more
            mirror.replay(&r).unwrap();
        }
    }
    assert!(trimmed > 0);
    assert_eq!(mirror.undo_count(), m.undo_count());
    assert_eq!(mirror.doc, m.doc);
    assert_eq!(mirror.history, m.history);
}

/// A redo puts a step back into the log the budget keeps: the oldest go
/// past it then as at any step.
#[test]
fn a_redo_does_not_leave_the_log_over_its_budget() {
    let (mut m, [a, ..]) = base();
    for k in 0..3 {
        m.begin("Set").unwrap();
        m.set(a, |o| o.data = Toy::Value(10 + k)).unwrap();
        m.commit().unwrap();
    }
    m.undo().unwrap();
    m.undo().unwrap();
    m.set_budget(0);
    m.redo().unwrap();
    m.redo().unwrap();
    assert!(
        m.memory() == 0 || m.undo_count() <= 1,
        "{} held with {} steps",
        m.memory(),
        m.undo_count()
    );
}

/// Steps undone are held, counted, until a new step clears them; the log
/// is trimmed only of what can be undone.
#[test]
fn undone_steps_are_counted_and_freed_by_the_step_that_clears_them() {
    let (mut m, [a, ..]) = base();
    let base_memory = m.memory();
    for k in 0..10 {
        m.begin("Set").unwrap();
        m.set(a, |o| o.data = Toy::Value(k)).unwrap();
        m.commit().unwrap();
    }
    let full = m.memory();
    for _ in 0..6 {
        m.undo().unwrap();
    }
    assert_eq!(m.memory(), full, "undone, still held");
    m.begin("Set").unwrap();
    m.set(a, |o| o.label = "new".into()).unwrap();
    m.commit().unwrap();
    assert_eq!(m.redo_count(), 0);
    assert!(m.memory() < full, "six steps freed");
    assert!(m.memory() > base_memory);
    let recount = Model::with_history(m.doc.clone(), m.history.clone()).memory();
    assert_eq!(m.memory(), recount);
}

// ---------------------------------------------------- what shows, outside

/// What shows is outside the history in every way it is changed: nested
/// `outside` calls merge, an abort leaves it, a rollback leaves it, and an
/// undo of a step that did not change it leaves it as it is, redo too.
#[test]
fn what_shows_is_untouched_by_abort_rollback_undo_and_redo_of_other_changes() {
    let (mut m, [a, b, ..]) = base();
    m.begin("Edit").unwrap();
    m.set(a, |o| o.label = "Width".into()).unwrap();
    m.set_visible(a, false).unwrap();
    let at = m.savepoint();
    m.set(b, |o| o.label = "Depth".into()).unwrap();
    m.set_visible(b, false).unwrap();
    m.rollback(at);
    assert_eq!(m.doc.get(b).unwrap().label, "B");
    assert!(
        !m.doc.get(b).unwrap().visible,
        "the hide stays: it was never a change"
    );
    m.abort().unwrap();
    assert_eq!(m.doc.get(a).unwrap().label, "A", "the label taken back");
    assert!(!m.doc.get(a).unwrap().visible, "the hide stays");
    // nested outside: both land outside, each journaled as what it set,
    // a show of its object and never the whole object
    m.take_records();
    m.outside(|m| {
        m.set_visible(a, true).unwrap();
        m.outside(|m| m.set_visible(b, true).unwrap());
    });
    let records = m.take_records();
    assert_eq!(records.len(), 2, "{records:?}");
    assert!(
        matches!(
            records.as_slice(),
            [Record::Shown { id: x, visible: true }, Record::Shown { id: y, visible: true }]
                if *x == a && *y == b
        ),
        "{records:?}"
    );
    assert_eq!(m.undo_count(), 1, "only base's step: shows are no steps");
    // a step that sets the label; hidden after; undone: label back, hide kept
    m.begin("Label").unwrap();
    m.set(a, |o| o.label = "X".into()).unwrap();
    m.commit().unwrap();
    m.set_visible(a, false).unwrap();
    m.undo().unwrap();
    assert_eq!(m.doc.get(a).unwrap().label, "A");
    assert!(!m.doc.get(a).unwrap().visible);
    m.set_visible(a, true).unwrap();
    m.redo().unwrap();
    assert_eq!(m.doc.get(a).unwrap().label, "X");
    assert!(m.doc.get(a).unwrap().visible);
}

/// A step that itself shows or hides is undone and redone with that, and a
/// later show or hide of the same object is overridden by the step's own
/// recorded value (the step changed it).
#[test]
fn a_step_that_changed_what_shows_puts_it_back_whatever_came_between() {
    let (mut m, [_, b, ..]) = base();
    m.begin("Hide in a step").unwrap();
    m.set(b, |o| o.visible = false).unwrap();
    m.commit().unwrap();
    m.set_visible(b, true).unwrap();
    m.undo().unwrap();
    assert!(m.doc.get(b).unwrap().visible, "the step's own before");
    m.set_visible(b, false).unwrap();
    m.redo().unwrap();
    assert!(!m.doc.get(b).unwrap().visible, "the step's own after");
}

// --------------------------------------------------------------- names

/// Names stay one object's each through every rename, swap, removal, undo
/// and redo.
#[derive(Clone, Debug)]
enum N {
    Add(u8),
    Rename(usize, u8),
    Swap(usize, usize),
    Remove(usize),
    Undo,
    Redo,
}

fn n_op() -> impl Strategy<Value = N> {
    prop_oneof![
        3 => (0u8..6).prop_map(N::Add),
        4 => (0usize..8, 0u8..6).prop_map(|(i, n)| N::Rename(i, n)),
        2 => (0usize..8, 0usize..8).prop_map(|(a, b)| N::Swap(a, b)),
        2 => (0usize..8).prop_map(N::Remove),
        2 => Just(N::Undo),
        1 => Just(N::Redo),
    ]
}

proptest! {
    #![proptest_config(cases(200))]

    #[test]
    fn a_name_is_one_objects_through_renames_swaps_removals_undo_and_redo(
        ops in proptest::collection::vec(n_op(), 1..40),
    ) {
        let mut m: Model<Toy> = Model::new();
        let pool = ["alpha", "beta", "gamma", "delta", "eps", "zeta"];
        let pick = |m: &Model<Toy>, i: usize| -> Option<ObjectId> {
            let ids: Vec<ObjectId> = m.doc.objects().map(|o| o.id).collect();
            ids.get(i % ids.len().max(1)).copied()
        };
        for o in &ops {
            match o {
                N::Add(k) => {
                    m.begin("Add").unwrap();
                    let object = cad_model::Object::new(ObjectId(0), pool[*k as usize], "L", Toy::Value(1));
                    let taken = m.doc.by_name(pool[*k as usize]).is_some();
                    let made = m.add_object(object, None);
                    prop_assert_eq!(made.is_err(), taken, "a taken name is refused, a free one made");
                    m.commit().unwrap();
                }
                N::Rename(i, k) => {
                    if let Some(id) = pick(&m, *i) {
                        m.begin("Rename").unwrap();
                        let taken = m.doc.by_name(pool[*k as usize]).is_some_and(|x| x.id != id);
                        let done = m.set(id, |x| x.name = pool[*k as usize].into());
                        prop_assert_eq!(done.is_err(), taken);
                        if let Err(e) = done {
                            prop_assert!(matches!(e, HistoryError::NameTaken(_)));
                        }
                        m.commit().unwrap();
                    }
                }
                N::Swap(i, j) => {
                    if let (Some(a), Some(b)) = (pick(&m, *i), pick(&m, *j))
                        && a != b
                    {
                        m.begin("Swap").unwrap();
                        let (na, nb) = (m.doc.get(a).unwrap().name.clone(), m.doc.get(b).unwrap().name.clone());
                        m.set(a, |x| x.name = "tmp".into()).unwrap();
                        m.set(b, |x| x.name = na.clone()).unwrap();
                        m.set(a, |x| x.name = nb.clone()).unwrap();
                        m.commit().unwrap();
                        prop_assert_eq!(&m.doc.by_name(&na).unwrap().id, &b);
                        prop_assert_eq!(&m.doc.by_name(&nb).unwrap().id, &a);
                    }
                }
                N::Remove(i) => {
                    if let Some(id) = pick(&m, *i) {
                        m.begin("Remove").unwrap();
                        let name = m.doc.get(id).unwrap().name.clone();
                        m.remove(id).unwrap();
                        m.commit().unwrap();
                        prop_assert!(m.doc.by_name(&name).is_none());
                    }
                }
                N::Undo => { m.undo().unwrap(); }
                N::Redo => { m.redo().unwrap(); }
            }
            m.doc.check().map_err(TestCaseError::fail)?;
            for obj in m.doc.objects() {
                prop_assert_eq!(m.doc.by_name(&obj.name).map(|x| x.id), Some(obj.id));
            }
        }
        // redone to the end, undone to nothing, redone: the same names
        while m.redo().unwrap().is_some() {}
        let last = m.doc.clone();
        while m.undo().unwrap().is_some() {}
        prop_assert!(m.doc.is_empty());
        while m.redo().unwrap().is_some() {}
        prop_assert_eq!(&m.doc, &last);
    }
}

// ------------------------------------------------------------- refusals

/// Every refusal says what it is and leaves the document, the history and
/// the journal as they were.
#[test]
fn a_refusal_changes_nothing_and_says_why() {
    let (mut m, [a, b, ..]) = base();
    m.take_records();
    let (doc, history) = (m.doc.clone(), m.history.clone());
    let same = |m: &Model<Toy>| m.doc == doc && m.history == history;
    // nothing open to keep or take back
    assert_eq!(m.commit(), Err(HistoryError::NotOpen));
    assert_eq!(m.abort(), Err(HistoryError::NotOpen));
    // a missing object
    assert_eq!(m.set(ObjectId(99), |_| {}), Err(HistoryError::NoObject));
    assert_eq!(m.set(ObjectId(0), |_| {}), Err(HistoryError::NoObject));
    assert_eq!(m.remove(ObjectId(99)), Err(HistoryError::NoObject));
    assert_eq!(m.delete(ObjectId(99)), Err(HistoryError::NoObject));
    assert_eq!(
        m.set_visible(ObjectId(99), false),
        Err(HistoryError::NoObject)
    );
    assert!(same(&m) && m.take_records().is_empty());
    // a taken name, by rename and by add_object
    m.begin("Rename").unwrap();
    assert_eq!(
        m.set(a, |o| o.name = "B".into()),
        Err(HistoryError::NameTaken("B".into()))
    );
    let dup = cad_model::Object::new(ObjectId(0), "A", "A", Toy::Value(0));
    assert_eq!(
        m.add_object(dup, None),
        Err(HistoryError::NameTaken("A".into()))
    );
    m.abort().unwrap();
    assert!(same(&m));
    // steps do not nest and undo waits for the open one
    m.begin("One").unwrap();
    assert_eq!(m.begin("Two"), Err(HistoryError::Open));
    assert_eq!(m.undo(), Err(HistoryError::Open));
    assert_eq!(m.redo(), Err(HistoryError::Open));
    assert_eq!(m.open_name(), Some("One"));
    m.abort().unwrap();
    assert!(same(&m));
    // a closure that tries to change the id changes the object, not its id
    m.begin("Id").unwrap();
    m.set(b, |o| {
        o.id = ObjectId(77);
        o.label = "changed".into();
    })
    .unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.get(b).unwrap().id, b);
    assert!(m.doc.get(ObjectId(77)).is_none());
    m.doc.check().unwrap();
    // its message
    assert_eq!(
        HistoryError::Open.to_string(),
        "Finish what you are doing first"
    );
    assert_eq!(
        HistoryError::NameTaken("B".into()).to_string(),
        "B already exists"
    );
}

/// A history read back from its written form shares what it shared:
/// the same document and history from a serialised model, its memory the
/// same count or less (values shared with the document read apart).
#[test]
fn a_model_written_and_read_back_is_the_same_document_and_history() {
    let (mut m, [a, ..]) = base();
    for k in 0..12 {
        m.begin(&format!("Set {k}")).unwrap();
        m.set(a, |o| o.data = Toy::Value(k)).unwrap();
        if k % 3 == 0 {
            m.set_variable("w", Some(&format!("{k}")), None).unwrap();
        }
        m.commit().unwrap();
    }
    for _ in 0..4 {
        m.undo().unwrap();
    }
    let text = serde_json::to_string(&m).unwrap();
    let back: Model<Toy> = serde_json::from_str(&text).unwrap();
    assert_eq!(back.doc, m.doc);
    assert_eq!(back.history, m.history);
    assert_eq!(back.undo_names(), m.undo_names());
    assert!(back.memory() <= m.memory());
    // each object version is written once however many changes hold it
    let values = serde_json::from_str::<serde_json::Value>(&text).unwrap()["history"]["values"]
        .as_array()
        .unwrap()
        .len();
    let changes: usize = m
        .history
        .done
        .iter()
        .chain(&m.history.undone)
        .map(|s| s.changes.len())
        .sum();
    assert!(
        values < changes * 2,
        "{values} values for {changes} changes"
    );
    // and a history that names a value it does not hold is refused
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["history"]["done"][0]["changes"][0]["after"] = serde_json::json!(9999);
    let bad = serde_json::from_value::<History<Toy>>(v["history"].clone());
    assert!(bad.is_err());
}

/// An object a step took away put back under its own id (Free mode's Edit): what links to it by id finds it again, Undo takes it
/// out again, and an id held, a name taken or an id never given is refused.
#[test]
fn an_object_taken_away_comes_back_under_its_own_id() {
    let (mut m, [a, _, c, s]) = base();
    let was = (**m.doc.get(c).unwrap()).clone();
    m.begin("Delete").unwrap();
    m.remove(c).unwrap();
    m.commit().unwrap();
    assert!(m.doc.get(c).is_none());
    m.begin("Back").unwrap();
    assert_eq!(m.restore_object(was.clone(), Some(2)).unwrap(), c);
    m.commit().unwrap();
    assert_eq!(m.doc.get(c).map(|o| o.data.clone()), Some(was.data.clone()));
    assert_eq!(m.doc.order()[2], c);
    m.undo().unwrap();
    assert!(m.doc.get(c).is_none());
    m.redo().unwrap();
    assert!(m.doc.get(c).is_some());
    // refused: held, a name another has, an id never given
    m.begin("Again").unwrap();
    assert!(matches!(
        m.restore_object(was.clone(), None),
        Err(HistoryError::Refused(_))
    ));
    let mut renamed = was.clone();
    renamed.id = s;
    assert!(m.restore_object(renamed, None).is_err());
    let mut other = was.clone();
    other.id = ObjectId(m.doc.next_id().0 + 5);
    other.name = "New".into();
    assert!(matches!(
        m.restore_object(other, None),
        Err(HistoryError::Refused(_))
    ));
    let mut named = (**m.doc.get(a).unwrap()).clone();
    m.abort().unwrap();
    m.begin("Name").unwrap();
    m.remove(a).unwrap();
    named.name = "B".into();
    assert!(matches!(
        m.restore_object(named, None),
        Err(HistoryError::NameTaken(_))
    ));
    m.abort().unwrap();
}

/// Each step has a number no other step of the document is given: the same through an undo and a redo, another where a step
/// is made in place of one undone, though it is called the same.
#[test]
fn a_steps_number_is_its_own_through_undo_redo_and_a_step_made_in_its_place() {
    let (mut m, [a, ..]) = base();
    let made = m.undo_numbers();
    assert_eq!(made.len(), 2, "one step, and none gone from the log");
    assert_eq!(made[1], 0);
    let change = |m: &mut Model<Toy>, v| {
        m.begin("Change").unwrap();
        m.set(a, |o| o.data = Toy::Value(v)).unwrap();
        m.commit().unwrap();
    };
    change(&mut m, 5);
    let changed = m.undo_numbers();
    m.undo().unwrap();
    assert_eq!(m.undo_numbers(), made);
    m.redo().unwrap();
    assert_eq!(m.undo_numbers(), changed);
    m.undo().unwrap();
    change(&mut m, 6);
    assert_ne!(m.undo_numbers()[0], changed[0], "another step");
    // read back with its history, as a move to another engine does
    let written = serde_json::to_string(&m.history).unwrap();
    let history: History<Toy> = serde_json::from_str(&written).unwrap();
    let mut read = Model::with_history(m.doc.clone(), history);
    assert_eq!(read.undo_numbers(), m.undo_numbers());
    change(&mut read, 7);
    assert!(!m.undo_numbers().contains(&read.undo_numbers()[0]));
    // the oldest gone from the log: undone to its end is not as it was made
    for v in 0..50 {
        change(&mut m, v);
    }
    m.set_budget(1);
    while m.undo().unwrap().is_some() {}
    assert_ne!(
        m.undo_numbers(),
        [0],
        "a step is gone that cannot be undone"
    );
}
