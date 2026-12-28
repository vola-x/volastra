//! The dependency graph's shapes: cycles formed and broken, failure
//! chains, links of every scope, stops at every point on every shape, the
//! results cache's reach, the rollback bar's moves, builds in dependency
//! order on one thread and many, and graphs far bigger than a part. Every
//! rebuild is held to an oracle worked out from the links alone
//! (`common::net::oracle`), never to the model's own code.

mod common;

use cad_model::{
    Document, Link, Model, ObjectId, Published, Results, Run, Scope, Timings, rebuild, run, wanted,
};
use common::cases;
use common::net::{Exp, Net, NetBuilder, external, oracle, seen, without_shadow};
use proptest::prelude::*;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

fn never() -> bool {
    false
}

/// A model of these objects in this order, the bar under the last, built
/// in one step. Ids are 1, 2, 3, ... in the order given, so objects may
/// name ones after them (a cycle).
fn model_of(objects: Vec<Net>) -> (Model<Net>, Vec<ObjectId>) {
    let mut m = Model::new();
    m.begin("Make").unwrap();
    let ids: Vec<ObjectId> = objects
        .into_iter()
        .enumerate()
        .map(|(k, n)| m.add(&format!("N{k}"), &format!("N{k}"), n, Some(k)))
        .collect();
    m.set_tip(ids.last().copied());
    m.commit().unwrap();
    (m, ids)
}

fn id(n: u64) -> ObjectId {
    ObjectId(n)
}

fn full(doc: &Document<Net>) -> Results<i64> {
    let mut r = Results::default();
    rebuild(doc, &NetBuilder::default(), &mut r, &never);
    r
}

fn pool(threads: usize) -> rayon::ThreadPool {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
}

fn set(m: &mut Model<Net>, name: &str, who: ObjectId, f: impl FnOnce(&mut Net)) {
    m.begin(name).unwrap();
    m.set(who, |o| f(&mut o.data)).unwrap();
    m.commit().unwrap();
}

fn summary(r: &Results<i64>, who: ObjectId) -> String {
    match &r.get(who).unwrap().result {
        Ok(v) => format!("= {v}"),
        Err(e) => e.summary.english(),
    }
}

// ------------------------------------------------------------- cycles

/// Every shape a cycle takes: which objects fail saying they use
/// themselves, which fail on their own because a cycle fed them, which
/// build; then the one link that closes it taken away, and every object
/// builds, and only those that could not before are built.
#[test]
fn cycles_of_every_shape_fail_saying_so_and_break_when_a_link_goes() {
    struct Shape {
        name: &'static str,
        objects: Vec<Net>,
        in_cycle: Vec<u64>,
        /// The change that breaks it: the object and what it links to
        /// then.
        break_at: (u64, Vec<u64>),
        /// Built the first time after the break (everything else was
        /// already right).
        fed_by_cycle: Vec<u64>,
    }
    let l = |ids: &[u64]| -> Vec<ObjectId> { ids.iter().map(|k| id(*k)).collect() };
    let shapes = vec![
        Shape {
            name: "an object that links to itself",
            objects: vec![Net::sum(1, &l(&[1])), Net::leaf(5)],
            in_cycle: vec![1],
            break_at: (1, vec![]),
            fed_by_cycle: vec![],
        },
        Shape {
            name: "two that link to each other",
            objects: vec![Net::sum(1, &l(&[2])), Net::sum(2, &l(&[1]))],
            in_cycle: vec![1, 2],
            break_at: (2, vec![]),
            fed_by_cycle: vec![],
        },
        Shape {
            name: "three in a ring, one object after it",
            objects: vec![
                Net::sum(1, &l(&[3])),
                Net::sum(1, &l(&[1])),
                Net::sum(1, &l(&[2])),
                Net::sum(10, &l(&[3])),
            ],
            in_cycle: vec![1, 2, 3],
            break_at: (1, vec![]),
            fed_by_cycle: vec![4],
        },
        Shape {
            name: "a ring fed by a tail that builds",
            objects: vec![
                Net::leaf(7),
                Net::sum(1, &l(&[1, 3])),
                Net::sum(1, &l(&[2])),
            ],
            in_cycle: vec![2, 3],
            break_at: (2, vec![1]),
            fed_by_cycle: vec![],
        },
        Shape {
            name: "two rings sharing an object (a figure eight)",
            objects: vec![
                Net::sum(1, &l(&[2, 3])),
                Net::sum(1, &l(&[1])),
                Net::sum(1, &l(&[1])),
            ],
            in_cycle: vec![1, 2, 3],
            break_at: (1, vec![]),
            fed_by_cycle: vec![2, 3],
        },
        Shape {
            name: "a ring that takes its stand-in from a tail",
            objects: vec![
                Net::leaf(100),
                Net::step(1, id(1)).with_other(Link::global(id(3))),
                Net::sum(1, &l(&[2])),
            ],
            in_cycle: vec![2, 3],
            break_at: (2, vec![1]),
            fed_by_cycle: vec![],
        },
    ];
    for s in shapes {
        let (mut m, ids) = model_of(s.objects.clone());
        let mut r = Results::default();
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        assert_eq!(seen(&r), oracle(&m.doc), "{}: the oracle's", s.name);
        let ringed: BTreeSet<u64> = ids
            .iter()
            .filter(|i| summary(&r, **i) == "depends on itself")
            .map(|i| i.0)
            .collect();
        assert_eq!(ringed, s.in_cycle.iter().copied().collect(), "{}", s.name);
        // taken away: the member that closed it links elsewhere
        let (at, to) = s.break_at.clone();
        let to: Vec<ObjectId> = to.iter().map(|k| id(*k)).collect();
        set(&mut m, "Break", id(at), |n| {
            n.local = to;
            n.other.clear();
            n.pass = n.pass.filter(|p| n.local.contains(p));
        });
        let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        assert_eq!(seen(&r), oracle(&m.doc), "{}: after the break", s.name);
        assert!(
            ids.iter().all(|i| summary(&r, *i) != "depends on itself"),
            "{}: nothing is left in a cycle",
            s.name
        );
        // exactly the members, what they fed and the object edited are
        // built again: not an object beside the cycle
        let touched: BTreeSet<u64> = report
            .built
            .iter()
            .chain(&report.failed)
            .map(|i| i.0)
            .collect();
        let want: BTreeSet<u64> = s
            .in_cycle
            .iter()
            .chain(&s.fed_by_cycle)
            .chain([&at])
            .copied()
            .collect();
        assert_eq!(touched, want, "{}: what is built again", s.name);
        // closed again: the same objects fail again
        let back = s.objects[(at - 1) as usize].clone();
        set(&mut m, "Close", id(at), |n| *n = back);
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        assert_eq!(seen(&r), oracle(&m.doc), "{}: closed again", s.name);
        let ringed: BTreeSet<u64> = ids
            .iter()
            .filter(|i| summary(&r, **i) == "depends on itself")
            .map(|i| i.0)
            .collect();
        assert_eq!(ringed, s.in_cycle.iter().copied().collect(), "{}", s.name);
    }
}

