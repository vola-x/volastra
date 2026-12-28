//! The model's behaviour, case by case, on the toy library: rebuilds in
//! dependency order on one thread and many, failures skipped and passed
//! on, results back from the cache, stops, the undo log's budget, edit
//! sessions, what shows, deletes and moves, variables. The hardest case,
//! the one the other tests copy the standard of, is first.

mod common;

use cad_model::{
    BUDGET, Data, HistoryError, Model, ObjectId, Progress, Results, Run, rebuild, run,
};
use common::{Adder, Toy, never, values};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A part of `chains` independent bodies, each a value then `steps` steps,
/// the middle step of every third chain failing (a fillet too big), and a
/// sum over every chain's last step at the end (a result of all bodies).
fn bodies(chains: usize, steps: usize) -> (Model<Toy>, Vec<Vec<ObjectId>>, ObjectId) {
    let mut m = Model::new();
    m.begin("Make").unwrap();
    let mut all = vec![];
    for c in 0..chains {
        let mut chain = vec![];
        let name = m.doc.free_name("Body");
        let at = m.doc.order().len();
        let mut last = m.add(&name, &name, Toy::Value(c as i64 * 100), Some(at));
        chain.push(last);
        for s in 0..steps {
            let add = if c % 3 == 0 && s == steps / 2 {
                -1
            } else {
                1 + s as i64
            };
            let name = m.doc.free_name("Step");
            let at = m.doc.order().len();
            last = m.add(&name, &name, Toy::Step { base: last, add }, Some(at));
            chain.push(last);
        }
        all.push(chain);
    }
    let tops: Vec<ObjectId> = all.iter().map(|c| *c.last().unwrap()).collect();
    let at = m.doc.order().len();
    let total = m.add("Total", "Total", Toy::Sum(tops), Some(at));
    m.set_tip(Some(total));
    m.commit().unwrap();
    (m, all, total)
}

/// The hard case. A part of independent bodies with failures inside their
/// histories, stopped after every possible number of objects: each time,
/// what was built is right, nothing built after the stop, a failed step
/// passes its body on and never keeps an old result, and the next rebuild
/// finishes the part to exactly what a rebuild that was never stopped
/// gives, building only what the stop left. Then an edit at the start of
/// one chain rebuilds that chain alone, and its undo builds nothing.
#[test]
fn a_stop_at_any_point_then_a_rebuild_equals_one_never_stopped() {
    let (mut m, chains, total) = bodies(9, 6);
    let objects = m.doc.len();
    let mut whole = Results::default();
    let full = rebuild(&m.doc, &Adder::default(), &mut whole, &never);
    assert_eq!(full.built.len() + full.failed.len(), objects);
    // every third chain's middle step fails and passes its body on: the
    // steps after it build on the body before it
    for (c, chain) in chains.iter().enumerate() {
        let bad = chain[1 + 6 / 2];
        let b = whole.get(bad).unwrap();
        if c % 3 == 0 {
            assert_eq!(b.result.as_ref().unwrap_err().summary, "does not fit");
            let before = *whole.effective(chain[6 / 2]).unwrap().as_ref();
            assert_eq!(b.passed.as_deref(), Some(&before), "it passes its body on");
            assert!(whole.ok(bad).is_none(), "never a result of its own");
            assert!(
                whole.ok(*chain.last().unwrap()).is_some(),
                "what follows builds"
            );
        } else {
            assert!(b.result.is_ok());
        }
    }
    let want = values(&whole);
    for stop_after in 0..objects {
        let mut results = Results::default();
        let asked = AtomicUsize::new(0);
        let adder = Adder::default();
        let cancelled = || asked.fetch_add(1, Ordering::SeqCst) >= stop_after;
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap();
        let report = pool.install(|| rebuild(&m.doc, &adder, &mut results, &cancelled));
        assert!(report.cancelled, "{stop_after}");
        assert_eq!(
            adder.calls.load(Ordering::SeqCst),
            stop_after,
            "nothing builds once stopped"
        );
        assert_eq!(report.built.len() + report.failed.len(), stop_after);
        assert_eq!(report.unreached.len(), objects - stop_after);
        // what was built is right
        for (id, b) in &results.built {
            if let Ok(v) = &b.result {
                assert_eq!(Some(**v), whole.ok(*id).map(|x| **x), "{id:?}");
            }
        }
        // the next rebuild builds what the stop left, and only that
        let again = Adder::default();
        let second = rebuild(&m.doc, &again, &mut results, &never);
        assert!(!second.cancelled);
        assert_eq!(again.calls.load(Ordering::SeqCst), objects - stop_after);
        assert_eq!(values(&results), want, "after a stop at {stop_after}");
    }
    // one chain's start changed: that chain and the total rebuild, nothing else
    let first = chains[4][0];
    m.begin("Edit").unwrap();
    m.set(first, |o| o.data = Toy::Value(7)).unwrap();
    m.commit().unwrap();
    let adder = Adder::default();
    let edit = rebuild(&m.doc, &adder, &mut whole, &never);
    let mut expected: Vec<ObjectId> = chains[4].clone();
    expected.push(total);
    expected.sort();
    assert_eq!(edit.built, expected, "one chain and what sums them");
    // undone: all from the cache, nothing built
    m.undo().unwrap();
    let adder = Adder::default();
    let undone = rebuild(&m.doc, &adder, &mut whole, &never);
    assert_eq!(adder.calls.load(Ordering::SeqCst), 0);
    assert_eq!(undone.reused, expected);
    assert_eq!(values(&whole), want);
}

