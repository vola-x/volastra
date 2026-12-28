//! Links and in-lists: the three scopes, links to objects that are not
//! there yet or any more, duplicates, other documents' results, the in-list
//! held to one worked out from the links in the test, what a delete moves
//! by scope and by what the object passes on, and the links' written form.

mod common;

use cad_model::{External, Link, Model, ObjectId, Results, Scope, Target, User, rebuild};
use common::cases;
use common::net::{Net, NetBuilder, external, oracle, seen};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

fn never() -> bool {
    false
}

fn id(n: u64) -> ObjectId {
    ObjectId(n)
}

/// What `doc.users(t)` must say, from the links of every object: who has a
/// link to `t`, in id order, and whether any of the links is a dependency.
fn users_by_hand(m: &Model<Net>, t: ObjectId) -> Vec<User> {
    let mut out = vec![];
    for o in m.doc.objects() {
        let mut found: Option<bool> = None;
        for l in o.all_links() {
            if l.object() == Some(t) && t.0 > 0 {
                found = Some(found.unwrap_or(false) | l.scope.depends());
            }
        }
        if let Some(depends) = found {
            out.push(User { id: o.id, depends });
        }
    }
    out
}

/// What `dependents(t)` must say: every object that reaches `t` through
/// dependency links, `t` aside, by id.
fn dependents_by_hand(m: &Model<Net>, t: ObjectId) -> Vec<ObjectId> {
    let mut seen_ids = BTreeSet::new();
    let mut todo = vec![t];
    while let Some(x) = todo.pop() {
        for u in users_by_hand(m, x) {
            if u.depends && seen_ids.insert(u.id) {
                todo.push(u.id);
            }
        }
    }
    seen_ids.remove(&t);
    seen_ids.into_iter().collect()
}