/// A hidden link orders nothing and is no cycle: two objects naming each
/// other hidden build apart, and a change of one rebuilds only itself.
#[test]
fn hidden_links_never_close_a_cycle_order_a_build_or_rebuild_the_holder() {
    let (mut m, ids) = model_of(vec![
        Net::leaf(1).with_other(Link::hidden(id(2))),
        Net::leaf(2).with_other(Link::hidden(id(1))),
        Net::leaf(3).with_other(Link::hidden(id(3))),
    ]);
    let mut r = Results::default();
    let first = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert!(first.failed.is_empty(), "{first:?}");
    assert_eq!(seen(&r), oracle(&m.doc));
    set(&mut m, "Set", ids[1], |n| n.v = 20);
    let second = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(second.built, vec![ids[1]], "only itself: nobody depends");
    assert_eq!(seen(&r), oracle(&m.doc));
    // the same link made a dependency closes the ring
    set(&mut m, "Depend", ids[0], |n| {
        n.other = vec![Link::global(id(2))]
    });
    set(&mut m, "Depend", ids[1], |n| {
        n.other = vec![Link::global(id(1))]
    });
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(summary(&r, ids[0]), "depends on itself");
    assert_eq!(summary(&r, ids[1]), "depends on itself");
    assert_eq!(seen(&r), oracle(&m.doc));
    // and hidden again: both build
    set(&mut m, "Hide", ids[0], |n| {
        n.other = vec![Link::hidden(id(2))]
    });
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    assert_eq!(
        summary(&r, ids[1]),
        "= 21",
        "20 and the object it now depends on, 1"
    );
}

/// A chain of failures: each failing step passes the one before it on, the
/// next failing step passes that one's stand-in, and what comes after all
/// of them builds on the first good one; mend one in the middle and the
/// rest follow it.
#[test]
fn a_run_of_failing_steps_passes_the_last_good_body_on_and_mending_one_moves_it() {
    let mut objects = vec![Net::leaf(100)];
    for k in 1..=8u64 {
        // steps 2, 3, 4 and 6 fail
        let step = Net::step(1, id(k));
        objects.push(if [2, 3, 4, 6].contains(&k) {
            step.failing()
        } else {
            step
        });
    }
    let (mut m, ids) = model_of(objects);
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    let value = |r: &Results<i64>, i: usize| *r.effective(ids[i]).unwrap().as_ref();
    // body 100, step 1 -> 101, steps 2-4 fail passing 101, step 5 -> 102,
    // step 6 fails passing 102, step 7 -> 103, step 8 -> 104
    assert_eq!(
        (1..=8).map(|k| value(&r, k)).collect::<Vec<_>>(),
        vec![101, 101, 101, 101, 102, 102, 103, 104]
    );
    // none of the failures keeps a result of its own
    for k in [2, 3, 4, 6] {
        assert!(r.ok(ids[k]).is_none(), "step {k}");
    }
    // step 3 mended: 4 still fails, 5 builds on what 4 passes (3's result)
    set(&mut m, "Mend", ids[3], |n| n.fail = false);
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    assert_eq!(
        (1..=8).map(|k| value(&r, k)).collect::<Vec<_>>(),
        vec![101, 101, 102, 102, 103, 103, 104, 105]
    );
    assert_eq!(
        report.built.iter().chain(&report.failed).count(),
        6,
        "from step 3 on, and nothing before it: {report:?}"
    );
}

// ----------------------------------------------------------- the oracle

/// An edit of a random net. Indices pick among the objects there are,
/// and past the last, among ids not given yet (a link that becomes live
/// when its object is made).
#[derive(Clone, Debug)]
enum G {
    Add {
        v: i64,
        links: Vec<usize>,
        global: Option<usize>,
        hidden: Option<usize>,
        pass: bool,
        fail: bool,
        timeline: bool,
    },
    Set(usize, i64),
    Fail(usize, bool),
    Link(usize, usize, u8),
    Unlink(usize),
    Remove(usize),
    Delete(usize),
    Tip(usize),
    TipNone,
    Undo,
    Redo,
    Rebuild,
}

