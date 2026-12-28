//! The two timelines as one: a feature of either stays after what it came
//! after there; where both branches added features at one place, the part's
//! own come first.

use super::Decided;
use super::assembly::{Known, copied};
use cad_features::Feature;
use cad_model::{Document, Object, ObjectId};
use cad_protocol::merge::{Answer, Change, Conflict, Row, Side, What};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Lines<'a> {
    pub base: &'a Document<Feature>,
    pub ours: &'a Document<Feature>,
    pub theirs: &'a Document<Feature>,
    pub known: &'a Known,
}

/// What an answer names the timeline's order by.
const ORDER: &str = "order";

type Kept = BTreeMap<ObjectId, (Option<Side>, Object<Feature>)>;

impl Lines<'_> {
    /// The timeline of the objects `kept`, and the question of its order where
    /// both branches moved features they share, each its own way.
    pub fn splice(
        &self,
        kept: &Kept,
        answers: &BTreeMap<String, Answer>,
    ) -> (Vec<ObjectId>, Option<Row>) {
        let shared = |d: &Document<Feature>| -> Vec<ObjectId> {
            let all = |id: &ObjectId| {
                [self.base, self.ours, self.theirs]
                    .iter()
                    .all(|d| d.get(*id).is_some())
            };
            d.order().iter().copied().filter(all).collect()
        };
        let (b, o, t) = (shared(self.base), shared(self.ours), shared(self.theirs));
        let (mut main, mut row) = (Side::Ours, None);
        if t != b && o == b {
            main = Side::Theirs;
        } else if t != b && o != t && !self.known.assembly {
            let side = match answers.get(ORDER) {
                Some(Answer::One(s)) => Some(*s),
                _ => None,
            };
            main = side.unwrap_or(Side::Ours);
            row = Some(Row {
                key: ORDER.into(),
                what: What::Order,
                label: String::new(),
                from: None,
                change: None,
                conflict: Some(Conflict {
                    ours: Change::Moved,
                    theirs: Change::Moved,
                    both: false,
                    units: vec![],
                    values: None,
                    answer: side.map(Answer::One),
                    answered: side.is_some(),
                }),
                values: None,
                units: vec![],
                follows: vec![],
                suppressed: None,
                same: None,
                called: None,
                gone_in: None,
                dropped: false,
                fails: None,
            });
        }
        let (first, second) = match main {
            Side::Ours => (self.ours, self.theirs),
            Side::Theirs => (self.theirs, self.ours),
        };
        let mut out: Vec<ObjectId> = first
            .order()
            .iter()
            .copied()
            .filter(|id| kept.contains_key(id))
            .collect();
        self.insert(&mut out, second, |id| kept.contains_key(&id), main);
        (builds(out, kept, self.known), row)
    }

    /// Puts each object of `from`'s timeline that `out` lacks and `wanted`
    /// takes after the one it follows there; past what the other branch added
    /// at that place, where the part's own go first (`main`: whose timeline
    /// `out` is).
    fn insert(
        &self,
        out: &mut Vec<ObjectId>,
        from: &Document<Feature>,
        wanted: impl Fn(ObjectId) -> bool,
        main: Side,
    ) {
        let mut after: Option<ObjectId> = None;
        for &id in from.order() {
            if out.contains(&id) {
                after = Some(id);
                continue;
            }
            if !wanted(id) {
                continue;
            }
            let mut at = after
                .and_then(|a| out.iter().position(|x| *x == a))
                .map_or(0, |i| i + 1);
            // the first of a run added goes past what the other branch added
            // there; one of the common version's goes back where it was
            let begins =
                self.base.get(id).is_none() && after.is_none_or(|a| self.base.get(a).is_some());
            if main == Side::Ours && begins {
                while out
                    .get(at)
                    .is_some_and(|x| self.base.get(*x).is_none() && from.get(*x).is_none())
                {
                    at += 1;
                }
            }
            out.insert(at, id);
            after = Some(id);
        }
    }

    /// The rows in order: the merged timeline, and what is not in it with
    /// something to say (deleted, or a question answered so) where it was.
    pub fn shown<T>(
        &self,
        order: &[ObjectId],
        gone: &BTreeSet<ObjectId>,
        decided: &BTreeMap<ObjectId, (Decided, T)>,
    ) -> Vec<ObjectId> {
        let mut out: Vec<ObjectId> = order
            .iter()
            .copied()
            .filter(|id| decided.contains_key(id))
            .collect();
        for from in [self.base, self.ours, self.theirs] {
            self.insert(&mut out, from, |id| gone.contains(&id), Side::Theirs);
        }
        // a component pattern's copies are said by the pattern
        out.retain(|id| {
            let of = [self.ours, self.theirs, self.base];
            !of.iter().any(|d| d.get(*id).is_some_and(|o| copied(o)))
        });
        out
    }
}

/// `order` with each object after those it is made of, moved no further than
/// that.
fn builds(order: Vec<ObjectId>, kept: &Kept, known: &Known) -> Vec<ObjectId> {
    let needs: BTreeMap<ObjectId, Vec<ObjectId>> = order
        .iter()
        .map(|id| {
            let of = super::objects::needs(&kept[id].1, known);
            (*id, of.into_iter().filter(|n| order.contains(n)).collect())
        })
        .collect();
    let mut out: Vec<ObjectId> = Vec::with_capacity(order.len());
    let mut waiting = order;
    while !waiting.is_empty() {
        let ready = waiting
            .iter()
            .position(|id| needs[id].iter().all(|n| n == id || out.contains(n)));
        // two that need each other: as they are, and the build says so
        out.push(waiting.remove(ready.unwrap_or(0)));
    }
    out
}
