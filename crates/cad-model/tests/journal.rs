//! The journal: cut at every byte, damaged at every byte, started again at
//! every save, replayed onto the document it follows and refused where it
//! cannot be true, written as the engine writes it (one write per request,
//! a rename to start it), and a recovered model going on exactly as the
//! live one would have.

mod common;

use cad_model::journal::{Base, Entry, Journal, JournalError, JournalWriter, MAGIC, recover};
use cad_model::{Model, ObjectId, Record};
use common::{Edit, Toy, apply, cases, edit};
use proptest::prelude::*;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "cad-model-journal-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn start() -> Entry<Toy> {
    Entry::Start {
        uid: "u-1".into(),
        base: Base::New {
            kind: "part".into(),
            label: "P".into(),
            content: None,
        },
    }
}

/// A frame as the writer makes it: length, xxh3, payload.
fn frame(payload: &[u8]) -> Vec<u8> {
    let mut out = (payload.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&xxhash_rust::xxh3::xxh3_64(payload).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// The journal of a short life of a part, written one request at a time as
/// the engine does: the bytes after each whole request, the model then, and
/// the byte where each entry ends.
struct Life {
    bytes: Vec<u8>,
    /// (bytes written, the live model) after each request.
    requests: Vec<(usize, Model<Toy>)>,
    /// Where each entry ends in the file.
    entry_ends: Vec<usize>,
    entries: Vec<Entry<Toy>>,
}

fn life() -> Life {
    let dir = scratch("life");
    let path = dir.join("doc.journal");
    let mut m: Model<Toy> = Model::new();
    let mut w = JournalWriter::create(&path, &[start()]).unwrap();
    let mut requests = vec![(w.len() as usize, m.clone())];
    let go = |m: &mut Model<Toy>,
              w: &mut JournalWriter,
              requests: &mut Vec<(usize, Model<Toy>)>,
              f: &dyn Fn(&mut Model<Toy>)| {
        f(m);
        w.records(m).unwrap();
        requests.push((w.len() as usize, m.clone()));
    };
    let mut ids: Vec<ObjectId> = vec![];
    go(&mut m, &mut w, &mut requests, &|m| {
        m.begin("New").unwrap();
        let a = m.add("A", "A", Toy::Value(1), Some(0));
        let b = m.add("B", "B", Toy::Sum(vec![a]), Some(1));
        m.set_tip(Some(b));
        m.commit().unwrap();
    });
    ids.extend(m.doc.objects().map(|o| o.id));
    let (a, b) = (ids[0], ids[1]);
    go(&mut m, &mut w, &mut requests, &|m| {
        m.begin("Edit").unwrap();
        m.set(a, |o| o.data = Toy::Value(5)).unwrap();
        m.commit().unwrap();
    });
    go(&mut m, &mut w, &mut requests, &|m| {
        m.undo().unwrap();
    });
    go(&mut m, &mut w, &mut requests, &|m| {
        m.redo().unwrap();
    });
    go(&mut m, &mut w, &mut requests, &|m| {
        m.set_visible(b, false).unwrap();
    });
    // an aborted step that gave an id away
    go(&mut m, &mut w, &mut requests, &|m| {
        m.begin("Abort").unwrap();
        m.add("X", "X", Toy::Value(0), None);
        m.abort().unwrap();
    });
    go(&mut m, &mut w, &mut requests, &|m| {
        m.begin("Variable").unwrap();
        m.set_variable("w", Some("3"), None).unwrap();
        m.bind(a, "value", Some("=w * 2")).unwrap();
        m.commit().unwrap();
    });
    go(&mut m, &mut w, &mut requests, &|m| m.set_budget(1_000_000));
    // a tight budget trims the oldest
    go(&mut m, &mut w, &mut requests, &|m| {
        m.set_budget(900);
        for k in 0..4 {
            m.begin("Tight").unwrap();
            m.set(a, |o| o.label = format!("L{k}")).unwrap();
            m.commit().unwrap();
        }
    });
    // a note of the engine's own, then more work
    w.append::<Toy>(&[Entry::Note {
        note: serde_json::json!({"label": "Renamed"}),
    }])
    .unwrap();
    requests.push((w.len() as usize, m.clone()));
    go(&mut m, &mut w, &mut requests, &|m| {
        m.set_budget(1 << 20);
        m.begin("Order").unwrap();
        m.set_order(vec![b, a]);
        m.set_attr("tag", Some(serde_json::json!({"k": [1, 2.5, "x"]})));
        m.commit().unwrap();
    });
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.len(), w.len() as usize);
    let j: Journal<Toy> = Journal::from_bytes(&bytes).unwrap();
    // entry ends, found by walking the frames
    let mut entry_ends = vec![];
    let mut at = MAGIC.len();
    while at < bytes.len() {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        at += 12 + len;
        entry_ends.push(at);
    }
    assert_eq!(entry_ends.len(), j.entries.len());
    let _ = std::fs::remove_dir_all(dir);
    Life {
        bytes,
        requests,
        entry_ends,
        entries: j.entries,
    }
}

/// The journal of a life cut at every byte of its file: read, it gives the
/// entries whole before the cut and says it was cut unless the cut falls
/// between two; recovered, those entries make a document that checks; and
/// where the cut falls after a whole request the model is the live model
/// then, history and all.
#[test]
fn a_journal_cut_at_every_byte_recovers_the_state_after_its_last_whole_entry() {
    let life = life();
    let total = life.bytes.len();
    assert!(
        life.entries.len() > 20 && total < 40_000,
        "{} entries, {total} bytes",
        life.entries.len()
    );
    let mut seen_counts = std::collections::BTreeSet::new();
    for at in 0..=total {
        let cut = &life.bytes[..at];
        let read = Journal::<Toy>::from_bytes(cut);
        if at < MAGIC.len() {
            assert!(matches!(read, Err(JournalError::NotAJournal)), "{at}");
            continue;
        }
        let whole = life.entry_ends.iter().take_while(|e| **e <= at).count();
        if whole == 0 {
            assert!(
                matches!(read, Err(JournalError::NoStart)),
                "{at}: a journal that starts nowhere is refused: {read:?}"
            );
            continue;
        }
        let journal = read.unwrap_or_else(|e| panic!("{at}: {e}"));
        assert_eq!(journal.entries.len(), whole, "{at}");
        assert_eq!(
            journal.cut,
            at != life.entry_ends[whole - 1],
            "{at}: cut unless between two entries"
        );
        assert_eq!(
            journal.entries,
            life.entries[..whole],
            "{at}: the entries whole"
        );
        // recovery once per number of entries, and at every request's end
        if seen_counts.insert(whole) {
            let model = recover(Model::new(), &journal).unwrap_or_else(|e| panic!("{at}: {e}"));
            model.doc.check().unwrap_or_else(|e| panic!("{at}: {e}"));
            assert_eq!(model.history.open, None);
        }
        if let Some((_, live)) = life.requests.iter().find(|(end, _)| *end == at) {
            let model = recover(Model::new(), &journal).unwrap();
            assert_eq!(model.doc, live.doc, "after the request ending at {at}");
            assert_eq!(model.history, live.history, "its history too");
            assert_eq!(model.doc.next_id(), live.doc.next_id(), "no id given again");
        }
    }
    assert!(seen_counts.len() > 20);
}

/// One byte of a journal changed, anywhere: the reading stops at the entry
/// it falls in (everything before it is whole and equal), never reads the
/// damaged entry as something else, never reads on past it.
#[test]
fn a_byte_changed_anywhere_in_a_journal_stops_the_reading_at_that_entry() {
    let life = life();
    for at in 0..life.bytes.len() {
        let mut bytes = life.bytes.clone();
        bytes[at] ^= if at % 2 == 0 { 0x01 } else { 0x80 };
        let read = Journal::<Toy>::from_bytes(&bytes);
        if at < MAGIC.len() {
            assert!(matches!(read, Err(JournalError::NotAJournal)), "{at}");
            continue;
        }
        let frame_of = life.entry_ends.iter().take_while(|e| **e <= at).count();
        if frame_of == 0 {
            assert!(matches!(read, Err(JournalError::NoStart)), "{at}: {read:?}");
            continue;
        }
        let j = read.unwrap();
        assert!(j.cut, "{at}: the damage is noticed");
        assert_eq!(
            j.entries,
            life.entries[..frame_of],
            "{at}: what is before the damaged entry"
        );
    }
}

/// A frame that is whole (its length and checksum right) but no entry of
/// this engine's ends the reading as a cut does; so do the odd ones.
#[test]
fn a_whole_frame_that_is_no_entry_ends_the_reading_there() {
    let good = serde_json::to_vec(&start()).unwrap();
    let note = serde_json::to_vec(&Entry::<Toy>::Note {
        note: serde_json::json!(1),
    })
    .unwrap();
    let odd: Vec<&[u8]> = vec![
        b"{\"entry\":\"from_a_newer_engine\",\"x\":1}",
        b"[1,2,3]",
        b"null",
        b"",
        b"not json at all",
        b"{\"entry\":\"record\",\"record\":{\"record\":\"nope\"}}",
    ];
    for payload in odd {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(frame(&good));
        bytes.extend(frame(payload));
        bytes.extend(frame(&note));
        let j = Journal::<Toy>::from_bytes(&bytes).unwrap();
        assert_eq!(j.entries.len(), 1, "{:?}", String::from_utf8_lossy(payload));
        assert!(j.cut);
    }
    // a length that cannot be right
    for claimed in [u32::MAX, 1 << 31, 13, 1_000_000] {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(frame(&good));
        bytes.extend_from_slice(&claimed.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 8]);
        bytes.extend_from_slice(b"short");
        let j = Journal::<Toy>::from_bytes(&bytes).unwrap();
        assert_eq!((j.entries.len(), j.cut), (1, true), "claimed {claimed}");
    }
    // not a journal, a journal of another kind, an empty file
    for bytes in [
        &b""[..],
        b"CAD-JOURNAL 2\n",
        b"PK\x03\x04",
        b"CAD-JOURNAL 1",
    ] {
        assert!(matches!(
            Journal::<Toy>::from_bytes(bytes),
            Err(JournalError::NotAJournal)
        ));
    }
    let mut only_magic = MAGIC.to_vec();
    assert!(matches!(
        Journal::<Toy>::from_bytes(&only_magic),
        Err(JournalError::NoStart)
    ));
    // one that starts with something else
    only_magic.extend(frame(&note));
    assert!(matches!(
        Journal::<Toy>::from_bytes(&only_magic),
        Err(JournalError::NoStart)
    ));
}