/// A chain and a branch beside it.
fn chain() -> (Model<Toy>, [ObjectId; 4]) {
    let mut m = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Toy::Value(1), Some(0));
    let b = m.add("B", "B", Toy::Sum(vec![a]), Some(1));
    let c = m.add("C", "C", Toy::Sum(vec![b, a]), Some(2));
    let d = m.add("D", "D", Toy::Value(7), Some(3));
    m.set_tip(Some(d));
    m.commit().unwrap();
    (m, [a, b, c, d])
}

#[test]
fn a_change_rebuilds_what_depends_on_it_in_order_and_nothing_else() {
    let (mut m, [a, b, c, d]) = chain();
    let adder = Adder::default();
    let mut results = Results::default();
    let first = rebuild(&m.doc, &adder, &mut results, &never);
    assert_eq!(first.built, vec![a, b, c, d]);
    assert_eq!(*results.ok(c).unwrap().as_ref(), 2);
    m.begin("Set A").unwrap();
    m.set(a, |o| o.data = Toy::Value(5)).unwrap();
    m.commit().unwrap();
    let calls = adder.calls.load(Ordering::SeqCst);
    let second = rebuild(&m.doc, &adder, &mut results, &never);
    assert_eq!(second.built, vec![a, b, c], "D does not depend on A");
    assert_eq!(adder.calls.load(Ordering::SeqCst) - calls, 3);
    assert_eq!(*results.ok(c).unwrap().as_ref(), 10);
    // undone: every result comes back from the cache, nothing builds
    m.undo().unwrap();
    let calls = adder.calls.load(Ordering::SeqCst);
    let third = rebuild(&m.doc, &adder, &mut results, &never);
    assert_eq!(adder.calls.load(Ordering::SeqCst), calls, "nothing built");
    assert_eq!(third.reused, vec![a, b, c]);
    assert_eq!(*results.ok(c).unwrap().as_ref(), 2);
    // the rollback bar above C: C and D lose their results
    m.begin("Roll back").unwrap();
    m.set_tip(Some(b));
    m.commit().unwrap();
    let fourth = rebuild(&m.doc, &adder, &mut results, &never);
    assert!(results.get(c).is_none() && results.get(d).is_none());
    assert!(fourth.changed.contains(&c));
}

/// Out of date is exact however deep: a change four links up rebuilds the
/// end of the chain (FreeCAD's touch went one level, Document.cpp:2985).
#[test]
fn a_change_reaches_everything_downstream_however_deep() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Chain").unwrap();
    let mut last = m.add("V", "V", Toy::Value(1), Some(0));
    let first = last;
    for k in 1..50 {
        last = m.add(
            &format!("S{k}"),
            "S",
            Toy::Step { base: last, add: 1 },
            Some(k),
        );
    }
    m.set_tip(Some(last));
    m.commit().unwrap();
    let mut results = Results::default();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(**results.ok(last).unwrap(), 50);
    m.begin("Set").unwrap();
    m.set(first, |o| o.data = Toy::Value(101)).unwrap();
    m.commit().unwrap();
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(r.built.len(), 50);
    assert_eq!(**results.ok(last).unwrap(), 150);
}