fn check_in_lists(m: &Model<Net>) -> Result<(), TestCaseError> {
    let top = m.doc.next_id().0 + 3;
    for t in 0..=top {
        let t = id(t);
        prop_assert_eq!(
            m.doc.users(t).to_vec(),
            users_by_hand(m, t),
            "users of {:?}",
            t
        );
        if m.doc.get(t).is_some() {
            prop_assert_eq!(
                m.doc.dependents(t),
                dependents_by_hand(m, t),
                "dependents of {:?}",
                t
            );
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
enum E {
    Add(Vec<usize>, Vec<(usize, u8)>),
    Link(usize, usize, u8),
    Unlink(usize, usize),
    Remove(usize),
    Delete(usize),
    Undo,
    Redo,
}

fn e() -> impl Strategy<Value = E> {
    prop_oneof![
        4 => (proptest::collection::vec(0usize..30, 0..4),
              proptest::collection::vec((0usize..30, 0u8..3), 0..3)).prop_map(|(l, o)| E::Add(l, o)),
        3 => (0usize..30, 0usize..30, 0u8..3).prop_map(|(a, b, k)| E::Link(a, b, k)),
        2 => (0usize..30, 0usize..30).prop_map(|(a, b)| E::Unlink(a, b)),
        1 => (0usize..30).prop_map(E::Remove),
        1 => (0usize..30).prop_map(E::Delete),
        2 => Just(E::Undo),
        1 => Just(E::Redo),
    ]
}

fn pick(m: &Model<Net>, i: usize) -> ObjectId {
    let ids: Vec<ObjectId> = m.doc.objects().map(|o| o.id).collect();
    // an object, or an id not made yet, or none at all (0)
    match i % (ids.len() + 3) {
        k if k < ids.len() => ids[k],
        k if k == ids.len() => id(0),
        k => id(m.doc.next_id().0 + (k - ids.len()) as u64),
    }
}

fn link_of(to: ObjectId, kind: u8) -> Link {
    match kind {
        0 => Link::local(to),
        1 => Link::global(to),
        _ => Link::hidden(to),
    }
}

proptest! {
    #![proptest_config(cases(200))]

    /// Whatever the links are made, unmade, removed, deleted, undone and
    /// redone, the in-list of every id (those of objects, of ones gone, of
    /// ones not made yet, and 0) is what the links say, and so are the
    /// dependents; and a link to an id that comes to be is live from then.
    #[test]
    fn the_in_list_is_what_the_links_say_after_any_edit(edits in proptest::collection::vec(e(), 1..40)) {
        let mut m: Model<Net> = Model::new();
        for edit in &edits {
            match edit {
                E::Undo => { m.undo().unwrap(); }
                E::Redo => { m.redo().unwrap(); }
                other => {
                    m.begin("Edit").unwrap();
                    match other {
                        E::Add(local, others) => {
                            let local: Vec<ObjectId> = local.iter().map(|i| pick(&m, *i)).collect();
                            let mut n = Net::sum(1, &local);
                            for (i, k) in others {
                                n.other.push(link_of(pick(&m, *i), *k));
                            }
                            let name = m.doc.free_name("N");
                            m.add(&name, &name, n, None);
                        }
                        E::Link(a, b, k) => {
                            let (who, to) = (pick(&m, *a), pick(&m, *b));
                            if m.doc.get(who).is_some() {
                                m.set(who, |o| match k {
                                    0 => o.data.local.push(to),
                                    _ => o.data.other.push(link_of(to, *k)),
                                }).unwrap();
                            }
                        }
                        E::Unlink(a, b) => {
                            let (who, to) = (pick(&m, *a), pick(&m, *b));
                            if m.doc.get(who).is_some() {
                                m.set(who, |o| {
                                    o.data.local.retain(|x| *x != to);
                                    o.data.other.retain(|l| l.object() != Some(to));
                                }).unwrap();
                            }
                        }
                        E::Remove(a) => {
                            let who = pick(&m, *a);
                            if m.doc.get(who).is_some() { m.remove(who).unwrap(); }
                        }
                        E::Delete(a) => {
                            let who = pick(&m, *a);
                            if m.doc.get(who).is_some() { m.delete(who).unwrap(); }
                        }
                        _ => unreachable!(),
                    }
                    m.commit().unwrap();
                }
            }
            m.doc.check().map_err(TestCaseError::fail)?;
            check_in_lists(&m)?;
        }
        // read back from its written form, the in-lists are the same
        let back: cad_model::Document<Net> =
            serde_json::from_str(&serde_json::to_string(&m.doc).unwrap()).unwrap();
        for t in 0..=m.doc.next_id().0 + 3 {
            prop_assert_eq!(back.users(id(t)), m.doc.users(id(t)));
        }
    }
}

/// A link to an object that is not made yet: the holder fails building on
/// nothing, its in-list entry waits on the id, and the object made later
/// rebuilds the holder; an undo of that and the holder fails again.
#[test]
fn a_link_to_an_object_not_made_yet_is_live_the_moment_it_is() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    // ids 1 and 2; both name 3
    let holder = m.add("H", "H", Net::sum(1, &[id(3)]), Some(0));
    let hidden = m.add(
        "Q",
        "Q",
        Net::leaf(1).with_other(Link::hidden(id(3))),
        Some(1),
    );
    m.set_tip(Some(hidden));
    m.commit().unwrap();
    assert_eq!(
        m.doc.users(id(3)),
        [
            User {
                id: holder,
                depends: true
            },
            User {
                id: hidden,
                depends: false
            }
        ]
    );
    assert!(m.doc.get(id(3)).is_none());
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    assert!(r.get(holder).unwrap().result.is_err());
    // the object arrives with the id the holder named
    m.begin("Arrive").unwrap();
    let it = m.add("It", "It", Net::leaf(40), Some(2));
    m.set_tip(Some(it));
    m.commit().unwrap();
    assert_eq!(it, id(3));
    assert_eq!(m.doc.dependents(it), vec![holder]);
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    assert_eq!(*r.ok(holder).unwrap().as_ref(), 41);
    assert!(report.built.contains(&holder) && !report.built.contains(&hidden));
    m.undo().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    assert!(r.get(holder).unwrap().result.is_err());
}

/// Several links to one object are one entry in its in-list; it depends
/// if any of the links does; unlinking one by one changes the entry only
/// when the last of that kind goes.
#[test]
fn several_links_to_one_object_are_one_entry_that_depends_if_any_does() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let target = m.add("T", "T", Net::leaf(5), Some(0));
    let user = m.add(
        "U",
        "U",
        Net::sum(1, &[target, target, target])
            .with_other(Link::hidden(target))
            .with_other(Link::global(target).element("Face3"))
            .with_other(Link::hidden(target).element("Face4")),
        Some(1),
    );
    m.set_tip(Some(user));
    m.commit().unwrap();
    assert_eq!(
        m.doc.users(target),
        [User {
            id: user,
            depends: true
        }]
    );
    let step = |m: &mut Model<Net>, f: &dyn Fn(&mut Net)| {
        m.begin("Unlink").unwrap();
        m.set(user, |o| f(&mut o.data)).unwrap();
        m.commit().unwrap();
    };
    step(&mut m, &|n| {
        n.local.pop();
    });
    step(&mut m, &|n| {
        n.local.pop();
    });
    assert_eq!(
        m.doc.users(target),
        [User {
            id: user,
            depends: true
        }]
    );
    step(&mut m, &|n| {
        n.local.clear();
    });
    assert_eq!(
        m.doc.users(target),
        [User {
            id: user,
            depends: true
        }],
        "the global one"
    );
    step(&mut m, &|n| {
        n.other.retain(|l| l.scope != Scope::Global);
    });
    assert_eq!(
        m.doc.users(target),
        [User {
            id: user,
            depends: false
        }],
        "only hidden ones are left"
    );
    step(&mut m, &|n| n.other.clear());
    assert!(m.doc.users(target).is_empty());
    m.doc.check().unwrap();
    // the sum counted the object once (the oracle's rule), whatever it was named
    let mut r = Results::default();
    m.undo().unwrap();
    m.undo().unwrap();
    m.undo().unwrap();
    m.undo().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
}

/// A link to itself is an in-list entry of its own object and a cycle of
/// one, but is not its own dependent; a link to id 0 is no link at all.
#[test]
fn a_link_to_itself_is_in_its_own_in_list_and_to_nothing_is_not() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add(
        "A",
        "A",
        Net::sum(1, &[id(1), id(0)]).with_other(Link::hidden(id(0))),
        Some(0),
    );
    m.set_tip(Some(a));
    m.commit().unwrap();
    assert_eq!(a, id(1));
    assert_eq!(
        m.doc.users(a),
        [User {
            id: a,
            depends: true
        }]
    );
    assert!(m.doc.dependents(a).is_empty());
    assert!(m.doc.users(id(0)).is_empty());
    m.doc.check().unwrap();
    assert_eq!(m.doc.get(id(0)).map(|o| o.id), None, "there is no object 0");
}

