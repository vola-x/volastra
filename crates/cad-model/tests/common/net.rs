//! A second toy for the graph tests: objects with links of every scope,
//! a stand-in they pass on when they fail, a failure of their own, and
//! the independent oracle of what a rebuild must give (worked out from the
//! links alone, never by the
//! model's own code).

#![allow(dead_code)]

use cad_model::{
    BuildError, Builder, Data, Document, External, Inputs, Link, Object, ObjectId, Results, Scope,
    Target, wanted,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// One object of the net: a number of its own, the objects it is built
/// from (`local`, in order), its other links (global ones depend, hidden
/// ones and other documents' do not order anything), the link it passes on
/// when it fails, and whether it fails of its own accord.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Net {
    pub v: i64,
    pub local: Vec<ObjectId>,
    pub other: Vec<Link>,
    pub pass: Option<ObjectId>,
    pub fail: bool,
}

impl Net {
    pub fn leaf(v: i64) -> Net {
        Net {
            v,
            local: vec![],
            other: vec![],
            pass: None,
            fail: false,
        }
    }

    pub fn sum(v: i64, local: &[ObjectId]) -> Net {
        Net {
            local: local.to_vec(),
            ..Net::leaf(v)
        }
    }

    /// Passes its first link on when it fails.
    pub fn step(v: i64, base: ObjectId) -> Net {
        Net {
            local: vec![base],
            pass: Some(base),
            ..Net::leaf(v)
        }
    }

    pub fn failing(mut self) -> Net {
        self.fail = true;
        self
    }

    pub fn with_other(mut self, l: Link) -> Net {
        self.other.push(l);
        self
    }

    /// The objects of this document it depends on, as the oracle counts
    /// them: local links, and global ones.
    pub fn deps(&self) -> Vec<ObjectId> {
        let mut out: Vec<ObjectId> = vec![];
        for id in &self.local {
            if !out.contains(id) {
                out.push(*id);
            }
        }
        for l in &self.other {
            if let Target::Object(id) = l.target
                && l.scope != Scope::Hidden
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
        out
    }
}

impl Data for Net {
    fn links(&self) -> Vec<ObjectId> {
        self.local.clone()
    }

    fn other_links(&self) -> Vec<Link> {
        self.other.clone()
    }

    fn passes(&self) -> Option<ObjectId> {
        self.pass
    }

    fn relink(&mut self, old: ObjectId, new: Option<ObjectId>) -> bool {
        let mut changed = false;
        match new {
            Some(n) => {
                for x in self.local.iter_mut().filter(|x| **x == old) {
                    *x = n;
                    changed = true;
                }
                for l in &mut self.other {
                    if l.target == Target::Object(old) {
                        l.target = Target::Object(n);
                        changed = true;
                    }
                }
                if self.pass == Some(old) {
                    self.pass = Some(n);
                    changed = true;
                }
            }
            None => {
                let before = self.local.len() + self.other.len();
                self.local.retain(|x| *x != old);
                self.other.retain(|l| l.target != Target::Object(old));
                changed = before != self.local.len() + self.other.len();
                if self.pass == Some(old) {
                    self.pass = None;
                    changed = true;
                }
            }
        }
        changed
    }

    fn number(&self, path: &str) -> Option<f64> {
        (path == "v").then_some(self.v as f64)
    }

    fn set_number(&mut self, path: &str, value: f64) -> Result<bool, cad_words::Text> {
        if path != "v" {
            return Err(cad_words::Text::verbatim(format!(
                "{path} cannot follow a variable"
            )));
        }
        if value.fract() != 0.0 || value.abs() > 1e12 {
            return Err(cad_words::Text::verbatim(format!(
                "{value} is not a whole number"
            )));
        }
        let changed = self.v != value as i64;
        self.v = value as i64;
        Ok(changed)
    }

    fn weight(&self) -> usize {
        96 + 8 * (self.local.len() + self.other.len())
    }
}

/// Builds a net, remembering the order it built in.
#[derive(Default)]
pub struct NetBuilder {
    pub calls: AtomicUsize,
    /// The sequence number each object was built at, last build.
    pub seq: Mutex<BTreeMap<ObjectId, usize>>,
    /// Every object built, in the order the builds started.
    pub log: Mutex<Vec<ObjectId>>,
}

impl NetBuilder {
    pub fn built(&self) -> Vec<ObjectId> {
        self.log.lock().unwrap().clone()
    }
}

impl Builder<Net> for NetBuilder {
    type Output = i64;

    fn build(
        &self,
        _doc: &Document<Net>,
        o: &Object<Net>,
        inputs: &Inputs<'_, i64>,
    ) -> Result<i64, BuildError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        self.seq.lock().unwrap().insert(o.id, n);
        self.log.lock().unwrap().push(o.id);
        if o.data.fail {
            return Err(BuildError::new(
                cad_words::Text::verbatim("own"),
                cad_words::Text::verbatim("It fails of its own accord"),
            ));
        }
        // each distinct dependency counts once, however often it is named
        let mut total = o.data.v;
        for id in o.data.deps() {
            match inputs.of(id) {
                Some(x) => total = total.wrapping_add(**x),
                None => {
                    return Err(BuildError::new(
                        cad_words::Text::verbatim("missing"),
                        cad_words::Text::verbatim("Something it uses did not build"),
                    ));
                }
            }
        }
        Ok(total)
    }
}