#[test]
fn a_failure_fails_what_cannot_build_without_it_and_nothing_beside() {
    let (mut m, [a, b, c, d]) = chain();
    m.begin("Break").unwrap();
    m.set(a, |o| o.data = Toy::Broken).unwrap();
    m.commit().unwrap();
    let mut results = Results::default();
    let report = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(report.failed, vec![a, b, c]);
    assert_eq!(*results.ok(d).unwrap().as_ref(), 7);
    assert_eq!(
        results.get(b).unwrap().result.as_ref().unwrap_err().summary,
        "missing geometry"
    );
    // a rebuild of something else never clears their errors (FreeCAD's
    // partial recompute did, Document.cpp:2898)
    m.begin("D").unwrap();
    m.set(d, |o| o.data = Toy::Value(8)).unwrap();
    m.commit().unwrap();
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(r.built, vec![d]);
    assert_eq!(
        results.failed().map(|(id, _)| id).collect::<Vec<_>>(),
        vec![a, b, c]
    );
}

/// A failed step is skipped: what uses it builds on its input, its own
/// old result is gone (FreeCAD kept the stale shape); mended, it builds
/// again and what follows builds on it.
#[test]
fn a_failed_object_passes_its_input_on_never_its_old_result() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let body = m.add("Body", "Body", Toy::Value(10), Some(0));
    let f1 = m.add("F1", "F1", Toy::Step { base: body, add: 5 }, Some(1));
    let f2 = m.add("F2", "F2", Toy::Step { base: f1, add: 1 }, Some(2));
    m.set_tip(Some(f2));
    m.commit().unwrap();
    let mut results = Results::default();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(**results.ok(f2).unwrap(), 16);
    m.begin("too big for the corner").unwrap();
    m.set(f1, |o| {
        o.data = Toy::Step {
            base: body,
            add: -3,
        }
    })
    .unwrap();
    m.commit().unwrap();
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(r.failed, vec![f1]);
    assert!(results.ok(f1).is_none(), "not its old 15");
    assert_eq!(results.get(f1).unwrap().passed.as_deref(), Some(&10));
    assert_eq!(**results.ok(f2).unwrap(), 11, "built on the body before F1");
    // the body before it changes: F1 still fails, passing the new body
    m.begin("Body").unwrap();
    m.set(body, |o| o.data = Toy::Value(20)).unwrap();
    m.commit().unwrap();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(**results.ok(f2).unwrap(), 21);
    // mended
    m.begin("Fits").unwrap();
    m.set(f1, |o| o.data = Toy::Step { base: body, add: 2 })
        .unwrap();
    m.commit().unwrap();
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert!(r.failed.is_empty());
    assert_eq!(**results.ok(f2).unwrap(), 23);
    // undo twice: the failure comes back from the cache, its stand-in the
    // body as it is then
    m.undo().unwrap();
    m.undo().unwrap();
    let adder = Adder::default();
    let r = rebuild(&m.doc, &adder, &mut results, &never);
    assert_eq!(r.failed, vec![f1]);
    assert_eq!(adder.calls.load(Ordering::SeqCst), 0, "{r:?}");
    assert_eq!(**results.ok(f2).unwrap(), 11);
}

#[test]
fn independent_objects_build_at_once_and_give_the_same_on_one_thread_and_many() {
    let (m, _, _) = bodies(32, 8);
    let go = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let adder = Adder::napping(100);
        let mut results = Results::default();
        pool.install(|| rebuild(&m.doc, &adder, &mut results, &never));
        let used = adder.threads.lock().unwrap().len();
        (values(&results), used)
    };
    let (one, used_one) = go(1);
    let (many, used_many) = go(8);
    assert_eq!(one, many);
    assert_eq!(used_one, 1);
    assert!(
        used_many > 1,
        "the chains spread over the pool: {used_many}"
    );
}