fn g_edit() -> impl Strategy<Value = G> {
    prop_oneof![
        5 => (-9i64..9, proptest::collection::vec(0usize..40, 0..4),
              proptest::option::of(0usize..40), proptest::option::of(0usize..40),
              any::<bool>(), proptest::bool::weighted(0.2), proptest::bool::weighted(0.85))
            .prop_map(|(v, links, global, hidden, pass, fail, timeline)| G::Add { v, links, global, hidden, pass, fail, timeline }),
        2 => (0usize..40, -9i64..9).prop_map(|(a, v)| G::Set(a, v)),
        2 => (0usize..40, any::<bool>()).prop_map(|(a, f)| G::Fail(a, f)),
        3 => (0usize..40, 0usize..40, 0u8..3).prop_map(|(a, b, k)| G::Link(a, b, k)),
        2 => (0usize..40).prop_map(G::Unlink),
        1 => (0usize..40).prop_map(G::Remove),
        1 => (0usize..40).prop_map(G::Delete),
        2 => (0usize..40).prop_map(G::Tip),
        1 => Just(G::TipNone),
        2 => Just(G::Undo),
        1 => Just(G::Redo),
        3 => Just(G::Rebuild),
    ]
}

/// The id that index `i` means: an object there is, else one not made yet.
fn target(m: &Model<Net>, i: usize) -> ObjectId {
    let ids: Vec<ObjectId> = m.doc.objects().map(|o| o.id).collect();
    let n = ids.len();
    if n == 0 || i % (n + 3) >= n {
        ObjectId(m.doc.next_id().0 + (i % 3) as u64)
    } else {
        ids[i % (n + 3)]
    }
}

fn existing(m: &Model<Net>, i: usize) -> Option<ObjectId> {
    let ids: Vec<ObjectId> = m.doc.objects().map(|o| o.id).collect();
    ids.get(i % ids.len().max(1)).copied()
}

/// A net as the oracle can judge it: what it passes on is a link it has.
fn tidy(n: &mut Net) {
    let deps = n.deps();
    n.pass = n.pass.filter(|p| deps.contains(p));
}

fn apply(m: &mut Model<Net>, e: &G) -> bool {
    match e {
        G::Add {
            v,
            links,
            global,
            hidden,
            pass,
            fail,
            timeline,
        } => {
            let local: Vec<ObjectId> = links.iter().map(|i| target(m, *i)).collect();
            let mut n = Net {
                v: *v,
                pass: if *pass { local.first().copied() } else { None },
                local,
                other: vec![],
                fail: *fail,
            };
            if let Some(i) = global {
                n.other.push(Link::global(target(m, *i)));
            }
            if let Some(i) = hidden {
                n.other.push(Link::hidden(target(m, *i)));
            }
            tidy(&mut n);
            let name = m.doc.free_name("N");
            let at = timeline.then(|| m.doc.rollback_index());
            let id = m.add(&name, &name, n, at);
            if *timeline {
                m.set_tip(Some(id));
            }
        }
        G::Set(a, v) => {
            let Some(who) = existing(m, *a) else {
                return false;
            };
            m.set(who, |o| o.data.v = *v).unwrap();
        }
        G::Fail(a, f) => {
            let Some(who) = existing(m, *a) else {
                return false;
            };
            m.set(who, |o| o.data.fail = *f).unwrap();
        }
        G::Link(a, b, kind) => {
            let Some(who) = existing(m, *a) else {
                return false;
            };
            let to = target(m, *b);
            m.set(who, |o| {
                match kind {
                    0 => o.data.local.push(to),
                    1 => o.data.other.push(Link::global(to)),
                    _ => o.data.other.push(Link::hidden(to)),
                }
                tidy(&mut o.data);
            })
            .unwrap();
        }
        G::Unlink(a) => {
            let Some(who) = existing(m, *a) else {
                return false;
            };
            m.set(who, |o| {
                if o.data.other.pop().is_none() {
                    o.data.local.pop();
                }
                tidy(&mut o.data);
            })
            .unwrap();
        }
        G::Remove(a) => {
            let Some(who) = existing(m, *a) else {
                return false;
            };
            m.remove(who).unwrap();
        }
        G::Delete(a) => {
            let Some(who) = existing(m, *a) else {
                return false;
            };
            m.delete(who).unwrap();
            // what was relinked passes what is still a link
            let users: Vec<ObjectId> = m.doc.objects().map(|o| o.id).collect();
            for u in users {
                let _ = m.set(u, |o| tidy(&mut o.data));
            }
        }
        G::Tip(a) => {
            let order = m.doc.order().to_vec();
            if order.is_empty() {
                return false;
            }
            m.set_tip(Some(order[*a % order.len()]));
        }
        G::TipNone => m.set_tip(None),
        G::Undo | G::Redo | G::Rebuild => unreachable!("the caller's"),
    }
    true
}