/// The wanted objects that are in a cycle: each reaches itself through at
/// least one dependency.
pub fn cyclic(doc: &Document<Net>) -> BTreeSet<ObjectId> {
    let wanted: BTreeSet<ObjectId> = wanted(doc).into_iter().collect();
    let deps = |id: ObjectId| -> Vec<ObjectId> {
        doc.get(id)
            .map(|o| o.data.deps())
            .unwrap_or_default()
            .into_iter()
            .filter(|d| wanted.contains(d))
            .collect()
    };
    wanted
        .iter()
        .copied()
        .filter(|&n| {
            let mut seen = BTreeSet::new();
            let mut todo = deps(n);
            while let Some(x) = todo.pop() {
                if x == n {
                    return true;
                }
                if seen.insert(x) {
                    todo.extend(deps(x));
                }
            }
            false
        })
        .collect()
}

/// What the oracle says of one object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exp {
    /// Its value, or the summary of its failure.
    pub value: Result<i64, &'static str>,
    /// What it passes on when it failed.
    pub passed: Option<i64>,
}

/// What a rebuild of `doc` must give, from the links alone: the objects
/// wanted (above the bar, and outside the timeline); the ones in cycles
/// fail saying they use themselves; one that fails of its own accord, or
/// builds on what gave it nothing, fails on its own; a failed one passes
/// on what its pass link gives; the rest sum their own number and what
/// each dependency gives (the result, else what it passed on).
pub fn oracle(doc: &Document<Net>) -> BTreeMap<ObjectId, Exp> {
    let wanted: BTreeSet<ObjectId> = wanted(doc).into_iter().collect();
    let cyclic = cyclic(doc);
    fn eval(
        n: ObjectId,
        doc: &Document<Net>,
        wanted: &BTreeSet<ObjectId>,
        cyclic: &BTreeSet<ObjectId>,
        memo: &mut BTreeMap<ObjectId, Exp>,
    ) -> Exp {
        if let Some(e) = memo.get(&n) {
            return e.clone();
        }
        let o = doc.get(n).expect("a wanted object is there");
        let mut effective = |x: ObjectId, memo: &mut BTreeMap<ObjectId, Exp>| -> Option<i64> {
            if !wanted.contains(&x) {
                return None;
            }
            let e = eval(x, doc, wanted, cyclic, memo);
            e.value.ok().or(e.passed)
        };
        type Effective<'a> = dyn FnMut(ObjectId, &mut BTreeMap<ObjectId, Exp>) -> Option<i64> + 'a;
        let passed = |memo: &mut BTreeMap<ObjectId, Exp>, effective: &mut Effective| {
            o.data
                .pass
                .filter(|p| *p != n && !cyclic.contains(p))
                .and_then(|p| effective(p, memo))
        };
        let e = if cyclic.contains(&n) {
            Exp {
                value: Err("depends on itself"),
                passed: passed(memo, &mut effective),
            }
        } else if o.data.fail {
            Exp {
                value: Err("own"),
                passed: passed(memo, &mut effective),
            }
        } else {
            let mut total = Some(o.data.v);
            for d in o.data.deps() {
                total = match (total, effective(d, memo)) {
                    (Some(t), Some(x)) => Some(t.wrapping_add(x)),
                    _ => None,
                };
            }
            match total {
                Some(t) => Exp {
                    value: Ok(t),
                    passed: None,
                },
                None => Exp {
                    value: Err("missing"),
                    passed: passed(memo, &mut effective),
                },
            }
        };
        memo.insert(n, e.clone());
        e
    }
    let mut memo = BTreeMap::new();
    for &n in &wanted {
        eval(n, doc, &wanted, &cyclic, &mut memo);
    }
    memo
}

/// The results as the oracle writes them.
pub fn seen(results: &Results<i64>) -> BTreeMap<ObjectId, Exp> {
    results
        .built
        .iter()
        .map(|(id, b)| {
            let value = match &b.result {
                Ok(v) => Ok(**v),
                Err(e) if e.cancelled => Err("stopped"),
                Err(e) => Err(match e.summary.english().as_str() {
                    "own" => "own",
                    "missing" => "missing",
                    "depends on itself" => "depends on itself",
                    _ => "other",
                }),
            };
            (
                *id,
                Exp {
                    value,
                    passed: b.passed.as_ref().map(|p| **p),
                },
            )
        })
        .collect()
}

/// An external link to `body` of the other document `doc`.
pub fn external(doc: &str, body: u64) -> Link {
    Link::external(External {
        doc: doc.into(),
        file: None,
        body: ObjectId(body),
    })
}

/// The objects whose results depend on a stand-in the model gets wrong
/// when a member of a cycle has one: the cycle's
/// members that have a pass link, and everything that depends on them,
/// however far.
pub fn shadow(doc: &Document<Net>) -> BTreeSet<ObjectId> {
    let cyc = cyclic(doc);
    let mut out: BTreeSet<ObjectId> = cyc
        .iter()
        .copied()
        .filter(|n| doc.get(*n).is_some_and(|o| o.data.pass.is_some()))
        .collect();
    loop {
        let before = out.len();
        for o in doc.objects() {
            if o.data.deps().iter().any(|d| out.contains(d)) {
                out.insert(o.id);
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// The maps without the objects of the shadow.
pub fn without_shadow(
    doc: &Document<Net>,
    mut maps: Vec<BTreeMap<ObjectId, Exp>>,
) -> Vec<BTreeMap<ObjectId, Exp>> {
    let shadow = shadow(doc);
    for m in &mut maps {
        m.retain(|id, _| !shadow.contains(id));
    }
    maps
}
