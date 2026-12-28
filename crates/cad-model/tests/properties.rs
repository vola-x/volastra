//! The model's laws over thousands of random edit sequences (the toy
//! library of `common`): undo then redo restores the same state; the
//! journal, written as it goes and rotated at every save, replays to the
//! live document, history and all; a snapshot read while edits go on is
//! always one whole state the writer had; an incremental rebuild equals
//! one from nothing, on one thread and many.

mod common;

use cad_model::journal::{Base, Entry, Journal, JournalWriter, recover};
use cad_model::{Document, Model, Published, Results, rebuild};
use common::{Adder, Edit, Toy, apply, edit, never, values};
use proptest::prelude::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// What happens next to the document.
#[derive(Clone, Debug)]
enum Op {
    /// A step of edits, committed or aborted.
    Step(Vec<Edit>, bool),
    Undo,
    Redo,
    /// An object shown or hidden, outside the history.
    Show(usize, bool),
    Budget(usize),
    /// Saved: the journal starts again from the save.
    Save,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (proptest::collection::vec(edit(), 1..6), proptest::bool::weighted(0.8))
            .prop_map(|(e, keep)| Op::Step(e, keep)),
        3 => Just(Op::Undo),
        2 => Just(Op::Redo),
        1 => (0usize..64, any::<bool>()).prop_map(|(i, v)| Op::Show(i, v)),
        1 => (2_000usize..40_000).prop_map(Op::Budget),
        1 => Just(Op::Save),
    ]
}

fn step(m: &mut Model<Toy>, n: usize, edits: &[Edit], keep: bool) {
    m.begin(&format!("Step {n}")).unwrap();
    for e in edits {
        apply(m, e);
        m.doc.check().unwrap();
    }
    if keep {
        m.commit().unwrap();
    } else {
        m.abort().unwrap();
    }
}

fn show(m: &mut Model<Toy>, i: usize, visible: bool) {
    let ids: Vec<_> = m.doc.objects().map(|o| o.id).collect();
    if let Some(id) = ids.get(i % ids.len().max(1)) {
        m.set_visible(*id, visible).unwrap();
    }
}