/// A chain never waits for a level: a slow object holds only what uses
/// it. The slow object here waits until the other chain's last step is
/// built: a scheduler by levels would hold that chain behind it and never
/// get there (the wait gives up after 5 s and fails the test).
#[test]
fn a_slow_object_holds_only_what_uses_it() {
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, Sender, channel};
    struct Slow {
        done: Mutex<Option<Sender<()>>>,
        wait: Mutex<Receiver<()>>,
    }
    impl cad_model::Builder<Toy> for Slow {
        type Output = i64;
        fn build(
            &self,
            _d: &cad_model::Document<Toy>,
            o: &cad_model::Object<Toy>,
            inputs: &cad_model::Inputs<'_, i64>,
        ) -> Result<i64, cad_model::BuildError> {
            if o.name == "Slow" {
                let got = self
                    .wait
                    .lock()
                    .unwrap()
                    .recv_timeout(std::time::Duration::from_secs(5));
                if got.is_err() {
                    return Err(cad_model::BuildError::new(
                        cad_words::Text::verbatim("held"),
                        cad_words::Text::verbatim("the other chain was held"),
                    ));
                }
            }
            if o.name == "F39"
                && let Some(tx) = self.done.lock().unwrap().take()
            {
                let _ = tx.send(());
            }
            Ok(match &o.data {
                Toy::Value(v) => *v,
                Toy::Step { base, add } => **inputs.of(*base).unwrap() + add,
                _ => 0,
            })
        }
    }
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let slow = m.add("Slow", "Slow", Toy::Value(1), Some(0));
    let fast = m.add("Fast", "Fast", Toy::Value(1), Some(1));
    let mut last = fast;
    for k in 0..40 {
        last = m.add(
            &format!("F{k}"),
            "F",
            Toy::Step { base: last, add: 1 },
            Some(2 + k),
        );
    }
    let after_slow = m.add("AfterSlow", "A", Toy::Step { base: slow, add: 1 }, Some(42));
    m.set_tip(Some(after_slow));
    m.commit().unwrap();
    let (tx, rx) = channel();
    let builder = Slow {
        done: Mutex::new(Some(tx)),
        wait: Mutex::new(rx),
    };
    let progress = Progress::default();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    let mut results = Results::default();
    let report = pool.install(|| {
        run(
            &m.doc,
            &builder,
            &mut results,
            &Run {
                progress: Some(&progress),
                ..Run::default()
            },
        )
    });
    assert!(
        report.failed.is_empty(),
        "{:?}",
        results.failed().collect::<Vec<_>>()
    );
    assert_eq!(report.built.len(), 43);
    assert_eq!(progress.get(), (43, 43));
    assert_eq!(**results.ok(last).unwrap(), 41);
    assert_eq!(**results.ok(after_slow).unwrap(), 2);
}

#[test]
fn a_panic_in_one_build_fails_that_object_only() {
    struct Panics;
    impl cad_model::Builder<Toy> for Panics {
        type Output = i64;
        fn build(
            &self,
            _d: &cad_model::Document<Toy>,
            o: &cad_model::Object<Toy>,
            _i: &cad_model::Inputs<'_, i64>,
        ) -> Result<i64, cad_model::BuildError> {
            match &o.data {
                Toy::Value(v) if *v == 13 => panic!("unlucky"),
                Toy::Value(v) => Ok(*v),
                _ => Ok(0),
            }
        }
    }
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let ids: Vec<ObjectId> = (10..20)
        .map(|v| {
            m.add(
                &format!("V{v}"),
                "V",
                Toy::Value(v),
                Some((v - 10) as usize),
            )
        })
        .collect();
    m.set_tip(ids.last().copied());
    m.commit().unwrap();
    let mut results = Results::default();
    let r = rebuild(&m.doc, &Panics, &mut results, &never);
    assert_eq!(r.failed, vec![ids[3]]);
    let e = results.get(ids[3]).unwrap().result.as_ref().unwrap_err();
    assert_eq!(e.detail, "unlucky");
    assert_eq!(r.built.len(), 9);
}

