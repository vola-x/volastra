//! The timeline and its rollback bar: moves held to a plain
//! reference on random timelines, the refusals and what they leave, where
//! the bar goes when its object goes, and what is built where.

mod common;

use cad_model::{HistoryError, Model, ObjectId, Results, rebuild};
use common::cases;
use common::net::{Net, NetBuilder, oracle, seen};
use proptest::prelude::*;

fn never() -> bool {
    false
}

/// A timeline of `n` leaves, the bar under the first `built`.
fn timeline(n: usize, built: usize) -> (Model<Net>, Vec<ObjectId>) {
    let mut m = Model::new();
    m.begin("Make").unwrap();
    let ids: Vec<ObjectId> = (0..n)
        .map(|k| {
            m.add(
                &format!("O{k}"),
                &format!("O{k}"),
                Net::leaf(k as i64),
                Some(k),
            )
        })
        .collect();
    m.set_tip(built.checked_sub(1).map(|i| ids[i]));
    m.commit().unwrap();
    (m, ids)
}

/// The reference for a move: the group (in timeline order) taken out and
/// put back just after `after` (none: first); none when it may not move.
fn moved(order: &[ObjectId], group: &[ObjectId], after: Option<ObjectId>) -> Option<Vec<ObjectId>> {
    if group.is_empty() || group.iter().any(|g| !order.contains(g)) {
        return None;
    }
    if after.is_some_and(|a| group.contains(&a) || !order.contains(&a)) {
        return None;
    }
    let mut rest: Vec<ObjectId> = order
        .iter()
        .copied()
        .filter(|o| !group.contains(o))
        .collect();
    let at = after.map_or(0, |a| rest.iter().position(|o| *o == a).unwrap() + 1);
    for (k, g) in order
        .iter()
        .copied()
        .filter(|o| group.contains(o))
        .enumerate()
    {
        rest.insert(at + k, g);
    }
    Some(rest)
}

proptest! {
    #![proptest_config(cases(300))]

    /// A move gives the reference's order, keeps the bar under as many
    /// objects as were above it, is one undo step that undoes whole, says
    /// whether anything moved, and a refused one changes nothing; the
    /// objects above the bar afterwards are built and no others.
    #[test]
    fn a_move_is_the_reference_moves_with_the_bar_under_as_many_objects(
        n in 1usize..12,
        built in 0usize..13,
        group in proptest::collection::vec(0usize..14, 0..5),
        after in proptest::option::of(0usize..14),
    ) {
        let built = built.min(n);
        let (mut m, ids) = timeline(n, built);
        // indices past the end name an object that is not in the timeline
        let ghost = ObjectId(500);
        let name = |i: usize| ids.get(i).copied().unwrap_or(ghost);
        let group: Vec<ObjectId> = group.iter().map(|i| name(*i)).collect();
        let after = after.map(name);
        let order = m.doc.order().to_vec();
        let before = (m.doc.clone(), m.undo_count());
        m.begin("Move").unwrap();
        let result = m.move_objects(&group, after);
        m.commit().unwrap();
        match moved(&order, &group, after) {
            None => {
                prop_assert!(matches!(result, Err(HistoryError::Refused(_))), "{:?}", result);
                prop_assert_eq!(&m.doc, &before.0);
                prop_assert_eq!(m.undo_count(), before.1);
            }
            Some(want) => {
                prop_assert_eq!(result.unwrap(), want != order);
                prop_assert_eq!(m.doc.order(), &want[..]);
                prop_assert_eq!(m.doc.rollback_index(), built, "the bar under as many");
                prop_assert_eq!(m.doc.built(), &want[..built]);
                prop_assert_eq!(m.undo_count(), before.1 + usize::from(want != order));
                if want != order {
                    m.undo().unwrap();
                    prop_assert_eq!(&m.doc, &before.0);
                    m.redo().unwrap();
                    prop_assert_eq!(m.doc.order(), &want[..]);
                }
            }
        }
        m.doc.check().map_err(TestCaseError::fail)?;
        // built are those above the bar
        let mut r = Results::default();
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        prop_assert_eq!(seen(&r), oracle(&m.doc));
        let wanted: Vec<ObjectId> = m.doc.built().to_vec();
        let mut got: Vec<ObjectId> = r.built.keys().copied().collect();
        got.sort();
        let mut wanted_sorted = wanted;
        wanted_sorted.sort();
        prop_assert_eq!(got, wanted_sorted);
    }
}

/// Every refusal of a move says why, in the words the app shows, and
/// leaves the document and the history as they were.
#[test]
fn a_move_that_is_refused_says_why_and_changes_nothing() {
    let (mut m, ids) = timeline(5, 3);
    let before = (m.doc.clone(), m.history.clone());
    m.begin("Move").unwrap();
    for (group, after, says) in [
        (
            vec![],
            Some(ids[0]),
            "Only items in the timeline can be moved",
        ),
        (
            vec![ObjectId(99)],
            None,
            "Only items in the timeline can be moved",
        ),
        (
            vec![ids[0], ObjectId(99)],
            None,
            "Only items in the timeline can be moved",
        ),
        (
            vec![ids[1]],
            Some(ids[1]),
            "Move it after something else in the timeline",
        ),
        (
            vec![ids[1], ids[2]],
            Some(ids[2]),
            "Move it after something else in the timeline",
        ),
        (
            vec![ids[1]],
            Some(ObjectId(99)),
            "Move it after something else in the timeline",
        ),
    ] {
        let err = m.move_objects(&group, after).unwrap_err();
        assert_eq!(
            err,
            HistoryError::Refused(cad_words::Text::verbatim(says)),
            "{group:?} after {after:?}"
        );
        assert_eq!(err.to_string(), says);
    }
    m.abort().unwrap();
    assert_eq!((m.doc.clone(), m.history.clone()), before);
}