proptest! {
    #![proptest_config(cases(160))]

    /// A net built by random edits (links of every scope, to objects there
    /// and not yet, cycles formed and broken, objects outside the
    /// timeline, deletes that relink, the bar moved, undo and redo) is
    /// rebuilt after some of the edits and after the last: every time the
    /// results are the oracle's, to the failure and the stand-in; nothing
    /// is out of date after it; and a rebuild from nothing, on one thread
    /// and on eight, gives the same.
    #[test]
    fn a_rebuild_of_any_net_is_what_the_links_alone_say(
        edits in proptest::collection::vec(g_edit(), 1..45),
    ) {
        let mut m: Model<Net> = Model::new();
        let mut r = Results::default();
        let builder = NetBuilder::default();
        for e in &edits {
            let rebuild_now = match e {
                G::Undo => { m.undo().unwrap(); true }
                G::Redo => { m.redo().unwrap(); true }
                G::Rebuild => true,
                other => {
                    m.begin("Edit").unwrap();
                    apply(&mut m, other);
                    m.commit().unwrap();
                    false
                }
            };
            m.doc.check().unwrap();
            if rebuild_now {
                let report = rebuild(&m.doc, &builder, &mut r, &never);
                let both = without_shadow(&m.doc, vec![seen(&r), oracle(&m.doc)]);
                prop_assert_eq!(&both[0], &both[1]);
                let wanted: BTreeSet<ObjectId> = wanted(&m.doc).into_iter().collect();
                for i in report.built.iter().chain(&report.failed).chain(&report.reused) {
                    prop_assert!(wanted.contains(i), "{:?} is not wanted", i);
                }
            }
        }
        let last = rebuild(&m.doc, &builder, &mut r, &never);
        let want = oracle(&m.doc);
        let both = without_shadow(&m.doc, vec![seen(&r), want.clone()]);
        prop_assert_eq!(&both[0], &both[1]);
        let again = rebuild(&m.doc, &builder, &mut r, &never);
        prop_assert!(again.built.is_empty() && again.failed.is_empty() && again.reused.is_empty(),
            "nothing is out of date: {:?} after {:?}", again, last);
        let both = without_shadow(&m.doc, vec![seen(&full(&m.doc)), want.clone()]);
        prop_assert_eq!(&both[0], &both[1]);
        let mut many = Results::default();
        pool(8).install(|| rebuild(&m.doc, &NetBuilder::default(), &mut many, &never));
        let both = without_shadow(&m.doc, vec![seen(&many), want]);
        prop_assert_eq!(&both[0], &both[1]);
    }
}

/// Found by the net property: an object in a cycle whose pass link is in a
/// cycle too takes no stand-in from it in a rebuild that decides both
/// (the cycles of the decided objects are all the model knows), and the
/// other's in a rebuild that decides only the later one (the earlier is
/// up to date and is not known to be in one). The same document, two
/// answers.
#[test]
fn an_incremental_rebuild_gives_the_stand_in_a_full_one_gives() {
    let first = vec![
        Net::leaf(5),
        Net {
            pass: Some(id(1)),
            ..Net::sum(0, &[id(1), id(2)])
        },
    ];
    let (mut m, _) = model_of(first);
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    // a third object, in a cycle of its own, whose stand-in would be the
    // second's, itself in a cycle
    m.begin("Add").unwrap();
    let third = m.add(
        "N2",
        "N2",
        Net {
            pass: Some(id(2)),
            ..Net::sum(0, &[id(2), id(3)])
        },
        Some(2),
    );
    m.set_tip(Some(third));
    m.commit().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    let incremental = seen(&r);
    let fresh = seen(&full(&m.doc));
    assert_eq!(incremental, fresh);
}

/// Found by the same property: a member of a cycle keeps the stand-in it
/// had when its pass link changes (its fingerprint is the same while it
/// stays in a cycle, and says nothing of its links), so what builds on it
/// keeps a value that was true before.
#[test]
fn a_cycle_members_stand_in_follows_its_pass_link() {
    let (mut m, ids) = model_of(vec![
        Net::leaf(5),
        Net {
            pass: Some(id(1)),
            ..Net::sum(0, &[id(1), id(2)])
        },
        Net::sum(0, &[id(2)]),
    ]);
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(summary(&r, ids[2]), "= 5", "built on the stand-in 5");
    set(&mut m, "Set", ids[0], |n| n.v = 6);
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), seen(&full(&m.doc)));
    assert_eq!(summary(&r, ids[2]), "= 6");
}

// ----------------------------------------------------------------- stops

/// A net of `layers` layers of `width` objects, each summing the whole
/// layer before it; every `fail_every`-th fails, passing its first link.
fn layered(layers: usize, width: usize, fail_every: usize) -> Vec<Net> {
    let mut out: Vec<Net> = vec![];
    for l in 0..layers {
        for w in 0..width {
            let below: Vec<ObjectId> = if l == 0 {
                vec![]
            } else {
                (0..width)
                    .map(|k| id(((l - 1) * width + k + 1) as u64))
                    .collect()
            };
            let mut n = Net::sum((l * width + w) as i64, &below);
            n.pass = below.first().copied();
            n.fail = fail_every > 0 && (l * width + w) % fail_every == fail_every - 1;
            out.push(n);
        }
    }
    out
}