// -------------------------------------------------------------- rotation

/// A journal started at a save carries the history the file does not keep;
/// replayed onto the file's document it gives the live model, and the
/// journal that came before is not needed. One that lacks the history
/// refuses to undo a step the file does not hold.
#[test]
fn a_journal_started_at_a_save_follows_it_with_its_history_or_refuses() {
    let dir = scratch("rotate");
    let path = dir.join("doc.journal");
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Toy::Value(1), Some(0));
    m.set_tip(Some(a));
    m.commit().unwrap();
    m.begin("Edit").unwrap();
    m.set(a, |o| o.data = Toy::Value(2)).unwrap();
    m.commit().unwrap();
    // the save: the file holds the document, not its history
    m.take_records();
    let saved = serde_json::to_string(&m.doc).unwrap();
    let saved_model = || Model::of(serde_json::from_str(&saved).unwrap());
    let mut w = JournalWriter::create(
        &path,
        &[
            Entry::Start {
                uid: "u".into(),
                base: Base::Saved {
                    file: "P.vola".into(),
                    stamp: "s1".into(),
                },
            },
            Entry::History {
                history: m.history.clone(),
            },
        ],
    )
    .unwrap();
    // work after it, including an undo of a step from before it
    m.undo().unwrap();
    m.begin("After").unwrap();
    m.set(a, |o| o.data = Toy::Value(3)).unwrap();
    m.commit().unwrap();
    w.records(&mut m).unwrap();
    let j: Journal<Toy> = Journal::read(&path).unwrap();
    let back = recover(saved_model(), &j).unwrap();
    assert_eq!(back.doc, m.doc);
    assert_eq!(back.history, m.history);
    assert_eq!(
        back.undo_names(),
        vec!["After".to_string(), "Make".to_string()]
    );
    // the same records without the history entry: the undo has nothing to undo
    let mut without = j.clone();
    without
        .entries
        .retain(|e| !matches!(e, Entry::History { .. }));
    let err = recover(saved_model(), &without).unwrap_err();
    assert!(
        err.to_string().contains("an undo with nothing to undo"),
        "{err}"
    );
    assert!(
        err.to_string()
            .starts_with("the recovery log does not match this document")
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// What a replay refuses: a step open, an undo or redo with nothing there.
#[test]
fn replay_refuses_what_cannot_be_true_and_leaves_the_model_as_it_was() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    m.add("A", "A", Toy::Value(1), Some(0));
    m.commit().unwrap();
    let before = m.clone();
    assert!(
        m.replay(&Record::Redo)
            .unwrap_err()
            .0
            .contains("nothing to redo")
    );
    m.begin("Open").unwrap();
    assert!(
        m.replay(&Record::Undo)
            .unwrap_err()
            .0
            .contains("a change is in progress")
    );
    m.abort().unwrap();
    assert_eq!(m.doc, before.doc);
    m.undo().unwrap();
    assert!(
        m.replay(&Record::Undo)
            .unwrap_err()
            .0
            .contains("nothing to undo")
    );
    // a Trim of more than there is, a Next below the next id: harmless
    m.replay(&Record::Trim { steps: 99 }).unwrap();
    m.replay(&Record::Next { next: 1 }).unwrap();
    assert!(m.doc.next_id().0 >= 2);
    m.replay(&Record::Next { next: 50 }).unwrap();
    assert_eq!(m.doc.next_id().0, 50);
}