/// The document without what shows (which undo and redo leave as it is).
fn content(d: &Document<Toy>) -> serde_json::Value {
    let mut v = serde_json::to_value(d).unwrap();
    for o in v["objects"].as_object_mut().unwrap().values_mut() {
        o.as_object_mut().unwrap().remove("visible");
    }
    v
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Steps of random edits: undoing every step gives back the empty
    /// document, redoing every step the final one, and at every point an
    /// undo followed by a redo changes nothing. Aborted steps leave no
    /// trace; refused requests inside a step leave the step as it was; the
    /// in-lists agree with the links after every change.
    #[test]
    fn undo_then_redo_restores_the_same_state(
        steps in proptest::collection::vec(
            (proptest::collection::vec(edit(), 1..6), proptest::bool::weighted(0.8)), 1..25),
    ) {
        let mut m: Model<Toy> = Model::new();
        let empty = m.doc.clone();
        let mut states = vec![m.doc.clone()];
        for (n, (edits, keep)) in steps.iter().enumerate() {
            let before = m.doc.clone();
            step(&mut m, n, edits, *keep);
            if !*keep {
                prop_assert_eq!(&m.doc, &before, "an aborted step leaves no trace");
            } else if m.doc != before {
                states.push(m.doc.clone());
            }
            prop_assert_eq!(m.undo_count(), states.len() - 1);
        }
        let last = m.doc.clone();
        for k in (1..states.len()).rev() {
            prop_assert_eq!(&m.doc, &states[k]);
            m.undo().unwrap().unwrap();
            prop_assert_eq!(&m.doc, &states[k - 1]);
            m.doc.check().unwrap();
            m.redo().unwrap().unwrap();
            prop_assert_eq!(&m.doc, &states[k]);
            m.undo().unwrap().unwrap();
        }
        prop_assert_eq!(&m.doc, &empty, "every step undone: the empty document");
        prop_assert_eq!(m.undo().unwrap(), None);
        while m.redo().unwrap().is_some() {}
        prop_assert_eq!(&m.doc, &last);
        m.doc.check().unwrap();
    }

    /// The journal, written as each operation ends and started again at
    /// every save (the save, then the history the file does not keep),
    /// read back and replayed onto the last save, is the live document:
    /// the same objects, timeline, bar, variables and what shows, the same
    /// undo and redo steps, the same memory counted. A journal cut in the
    /// middle of its last write still replays to the state before it.
    #[test]
    fn the_journal_replayed_is_the_live_document(
        ops in proptest::collection::vec(op(), 1..40),
        cut in 1usize..40,
    ) {
        let dir = std::env::temp_dir().join(format!(
            "cad-model-journal-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("doc.journal");
        let mut m: Model<Toy> = Model::new();
        let start = |base: Base| Entry::<Toy>::Start { uid: "u-1".into(), base };
        let mut w = JournalWriter::create(&path, &[start(Base::New { kind: "part".into(), label: "P".into(), content: None })]).unwrap();
        // the last save: the document as the file holds it
        let mut saved: Option<String> = None;
        let mut before_last_write = (m.clone(), w.len());
        for (n, o) in ops.iter().enumerate() {
            before_last_write = (m.clone(), w.len());
            match o {
                Op::Step(edits, keep) => step(&mut m, n, edits, *keep),
                Op::Undo => { m.undo().unwrap(); }
                Op::Redo => { m.redo().unwrap(); }
                Op::Show(i, v) => show(&mut m, *i, *v),
                Op::Budget(b) => m.set_budget(*b),
                Op::Save => {
                    m.take_records();
                    let file = serde_json::to_string(&m.doc).unwrap();
                    w = JournalWriter::create(&path, &[
                        start(Base::Saved { file: "Part.vola".into(), stamp: format!("s{n}") }),
                        Entry::History { history: m.history.clone() },
                    ]).unwrap();
                    saved = Some(file);
                    before_last_write = (m.clone(), w.len());
                    continue;
                }
            }
            w.records(&mut m).unwrap();
        }
        let base_of = |j: &Journal<Toy>| -> Model<Toy> {
            match j.start().unwrap().1 {
                Base::New { .. } => Model::new(),
                Base::Saved { .. } => Model::of(serde_json::from_str(saved.as_ref().unwrap()).unwrap()),
            }
        };
        let journal: Journal<Toy> = Journal::read(&path).unwrap();
        prop_assert!(!journal.cut);
        let back = recover(base_of(&journal), &journal).unwrap();
        prop_assert_eq!(&back.doc, &m.doc);
        back.doc.check().unwrap();
        prop_assert_eq!(&back.history, &m.history);
        // the same values, as shared, or more so: a value shown again equal
        // to an older one is two copies live and one read back
        prop_assert!(back.memory() <= m.memory(), "{} > {}", back.memory(), m.memory());
        prop_assert_eq!(back.doc.next_id(), m.doc.next_id());
        // cut in its last write: the state before it
        let bytes = std::fs::read(&path).unwrap();
        let (was, len) = &before_last_write;
        if (bytes.len() as u64) > *len {
            let at = *len as usize + (cut % (bytes.len() - *len as usize));
            let j: Journal<Toy> = Journal::from_bytes(&bytes[..at]).unwrap();
            prop_assert!(j.cut);
            let back = recover(base_of(&j), &j).unwrap();
            prop_assert_eq!(&back.doc, &was.doc);
            prop_assert_eq!(&back.history, &was.history);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Readers on three threads take the published document again and
    /// again while the writer edits, undoes and redoes as fast as it can:
    /// every snapshot read is whole (its derived indexes agree with its
    /// objects) and is exactly one of the states the writer published.
    #[test]
    fn a_snapshot_read_while_edits_go_on_is_consistent(
        ops in proptest::collection::vec(op(), 20..80),
    ) {
        let mut m: Model<Toy> = Model::new();
        let digest = |d: &Document<Toy>| xxhash_rust::xxh3::xxh3_128(&serde_json::to_vec(d).unwrap());
        let published = Arc::new(Published::new(m.snapshot()));
        let states: Arc<Mutex<HashMap<u64, u128>>> = Arc::new(Mutex::new(HashMap::new()));
        states.lock().unwrap().insert(m.doc.version(), digest(&m.doc));
        let done = Arc::new(AtomicBool::new(false));
        let readers: Vec<_> = (0..3)
            .map(|_| {
                let (p, s, d) = (published.clone(), states.clone(), done.clone());
                std::thread::spawn(move || -> Result<usize, String> {
                    let mut seen = 0;
                    loop {
                        let finished = d.load(Ordering::SeqCst);
                        let snap = p.load();
                        snap.check()?;
                        let want = s.lock().unwrap().get(&snap.version()).copied();
                        let got = digest(&snap);
                        if want != Some(got) {
                            return Err(format!("version {} read as no state published", snap.version()));
                        }
                        seen += 1;
                        if finished {
                            return Ok(seen);
                        }
                    }
                })
            })
            .collect();
        for (n, o) in ops.iter().enumerate() {
            match o {
                Op::Step(edits, keep) => step(&mut m, n, edits, *keep),
                Op::Undo => { m.undo().unwrap(); }
                Op::Redo => { m.redo().unwrap(); }
                Op::Show(i, v) => show(&mut m, *i, *v),
                Op::Budget(_) | Op::Save => {}
            }
            let snap = m.snapshot();
            states.lock().unwrap().insert(snap.version(), digest(&snap));
            published.publish(snap);
        }
        done.store(true, Ordering::SeqCst);
        for r in readers {
            let seen = r.join().unwrap();
            prop_assert!(seen.is_ok(), "{:?}", seen);
        }
    }

    /// A rebuild after any edits gives what a rebuild from nothing gives:
    /// what is out of date is found from the fingerprints alone, failures
    /// passed on and taken from the cache as built; and the same on one
    /// thread as on eight.
    #[test]
    fn an_incremental_rebuild_equals_a_full_one(
        steps in proptest::collection::vec(
            (proptest::collection::vec(edit(), 1..5), proptest::bool::weighted(0.85)), 1..20),
        undos in 0usize..6,
        splits in proptest::collection::vec(any::<bool>(), 20),
    ) {
        let mut m: Model<Toy> = Model::new();
        let adder = Adder::default();
        let mut results = Results::default();
        for (n, (edits, keep)) in steps.iter().enumerate() {
            step(&mut m, n, edits, *keep);
            if splits[n % splits.len()] {
                rebuild(&m.doc, &adder, &mut results, &never);
            }
        }
        for _ in 0..undos {
            m.undo().unwrap();
            rebuild(&m.doc, &adder, &mut results, &never);
        }
        rebuild(&m.doc, &adder, &mut results, &never);
        let mut fresh = Results::default();
        rebuild(&m.doc, &adder, &mut fresh, &never);
        prop_assert_eq!(values(&results), values(&fresh));
        let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
        let mut many = Results::default();
        pool.install(|| rebuild(&m.doc, &Adder::default(), &mut many, &never));
        prop_assert_eq!(values(&many), values(&fresh));
        // nothing out of date after it
        let again = rebuild(&m.doc, &adder, &mut results, &never);
        prop_assert!(again.built.is_empty() && again.failed.is_empty() && again.reused.is_empty(),
            "{:?}", again);
    }
}

/// The content of a document, what shows aside, survives undo and redo
/// with what shows changed in between: what shows is never undone.
#[test]
fn what_shows_survives_undo_and_redo() {
    let mut m: Model<Toy> = Model::new();
    step(&mut m, 0, &[Edit::AddValue(1), Edit::AddValue(2)], true);
    step(&mut m, 1, &[Edit::Set(0, 5), Edit::Rename(1, 3)], true);
    let shown = content(&m.doc);
    show(&mut m, 0, false);
    m.undo().unwrap();
    m.redo().unwrap();
    assert_eq!(content(&m.doc), shown);
    assert!(!m.doc.objects().next().unwrap().visible);
}