/// The shapes a stop falls on: a chain, a diamond lattice, a fan out and
/// a fan in, each with failures that pass their input on. Stopped after
/// every possible number of objects, on one thread and four: what is built
/// is the oracle's, nothing builds after the stop, the objects it left
/// are named, and the next rebuild finishes to the oracle's and builds
/// only them.
#[test]
fn a_stop_at_every_point_of_every_shape_leaves_only_what_the_oracle_would_give() {
    let mut shapes: Vec<(&str, Vec<Net>)> = vec![];
    let mut chain = vec![Net::leaf(1)];
    for k in 1..24u64 {
        let s = Net::step(1, id(k));
        chain.push(if k % 5 == 0 { s.failing() } else { s });
    }
    shapes.push(("a chain with failures", chain));
    shapes.push(("a lattice of four layers", layered(4, 5, 7)));
    let mut fan_out = vec![Net::leaf(1)];
    for _ in 0..20 {
        fan_out.push(Net::step(2, id(1)));
    }
    shapes.push(("a fan out", fan_out));
    let mut fan_in: Vec<Net> = (0..20).map(Net::leaf).collect();
    fan_in.push(Net::sum(0, &(1..=20).map(id).collect::<Vec<_>>()));
    shapes.push(("a fan in", fan_in));
    for (name, objects) in shapes {
        let (m, _) = model_of(objects);
        let want = oracle(&m.doc);
        let n = want.len();
        for threads in [1usize, 4] {
            for stop_after in 0..=n {
                let mut r = Results::default();
                let builder = NetBuilder::default();
                let asked = AtomicUsize::new(0);
                let cancelled = || asked.fetch_add(1, Ordering::SeqCst) >= stop_after;
                let report =
                    pool(threads).install(|| rebuild(&m.doc, &builder, &mut r, &cancelled));
                assert_eq!(report.cancelled, stop_after < n, "{name} {stop_after}");
                assert_eq!(
                    builder.calls.load(Ordering::SeqCst),
                    stop_after.min(n),
                    "{name}: nothing builds once stopped"
                );
                assert_eq!(report.unreached.len(), n - stop_after.min(n), "{name}");
                // every object that was decided is the oracle's
                for (who, got) in seen(&r) {
                    if got.value == Err("stopped") {
                        assert!(report.unreached.contains(&who), "{name} {who:?}");
                    } else {
                        assert_eq!(
                            Some(&got),
                            want.get(&who),
                            "{name} {who:?} after {stop_after}"
                        );
                    }
                }
                // finished: only what the stop left is built, to the oracle's
                let again = NetBuilder::default();
                let second = rebuild(&m.doc, &again, &mut r, &never);
                assert!(!second.cancelled);
                assert_eq!(
                    again.calls.load(Ordering::SeqCst),
                    n - stop_after.min(n),
                    "{name}"
                );
                assert_eq!(seen(&r), want, "{name}: after a stop at {stop_after}");
            }
        }
    }
}

/// A stop that is asked for once (a closure true at one question only, not
/// a flag that stays up): what it stopped is built next time, and what was
/// built from nothing in its place is not left failed for good.
#[test]
fn a_stop_asked_once_does_not_leave_failures_built_from_what_it_stopped() {
    for at in 0..9 {
        let (m, _) = model_of(layered(3, 3, 0));
        let asked = AtomicUsize::new(0);
        let once = || asked.fetch_add(1, Ordering::SeqCst) == at;
        let mut r = Results::default();
        pool(1).install(|| rebuild(&m.doc, &NetBuilder::default(), &mut r, &once));
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        assert_eq!(seen(&r), oracle(&m.doc), "stopped at the question {at}");
    }
}

/// Stopped, the document changes before the next rebuild: an object the
/// stop left is edited, another is removed, the bar moves; the rebuild
/// that follows is the oracle's for the document as it is, not for the
/// one that was stopped.
#[test]
fn a_stop_then_an_edit_of_what_it_left_builds_the_new_document() {
    for stop_after in 0..12 {
        let (mut m, ids) = model_of(layered(3, 4, 0));
        let mut r = Results::default();
        let asked = AtomicUsize::new(0);
        let cancelled = || asked.fetch_add(1, Ordering::SeqCst) >= stop_after;
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &cancelled);
        // an object of the second layer changes, one of the third goes,
        // and the bar comes down one object
        set(&mut m, "Edit", ids[5], |n| n.v = 1000);
        m.begin("Remove").unwrap();
        m.remove(ids[10]).unwrap();
        m.commit().unwrap();
        m.begin("Bar").unwrap();
        m.set_tip(Some(ids[9]));
        m.commit().unwrap();
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        assert_eq!(seen(&r), oracle(&m.doc), "stopped after {stop_after}");
        assert!(r.get(ids[10]).is_none() && r.get(ids[11]).is_none());
        // and undone, all of it, to the document that was stopped on
        for _ in 0..3 {
            m.undo().unwrap();
        }
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        assert_eq!(
            seen(&r),
            oracle(&m.doc),
            "undone, stopped after {stop_after}"
        );
    }
}

// ---------------------------------------------------------------- cache

/// One object edited through six values with `keep` results kept: undoing
/// back through them brings back exactly the last `keep - 1` from the
/// cache (the value in use is always among the `keep`) and builds the
/// rest again, each build keeping its result in place of the oldest used;
/// redoing forward finds, again, exactly what the undoing left.
#[test]
fn the_cache_brings_back_exactly_the_last_results_it_keeps() {
    for keep in 1..=5usize {
        let (mut m, ids) = model_of(vec![Net::leaf(0), Net::sum(0, &[id(1)])]);
        let mut r: Results<i64> = Results::default();
        r.keep = keep;
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        for v in 1..=5 {
            set(&mut m, "Set", ids[0], |n| n.v = v);
            rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        }
        let expected: Vec<usize> = (0..5).map(|k| if k + 1 < keep { 2 } else { 0 }).collect();
        for going in ["undo", "redo"] {
            let mut reused = vec![];
            for _ in 0..5 {
                if going == "undo" {
                    m.undo().unwrap();
                } else {
                    m.redo().unwrap();
                }
                let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
                reused.push(report.reused.len());
                assert_eq!(seen(&r), oracle(&m.doc));
            }
            assert_eq!(reused, expected, "keep {keep}, {going}");
        }
        assert_eq!(r.cached(), 2 * keep, "each of the two keeps {keep}");
    }
}