/// The engine's own notes ride in the journal in order, unread by the
/// model; a journal of only notes after its start recovers the empty model.
#[test]
fn notes_are_kept_in_order_and_the_model_does_not_read_them() {
    let dir = scratch("notes");
    let path = dir.join("doc.journal");
    let mut w = JournalWriter::create(&path, &[start()]).unwrap();
    let notes: Vec<serde_json::Value> = (0..5)
        .map(|k| serde_json::json!({"label": format!("Name {k}"), "file": format!("/f/{k}")}))
        .collect();
    for n in &notes {
        w.append::<Toy>(&[Entry::Note { note: n.clone() }]).unwrap();
    }
    let j: Journal<Toy> = Journal::read(&path).unwrap();
    assert_eq!(j.notes().cloned().collect::<Vec<_>>(), notes);
    assert!(!j.cut);
    let m = recover(Model::new(), &j).unwrap();
    assert!(m.doc.is_empty() && m.undo_count() == 0);
    let _ = std::fs::remove_dir_all(dir);
}

/// How the writer works: a journal starts by a rename (an old one is
/// replaced whole, nothing left beside it), its parent folders are made, an
/// append of nothing writes nothing, one append is one write, and a journal
/// that cannot be started leaves the old one.
#[test]
fn the_writer_replaces_whole_makes_folders_and_leaves_the_old_when_it_cannot() {
    let dir = scratch("writer");
    let path = dir.join("deep").join("er").join("doc.journal");
    let mut w = JournalWriter::create::<Toy>(&path, &[]).unwrap();
    assert!(w.is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), MAGIC);
    assert!(matches!(
        Journal::<Toy>::read(&path),
        Err(JournalError::NoStart)
    ));
    w.append::<Toy>(&[]).unwrap();
    assert_eq!(w.len(), MAGIC.len() as u64);
    w.append::<Toy>(&[start()]).unwrap();
    assert!(!w.is_empty());
    assert_eq!(w.len(), std::fs::metadata(&path).unwrap().len());
    // replaced: the old content gone
    let w2 = JournalWriter::create::<Toy>(&path, &[start(), start()]).unwrap();
    assert_eq!(w2.len(), std::fs::metadata(&path).unwrap().len());
    assert_eq!(Journal::<Toy>::read(&path).unwrap().entries.len(), 2);
    let left: Vec<String> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["doc.journal"], "nothing beside it");
    // cannot be started (a file where its folder should be): the old stays
    let blocked = dir
        .join("deep")
        .join("er")
        .join("doc.journal")
        .join("inside.journal");
    assert!(JournalWriter::create::<Toy>(&blocked, &[start()]).is_err());
    assert_eq!(Journal::<Toy>::read(&path).unwrap().entries.len(), 2);
    // not there / a folder
    assert!(matches!(
        Journal::<Toy>::read(&dir.join("none.journal")),
        Err(JournalError::Io(_))
    ));
    assert!(Journal::<Toy>::read(&dir).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

// ------------------------------------------------------ outside, sessions

/// What shows is changed outside the history, and in a session the
/// journal gets that change before the step it was made inside is kept:
/// replayed, the step then overwrites the change with the object it
/// recorded. A hide made during an edit session recovers shown.
#[test]
fn an_outside_change_made_inside_a_session_replays_as_it_was() {
    for when in ["before the change", "between two changes", "after the last"] {
        let mut m: Model<Toy> = Model::new();
        m.begin("Make").unwrap();
        let a = m.add("A", "A", Toy::Value(1), Some(0));
        let b = m.add("B", "B", Toy::Value(2), Some(1));
        m.set_tip(Some(b));
        m.commit().unwrap();
        let base = m.clone();
        m.take_records();
        m.begin("Edit Sketch").unwrap();
        if when == "before the change" {
            m.set_visible(a, false).unwrap();
        }
        m.set(a, |o| o.label = "Width".into()).unwrap();
        if when == "between two changes" {
            m.set_visible(a, false).unwrap();
        }
        m.set(b, |o| o.data = Toy::Value(20)).unwrap();
        m.set(a, |o| o.data = Toy::Value(10)).unwrap();
        if when == "after the last" {
            m.set_visible(a, false).unwrap();
        }
        m.commit().unwrap();
        assert!(!m.doc.get(a).unwrap().visible);
        let mut replayed = base.clone();
        for r in m.take_records() {
            replayed.replay(&r).unwrap();
        }
        assert_eq!(replayed.doc, m.doc, "hidden {when}");
    }
}

/// The same through an abort: what a session made and was taken back is in
/// no journal, and a hide made inside it was outside the history, so it
/// is in the journal alone and replays as an object that was never kept.
#[test]
fn an_outside_change_in_an_aborted_session_leaves_nothing_to_replay() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Toy::Value(1), Some(0));
    m.commit().unwrap();
    let base = m.clone();
    m.take_records();
    m.begin("Sketch").unwrap();
    let sketch = m.add("S", "S", Toy::Value(2), Some(1));
    m.set(sketch, |o| o.visible = false).unwrap();
    m.set_visible(sketch, true).unwrap();
    m.set_visible(a, false).unwrap();
    m.abort().unwrap();
    assert!(m.doc.get(sketch).is_none());
    let mut replayed = base.clone();
    for r in m.take_records() {
        replayed.replay(&r).unwrap();
    }
    assert!(
        replayed.doc.get(sketch).is_none(),
        "an object the user discarded is back"
    );
    assert_eq!(replayed.doc, m.doc);
}

