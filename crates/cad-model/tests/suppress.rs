//! Suppress on the toy library: a suppressed
//! object is left out of the build, never failed; what builds on it takes
//! what it leaves in its place; what does not build without it is
//! suppressed with it; and the flag is the model's, an undo step, in the
//! fingerprint and in the file.

mod common;

use cad_model::{Data, Model, Object, ObjectId, Results, Suppressed, rebuild};
use common::{Adder, Toy, never};
use std::sync::atomic::Ordering;

/// A body, two steps on it, and a sum of the last.
fn steps() -> (Model<Toy>, [ObjectId; 4]) {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let body = m.add("Body", "Body", Toy::Value(10), Some(0));
    let f1 = m.add("F1", "F1", Toy::Step { base: body, add: 5 }, Some(1));
    let f2 = m.add("F2", "F2", Toy::Step { base: f1, add: 1 }, Some(2));
    let total = m.add("Total", "Total", Toy::Sum(vec![f2]), Some(3));
    m.set_tip(Some(total));
    m.commit().unwrap();
    (m, [body, f1, f2, total])
}

fn suppress(m: &mut Model<Toy>, id: ObjectId, on: bool) {
    m.begin(if on { "Suppress" } else { "Unsuppress" }).unwrap();
    m.set(id, |o| o.suppressed = on).unwrap();
    m.commit().unwrap();
}

/// A step suppressed is never built and never failed: what follows builds
/// on the body before it, as on a failed one's; put back (an undo), every
/// result comes back from the cache.
#[test]
fn a_suppressed_object_is_left_out_and_what_builds_on_it_takes_what_it_passes() {
    let (mut m, [body, f1, f2, total]) = steps();
    let mut results = Results::default();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(**results.ok(total).unwrap(), 16);
    suppress(&mut m, f1, true);
    let adder = Adder::default();
    let r = rebuild(&m.doc, &adder, &mut results, &never);
    assert_eq!(r.suppressed, vec![f1]);
    assert!(r.failed.is_empty(), "left out, not failed: {r:?}");
    assert_eq!(r.built, vec![f2, total]);
    assert_eq!(
        adder.calls.load(Ordering::SeqCst),
        2,
        "F1 itself is not built"
    );
    assert_eq!(results.failed().count(), 0);
    assert_eq!(results.suppressed(f1), Some(Suppressed::Own));
    assert!(results.ok(f1).is_none());
    assert_eq!(results.get(f1).unwrap().passed.as_deref(), Some(&10));
    assert_eq!(**results.ok(f2).unwrap(), 11, "built on the body before F1");
    assert_eq!(**results.ok(total).unwrap(), 11);
    assert_eq!(results.suppressed(body), None);
    // the body changes under it: F1 stays out, passing the new body
    m.begin("Body").unwrap();
    m.set(body, |o| o.data = Toy::Value(20)).unwrap();
    m.commit().unwrap();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(**results.ok(total).unwrap(), 21);
    // both undone: back as it was, from the cache, nothing built
    m.undo().unwrap();
    m.undo().unwrap();
    let adder = Adder::default();
    let r = rebuild(&m.doc, &adder, &mut results, &never);
    assert_eq!(adder.calls.load(Ordering::SeqCst), 0, "{r:?}");
    assert!(r.suppressed.is_empty());
    assert_eq!(results.suppressed(f1), None);
    assert_eq!(**results.ok(total).unwrap(), 16);
    // and redone: out again, still from the cache
    m.redo().unwrap();
    let adder = Adder::default();
    let r = rebuild(&m.doc, &adder, &mut results, &never);
    assert_eq!(adder.calls.load(Ordering::SeqCst), 0, "{r:?}");
    assert_eq!(r.suppressed, vec![f1]);
    assert_eq!(**results.ok(total).unwrap(), 11);
}

/// What leaves nothing in its place (a body's first feature) takes with it
/// what does not build without it, however deep, as a feature's children
/// are: suppressed with it, never failed, each saying
/// which one the user suppressed. What is beside it builds.
#[test]
fn what_does_not_build_without_a_suppressed_object_is_suppressed_with_it() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Toy::Value(1), Some(0));
    let b = m.add("B", "B", Toy::Step { base: a, add: 1 }, Some(1));
    let c = m.add("C", "C", Toy::Sum(vec![b, a]), Some(2));
    let d = m.add("D", "D", Toy::Value(7), Some(3));
    let e = m.add("E", "E", Toy::Sum(vec![d]), Some(4));
    m.set_tip(Some(e));
    m.commit().unwrap();
    let mut results = Results::default();
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    suppress(&mut m, a, true);
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(r.suppressed, vec![a, b, c]);
    assert!(r.failed.is_empty(), "{r:?}");
    assert_eq!(results.suppressed(a), Some(Suppressed::Own));
    assert_eq!(results.suppressed(b), Some(Suppressed::With(a)));
    // through B, suppressed with A, it names A: the one to put back
    assert_eq!(results.suppressed(c), Some(Suppressed::With(a)));
    assert_eq!(**results.ok(e).unwrap(), 7, "what is beside it builds");
    assert_eq!(results.failed().count(), 0);
    // put back, all of it builds again
    suppress(&mut m, a, false);
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert!(r.suppressed.is_empty() && r.failed.is_empty(), "{r:?}");
    assert_eq!(**results.ok(c).unwrap(), 3);
}