/// An object outside the timeline cannot move; a group given out of order
/// keeps the timeline's order; moving to where it is moves nothing and
/// makes no step.
#[test]
fn a_group_keeps_the_timeline_order_and_moving_to_where_it_is_moves_nothing() {
    let (mut m, ids) = timeline(6, 4);
    let outside = {
        m.begin("Free").unwrap();
        let o = m.add("Free", "Free", Net::leaf(0), None);
        m.commit().unwrap();
        o
    };
    m.begin("Move").unwrap();
    assert!(m.move_objects(&[outside], None).is_err());
    // the group given back to front
    assert!(m.move_objects(&[ids[4], ids[1]], Some(ids[5])).unwrap());
    m.commit().unwrap();
    assert_eq!(
        m.doc.order(),
        &[ids[0], ids[2], ids[3], ids[5], ids[1], ids[4]]
    );
    assert_eq!(m.doc.rollback_index(), 4);
    let steps = m.undo_count();
    m.begin("Nothing").unwrap();
    assert!(!m.move_objects(&[ids[1], ids[4]], Some(ids[5])).unwrap());
    assert!(!m.move_objects(&[ids[0]], None).unwrap());
    m.commit().unwrap();
    assert_eq!(m.undo_count(), steps);
}

/// Removing the object the bar is under puts it under the one before it in
/// the timeline (none, when it was the first); removing another leaves it;
/// the undo puts both back.
#[test]
fn removing_the_object_under_the_bar_moves_the_bar_up_to_the_one_before() {
    let (mut m, ids) = timeline(5, 3);
    m.begin("Remove the one under the bar").unwrap();
    m.remove(ids[2]).unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.tip(), Some(ids[1]));
    assert_eq!(m.doc.order(), &[ids[0], ids[1], ids[3], ids[4]]);
    m.undo().unwrap();
    assert_eq!((m.doc.tip(), m.doc.order().len()), (Some(ids[2]), 5));
    m.begin("Remove another").unwrap();
    m.remove(ids[4]).unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.tip(), Some(ids[2]));
    m.undo().unwrap();
    // the first of the timeline, with the bar under it alone
    let (mut m, ids) = timeline(3, 1);
    m.begin("Remove").unwrap();
    m.remove(ids[0]).unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.tip(), None, "nothing is built");
    assert_eq!(m.doc.rollback_index(), 0);
    assert!(m.doc.built().is_empty());
    m.doc.check().unwrap();
    // an object outside the timeline goes without touching the bar
    m.begin("Free").unwrap();
    let free = m.add("Free", "Free", Net::leaf(0), None);
    m.commit().unwrap();
    let tip = m.doc.tip();
    m.begin("Remove free").unwrap();
    m.remove(free).unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.tip(), tip);
}

/// Where the bar is and what it means: built is above it, a bar that is
/// none builds nothing of the timeline, an object outside the timeline is
/// always built, `tip_for` names the object a count of built puts it under.
#[test]
fn the_bar_says_what_is_built() {
    let (mut m, ids) = timeline(4, 2);
    assert_eq!(m.doc.rollback_index(), 2);
    assert_eq!(m.doc.built(), &ids[..2]);
    assert!(m.doc.is_built(ids[1]) && !m.doc.is_built(ids[2]));
    assert!(!m.doc.is_built(ObjectId(99)), "no such object is not built");
    m.begin("Free").unwrap();
    let free = m.add("Free", "Free", Net::leaf(0), None);
    m.commit().unwrap();
    assert!(m.doc.is_built(free), "outside the timeline: always built");
    for count in 0..=4 {
        let tip = m.tip_for(count);
        assert_eq!(tip, count.checked_sub(1).map(|i| ids[i]));
        m.begin("Bar").unwrap();
        m.set_tip(tip);
        m.commit().unwrap();
        assert_eq!(m.doc.rollback_index(), count);
        assert_eq!(m.doc.built().len(), count);
    }
    assert_eq!(m.tip_for(9), None, "past the end names nothing");
}

/// An object is added at the bar, the bar moved onto it, as the engine
/// adds; a rebuild then builds just it; and with the bar rolled back an
/// add goes in just after the bar, above the objects it is under.
#[test]
fn an_object_added_with_the_bar_back_goes_in_after_the_bar_and_builds_alone() {
    let (mut m, ids) = timeline(4, 4);
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    m.begin("Roll back").unwrap();
    m.set_tip(Some(ids[1]));
    m.commit().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    m.begin("Add").unwrap();
    let at = m.doc.rollback_index();
    let n = m.add("N", "N", Net::leaf(100), Some(at));
    m.set_tip(Some(n));
    m.commit().unwrap();
    assert_eq!(m.doc.order(), &[ids[0], ids[1], n, ids[2], ids[3]]);
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(
        report.built,
        vec![n],
        "just the new one: the rest were built"
    );
    assert_eq!(seen(&r), oracle(&m.doc));
    assert!(
        r.get(ids[2]).is_none() && r.get(ids[3]).is_none(),
        "under the bar"
    );
}