// ----------------------------------------------------- going on after a crash

/// What happens to a model whose journal is kept.
#[derive(Clone, Debug)]
enum Op {
    Step(Vec<Edit>, bool),
    Undo,
    Redo,
    Show(usize, bool),
    /// A save: the journal starts again from it.
    Save,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (proptest::collection::vec(edit(), 1..5), proptest::bool::weighted(0.85))
            .prop_map(|(e, keep)| Op::Step(e, keep)),
        3 => Just(Op::Undo),
        2 => Just(Op::Redo),
        1 => (0usize..64, any::<bool>()).prop_map(|(i, v)| Op::Show(i, v)),
        1 => Just(Op::Save),
    ]
}

/// Does one op to a model; what it wrote to its journal is what it took.
fn do_op(m: &mut Model<Toy>, n: usize, o: &Op) {
    match o {
        Op::Step(edits, keep) => {
            m.begin(&format!("Step {n}")).unwrap();
            for e in edits {
                apply(m, e);
            }
            if *keep {
                m.commit().unwrap();
            } else {
                m.abort().unwrap();
            }
        }
        Op::Undo => {
            m.undo().unwrap();
        }
        Op::Redo => {
            m.redo().unwrap();
        }
        Op::Show(i, v) => {
            let ids: Vec<ObjectId> = m.doc.objects().map(|o| o.id).collect();
            if let Some(id) = ids.get(i % ids.len().max(1)) {
                m.set_visible(*id, *v).unwrap();
            }
        }
        Op::Save => {}
    }
}