#[test]
fn objects_that_use_themselves_fail_saying_so_and_what_uses_them_builds_after() {
    let (mut m, [a, b, c, d]) = chain();
    m.begin("Loop").unwrap();
    // A sums C, which sums B and A: a cycle of three
    m.set(a, |o| o.data = Toy::Sum(vec![c])).unwrap();
    let e = m.add("E", "E", Toy::Step { base: c, add: 1 }, Some(4));
    m.set_tip(Some(e));
    m.commit().unwrap();
    let mut results = Results::default();
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    for id in [a, b, c] {
        assert_eq!(
            results
                .get(id)
                .unwrap()
                .result
                .as_ref()
                .unwrap_err()
                .summary,
            "depends on itself",
            "{id:?}"
        );
    }
    assert_eq!(**results.ok(d).unwrap(), 7);
    assert_eq!(
        results.get(e).unwrap().result.as_ref().unwrap_err().summary,
        "missing geometry"
    );
    assert!(r.failed.contains(&e));
    // the next rebuild leaves them as they are
    let again = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert!(
        again.built.is_empty() && again.failed.is_empty(),
        "{again:?}"
    );
}

#[test]
fn a_snapshot_stays_as_it_was_while_edits_go_on() {
    let (mut m, [a, ..]) = chain();
    let snap = m.snapshot();
    let reader = std::thread::spawn(move || {
        let mut seen = vec![];
        for _ in 0..200 {
            if let Some(Toy::Value(v)) = snap.get(a).map(|o| o.data.clone()) {
                seen.push(v);
            }
            snap.check().unwrap();
        }
        seen
    });
    for i in 0..200 {
        m.begin("Edit").unwrap();
        m.set(a, |o| o.data = Toy::Value(100 + i)).unwrap();
        m.commit().unwrap();
    }
    let seen = reader.join().unwrap();
    assert!(seen.iter().all(|&v| v == 1), "{seen:?}");
}

#[test]
fn steps_do_not_nest_and_undo_waits_for_the_open_one() {
    let (mut m, [a, ..]) = chain();
    m.begin("One").unwrap();
    assert_eq!(m.begin("Two"), Err(HistoryError::Open));
    assert!(m.undo().is_err() && m.redo().is_err());
    m.set(a, |o| o.label = "Renamed".into()).unwrap();
    m.commit().unwrap();
    assert_eq!(m.undo_names(), vec!["One".to_string(), "Make".to_string()]);
    assert_eq!((m.undo_count(), m.redo_count()), (2, 0));
    // a step that changed nothing, or changed and changed back, is no step
    m.begin("Nothing").unwrap();
    m.commit().unwrap();
    m.begin("Back and forth").unwrap();
    m.set(a, |o| o.label = "X".into()).unwrap();
    m.set(a, |o| o.label = "Renamed".into()).unwrap();
    m.commit().unwrap();
    assert_eq!(m.undo_count(), 2);
    m.undo().unwrap();
    assert_eq!((m.undo_count(), m.redo_count()), (1, 1));
    assert_eq!(m.redo_names(), vec!["One".to_string()]);
}

/// Far more than FreeCAD's 20 steps (DocumentP.h:96): a budget in bytes,
/// each value counted once however many steps hold it.
#[test]
fn the_log_keeps_to_its_budget_counting_each_value_once() {
    let mut m: Model<Toy> = Model::new();
    let a = m.add("A", "A", Toy::Value(0), Some(0));
    let one = m.doc.get(a).unwrap().weight();
    m.begin("Set 0").unwrap();
    m.set(a, |o| o.data = Toy::Value(1)).unwrap();
    m.commit().unwrap();
    let after_one = m.memory();
    m.begin("Set 1").unwrap();
    m.set(a, |o| o.data = Toy::Value(2)).unwrap();
    m.commit().unwrap();
    // the second step shares the first's after: one more version, not two
    assert_eq!(m.memory() - after_one, one);
    assert_eq!(BUDGET, 256 << 20);
    m.set_budget(20_000);
    for i in 0..2000 {
        m.begin(&format!("Set {i}")).unwrap();
        m.set(a, |o| o.data = Toy::Value(i)).unwrap();
        m.commit().unwrap();
    }
    let kept = m.undo_count();
    assert!(kept > 20, "far more than FreeCAD's 20 steps: {kept}");
    assert!(kept < 2000);
    assert!(m.memory() <= 20_000, "{}", m.memory());
    assert_eq!(m.undo_names()[0], "Set 1999");
    for _ in 0..kept {
        m.undo().unwrap();
    }
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(1999 - kept as i64));
    // a budget raised keeps more
    let mut big: Model<Toy> = Model::new();
    let b = big.add("B", "B", Toy::Value(0), Some(0));
    for i in 0..2000 {
        big.begin("Set").unwrap();
        big.set(b, |o| o.data = Toy::Value(i)).unwrap();
        big.commit().unwrap();
    }
    assert_eq!(big.undo_count(), 2001);
}