/// An object removed and made again by an undo, however often, finds its
/// old results; redo the same.
#[test]
fn an_object_removed_and_brought_back_finds_its_results_in_the_cache() {
    let (mut m, ids) = model_of(vec![Net::leaf(5), Net::step(1, id(1)), Net::step(1, id(2))]);
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    m.begin("Delete").unwrap();
    m.delete(ids[1]).unwrap();
    m.commit().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    for _ in 0..4 {
        m.undo().unwrap();
        let builder = NetBuilder::default();
        let back = rebuild(&m.doc, &builder, &mut r, &never);
        assert_eq!(builder.calls.load(Ordering::SeqCst), 0, "{back:?}");
        assert_eq!(seen(&r), oracle(&m.doc));
        m.redo().unwrap();
        let builder = NetBuilder::default();
        rebuild(&m.doc, &builder, &mut r, &never);
        assert_eq!(builder.calls.load(Ordering::SeqCst), 0);
        assert_eq!(seen(&r), oracle(&m.doc));
        m.undo().unwrap();
        m.redo().unwrap();
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    }
}

/// Objects added and removed again and again leave nothing behind: their
/// results stay only while an undo could bring them back, so the cache
/// stays within a few results of the objects there are, not of every id
/// ever given.
#[test]
fn adding_and_removing_objects_for_ever_does_not_grow_the_cache() {
    let mut m: Model<Net> = Model::new();
    m.set_budget(3000);
    let mut r: Results<i64> = Results::default();
    for i in 0..300 {
        m.begin("Add").unwrap();
        let who = m.add("V", "V", Net::leaf(i), Some(0));
        m.set_tip(Some(who));
        m.commit().unwrap();
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        m.begin("Remove").unwrap();
        m.remove(who).unwrap();
        m.commit().unwrap();
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    }
    assert!(m.undo_count() < 100, "the log is within its budget");
    assert!(
        r.cached() <= 8 * (m.doc.len() + m.undo_count()),
        "{} results kept for {} objects and {} steps",
        r.cached(),
        m.doc.len(),
        m.undo_count()
    );
}

/// A rebuild that is asked to build everything (Rebuild) builds everything
/// above the bar and takes nothing from the cache, then leaves the results
/// up to date.
#[test]
fn a_forced_rebuild_builds_everything_wanted_and_nothing_else() {
    let (m, ids) = model_of(layered(3, 3, 0));
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    let builder = NetBuilder::default();
    let report = run(
        &m.doc,
        &builder,
        &mut r,
        &Run {
            force: true,
            ..Run::default()
        },
    );
    assert_eq!(builder.calls.load(Ordering::SeqCst), ids.len());
    assert_eq!(report.built.len(), ids.len());
    assert!(report.reused.is_empty());
    assert_eq!(seen(&r), oracle(&m.doc));
    let quiet = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert!(quiet.built.is_empty() && quiet.changed.is_empty());
}

/// A rebuild asked to time its builds (Part Performance)
/// says each object it built once, with its time; one that builds nothing
/// says none.
#[test]
fn a_timed_rebuild_times_each_object_it_builds() {
    let (m, ids) = model_of(layered(3, 3, 0));
    let mut r = Results::default();
    let times = Timings::default();
    let timed = Run {
        force: true,
        timings: Some(&times),
        ..Run::default()
    };
    run(&m.doc, &NetBuilder::default(), &mut r, &timed);
    let got: BTreeSet<ObjectId> = times.take().into_iter().map(|(id, _)| id).collect();
    assert_eq!(got, ids.iter().copied().collect::<BTreeSet<_>>());
    let quiet = Run {
        timings: Some(&times),
        ..Run::default()
    };
    run(&m.doc, &NetBuilder::default(), &mut r, &quiet);
    assert!(times.take().is_empty(), "nothing built, nothing timed");
}

// -------------------------------------------------------- the rollback bar

/// The bar moved down loses the results of what is under it; moved up
/// again they come back from the cache, nothing built; moved up past what
/// was never built, exactly the new objects are built.
#[test]
fn the_bar_down_and_up_builds_only_what_it_has_not_built() {
    let (mut m, ids) = model_of(vec![
        Net::leaf(1),
        Net::step(1, id(1)),
        Net::step(1, id(2)),
        Net::step(1, id(3)),
        Net::leaf(9),
    ]);
    // built to the second object only
    set_bar(&mut m, Some(ids[1]));
    let mut r = Results::default();
    let first = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(first.built, vec![ids[0], ids[1]]);
    assert!(r.get(ids[2]).is_none());
    // up to the fourth: the two new ones are built, the first two kept
    set_bar(&mut m, Some(ids[3]));
    let up = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(up.built, vec![ids[2], ids[3]]);
    // to the top
    set_bar(&mut m, Some(ids[4]));
    let top = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(top.built, vec![ids[4]]);
    // right down: everything loses its result
    set_bar(&mut m, None);
    let down = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert!(down.built.is_empty());
    assert_eq!(down.changed.len(), 5, "all five lose theirs: {down:?}");
    assert!(r.built.is_empty());
    assert_eq!(seen(&r), oracle(&m.doc));
    // and up again to the top: all five from the cache
    set_bar(&mut m, Some(ids[4]));
    let builder = NetBuilder::default();
    let back = rebuild(&m.doc, &builder, &mut r, &never);
    assert_eq!(builder.calls.load(Ordering::SeqCst), 0, "{back:?}");
    assert_eq!(back.reused.len(), 5);
    assert_eq!(seen(&r), oracle(&m.doc));
}

fn set_bar(m: &mut Model<Net>, tip: Option<ObjectId>) {
    m.begin("Bar").unwrap();
    m.set_tip(tip);
    m.commit().unwrap();
}