/// The live side of a journal kept: the model, its writer, the document as
/// the last save wrote it.
struct Live {
    model: Model<Toy>,
    writer: JournalWriter,
    path: PathBuf,
    saved: Option<String>,
}

impl Live {
    fn new(path: PathBuf) -> Live {
        Live {
            model: Model::new(),
            writer: JournalWriter::create(&path, &[start()]).unwrap(),
            path,
            saved: None,
        }
    }

    /// Does `o` and writes what it made; the records it wrote.
    fn run(&mut self, n: usize, o: &Op) -> Vec<Record<Toy>> {
        if let Op::Save = o {
            let m = &mut self.model;
            m.take_records();
            self.saved = Some(serde_json::to_string(&m.doc).unwrap());
            self.writer = JournalWriter::create(
                &self.path,
                &[
                    Entry::Start {
                        uid: "u-1".into(),
                        base: Base::Saved {
                            file: "P.vola".into(),
                            stamp: format!("s{n}"),
                        },
                    },
                    Entry::History {
                        history: m.history.clone(),
                    },
                ],
            )
            .unwrap();
            return vec![];
        }
        do_op(&mut self.model, n, o);
        let records = self.model.take_records();
        let entries: Vec<Entry<Toy>> = records
            .iter()
            .cloned()
            .map(|record| Entry::Record { record })
            .collect();
        self.writer.append(&entries).unwrap();
        records
    }

