//! Harness: a toy feature library over the model, and random edit
//! sequences that drive it the way the engine does (steps, aborted steps,
//! requests refused part way inside a session, undo and redo, deletes that
//! relink, variables and bound fields, what shows changed outside the
//! history, moves along the timeline).
//!
//! The toy is small on purpose and its numbers are exact: a [`Toy`]
//! builds to an integer, so a rebuild's result is checked to the unit
//! against a rebuild from nothing, and a failure is a value of its own.
//! It has what makes the model's hard cases: objects that pass their input
//! on when they fail ([`Toy::Step`], a fillet's shape), links that are no
//! dependency ([`Toy::Note`]), several links to one object, links a relink
//! can turn into cycles, and fields bound to variables.

#![allow(dead_code)]

pub mod net;

use cad_model::{
    BuildError, Builder, Data, Document, Inputs, Link, Model, Object, ObjectId, Savepoint,
};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Toy {
    /// A number of its own (`value` binds).
    Value(i64),
    /// The sum of what its links give, each as often as it is named.
    Sum(Vec<ObjectId>),
    /// What `base` gives plus `add`; fails when `add` is negative (a
    /// fillet too big), passing `base` on in its place (`add` binds).
    Step { base: ObjectId, add: i64 },
    /// Fails to build, passing nothing.
    Broken,
    /// Names another object without depending on it (a hidden link).
    Note { about: ObjectId },
}

impl Data for Toy {
    fn links(&self) -> Vec<ObjectId> {
        match self {
            Toy::Sum(v) => v.clone(),
            Toy::Step { base, .. } => vec![*base],
            _ => vec![],
        }
    }

    fn other_links(&self) -> Vec<Link> {
        match self {
            Toy::Note { about } => vec![Link::hidden(*about)],
            _ => vec![],
        }
    }

    fn passes(&self) -> Option<ObjectId> {
        match self {
            Toy::Step { base, .. } => Some(*base),
            _ => None,
        }
    }