/// Suppressing turns no failure into another: what fails with nothing it
/// uses suppressed still fails; what the user suppressed after it fails is
/// suppressed, its own; what fails while something it builds on is left
/// out is left out with it (its children's failures are not the user's
/// to mend while it is suppressed).
#[test]
fn a_failure_is_a_failure_unless_it_comes_with_a_suppression() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let body = m.add("Body", "Body", Toy::Value(10), Some(0));
    let f1 = m.add("F1", "F1", Toy::Step { base: body, add: 5 }, Some(1));
    let big = m.add("Big", "Big", Toy::Step { base: f1, add: -1 }, Some(2));
    let broken = m.add("Broken", "Broken", Toy::Broken, Some(3));
    m.set_tip(Some(broken));
    m.commit().unwrap();
    let mut results = Results::default();
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(r.failed, vec![big, broken]);
    suppress(&mut m, f1, true);
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(
        results.failed().map(|(id, _)| id).collect::<Vec<_>>(),
        vec![broken],
        "fails on its own still"
    );
    assert_eq!(r.suppressed, vec![f1, big]);
    assert_eq!(results.suppressed(big), Some(Suppressed::With(f1)));
    suppress(&mut m, broken, true);
    rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(results.failed().count(), 0);
    assert_eq!(results.suppressed(broken), Some(Suppressed::Own));
}

/// Below the rollback bar a suppressed object is not built, as anything
/// there: it keeps its flag, and is left out once the bar passes it.
#[test]
fn below_the_bar_it_keeps_its_flag() {
    let (mut m, [_, f1, f2, total]) = steps();
    suppress(&mut m, f2, true);
    m.begin("Roll back").unwrap();
    m.set_tip(Some(f1));
    m.commit().unwrap();
    let mut results = Results::default();
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert!(r.suppressed.is_empty());
    assert!(results.get(f2).is_none() && results.get(total).is_none());
    assert!(m.doc.get(f2).unwrap().suppressed);
    m.begin("Roll forward").unwrap();
    m.set_tip(Some(total));
    m.commit().unwrap();
    let r = rebuild(&m.doc, &Adder::default(), &mut results, &never);
    assert_eq!(r.suppressed, vec![f2]);
    assert_eq!(**results.ok(total).unwrap(), 15);
}

/// The flag is the model's: a change of it alone is one undo step (what
/// shows is not), it is in the content's hash (so what depends on it is
/// out of date), and it is written to the file only when set, so an
/// object never suppressed hashes and saves as before suppression was
/// built (a file's cached results hold).
#[test]
fn the_flag_is_an_undo_step_in_the_fingerprint_and_in_the_file() {
    let (mut m, [_, f1, _, _]) = steps();
    let steps_before = m.undo_names().len();
    suppress(&mut m, f1, true);
    assert_eq!(m.undo_names().len(), steps_before + 1);
    assert_eq!(m.undo_names().first().map(String::as_str), Some("Suppress"));
    let on = m.doc.get(f1).unwrap().clone();
    let json = serde_json::to_value(&*on).unwrap();
    assert_eq!(json["suppressed"], serde_json::json!(true));
    let back: Object<Toy> = serde_json::from_value(json).unwrap();
    assert!(back.suppressed);
    assert_eq!(back, *on);
    m.undo().unwrap();
    let off = m.doc.get(f1).unwrap().clone();
    assert!(!off.suppressed);
    let json = serde_json::to_value(&*off).unwrap();
    assert!(json.get("suppressed").is_none(), "{json}");
    assert_ne!(on.content_hash(), off.content_hash());
    // never suppressed: its typed fields' hash, as before
    let fields = serde_json::to_vec(&off.data).unwrap();
    assert_eq!(off.content_hash(), xxhash_rust::xxh3::xxh3_128(&fields));
    assert!(off.data.links().contains(&m.doc.order()[0]));
}