/// A removed object's in-list is kept as it was for an undo to find, and
/// goes when the users do: removing the users too empties it; undoing
/// them brings it back whole.
#[test]
fn a_removed_objects_users_are_kept_for_the_undo_that_brings_it_back() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let x = m.add("X", "X", Net::leaf(1), Some(0));
    let u1 = m.add("U1", "U1", Net::sum(1, &[x]), Some(1));
    let u2 = m.add(
        "U2",
        "U2",
        Net::leaf(1).with_other(Link::hidden(x)),
        Some(2),
    );
    m.set_tip(Some(u2));
    m.commit().unwrap();
    let want = m.doc.users(x).to_vec();
    assert_eq!(want.len(), 2);
    m.begin("Remove X").unwrap();
    m.remove(x).unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.users(x), want, "the users still name it");
    m.doc.check().unwrap();
    m.begin("Remove the users").unwrap();
    m.remove(u1).unwrap();
    m.remove(u2).unwrap();
    m.commit().unwrap();
    assert!(m.doc.users(x).is_empty());
    m.doc.check().unwrap();
    m.undo().unwrap();
    assert_eq!(m.doc.users(x), want);
    m.undo().unwrap();
    assert_eq!(m.doc.users(x), want);
    m.doc.check().unwrap();
    assert!(m.doc.get(x).is_some() && m.doc.dependents(x) == vec![u1]);
}

/// A delete moves each user, by every scope, onto what the object passed
/// on; with nothing to pass, or itself, they lose the link or keep a
/// dangling one as the data decides; one undo step; undone, every link as it was.
#[test]
fn a_delete_moves_users_of_every_scope_onto_what_it_passed_on() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let body = m.add("Body", "Body", Net::leaf(10), Some(0));
    let x = m.add("X", "X", Net::step(5, body), Some(1));
    let local = m.add("Local", "Local", Net::sum(1, &[x]), Some(2));
    let global = m.add(
        "Global",
        "Global",
        Net::leaf(1).with_other(Link::global(x).element("Face1")),
        Some(3),
    );
    let hidden = m.add(
        "Hidden",
        "Hidden",
        Net::leaf(1).with_other(Link::hidden(x)),
        Some(4),
    );
    let step = m.add("Step", "Step", Net::step(1, x), Some(5));
    m.set_tip(Some(step));
    m.commit().unwrap();
    let before = m.doc.clone();
    m.begin("Delete X").unwrap();
    let moved = m.delete(x).unwrap();
    m.commit().unwrap();
    assert_eq!(moved, vec![local, global, hidden, step]);
    assert_eq!(m.doc.get(local).unwrap().data.local, vec![body]);
    assert_eq!(
        m.doc.get(global).unwrap().data.other,
        vec![Link::global(body).element("Face1")]
    );
    assert_eq!(
        m.doc.get(hidden).unwrap().data.other,
        vec![Link::hidden(body)]
    );
    let s = &m.doc.get(step).unwrap().data;
    assert_eq!((s.local.clone(), s.pass), (vec![body], Some(body)));
    assert!(m.doc.users(x).is_empty());
    assert_eq!(m.doc.users(body).len(), 4, "its users now");
    m.doc.check().unwrap();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    assert!(r.failed().next().is_none());
    assert_eq!(m.undo_count(), 2, "one step for the delete");
    m.undo().unwrap();
    assert_eq!(m.doc, before);
    // an object that passes nothing: its users lose the link
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let x = m.add("X", "X", Net::leaf(5), Some(0));
    let sum = m.add(
        "S",
        "S",
        Net::sum(1, &[x, x]).with_other(Link::global(x)),
        Some(1),
    );
    let step = m.add("Step", "Step", Net::step(1, x), Some(2));
    m.set_tip(Some(step));
    m.commit().unwrap();
    m.begin("Delete").unwrap();
    m.delete(x).unwrap();
    m.commit().unwrap();
    let s = &m.doc.get(sum).unwrap().data;
    assert!(s.local.is_empty() && s.other.is_empty());
    let st = &m.doc.get(step).unwrap().data;
    assert_eq!(
        (st.local.clone(), st.pass),
        (vec![], None),
        "the step has nothing to build on"
    );
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    // an object that passes itself loses its users' links as one that passes nothing
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let x = m.add("X", "X", Net::leaf(5), Some(0));
    m.set(x, |o| {
        o.data.local = vec![x];
        o.data.pass = Some(x);
    })
    .unwrap();
    let user = m.add("U", "U", Net::sum(1, &[x]), Some(1));
    m.set_tip(Some(user));
    m.commit().unwrap();
    m.begin("Delete").unwrap();
    m.delete(x).unwrap();
    m.commit().unwrap();
    assert!(m.doc.get(user).unwrap().data.local.is_empty());
    m.doc.check().unwrap();
}