/// What shows is the view's: hiding is no step, and an undo leaves it as
/// it is unless the step undone changed it.
#[test]
fn what_shows_is_outside_the_history() {
    let (mut m, [a, b, ..]) = chain();
    m.begin("Label").unwrap();
    m.set(a, |o| o.label = "Width".into()).unwrap();
    m.commit().unwrap();
    m.set_visible(a, false).unwrap();
    assert_eq!(m.undo_count(), 2, "hiding is no step");
    m.undo().unwrap();
    let o = m.doc.get(a).unwrap();
    assert_eq!(
        (o.label.as_str(), o.visible),
        ("A", false),
        "the label back, still hidden"
    );
    m.redo().unwrap();
    assert!(!m.doc.get(a).unwrap().visible);
    // a step that hides something (an extrude hides its sketch) is undone
    // with it
    m.begin("Extrude").unwrap();
    m.set(b, |o| o.visible = false).unwrap();
    let e = m.add("E", "E", Toy::Step { base: b, add: 1 }, Some(4));
    m.set_tip(Some(e));
    m.commit().unwrap();
    m.undo().unwrap();
    assert!(m.doc.get(b).unwrap().visible, "the sketch shows again");
    m.redo().unwrap();
    assert!(!m.doc.get(b).unwrap().visible);
}

/// A request inside an edit session refused part way takes back its own
/// changes, never the session's earlier ones; the session commits whole.
#[test]
fn a_request_refused_in_a_session_takes_back_its_own_changes_only() {
    let (mut m, [a, b, ..]) = chain();
    m.begin("Edit Sketch1").unwrap();
    m.set(a, |o| o.data = Toy::Value(3)).unwrap();
    let before = m.doc.clone();
    let at = m.savepoint();
    m.set(b, |o| o.label = "half".into()).unwrap();
    m.add("X", "X", Toy::Value(9), Some(0));
    m.rollback(at);
    assert_eq!(m.doc, before);
    m.commit().unwrap();
    assert_eq!(m.undo_names()[0], "Edit Sketch1");
    m.undo().unwrap();
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(1));
    m.doc.check().unwrap();
}

/// A delete moves what used the object onto what it passed on, found by
/// its in-list, never by a search of the document.
#[test]
fn a_delete_moves_its_users_onto_what_it_built_on() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let body = m.add("Body", "Body", Toy::Value(10), Some(0));
    let f1 = m.add("F1", "F1", Toy::Step { base: body, add: 5 }, Some(1));
    let f2 = m.add("F2", "F2", Toy::Step { base: f1, add: 1 }, Some(2));
    let f3 = m.add("F3", "F3", Toy::Sum(vec![f1, f1, f2]), Some(3));
    let note = m.add("N", "N", Toy::Note { about: f1 }, Some(4));
    m.set_tip(Some(note));
    m.commit().unwrap();
    let users: Vec<ObjectId> = m.doc.users(f1).iter().map(|u| u.id).collect();
    assert_eq!(users, vec![f2, f3, note]);
    assert!(!m.doc.users(f1)[2].depends, "the note's link is hidden");
    assert_eq!(m.doc.dependents(f1), vec![f2, f3]);
    m.begin("Delete F1").unwrap();
    let moved = m.delete(f1).unwrap();
    m.commit().unwrap();
    assert_eq!(moved, vec![f2, f3, note]);
    assert_eq!(m.doc.get(f3).unwrap().data, Toy::Sum(vec![body, body, f2]));
    assert!(m.doc.users(f1).is_empty());
    m.doc.check().unwrap();
    let mut results = Results::default();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(**results.ok(f2).unwrap(), 11);
    m.undo().unwrap();
    m.doc.check().unwrap();
    assert_eq!(m.doc.users(f1).len(), 3);
}