    /// The model the journal as it is on disk recovers.
    fn recovered(&self) -> Model<Toy> {
        let j: Journal<Toy> = Journal::read(&self.path).unwrap();
        assert!(!j.cut);
        let base = match j.start().unwrap().1 {
            Base::New { .. } => Model::new(),
            Base::Saved { .. } => {
                Model::of(serde_json::from_str(self.saved.as_ref().unwrap()).unwrap())
            }
        };
        recover(base, &j).unwrap()
    }
}

proptest! {
    #![proptest_config(cases(120))]

    /// A crash anywhere in a life, the model recovered from its journal,
    /// and the same work done on the recovered model as on the live one:
    /// they stay equal (document, history, and the records each makes), and
    /// a crash again recovers the same. (No trims: a budget decides what
    /// is shared, and what a read-back model shares differs; trims are the
    /// journal's own records.)
    #[test]
    fn a_recovered_model_goes_on_exactly_as_the_live_one_does(
        before in proptest::collection::vec(op(), 1..25),
        after in proptest::collection::vec(op(), 1..25),
    ) {
        let dir = scratch("goeson");
        let mut live = Live::new(dir.join("doc.journal"));
        for (n, o) in before.iter().enumerate() {
            live.run(n, o);
        }
        // the crash: a new model from what is on disk
        let mut twin = live.recovered();
        prop_assert_eq!(&twin.doc, &live.model.doc);
        prop_assert_eq!(&twin.history, &live.model.history);
        for (k, o) in after.iter().enumerate() {
            if matches!(o, Op::Save) {
                continue;
            }
            let n = before.len() + k;
            let made = live.run(n, o);
            do_op(&mut twin, n, o);
            prop_assert_eq!(&twin.doc, &live.model.doc, "after {:?}", o);
            prop_assert_eq!(&twin.history, &live.model.history);
            prop_assert_eq!(twin.take_records(), made, "the records of {:?}", o);
        }
        // and a second crash recovers the same
        let again = live.recovered();
        prop_assert_eq!(&again.doc, &live.model.doc);
        prop_assert_eq!(&again.history, &live.model.history);
        let _ = std::fs::remove_dir_all(dir);
    }
}