/// A delete of one in a ring, of the object that is the whole ring, and of
/// an object with many users, leaves a document that checks and rebuilds
/// as the oracle says.
#[test]
fn deleting_in_a_ring_or_among_many_users_leaves_a_sound_document() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Net::sum(1, &[id(3)]), Some(0));
    let b = m.add("B", "B", Net::step(1, a), Some(1));
    let c = m.add("C", "C", Net::step(1, b), Some(2));
    let fan: Vec<ObjectId> = (0..30)
        .map(|k| m.add(&format!("F{k}"), "F", Net::step(k, b), Some(3 + k as usize)))
        .collect();
    m.set_tip(fan.last().copied());
    m.commit().unwrap();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    m.begin("Delete b").unwrap();
    m.delete(b).unwrap();
    m.commit().unwrap();
    m.doc.check().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
    for k in &fan {
        assert_eq!(
            m.doc.get(*k).unwrap().data.local,
            vec![a],
            "relinked onto what b passed"
        );
    }
    m.begin("Delete the ring").unwrap();
    m.delete(a).unwrap();
    m.delete(c).unwrap();
    m.commit().unwrap();
    m.doc.check().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(seen(&r), oracle(&m.doc));
}

/// Links as they are written: every scope, an element, another document;
/// a link without a scope is local, without an element has none; a scope
/// that is not one is refused.
#[test]
fn links_are_written_and_read_in_every_form() {
    let links = vec![
        Link::local(id(3)),
        Link::global(id(4)).element("Face7"),
        Link::hidden(id(5)),
        external("uid-9", 12),
        Link {
            target: Target::External(External {
                doc: "uid-9".into(),
                file: Some("/w/Part.vola".into()),
                body: id(2),
            }),
            element: Some("Edge1".into()),
            scope: Scope::Hidden,
        },
    ];
    for l in &links {
        let text = serde_json::to_string(l).unwrap();
        assert_eq!(&serde_json::from_str::<Link>(&text).unwrap(), l, "{text}");
    }
    let bare: Link = serde_json::from_str(r#"{"target":{"object":5}}"#).unwrap();
    assert_eq!(bare, Link::local(id(5)));
    assert_eq!(
        serde_json::to_string(&Link::local(id(5))).unwrap(),
        r#"{"target":{"object":5},"scope":"local"}"#
    );
    assert!(serde_json::from_str::<Link>(r#"{"target":{"object":5},"scope":"inside"}"#).is_err());
    assert!(serde_json::from_str::<Link>(r#"{"scope":"local"}"#).is_err());
    assert!(serde_json::from_str::<Link>(r#"{"target":{"object":-1}}"#).is_err());
    // the other documents a net takes, once each
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    m.add(
        "A",
        "A",
        Net::leaf(1)
            .with_other(external("u1", 1))
            .with_other(external("u1", 1)),
        Some(0),
    );
    m.add(
        "B",
        "B",
        Net::leaf(1)
            .with_other(external("u1", 2))
            .with_other(external("u2", 1)),
        Some(1),
    );
    m.commit().unwrap();
    let subs: BTreeMap<(String, u64), ()> = m
        .doc
        .subscriptions()
        .into_iter()
        .map(|e| ((e.doc, e.body.0), ()))
        .collect();
    assert_eq!(
        subs.keys().cloned().collect::<Vec<_>>(),
        vec![("u1".into(), 1), ("u1".into(), 2), ("u2".into(), 1)]
    );
    // links to other documents are no in-list entries of this one
    for t in 0..6 {
        assert!(m.doc.users(id(t)).is_empty());
    }
}