#[test]
fn a_move_keeps_the_bar_under_as_many_objects() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let ids: Vec<ObjectId> = (0..5)
        .map(|k| m.add(&format!("O{k}"), "O", Toy::Value(k), Some(k as usize)))
        .collect();
    m.set_tip(Some(ids[2]));
    m.commit().unwrap();
    m.begin("Reorder").unwrap();
    assert!(m.move_objects(&[ids[0]], Some(ids[1])).unwrap());
    m.commit().unwrap();
    assert_eq!(m.doc.order(), &[ids[1], ids[0], ids[2], ids[3], ids[4]]);
    assert_eq!(m.doc.tip(), Some(ids[2]));
    m.begin("First").unwrap();
    assert!(m.move_objects(&[ids[2]], None).unwrap());
    m.commit().unwrap();
    assert_eq!(m.doc.built(), &[ids[2], ids[1], ids[0]]);
    // where it is already: no change
    m.begin("Nothing").unwrap();
    assert!(!m.move_objects(&[ids[2]], None).unwrap());
    m.commit().unwrap();
    assert_eq!(m.undo_count(), 3);
    assert!(m.move_objects(&[ObjectId(99)], None).is_err());
}

/// Variables: a change follows into every bound field; a field whose text
/// has no value, or that cannot take it, keeps its value and fails its
/// object saying why; a rename follows everywhere; a delete is refused
/// while anything uses one.
#[test]
fn variables_bind_fields_and_say_why_one_cannot_follow() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let body = m.add("Body", "Body", Toy::Value(10), Some(0));
    let step = m.add("Step", "Fillet1", Toy::Step { base: body, add: 1 }, Some(1));
    m.set_tip(Some(step));
    m.set_variable("width", Some("40"), None).unwrap();
    m.set_variable("n", Some("=width / 8"), Some("teeth"))
        .unwrap();
    m.bind(body, "value", Some("=width")).unwrap();
    m.bind(step, "add", Some("=n")).unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.get(body).unwrap().data, Toy::Value(40));
    assert_eq!(
        m.doc.get(step).unwrap().data,
        Toy::Step { base: body, add: 5 }
    );
    let mut results = Results::default();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(**results.ok(step).unwrap(), 45);
    // a change follows
    m.begin("Edit Variable").unwrap();
    let f = m.set_variable("width", Some("80"), None).unwrap();
    m.commit().unwrap();
    assert_eq!(f.changed, vec![body, step]);
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(**results.ok(step).unwrap(), 90);
    // a value it cannot take: the field as it was, the object failing
    m.begin("Edit Variable").unwrap();
    let f = m.set_variable("width", Some("81"), None).unwrap();
    m.commit().unwrap();
    assert_eq!(
        (f.changed.clone(), f.failed.clone()),
        (vec![body], vec![step])
    );
    let failure = m.doc.get(step).unwrap().bindings.failure.clone().unwrap();
    assert_eq!(failure.summary, "n is not valid here");
    assert!(
        failure.message.ends_with("This value uses n."),
        "{}",
        failure.message
    );
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(r.failed, vec![step]);
    assert_eq!(results.get(step).unwrap().passed.as_deref(), Some(&81));
    // no value at all: a division by a variable now 0
    m.begin("Edit Variable").unwrap();
    m.set_variable("n", Some("=width / (width - 81)"), None)
        .unwrap();
    m.commit().unwrap();
    let failure = m.doc.get(step).unwrap().bindings.failure.clone().unwrap();
    assert_eq!(failure.summary, "a variable it uses does not have a value");
    assert_eq!(
        failure.message,
        "This uses n, which does not have a value: Division by zero."
    );
    // mended by a later value
    m.begin("Edit Variable").unwrap();
    m.set_variable("n", Some("3"), None).unwrap();
    m.commit().unwrap();
    assert!(m.doc.get(step).unwrap().bindings.failure.is_none());
    // refused: a cycle, a name that is no variable, a bad name
    assert!(
        m.set_variable("width", Some("=n"), None).is_ok(),
        "n no longer names width"
    );
    assert!(
        m.set_variable("n", Some("=width"), None)
            .unwrap_err()
            .0
            .contains("itself")
    );
    assert!(
        m.set_variable("w2", Some("=nope"), None)
            .unwrap_err()
            .0
            .contains("nope")
    );
    assert!(
        m.set_variable("pi", Some("3"), None)
            .unwrap_err()
            .0
            .contains("already")
    );
    // what uses each, and a rename that follows everywhere
    let users = m.variable_users();
    assert_eq!(users["n"], vec!["width".to_string(), "Fillet1".to_string()]);
    m.begin("Rename Variable").unwrap();
    m.rename_variable("width", "breite").unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.get(body).unwrap().bindings.exprs["value"], "=breite");
    let listing = m.variable_listing();
    assert_eq!(listing[0].name, "breite");
    assert_eq!(listing[0].former, vec!["width".to_string()]);
    assert!(
        m.delete_variable("n")
            .unwrap_err()
            .0
            .contains("is used by breite and Fillet1")
    );
    m.undo().unwrap();
    assert_eq!(m.doc.variables().list[0].name, "width");
}