/// What lies outside the timeline is built whatever the bar says; what
/// used an object that the bar rolled under fails (it has nothing to build
/// on) and builds again when the bar comes back.
#[test]
fn what_is_outside_the_timeline_builds_at_any_bar_and_follows_it() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Net::leaf(1), Some(0));
    let b = m.add("B", "B", Net::step(1, a), Some(1));
    // outside the timeline, on the second object
    let free = m.add("Free", "Free", Net::step(10, b), None);
    m.set_tip(Some(b));
    m.commit().unwrap();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(summary(&r, free), "= 12");
    set_bar(&mut m, Some(a));
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(
        summary(&r, free),
        "missing",
        "B is under the bar: nothing to build on"
    );
    assert_eq!(seen(&r), oracle(&m.doc));
    set_bar(&mut m, None);
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    assert_eq!(r.built.len(), 1, "only the free one is there");
    set_bar(&mut m, Some(b));
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(summary(&r, free), "= 12");
}

/// A timeline order that is not the dependency order builds in the
/// dependency order: the model sorts, the timeline only breaks ties.
#[test]
fn a_timeline_against_the_dependencies_builds_in_dependency_order() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    // ids: user is 1, its input 2 and its input's input 3, in the
    // timeline 1, 2, 3
    let user = m.add("User", "User", Net::sum(1, &[id(2)]), Some(0));
    let mid = m.add("Mid", "Mid", Net::sum(2, &[id(3)]), Some(1));
    let base = m.add("Base", "Base", Net::leaf(4), Some(2));
    m.set_tip(Some(base));
    m.commit().unwrap();
    let mut r = Results::default();
    let builder = NetBuilder::default();
    rebuild(&m.doc, &builder, &mut r, &never);
    assert_eq!(builder.built(), vec![base, mid, user]);
    assert_eq!(summary(&r, user), "= 7");
    // the timeline reordered to follow them: nothing is built again
    m.begin("Reorder").unwrap();
    m.set_order(vec![base, mid, user]);
    m.commit().unwrap();
    let builder = NetBuilder::default();
    let report = rebuild(&m.doc, &builder, &mut r, &never);
    assert_eq!(builder.calls.load(Ordering::SeqCst), 0, "{report:?}");
}

// ------------------------------------------------------------ the order

proptest! {
    #![proptest_config(cases(60))]

    /// On random acyclic graphs of up to 300 objects, rebuilt on 1, 2 and
    /// 8 threads: every object is built exactly once, after everything it
    /// depends on; the results are the oracle's on every thread count.
    #[test]
    fn every_object_is_built_once_and_after_what_it_depends_on(
        links in proptest::collection::vec(proptest::collection::vec(0usize..300, 0..4), 1..300),
        fail in proptest::collection::vec(proptest::bool::weighted(0.1), 300),
    ) {
        let n = links.len();
        // an object links only to earlier ones: no cycle
        let objects: Vec<Net> = links
            .iter()
            .enumerate()
            .map(|(k, ls)| {
                let local: Vec<ObjectId> = ls.iter().filter(|_| k > 0).map(|x| id((x % k + 1) as u64)).collect();
                let mut net = Net::sum(k as i64, &local);
                net.pass = local.first().copied();
                net.fail = fail[k];
                net
            })
            .collect();
        let (m, ids) = model_of(objects);
        let want = oracle(&m.doc);
        for threads in [1usize, 2, 8] {
            let builder = NetBuilder::default();
            let mut r = Results::default();
            pool(threads).install(|| rebuild(&m.doc, &builder, &mut r, &never));
            prop_assert_eq!(builder.calls.load(Ordering::SeqCst), n);
            let seq = builder.seq.lock().unwrap().clone();
            prop_assert_eq!(seq.len(), n, "each built once");
            for who in &ids {
                for d in m.doc.get(*who).unwrap().data.deps() {
                    prop_assert!(seq[&d] < seq[who], "{:?} before {:?}", d, who);
                }
            }
            prop_assert_eq!(&seen(&r), &want);
        }
    }
}

// ------------------------------------------------------------- big graphs

/// A chain of 12,000 objects, a fan of 6,000 on one object, and a sum of
/// 3,000: rebuilt, changed at the root, and removed from the root, with no
/// recursion to overflow a stack and the rebuild after a change touching
/// exactly what depends on it.
#[test]
fn graphs_far_bigger_than_a_part_rebuild_without_recursion() {
    // the chain
    let mut objects = vec![Net::leaf(1)];
    for k in 1..12_000u64 {
        objects.push(Net::step(1, id(k)));
    }
    let (mut m, ids) = model_of(objects);
    let mut r = Results::default();
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(report.built.len(), 12_000);
    assert_eq!(summary(&r, *ids.last().unwrap()), "= 12000");
    set(&mut m, "Root", ids[0], |n| n.v = 2);
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(
        report.built.len(),
        12_000,
        "a change at the root reaches the end"
    );
    assert_eq!(summary(&r, *ids.last().unwrap()), "= 12001");
    // the end changed: only itself
    set(&mut m, "End", *ids.last().unwrap(), |n| n.v = 7);
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(report.built.len(), 1);
    assert_eq!(m.doc.dependents(ids[0]).len(), 11_999);
    m.doc.check().unwrap();
    // a fan out
    let mut objects = vec![Net::leaf(1)];
    for _ in 0..6_000 {
        objects.push(Net::step(1, id(1)));
    }
    let (mut m, ids) = model_of(objects);
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    set(&mut m, "Root", ids[0], |n| n.v = 5);
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(report.built.len(), 6_001);
    assert_eq!(m.doc.users(ids[0]).len(), 6_000);
    // a fan in
    let mut objects: Vec<Net> = (0..3_000).map(Net::leaf).collect();
    objects.push(Net::sum(0, &(1..=3_000).map(id).collect::<Vec<_>>()));
    let (mut m, ids) = model_of(objects);
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(
        summary(&r, *ids.last().unwrap()),
        format!("= {}", (0..3_000).sum::<i64>())
    );
    set(&mut m, "Leaf", ids[1500], |n| n.v = 100_000);
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(report.built.len(), 2, "the leaf and the sum");
}