    fn relink(&mut self, old: ObjectId, new: Option<ObjectId>) -> bool {
        match self {
            Toy::Sum(v) if v.contains(&old) => {
                match new {
                    Some(n) => v.iter_mut().filter(|x| **x == old).for_each(|x| *x = n),
                    None => v.retain(|x| *x != old),
                }
                true
            }
            Toy::Step { base, .. } if *base == old => match new {
                Some(n) => {
                    *base = n;
                    true
                }
                None => false,
            },
            Toy::Note { about } if *about == old => match new {
                Some(n) => {
                    *about = n;
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    fn number(&self, path: &str) -> Option<f64> {
        match (self, path) {
            (Toy::Value(v), "value") => Some(*v as f64),
            (Toy::Step { add, .. }, "add") => Some(*add as f64),
            _ => None,
        }
    }

    fn set_number(&mut self, path: &str, value: f64) -> Result<bool, cad_words::Text> {
        if value.fract() != 0.0 || value.abs() > 1e12 {
            return Err(cad_words::Text::verbatim(format!(
                "{value} is not a whole number"
            )));
        }
        let v = value as i64;
        let slot = match (self, path) {
            (Toy::Value(x), "value") => x,
            (Toy::Step { add, .. }, "add") => add,
            _ => {
                return Err(cad_words::Text::verbatim(format!(
                    "{path} cannot follow a variable"
                )));
            }
        };
        let changed = *slot != v;
        *slot = v;
        Ok(changed)
    }

    fn weight(&self) -> usize {
        match self {
            Toy::Sum(v) => 64 + 8 * v.len(),
            _ => 64,
        }
    }
}

/// Builds toys, counting its calls and the threads it ran on.
#[derive(Default)]
pub struct Adder {
    pub calls: AtomicUsize,
    pub threads: Mutex<BTreeSet<String>>,
    /// Sleeps this long per build, so a pool spreads them.
    pub nap_us: u64,
}

impl Adder {
    pub fn napping(us: u64) -> Adder {
        Adder {
            nap_us: us,
            ..Adder::default()
        }
    }
}

impl Builder<Toy> for Adder {
    type Output = i64;
    fn build(
        &self,
        _doc: &Document<Toy>,
        object: &Object<Toy>,
        inputs: &Inputs<'_, i64>,
    ) -> Result<i64, BuildError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.threads
            .lock()
            .unwrap()
            .insert(format!("{:?}", std::thread::current().id()));
        if self.nap_us > 0 {
            std::thread::sleep(std::time::Duration::from_micros(self.nap_us));
        }
        let missing = || {
            BuildError::new(
                cad_words::Text::verbatim("missing geometry"),
                cad_words::Text::verbatim("Something it uses failed"),
            )
        };
        match &object.data {
            Toy::Value(v) => Ok(*v),
            Toy::Broken => Err(BuildError::new(
                cad_words::Text::verbatim("broken"),
                cad_words::Text::verbatim("It is broken"),
            )),
            Toy::Note { .. } => Ok(0),
            Toy::Sum(ids) => ids.iter().try_fold(0i64, |acc, id| {
                inputs
                    .of(*id)
                    .map(|v| acc.wrapping_add(**v))
                    .ok_or_else(missing)
            }),
            Toy::Step { base, add } => {
                let b = inputs.of(*base).ok_or_else(missing)?;
                if *add < 0 {
                    return Err(BuildError::new(
                        cad_words::Text::verbatim("does not fit"),
                        cad_words::Text::verbatim(format!("A step of {add} does not fit")),
                    ));
                }
                Ok(b.wrapping_add(*add))
            }
        }
    }
}

pub fn never() -> bool {
    false
}

/// An edit the property tests make. Indices pick among what exists.
#[derive(Clone, Debug)]
pub enum Edit {
    AddValue(i64),
    AddSum(Vec<usize>),
    AddStep(usize, i64),
    AddBroken,
    AddNote(usize),
    Set(usize, i64),
    /// Points a sum's or step's link at another object: cycles can come.
    Relink(usize, usize),
    Remove(usize),
    /// A delete that moves users onto what it passed on.
    Delete(usize),
    Tip(Option<usize>),
    Swap(usize, usize),
    Move(usize, Option<usize>),
    Rename(usize, u8),
    Attr(u8, Option<i64>),
    Variable(u8, i64),
    Bind(usize, Option<u8>),
    /// A request inside the open step refused part way: its edits taken
    /// back to where it began, the step's earlier ones kept.
    Refused(Vec<Edit>),
}

pub fn simple_edit() -> impl Strategy<Value = Edit> {
    prop_oneof![
        3 => (-100i64..100).prop_map(Edit::AddValue),
        2 => proptest::collection::vec(0usize..64, 1..4).prop_map(Edit::AddSum),
        2 => (0usize..64, -20i64..60).prop_map(|(i, v)| Edit::AddStep(i, v)),
        1 => Just(Edit::AddBroken),
        1 => (0usize..64).prop_map(Edit::AddNote),
        3 => (0usize..64, -100i64..100).prop_map(|(i, v)| Edit::Set(i, v)),
        1 => (0usize..64, 0usize..64).prop_map(|(a, b)| Edit::Relink(a, b)),
        1 => (0usize..64).prop_map(Edit::Remove),
        1 => (0usize..64).prop_map(Edit::Delete),
        1 => proptest::option::of(0usize..64).prop_map(Edit::Tip),
        1 => (0usize..64, 0usize..64).prop_map(|(a, b)| Edit::Swap(a, b)),
        1 => (0usize..64, proptest::option::of(0usize..64)).prop_map(|(a, b)| Edit::Move(a, b)),
        1 => (0usize..64, any::<u8>()).prop_map(|(i, c)| Edit::Rename(i, c)),
        1 => (0u8..4, proptest::option::of(-5i64..5)).prop_map(|(k, v)| Edit::Attr(k, v)),
        1 => (0u8..3, -30i64..30).prop_map(|(k, v)| Edit::Variable(k, v)),
        1 => (0usize..64, proptest::option::of(0u8..3)).prop_map(|(i, v)| Edit::Bind(i, v)),
    ]
}

pub fn edit() -> impl Strategy<Value = Edit> {
    prop_oneof![
        12 => simple_edit(),
        1 => proptest::collection::vec(simple_edit(), 1..4).prop_map(Edit::Refused),
    ]
}

const VARIABLES: [&str; 3] = ["width", "depth", "n"];

fn pick(m: &Model<Toy>, i: usize) -> Option<ObjectId> {
    let ids: Vec<ObjectId> = m.doc.objects().map(|o| o.id).collect();
    ids.get(i % ids.len().max(1)).copied()
}

fn at_bar(m: &Model<Toy>) -> usize {
    m.doc.rollback_index()
}

/// Adds at the bar and moves the bar onto it, as the engine adds.
fn add(m: &mut Model<Toy>, base: &str, data: Toy) -> ObjectId {
    let name = m.doc.free_name(base);
    let at = at_bar(m);
    let id = m.add(&name, &name, data, Some(at));
    m.set_tip(Some(id));
    id
}

/// Applies one edit as the engine would (inside whatever step is open).
pub fn apply(m: &mut Model<Toy>, e: &Edit) {
    match e {
        Edit::AddValue(v) => {
            add(m, "Value", Toy::Value(*v));
        }
        Edit::AddSum(of) => {
            let links: Vec<ObjectId> = of.iter().filter_map(|&i| pick(m, i)).collect();
            add(m, "Sum", Toy::Sum(links));
        }
        Edit::AddStep(i, v) => {
            if let Some(base) = pick(m, *i) {
                add(m, "Step", Toy::Step { base, add: *v });
            }
        }
        Edit::AddBroken => {
            add(m, "Broken", Toy::Broken);
        }
        Edit::AddNote(i) => {
            if let Some(about) = pick(m, *i) {
                add(m, "Note", Toy::Note { about });
            }
        }
        Edit::Set(i, v) => {
            if let Some(id) = pick(m, *i) {
                m.set(id, |o| match &mut o.data {
                    Toy::Value(x) => *x = *v,
                    Toy::Step { add, .. } => *add = *v,
                    _ => {}
                })
                .unwrap();
            }
        }
        Edit::Relink(a, b) => {
            if let (Some(id), Some(to)) = (pick(m, *a), pick(m, *b)) {
                m.set(id, |o| match &mut o.data {
                    Toy::Sum(v) if !v.is_empty() => v[0] = to,
                    Toy::Step { base, .. } => *base = to,
                    _ => {}
                })
                .unwrap();
            }
        }
        Edit::Remove(i) => {
            if let Some(id) = pick(m, *i) {
                m.remove(id).unwrap();
            }
        }
        Edit::Delete(i) => {
            if let Some(id) = pick(m, *i) {
                m.delete(id).unwrap();
            }
        }
        Edit::Tip(i) => {
            let order = m.doc.order().to_vec();
            let tip = i.and_then(|i| order.get(i % order.len().max(1)).copied());
            m.set_tip(tip);
        }
        Edit::Swap(a, b) => {
            let mut order = m.doc.order().to_vec();
            if !order.is_empty() {
                let (a, b) = (a % order.len(), b % order.len());
                order.swap(a, b);
                m.set_order(order);
            }
        }
        Edit::Move(a, b) => {
            let order = m.doc.order().to_vec();
            if !order.is_empty() {
                let g = order[a % order.len()];
                let after = b.map(|b| order[b % order.len()]).filter(|x| *x != g);
                m.move_objects(&[g], after).unwrap();
            }
        }
        Edit::Rename(i, c) => {
            if let Some(id) = pick(m, *i) {
                m.set(id, |o| o.label = format!("L{c}")).unwrap();
            }
        }
        Edit::Attr(k, v) => {
            m.set_attr(&format!("tag{k}"), v.map(|v| serde_json::json!(v)));
        }
        Edit::Variable(k, v) => {
            let name = VARIABLES[*k as usize % 3];
            // `n` follows `width`: a variable that names another
            let text = if name == "n" && m.doc.variables().get("width").is_some() {
                format!("=width + {v}")
            } else {
                v.to_string()
            };
            m.set_variable(name, Some(&text), None).unwrap();
        }
        Edit::Bind(i, v) => {
            if let Some(id) = pick(m, *i) {
                let path = match m.doc.get(id).map(|o| &o.data) {
                    Some(Toy::Value(_)) => "value",
                    Some(Toy::Step { .. }) => "add",
                    _ => return,
                };
                let text = v.map(|k| VARIABLES[k as usize % 3]);
                if let Some(t) = text
                    && m.doc.variables().get(t).is_none()
                {
                    return;
                }
                m.bind(id, path, text).unwrap();
            }
        }
        Edit::Refused(edits) => {
            let at: Savepoint = m.savepoint();
            let before = m.doc.clone();
            for e in edits {
                apply(m, e);
            }
            m.rollback(at);
            assert_eq!(
                m.doc, before,
                "a refused request leaves the session as it was"
            );
        }
    }
}

/// What every object builds to, after a rebuild from nothing.
pub fn values(
    results: &cad_model::Results<i64>,
) -> Vec<(ObjectId, Result<i64, String>, Option<i64>)> {
    results
        .built
        .iter()
        .map(|(k, b)| {
            (
                *k,
                b.result
                    .clone()
                    .map(|v| *v)
                    .map_err(|e| e.summary.english()),
                b.passed.as_ref().map(|v| **v),
            )
        })
        .collect()
}

/// How many cases a property runs: `default`, or `PROPTEST_CASES` where the
/// environment asks for a longer run (the engine's long runs).
pub fn cases(default: u32) -> ProptestConfig {
    let n = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default);
    ProptestConfig::with_cases(n)
}