#[test]
fn a_document_reads_back_as_it_was_written_and_a_damaged_one_is_refused() {
    let (mut m, [a, b, ..]) = chain();
    m.begin("More").unwrap();
    m.set_attr(
        "bodies",
        Some(serde_json::json!({"1": {"label": "Bracket"}})),
    );
    m.set_variable("w", Some("2"), None).unwrap();
    m.bind(a, "value", Some("=w * 3")).unwrap();
    m.commit().unwrap();
    let text = serde_json::to_string(&m.doc).unwrap();
    let back: cad_model::Document<Toy> = serde_json::from_str(&text).unwrap();
    assert_eq!(back, m.doc);
    back.check().unwrap();
    assert_eq!(back.users(a), m.doc.users(a));
    assert_eq!(back.next_id(), m.doc.next_id());
    // an object filed under another's id, two of one name, a timeline
    // naming what is not there
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["objects"][b.0.to_string()]["name"] = serde_json::json!("A");
    let e = serde_json::from_value::<cad_model::Document<Toy>>(v).unwrap_err();
    assert!(e.to_string().contains("two objects are named A"), "{e}");
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["order"] = serde_json::json!([1, 2, 77]);
    let e = serde_json::from_value::<cad_model::Document<Toy>>(v).unwrap_err();
    assert!(e.to_string().contains("which does not exist"), "{e}");
    // The oldest form (no attributes, no variables) still reads
    let old = r#"{"objects":{"1":{"id":1,"name":"A","label":"A","visible":true,"data":{"Value":3}}},"order":[1],"tip":1,"next":2}"#;
    let d: cad_model::Document<Toy> = serde_json::from_str(old).unwrap();
    assert_eq!(d.len(), 1);
    let _ = Toy::Broken.weight();
}

/// Found by the property test: an object that leaves a cycle (another
/// member removed) is decided again, never left saying it uses itself.
#[test]
fn an_object_that_leaves_a_cycle_is_built_again() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Toy::Value(1), Some(0));
    let b = m.add("B", "B", Toy::Sum(vec![a]), Some(1));
    let c = m.add("C", "C", Toy::Sum(vec![b]), Some(2));
    m.set(b, |o| o.data = Toy::Sum(vec![c])).unwrap();
    m.set_tip(Some(c));
    m.commit().unwrap();
    let mut results = Results::default();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(
        results.get(b).unwrap().result.as_ref().unwrap_err().summary,
        "depends on itself"
    );
    m.begin("Remove C").unwrap();
    m.remove(c).unwrap();
    m.commit().unwrap();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(
        results.get(b).unwrap().result.as_ref().unwrap_err().summary,
        "missing geometry",
        "out of the cycle, it fails on its own"
    );
    let mut fresh = Results::default();
    rebuild(&m.doc, &Adder::default(), &mut fresh, &never);
    assert_eq!(values(&results), values(&fresh));
}