// ------------------------------------------------- other documents' results

/// Another document's published result is a dependency by its version
/// alone: a version that changed rebuilds what takes it and what builds
/// on that; a version unchanged builds nothing; a result not published
/// (none) is its own state; a hidden link to one orders nothing.
#[test]
fn a_new_published_version_rebuilds_the_holders_and_only_them() {
    let (m, ids) = model_of(vec![
        Net::leaf(1),
        Net::leaf(2).with_other(external("part-a", 7)),
        Net::step(3, id(2)),
        Net::leaf(4).with_other(external("part-b", 7)),
        Net::leaf(5).with_other(Link {
            scope: Scope::Hidden,
            ..external("part-a", 7)
        }),
    ]);
    assert_eq!(
        m.doc
            .subscriptions()
            .iter()
            .map(|e| e.doc.as_str())
            .collect::<Vec<_>>(),
        vec!["part-a", "part-b", "part-a"]
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>(),
        "the other documents it takes"
    );
    let version = AtomicUsize::new(1);
    let versions = |e: &cad_model::External| -> Option<u128> {
        match e.doc.as_str() {
            "part-a" => Some(version.load(Ordering::SeqCst) as u128),
            _ => None,
        }
    };
    let go = |r: &mut Results<i64>| {
        let builder = NetBuilder::default();
        run(
            &m.doc,
            &builder,
            r,
            &Run {
                published: Some(&versions),
                ..Run::default()
            },
        )
    };
    let mut r = Results::default();
    assert_eq!(go(&mut r).built.len(), 5);
    let quiet = go(&mut r);
    assert!(
        quiet.built.is_empty() && quiet.reused.is_empty(),
        "{quiet:?}"
    );
    version.store(2, Ordering::SeqCst);
    let new = go(&mut r);
    assert_eq!(
        new.built,
        vec![ids[1], ids[2]],
        "the holder of part-a's result and the step on it; not part-b's (no version), not the hidden one"
    );
    // back to the old version: both come back from the cache
    version.store(1, Ordering::SeqCst);
    let back = go(&mut r);
    assert!(back.built.is_empty(), "{back:?}");
    assert_eq!(back.reused, vec![ids[1], ids[2]]);
}

/// A published result that disappears (the other part closed) and comes
/// back is two states, not one: the holder is decided at each.
#[test]
fn a_result_published_then_not_then_again_is_three_states() {
    let (m, ids) = model_of(vec![Net::leaf(1).with_other(external("part-a", 1))]);
    let version = std::sync::Mutex::new(Some(5u128));
    let versions = |_: &cad_model::External| *version.lock().unwrap();
    let mut r = Results::default();
    let go = |r: &mut Results<i64>| {
        run(
            &m.doc,
            &NetBuilder::default(),
            r,
            &Run {
                published: Some(&versions),
                ..Run::default()
            },
        )
    };
    assert_eq!(go(&mut r).built, vec![ids[0]]);
    *version.lock().unwrap() = None;
    assert_eq!(
        go(&mut r).built,
        vec![ids[0]],
        "its fingerprint changed: nothing published"
    );
    *version.lock().unwrap() = Some(5);
    let back = go(&mut r);
    assert_eq!(back.reused, vec![ids[0]], "the first state, from the cache");
}

/// Readers published to while the writer builds: the document a rebuild
/// started on is the one it reads, whatever the writer publishes next.
#[test]
fn a_rebuild_reads_the_document_it_started_on() {
    let (mut m, ids) = model_of(layered(3, 6, 0));
    let snapshot = Published::new(m.snapshot());
    let mut r = Results::default();
    let held = snapshot.load();
    set(&mut m, "Edit", ids[0], |n| n.v = 99);
    snapshot.publish(m.snapshot());
    rebuild(&held, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&held), "the document that was taken");
    rebuild(&snapshot.load(), &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc), "then the one published since");
    let _: Exp = oracle(&m.doc)[&ids[0]].clone();
}

/// A feature edited with the part rolled back to it (`Run::upto`): it and what it uses build, what comes after waits,
/// and the next rebuild builds what waited, as the oracle has it. Two
/// branches from the leaf: the edited one's later step waits, the other
/// branch's step, placed before it, builds.
#[test]
fn a_rebuild_up_to_an_object_leaves_what_comes_after_for_the_next() {
    let (mut m, ids) = model_of(vec![
        Net::leaf(1),
        Net::step(2, id(1)),
        Net::step(3, id(1)),
        Net::step(4, id(2)),
        Net::sum(5, &[id(3), id(4)]),
    ]);
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    m.begin("Edit").unwrap();
    m.set(ids[0], |o| o.data.v = 10).unwrap();
    m.commit().unwrap();
    let builder = NetBuilder::default();
    let report = run(
        &m.doc,
        &builder,
        &mut r,
        &Run {
            upto: Some(ids[2]),
            ..Run::default()
        },
    );
    assert_eq!(
        report.built,
        vec![ids[0], ids[1], ids[2]],
        "up to the third in the timeline, what it uses with it"
    );
    assert!(
        !report.cancelled && report.unreached.is_empty(),
        "{report:?}"
    );
    let rest = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(
        rest.built,
        vec![ids[3], ids[4]],
        "what waited, and nothing else"
    );
    assert_eq!(seen(&r), oracle(&m.doc));
    let quiet = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert!(quiet.built.is_empty(), "{quiet:?}");
}
