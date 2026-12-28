//! The undo log: steps of typed changes, each change a value before and
//! after, shared rather than copied; transactions around them; the
//! records the journal writes as they happen.
//!
//! What FreeCAD gets wrong here, and this does not:
//! - **No cap of 20 steps** (DocumentP.h:96, Document.cpp:620): the log
//!   keeps steps within a memory budget ([`History::budget`]), counted.
//! - **Memory counted, values shared**: a property's first change copied
//!   it whole (Transactions.cpp:110) and nothing counted it. A change here
//!   holds the object's versions behind `Arc`s; each version is counted
//!   once however many steps hold it ([`Model::memory`]).
//! - **No half-applied undo**: an exception while FreeCAD applied a step
//!   was swallowed, leaving it half done (Transactions.cpp:187-215).
//!   Applying a change here is putting a value in place, which cannot
//!   fail: a step is undone whole.
//! - **Edit sessions**: a request inside the app's open transaction that
//!   is refused part way takes back its own changes only
//!   ([`Model::savepoint`], [`Model::rollback`]).

use crate::document::Document;
use crate::object::{Data, Object, ObjectId};
use crate::variables::Variables;
use cad_words::model::history as words;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// One change to a document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(bound = "D: Data", tag = "change", rename_all = "snake_case")]
pub enum Change<D: Data> {
    /// An object added (`before` none), changed, or removed (`after` none).
    Put {
        id: ObjectId,
        before: Option<Arc<Object<D>>>,
        after: Option<Arc<Object<D>>>,
    },
    /// The timeline reordered.
    Order {
        before: Arc<Vec<ObjectId>>,
        after: Arc<Vec<ObjectId>>,
    },
    /// The rollback bar moved.
    Tip {
        before: Option<ObjectId>,
        after: Option<ObjectId>,
    },
    /// One of the document's attributes set (`after` none: taken away).
    Attr {
        key: String,
        before: Option<serde_json::Value>,
        after: Option<serde_json::Value>,
    },
    /// The variables changed.
    Variables {
        before: Arc<Variables>,
        after: Arc<Variables>,
    },
}

/// What shows of an object as an undo or a redo puts its version back:
/// what shows is the view's, so a step that did not change it leaves it as
/// it is now (FreeCAD restores only the properties a step changed).
fn shown<D: Data>(
    doc: &Document<D>,
    id: ObjectId,
    to: &Option<Arc<Object<D>>>,
    other: &Option<Arc<Object<D>>>,
) -> Option<Arc<Object<D>>> {
    let to = to.as_ref()?;
    let now = doc.get(id);
    match (now, other) {
        (Some(now), Some(other)) if other.visible == to.visible && now.visible != to.visible => {
            let mut o = (**to).clone();
            o.visible = now.visible;
            Some(Arc::new(o))
        }
        _ => Some(to.clone()),
    }
}

impl<D: Data> Change<D> {
    pub(crate) fn apply(&self, doc: &mut Document<D>) {
        match self {
            Change::Put { id, before, after } => {
                let v = shown(doc, *id, after, before);
                doc.put(*id, v);
            }
            Change::Order { after, .. } => doc.set_order(after.clone()),
            Change::Tip { after, .. } => doc.set_tip_raw(*after),
            Change::Attr { key, after, .. } => doc.set_attr_raw(key, after.clone()),
            Change::Variables { after, .. } => doc.set_variables_raw(after.clone()),
        }
    }

    pub(crate) fn revert(&self, doc: &mut Document<D>) {
        match self {
            Change::Put { id, before, after } => {
                let v = shown(doc, *id, before, after);
                doc.put(*id, v);
            }
            Change::Order { before, .. } => doc.set_order(before.clone()),
            Change::Tip { before, .. } => doc.set_tip_raw(*before),
            Change::Attr { key, before, .. } => doc.set_attr_raw(key, before.clone()),
            Change::Variables { before, .. } => doc.set_variables_raw(before.clone()),
        }
    }

    /// The objects it touches.
    fn touches(&self, out: &mut Vec<ObjectId>) {
        if let Change::Put { id, .. } = self
            && !out.contains(id)
        {
            out.push(*id);
        }
    }

    /// The change as the journal keeps it: what it set, which is all a
    /// replay needs (what it replaced is what the replayed document holds).
    pub fn redo_form(&self) -> Redo<D> {
        match self {
            Change::Put { id, after, .. } => Redo::Put {
                id: *id,
                after: after.clone(),
            },
            Change::Order { after, .. } => Redo::Order {
                after: after.clone(),
            },
            Change::Tip { after, .. } => Redo::Tip { after: *after },
            Change::Attr { key, after, .. } => Redo::Attr {
                key: key.clone(),
                after: after.clone(),
            },
            Change::Variables { after, .. } => Redo::Variables {
                after: after.clone(),
            },
        }
    }
}

/// A change as the journal writes it: only what it set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(bound = "D: Data", tag = "change", rename_all = "snake_case")]
pub enum Redo<D: Data> {
    Put {
        id: ObjectId,
        after: Option<Arc<Object<D>>>,
    },
    Order {
        after: Arc<Vec<ObjectId>>,
    },
    Tip {
        after: Option<ObjectId>,
    },
    Attr {
        key: String,
        after: Option<serde_json::Value>,
    },
    Variables {
        after: Arc<Variables>,
    },
    /// What shows changed outside the history while the step was open, at
    /// its place among the step's changes: what it set, never the whole
    /// object.
    Shown {
        id: ObjectId,
        visible: bool,
    },
}

impl<D: Data> Redo<D> {
    /// The change it is on `doc` as it stands (none for what shows, which
    /// is no change of the history).
    fn change_on(&self, doc: &Document<D>) -> Option<Change<D>> {
        Some(match self {
            Redo::Shown { .. } => return None,
            Redo::Put { id, after } => Change::Put {
                id: *id,
                before: doc.get(*id).cloned(),
                after: after.clone(),
            },
            Redo::Order { after } => Change::Order {
                before: doc.order_arc().clone(),
                after: after.clone(),
            },
            Redo::Tip { after } => Change::Tip {
                before: doc.tip(),
                after: *after,
            },
            Redo::Attr { key, after } => Change::Attr {
                key: key.clone(),
                before: doc.attr(key).cloned(),
                after: after.clone(),
            },
            Redo::Variables { after } => Change::Variables {
                before: doc.variables_arc().clone(),
                after: after.clone(),
            },
        })
    }
}

/// An outside change as the journal keeps it: a show or hide alone when
/// that is all it changed (it never brings back a whole object an abort or
/// a later step took away), else what it set.
fn outside_form<D: Data>(c: &Change<D>) -> Redo<D> {
    if let Change::Put {
        id,
        before: Some(b),
        after: Some(a),
    } = c
        && b.visible != a.visible
        && a.id == b.id
        && a.name == b.name
        && a.label == b.label
        && a.data == b.data
        && a.attrs == b.attrs
        && a.bindings == b.bindings
    {
        return Redo::Shown {
            id: *id,
            visible: a.visible,
        };
    }
    c.redo_form()
}

/// One undo step: its name ("New Sketch", "Fillet1") and its changes, in
/// the order they were made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(bound = "D: Data")]
pub struct Step<D: Data> {
    pub name: String,
    /// Its own among this document's, never given to another, kept through
    /// an undo, a redo, the journal and a move to another engine: two lists of
    /// the same numbers are the same steps, which names cannot say. Given as the step is kept, so one taken back uses
    /// none; 0 while it is open, and in a journal from before steps had one.
    #[serde(default)]
    pub number: u64,
    pub changes: Vec<Change<D>>,
}

impl<D: Data> Step<D> {
    /// The objects it touched, in the order first touched.
    pub fn touched(&self) -> Vec<ObjectId> {
        let mut out = vec![];
        for c in &self.changes {
            c.touches(&mut out);
        }
        out
    }

    /// Whether it ends where it began: every object, the timeline, the
    /// bar, the attributes and the variables as they were (worked out
    /// from its changes, never by comparing two documents).
    pub fn is_empty(&self) -> bool {
        let mut first: HashMap<String, usize> = HashMap::new();
        let mut last: HashMap<String, usize> = HashMap::new();
        for (k, c) in self.changes.iter().enumerate() {
            let key = match c {
                Change::Put { id, .. } => format!("p{}", id.0),
                Change::Order { .. } => "order".into(),
                Change::Tip { .. } => "tip".into(),
                Change::Attr { key, .. } => format!("a{key}"),
                Change::Variables { .. } => "variables".into(),
            };
            first.entry(key.clone()).or_insert(k);
            last.insert(key, k);
        }
        first.iter().all(|(key, &a)| {
            let (from, to) = (&self.changes[a], &self.changes[last[key]]);
            match (from, to) {
                (Change::Put { before, .. }, Change::Put { after, .. }) => match (before, after) {
                    (None, None) => true,
                    (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x == y,
                    _ => false,
                },
                (Change::Order { before, .. }, Change::Order { after, .. }) => before == after,
                (Change::Tip { before, .. }, Change::Tip { after, .. }) => before == after,
                (Change::Attr { before, .. }, Change::Attr { after, .. }) => before == after,
                (Change::Variables { before, .. }, Change::Variables { after, .. }) => {
                    before == after
                }
                _ => false,
            }
        })
    }
}

/// The steps done and undone, and the one open. Written (a journal after
/// a save) with each object version once, however many changes hold it,
/// so it reads back as shared as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct History<D: Data> {
    pub done: Vec<Step<D>>,
    pub undone: Vec<Step<D>>,
    pub open: Option<Step<D>>,
    /// The newest step gone past the budget, by its [`Step::number`]: 0, none
    /// has, and every step undone is the document as it was opened.
    pub dropped: u64,
    /// How many bytes the steps may hold (counted by [`Model::memory`]);
    /// the oldest go past it. No count of steps caps them.
    pub budget: usize,
}

/// A change as a history is written: object versions by their place in
/// the written list of values.
#[derive(Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
enum WrittenChange {
    Put {
        id: ObjectId,
        before: Option<usize>,
        after: Option<usize>,
    },
    Order {
        before: usize,
        after: usize,
    },
    Tip {
        before: Option<ObjectId>,
        after: Option<ObjectId>,
    },
    Attr {
        key: String,
        before: Option<serde_json::Value>,
        after: Option<serde_json::Value>,
    },
    Variables {
        before: usize,
        after: usize,
    },
}

#[derive(Serialize, Deserialize)]
struct WrittenStep {
    name: String,
    #[serde(default)]
    number: u64,
    changes: Vec<WrittenChange>,
}

#[derive(Serialize, Deserialize)]
#[serde(bound = "D: Data")]
struct WrittenHistory<D: Data> {
    values: Vec<Object<D>>,
    #[serde(default)]
    orders: Vec<Vec<ObjectId>>,
    #[serde(default)]
    variables: Vec<Variables>,
    done: Vec<WrittenStep>,
    undone: Vec<WrittenStep>,
    #[serde(default)]
    open: Option<WrittenStep>,
    #[serde(default)]
    dropped: u64,
    budget: usize,
}

impl<D: Data> Serialize for History<D> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        /// Each shared value once, by its address while it is held.
        struct Table<T> {
            items: Vec<T>,
            at: HashMap<usize, usize>,
        }
        impl<T: Clone> Table<T> {
            fn put(&mut self, v: &Arc<T>) -> usize {
                *self.at.entry(Arc::as_ptr(v) as usize).or_insert_with(|| {
                    self.items.push((**v).clone());
                    self.items.len() - 1
                })
            }
        }
        let mut objects: Table<Object<D>> = Table {
            items: vec![],
            at: HashMap::new(),
        };
        let mut orders: Table<Vec<ObjectId>> = Table {
            items: vec![],
            at: HashMap::new(),
        };
        let mut vars: Table<Variables> = Table {
            items: vec![],
            at: HashMap::new(),
        };
        let mut step = |st: &Step<D>| WrittenStep {
            name: st.name.clone(),
            number: st.number,
            changes: st
                .changes
                .iter()
                .map(|c| match c {
                    Change::Put { id, before, after } => WrittenChange::Put {
                        id: *id,
                        before: before.as_ref().map(|o| objects.put(o)),
                        after: after.as_ref().map(|o| objects.put(o)),
                    },
                    Change::Order { before, after } => WrittenChange::Order {
                        before: orders.put(before),
                        after: orders.put(after),
                    },
                    Change::Tip { before, after } => WrittenChange::Tip {
                        before: *before,
                        after: *after,
                    },
                    Change::Attr { key, before, after } => WrittenChange::Attr {
                        key: key.clone(),
                        before: before.clone(),
                        after: after.clone(),
                    },
                    Change::Variables { before, after } => WrittenChange::Variables {
                        before: vars.put(before),
                        after: vars.put(after),
                    },
                })
                .collect(),
        };
        let done = self.done.iter().map(&mut step).collect();
        let undone = self.undone.iter().map(&mut step).collect();
        let open = self.open.as_ref().map(&mut step);
        WrittenHistory {
            values: objects.items,
            orders: orders.items,
            variables: vars.items,
            done,
            undone,
            open,
            dropped: self.dropped,
            budget: self.budget,
        }
        .serialize(s)
    }
}

impl<'de, D: Data> Deserialize<'de> for History<D> {
    fn deserialize<De: serde::Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
        use serde::de::Error;
        let w = WrittenHistory::<D>::deserialize(d)?;
        let values: Vec<Arc<Object<D>>> = w.values.into_iter().map(Arc::new).collect();
        let orders: Vec<Arc<Vec<ObjectId>>> = w.orders.into_iter().map(Arc::new).collect();
        let vars: Vec<Arc<Variables>> = w.variables.into_iter().map(Arc::new).collect();
        fn take<T, E: Error>(table: &[Arc<T>], k: usize) -> Result<Arc<T>, E> {
            table
                .get(k)
                .cloned()
                .ok_or_else(|| E::custom(words::value_k_of_the_history_is(k).to_string()))
        }
        let value = |k: Option<usize>| -> Result<Option<Arc<Object<D>>>, De::Error> {
            k.map(|k| take(&values, k)).transpose()
        };
        let step = |st: WrittenStep| -> Result<Step<D>, De::Error> {
            Ok(Step {
                name: st.name,
                number: st.number,
                changes: st
                    .changes
                    .into_iter()
                    .map(|c| {
                        Ok(match c {
                            WrittenChange::Put { id, before, after } => Change::Put {
                                id,
                                before: value(before)?,
                                after: value(after)?,
                            },
                            WrittenChange::Order { before, after } => Change::Order {
                                before: take(&orders, before)?,
                                after: take(&orders, after)?,
                            },
                            WrittenChange::Tip { before, after } => Change::Tip { before, after },
                            WrittenChange::Attr { key, before, after } => {
                                Change::Attr { key, before, after }
                            }
                            WrittenChange::Variables { before, after } => Change::Variables {
                                before: take(&vars, before)?,
                                after: take(&vars, after)?,
                            },
                        })
                    })
                    .collect::<Result<_, De::Error>>()?,
            })
        };
        Ok(History {
            done: w.done.into_iter().map(step).collect::<Result<_, _>>()?,
            undone: w.undone.into_iter().map(step).collect::<Result<_, _>>()?,
            open: w.open.map(step).transpose()?,
            dropped: w.dropped,
            budget: w.budget,
        })
    }
}

/// The undo log's budget unless the engine's options say otherwise.
pub const BUDGET: usize = 256 << 20;

impl<D: Data> Default for History<D> {
    fn default() -> Self {
        History {
            done: vec![],
            undone: vec![],
            open: None,
            dropped: 0,
            budget: BUDGET,
        }
    }
}

/// Why a change to the history is refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HistoryError {
    #[error("{}", cad_words::model::history::FINISH_WHAT_YOU_ARE_DOING_FIRST)]
    Open,
    #[error("{}", cad_words::model::history::NOTHING_IS_OPEN)]
    NotOpen,
    #[error("{}", cad_words::model::history::THERE_IS_NO_SUCH_OBJECT)]
    NoObject,
    #[error("{}", cad_words::model::history::value_is_taken_by_another_object(.0))]
    NameTaken(String),
    #[error("{0}")]
    Refused(cad_words::Text),
}

impl HistoryError {
    /// What it says, sent by its id.
    pub fn text(&self) -> cad_words::Text {
        use cad_words::model::history as words;
        match self {
            HistoryError::Open => words::FINISH_WHAT_YOU_ARE_DOING_FIRST.into(),
            HistoryError::NotOpen => words::NOTHING_IS_OPEN.into(),
            HistoryError::NoObject => words::THERE_IS_NO_SUCH_OBJECT.into(),
            HistoryError::NameTaken(name) => words::value_is_taken_by_another_object(name),
            HistoryError::Refused(t) => t.clone(),
        }
    }
}

/// What the journal writes, as it happens (`Model::take_records`): every
/// committed step, every undo and redo, and what changes outside the undo
/// history. A document as it was plus its records replayed is the
/// document as it is, history and all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(bound = "D: Data", tag = "record", rename_all = "snake_case")]
pub enum Record<D: Data> {
    Step {
        name: String,
        /// [`Step::number`].
        #[serde(default)]
        number: u64,
        changes: Vec<Redo<D>>,
        /// The document's next id after it (an aborted step's ids are
        /// not given again after a recovery either).
        next: u64,
    },
    Undo,
    Redo,
    /// Changes outside the history (what shows).
    Outside {
        changes: Vec<Redo<D>>,
    },
    /// The undo log's budget changed.
    Budget {
        bytes: usize,
    },
    /// Ids were given by a step that left nothing (aborted, or changed
    /// and changed back): they are not given again after a recovery.
    Next {
        next: u64,
    },
    /// The oldest steps went to keep the log within its budget: a replay
    /// drops exactly these, never deciding again (what is shared, and so
    /// counted, can differ in a document read back).
    Trim {
        steps: usize,
    },
    /// What shows of an object changed outside the history.
    Shown {
        id: ObjectId,
        visible: bool,
    },
    /// The open step was taken back: a replay that carries it (a save in
    /// the middle of an edit session wrote it in the journal's history)
    /// takes it back too; one that does not has nothing to do.
    Abort,
}

/// Why a record could not be replayed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}", cad_words::model::history::the_journal_does_not_follow_this(.0))]
pub struct ReplayError(pub String);

/// The values the history holds, each counted once: an object version
/// shared by the step that made it and the step that replaced it is one
/// value in memory.
#[derive(Clone, Debug, Default)]
struct Held {
    values: HashMap<usize, (u32, usize)>,
    loose: usize,
    total: usize,
}

impl Held {
    fn add(&mut self, key: usize, weight: usize) {
        let e = self.values.entry(key).or_insert((0, weight));
        if e.0 == 0 {
            self.total += weight;
        }
        e.0 += 1;
    }

    fn sub(&mut self, key: usize) {
        if let Some(e) = self.values.get_mut(&key) {
            e.0 -= 1;
            if e.0 == 0 {
                self.total -= e.1;
                self.values.remove(&key);
            }
        }
    }

    fn change<D: Data>(&mut self, c: &Change<D>, hold: bool) {
        let mut each = |key: usize, weight: usize| {
            if hold {
                self.add(key, weight)
            } else {
                self.sub(key)
            }
        };
        match c {
            Change::Put { before, after, .. } => {
                for o in [before, after].into_iter().flatten() {
                    each(Arc::as_ptr(o) as usize, o.weight());
                }
            }
            Change::Order { before, after } => {
                for o in [before, after] {
                    each(Arc::as_ptr(o) as usize, 32 + 8 * o.len());
                }
            }
            Change::Variables { before, after } => {
                for v in [before, after] {
                    // a configuration is shared between versions: counted
                    // as its pointer, its texts once however many hold it
                    let w = 64
                        + v.list
                            .iter()
                            .map(|x| 48 + x.name.len() + x.text.len())
                            .sum::<usize>()
                        + 8 * v.configurations.list.len();
                    each(Arc::as_ptr(v) as usize, w);
                }
            }
            Change::Tip { .. } => {
                let w = 32;
                if hold {
                    self.loose += w;
                    self.total += w;
                } else {
                    self.loose -= w;
                    self.total -= w;
                }
            }
            Change::Attr { key, before, after } => {
                let w = 48
                    + key.len()
                    + before.as_ref().map_or(0, |v| v.to_string().len())
                    + after.as_ref().map_or(0, |v| v.to_string().len());
                if hold {
                    self.loose += w;
                    self.total += w;
                } else {
                    self.loose -= w;
                    self.total -= w;
                }
            }
        }
    }

    fn step<D: Data>(&mut self, s: &Step<D>, hold: bool) {
        for c in &s.changes {
            self.change(c, hold);
        }
    }
}

/// A document and its undo log: every mutation is a recorded change in the
/// step that is open (or a step of its own), so undo and redo are exact.
#[derive(Debug, Default)]
pub struct Model<D: Data> {
    pub doc: Document<D>,
    pub history: History<D>,
    held: Held,
    /// What the journal has not taken yet.
    records: Vec<Record<D>>,
    /// Changes go outside the history (`Model::outside`).
    outside: Option<Vec<Change<D>>>,
    /// The newest [`Step::number`] given.
    numbered: u64,
    /// The next id the journal knows of.
    journaled_next: u64,
    /// A journal is being replayed: its records say when the log trims.
    replaying: bool,
    /// Outside changes made while a step is open, each with its place
    /// among the step's changes: journaled with the step, where they
    /// happened.
    extras: Vec<(usize, Redo<D>)>,
    /// Bound fields are being worked out (a configuration shown, a
    /// variable followed): the objects changed keep what they are worked
    /// out from ([`Object::base`]).
    pub(crate) deriving: bool,
}

impl<D: Data> Clone for Model<D> {
    /// A copy that shares every value; its records start empty.
    fn clone(&self) -> Self {
        Model {
            doc: self.doc.clone(),
            history: self.history.clone(),
            held: self.held.clone(),
            records: vec![],
            outside: None,
            journaled_next: self.journaled_next,
            numbered: self.numbered,
            replaying: false,
            extras: self.extras.clone(),
            deriving: false,
        }
    }
}

impl<D: Data> PartialEq for Model<D> {
    fn eq(&self, other: &Self) -> bool {
        self.doc == other.doc && self.history == other.history
    }
}

#[derive(Serialize)]
#[serde(bound(serialize = "D: Data"))]
struct ModelRef<'a, D: Data> {
    doc: &'a Document<D>,
    history: &'a History<D>,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "D: Data"))]
struct ModelOwned<D: Data> {
    doc: Document<D>,
    #[serde(default)]
    history: History<D>,
}

impl<D: Data> Serialize for Model<D> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        ModelRef {
            doc: &self.doc,
            history: &self.history,
        }
        .serialize(s)
    }
}

impl<'de, D: Data> Deserialize<'de> for Model<D> {
    fn deserialize<De: serde::Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
        let m = ModelOwned::<D>::deserialize(d)?;
        Ok(Model::with_history(m.doc, m.history))
    }
}

impl<D: Data> Model<D> {
    pub fn new() -> Self {
        Model {
            doc: Document::new(),
            history: History::default(),
            held: Held::default(),
            numbered: 0,
            records: vec![],
            outside: None,
            journaled_next: 1,
            replaying: false,
            extras: vec![],
            deriving: false,
        }
    }

    /// A document made without history (a file opened).
    pub fn of(doc: Document<D>) -> Self {
        Model {
            journaled_next: doc.next_id().0,
            doc,
            ..Model::new()
        }
    }

    /// A document with the history it had (a journal's, after a save).
    pub fn with_history(mut doc: Document<D>, history: History<D>) -> Self {
        // the document holds the same values as the history's last step
        // that set each, where they are equal (as it did when it was
        // live): read apart, they would be held twice
        let mut objects_done = std::collections::HashSet::new();
        let (mut order_done, mut vars_done) = (false, false);
        for st in history.done.iter().rev() {
            for c in st.changes.iter().rev() {
                match c {
                    Change::Put { id, after, .. } if objects_done.insert(*id) => {
                        if let (Some(a), Some(now)) = (after, doc.get(*id))
                            && !Arc::ptr_eq(a, now)
                            && **a == **now
                        {
                            let v = a.clone();
                            doc.put(*id, Some(v));
                        }
                    }
                    Change::Order { after, .. } if !order_done => {
                        order_done = true;
                        if **after == *doc.order() {
                            doc.set_order(after.clone());
                        }
                    }
                    Change::Variables { after, .. } if !vars_done => {
                        vars_done = true;
                        if **after == *doc.variables() {
                            doc.set_variables_raw(after.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut held = Held::default();
        let mut numbered = history.dropped;
        for s in history
            .done
            .iter()
            .chain(&history.undone)
            .chain(history.open.as_ref())
        {
            held.step(s, true);
            numbered = numbered.max(s.number);
        }
        Model {
            journaled_next: doc.next_id().0,
            doc,
            history,
            held,
            numbered,
            records: vec![],
            outside: None,
            replaying: false,
            extras: vec![],
            deriving: false,
        }
    }

    /// About how many bytes the history holds: each value it keeps counted
    /// once (a version shared by two steps, or by a step and the document,
    /// is one).
    pub fn memory(&self) -> usize {
        self.held.total
    }

    pub fn set_budget(&mut self, bytes: usize) {
        self.history.budget = bytes;
        self.records.push(Record::Budget { bytes });
        self.trim();
    }

    // ------------------------------------------------------ transactions

    /// Opens a step. Refused while one is open: steps do not nest (an edit
    /// session's requests join it, [`Model::savepoint`]).
    pub fn begin(&mut self, name: &str) -> Result<(), HistoryError> {
        if self.history.open.is_some() {
            return Err(HistoryError::Open);
        }
        self.history.open = Some(Step {
            name: name.to_owned(),
            number: 0,
            changes: vec![],
        });
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.history.open.is_some()
    }

    /// The open step's name.
    pub fn open_name(&self) -> Option<&str> {
        self.history.open.as_ref().map(|s| s.name.as_str())
    }

    /// Closes the open step, keeping it unless it changed nothing; returns
    /// what it touched. Keeping a step clears what was undone.
    pub fn commit(&mut self) -> Result<Vec<ObjectId>, HistoryError> {
        let mut step = self.history.open.take().ok_or(HistoryError::NotOpen)?;
        let touched = step.touched();
        let extras = std::mem::take(&mut self.extras);
        if step.is_empty() {
            self.held.step(&step, false);
            self.note_next();
            // no step kept, but what shows changed all the same
            self.outside_records(extras.into_iter().map(|(_, r)| r).collect());
            return Ok(touched);
        }
        self.numbered += 1;
        step.number = self.numbered;
        // the step's changes, and what shows changed among them where it did
        let mut changes: Vec<Redo<D>> = Vec::with_capacity(step.changes.len() + extras.len());
        let mut extras = extras.into_iter().peekable();
        for (k, c) in step.changes.iter().enumerate() {
            while let Some((_, r)) = extras.next_if(|(at, _)| *at <= k) {
                changes.push(r);
            }
            changes.push(c.redo_form());
        }
        changes.extend(extras.map(|(_, r)| r));
        self.records.push(Record::Step {
            name: step.name.clone(),
            number: step.number,
            changes,
            next: self.doc.next_id().0,
        });
        self.journaled_next = self.doc.next_id().0;
        for s in std::mem::take(&mut self.history.undone) {
            self.held.step(&s, false);
        }
        self.history.done.push(step);
        self.trim();
        Ok(touched)
    }

    /// Takes back every change of the open step, last first.
    pub fn abort(&mut self) -> Result<Vec<ObjectId>, HistoryError> {
        let step = self.history.open.take().ok_or(HistoryError::NotOpen)?;
        for c in step.changes.iter().rev() {
            c.revert(&mut self.doc);
        }
        self.held.step(&step, false);
        self.records.push(Record::Abort);
        self.note_next();
        // what shows changed in the session stays, as it is now, for what
        // is still there: an object the session made and the abort took
        // away comes back from no journal
        let mut shown: Vec<ObjectId> = vec![];
        for (_, r) in std::mem::take(&mut self.extras) {
            if let Redo::Shown { id, .. } = r
                && !shown.contains(&id)
            {
                shown.push(id);
            }
        }
        for id in shown {
            if let Some(o) = self.doc.get(id) {
                self.records.push(Record::Shown {
                    id,
                    visible: o.visible,
                });
            }
        }
        Ok(step.touched())
    }

    /// Outside changes made with no step open, as the journal keeps them.
    fn outside_records(&mut self, forms: Vec<Redo<D>>) {
        let mut rest: Vec<Redo<D>> = vec![];
        for r in forms {
            match r {
                Redo::Shown { id, visible } => {
                    if !rest.is_empty() {
                        self.records.push(Record::Outside {
                            changes: std::mem::take(&mut rest),
                        });
                    }
                    self.records.push(Record::Shown { id, visible });
                }
                other => rest.push(other),
            }
        }
        if !rest.is_empty() {
            self.records.push(Record::Outside { changes: rest });
        }
    }

    /// The ids given since the journal last heard of them, so a replay
    /// gives none of them again.
    fn note_next(&mut self) {
        let next = self.doc.next_id().0;
        if next > self.journaled_next {
            self.records.push(Record::Next { next });
            self.journaled_next = next;
        }
    }

    /// Where the open step is now, to come back to: what a request inside
    /// an edit session takes back if it is refused part way. With no step
    /// open, the request's own. Outside the undo history
    /// ([`Model::begin_outside`]), where the changes made outside it are.
    pub fn savepoint(&self) -> Savepoint {
        if let Some(out) = &self.outside {
            return Savepoint(out.len());
        }
        Savepoint(self.history.open.as_ref().map_or(0, |s| s.changes.len()))
    }

    /// Takes back the open step's changes after `at`, last first; outside
    /// the undo history, the changes made outside it after `at`.
    pub fn rollback(&mut self, at: Savepoint) {
        if let Some(out) = self.outside.as_mut() {
            let gone: Vec<Change<D>> = out.drain(at.0.min(out.len())..).collect();
            for c in gone.iter().rev() {
                c.revert(&mut self.doc);
            }
            return;
        }
        let Some(step) = self.history.open.as_mut() else {
            return;
        };
        let gone: Vec<Change<D>> = step.changes.drain(at.0.min(step.changes.len())..).collect();
        let len = step.changes.len();
        for e in &mut self.extras {
            e.0 = e.0.min(len);
        }
        for c in gone.iter().rev() {
            c.revert(&mut self.doc);
        }
        for c in &gone {
            self.held.change(c, false);
        }
    }

    // ------------------------------------------------------ undo and redo

    /// Undoes the last step: all of it, last change first. What it touched,
    /// or `None` with nothing to undo.
    pub fn undo(&mut self) -> Result<Option<Vec<ObjectId>>, HistoryError> {
        if self.history.open.is_some() {
            return Err(HistoryError::Open);
        }
        let Some(step) = self.history.done.pop() else {
            return Ok(None);
        };
        for c in step.changes.iter().rev() {
            c.revert(&mut self.doc);
        }
        let touched = step.touched();
        self.history.undone.push(step);
        self.records.push(Record::Undo);
        Ok(Some(touched))
    }

    pub fn redo(&mut self) -> Result<Option<Vec<ObjectId>>, HistoryError> {
        if self.history.open.is_some() {
            return Err(HistoryError::Open);
        }
        let Some(step) = self.history.undone.pop() else {
            return Ok(None);
        };
        for c in &step.changes {
            c.apply(&mut self.doc);
        }
        let touched = step.touched();
        self.history.done.push(step);
        self.records.push(Record::Redo);
        // a step back in the log: the oldest go past the budget, as at any
        // step kept
        self.trim();
        Ok(Some(touched))
    }

    /// Undo step names, most recent first.
    pub fn undo_names(&self) -> Vec<String> {
        self.history
            .done
            .iter()
            .rev()
            .map(|s| s.name.clone())
            .collect()
    }

    /// The undo steps' numbers ([`Step::number`]), most recent first, then
    /// the newest gone from the log ([`History::dropped`]).
    pub fn undo_numbers(&self) -> Vec<u64> {
        let done = self.history.done.iter().rev().map(|s| s.number);
        done.chain([self.history.dropped]).collect()
    }

    pub fn redo_names(&self) -> Vec<String> {
        self.history
            .undone
            .iter()
            .rev()
            .map(|s| s.name.clone())
            .collect()
    }

    pub fn undo_count(&self) -> usize {
        self.history.done.len()
    }

    pub fn redo_count(&self) -> usize {
        self.history.undone.len()
    }

    // -------------------------------------------------------- recording

    fn record(&mut self, change: Change<D>) {
        change.apply(&mut self.doc);
        if let Some(out) = self.outside.as_mut() {
            out.push(change);
            return;
        }
        match self.history.open.as_mut() {
            Some(step) => {
                self.held.change(&change, true);
                step.changes.push(change);
            }
            None => {
                // a change made outside a step is its own unnamed step
                self.numbered += 1;
                let step = Step {
                    name: String::new(),
                    number: self.numbered,
                    changes: vec![change],
                };
                self.held.step(&step, true);
                self.records.push(Record::Step {
                    name: String::new(),
                    number: step.number,
                    changes: step.changes.iter().map(Change::redo_form).collect(),
                    next: self.doc.next_id().0,
                });
                self.journaled_next = self.doc.next_id().0;
                for s in std::mem::take(&mut self.history.undone) {
                    self.held.step(&s, false);
                }
                self.history.done.push(step);
                self.trim();
            }
        }
    }

    /// Makes `f`'s changes outside the undo history: no step holds them,
    /// an undo leaves them (what shows is the view's). The journal still
    /// writes them.
    pub fn outside<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let mark = self.begin_outside();
        let out = f(self);
        self.end_outside(mark);
        out
    }

    /// [`Model::outside`] for work that needs more than the model while it
    /// runs (a script's run builds as it goes): changes
    /// made until [`Model::end_outside`] are outside the undo history.
    pub fn begin_outside(&mut self) -> Outside<D> {
        Outside(self.outside.replace(vec![]))
    }

    /// Ends what [`Model::begin_outside`] began.
    pub fn end_outside(&mut self, mark: Outside<D>) {
        let changes = std::mem::replace(&mut self.outside, mark.0).unwrap_or_default();
        if !changes.is_empty() {
            match self.outside.as_mut() {
                Some(outer) => outer.extend(changes),
                None => {
                    let forms: Vec<Redo<D>> = changes.iter().map(outside_form).collect();
                    match self.history.open.as_ref() {
                        // journaled with the step, at its place among the
                        // step's changes
                        Some(step) => {
                            let at = step.changes.len();
                            self.extras.extend(forms.into_iter().map(|r| (at, r)));
                        }
                        None => self.outside_records(forms),
                    }
                }
            }
        }
    }

    /// The oldest steps go once the log holds more than its budget; the
    /// newest stays whatever it weighs. Journaled; a replay leaves it to
    /// the journal's record of it.
    fn trim(&mut self) {
        if self.replaying {
            return;
        }
        let mut steps = 0;
        while self.held.total > self.history.budget && self.history.done.len() > 1 {
            let s = self.history.done.remove(0);
            self.held.step(&s, false);
            self.history.dropped = s.number;
            steps += 1;
        }
        if steps > 0 {
            self.records.push(Record::Trim { steps });
        }
    }

    /// Drops the oldest `steps` done steps.
    fn drop_oldest(&mut self, steps: usize) {
        for _ in 0..steps.min(self.history.done.len()) {
            let s = self.history.done.remove(0);
            self.held.step(&s, false);
            self.history.dropped = s.number;
        }
    }

    /// The records the journal has not written yet.
    pub fn take_records(&mut self) -> Vec<Record<D>> {
        std::mem::take(&mut self.records)
    }

    /// Makes one record of a journal again on this document: the document
    /// it was written on, as it was then, gives the document it was after.
    pub fn replay(&mut self, record: &Record<D>) -> Result<(), ReplayError> {
        if self.history.open.is_some() && matches!(record, Record::Undo | Record::Redo) {
            return Err(ReplayError(words::A_STEP_IS_OPEN.text().into()));
        }
        self.replaying = true;
        let out = self.replay_one(record);
        self.replaying = false;
        out
    }

    fn replay_one(&mut self, record: &Record<D>) -> Result<(), ReplayError> {
        match record {
            Record::Step {
                name,
                number,
                changes,
                next,
            } => {
                // a step open already is the session a save in its middle
                // carried (the journal's history): its first changes are in
                // the document read, the rest are made now
                let skip = match self.history.open.as_ref() {
                    Some(open) => open.changes.len(),
                    None => {
                        self.begin(name).map_err(|e| ReplayError(e.to_string()))?;
                        0
                    }
                };
                let mut passed = 0;
                for r in changes {
                    match r {
                        Redo::Shown { id, visible } => {
                            if passed >= skip && self.doc.get(*id).is_some() {
                                let _ = self.set_visible(*id, *visible);
                            }
                        }
                        other => {
                            if passed >= skip
                                && let Some(c) = other.change_on(&self.doc)
                            {
                                self.record(c);
                            }
                            passed += 1;
                        }
                    }
                }
                self.doc.raise_next(*next);
                // the number it had: the commit gives the next
                if *number > 0 {
                    self.numbered = number - 1;
                }
                self.commit().map_err(|e| ReplayError(e.to_string()))?;
            }
            Record::Abort => {
                if self.history.open.is_some() {
                    self.abort().map_err(|e| ReplayError(e.to_string()))?;
                }
            }
            Record::Shown { id, visible } => {
                if self.doc.get(*id).is_some() {
                    let _ = self.set_visible(*id, *visible);
                }
            }
            Record::Undo => {
                if self
                    .undo()
                    .map_err(|e| ReplayError(e.to_string()))?
                    .is_none()
                {
                    return Err(ReplayError(
                        words::AN_UNDO_WITH_NOTHING_TO_UNDO.text().into(),
                    ));
                }
            }
            Record::Redo => {
                if self
                    .redo()
                    .map_err(|e| ReplayError(e.to_string()))?
                    .is_none()
                {
                    return Err(ReplayError(
                        words::A_REDO_WITH_NOTHING_TO_REDO.text().into(),
                    ));
                }
            }
            Record::Outside { changes } => {
                self.outside(|m| {
                    for r in changes {
                        if let Some(c) = r.change_on(&m.doc) {
                            m.record(c);
                        }
                    }
                });
            }
            Record::Budget { bytes } => self.set_budget(*bytes),
            Record::Next { next } => {
                self.doc.raise_next(*next);
                self.journaled_next = self.journaled_next.max(*next);
            }
            Record::Trim { steps } => self.drop_oldest(*steps),
        }
        Ok(())
    }

    // -------------------------------------------------------- mutations

    /// Adds an object, at `at` in the timeline (none: not in it); returns
    /// its id.
    pub fn add(&mut self, name: &str, label: &str, data: D, at: Option<usize>) -> ObjectId {
        let id = self.doc.mint();
        let object = Arc::new(Object::new(id, name, label, data));
        self.record(Change::Put {
            id,
            before: None,
            after: Some(object),
        });
        if let Some(at) = at {
            let mut after = (*self.doc.order_arc().clone()).clone();
            after.insert(at.min(after.len()), id);
            self.set_order(after);
        }
        id
    }

    /// Adds an object made whole (its id taken from the document's next).
    pub fn add_object(
        &mut self,
        mut object: Object<D>,
        at: Option<usize>,
    ) -> Result<ObjectId, HistoryError> {
        if self.doc.by_name(&object.name).is_some() {
            return Err(HistoryError::NameTaken(object.name));
        }
        let id = self.doc.mint();
        object.id = id;
        self.record(Change::Put {
            id,
            before: None,
            after: Some(Arc::new(object)),
        });
        if let Some(at) = at {
            let mut after = (*self.doc.order_arc().clone()).clone();
            after.insert(at.min(after.len()), id);
            self.set_order(after);
        }
        Ok(id)
    }

    /// Adds an object under the id it carries, worked out by its caller from
    /// something lasting (a script's call's key), never
    /// minted: the same key is the same object on every run, in any process.
    /// Refused when the id is 0 or past [`crate::MAX_ID`], or an object holds
    /// the id or the name. The document's next id is raised past it, as for
    /// any object it holds (`Document::put`).
    pub fn add_keyed(
        &mut self,
        object: Object<D>,
        at: Option<usize>,
    ) -> Result<ObjectId, HistoryError> {
        let id = object.id;
        if id.0 == 0 || id.0 >= crate::MAX_ID {
            return Err(HistoryError::Refused(words::id_is_not_an_id_an(id.0)));
        }
        if self.doc.get(id).is_some() {
            return Err(HistoryError::Refused(words::object_id_is_there_already(
                id.0,
            )));
        }
        if self.doc.by_name(&object.name).is_some() {
            return Err(HistoryError::NameTaken(object.name));
        }
        self.record(Change::Put {
            id,
            before: None,
            after: Some(Arc::new(object)),
        });
        if let Some(at) = at {
            let mut after = (*self.doc.order_arc().clone()).clone();
            after.insert(at.min(after.len()), id);
            self.set_order(after);
        }
        Ok(id)
    }

    /// Puts back, under its own id, an object a step took away: what Free
    /// mode's Edit does with the feature a body's note kept,
    /// so the bodies it makes are the ones it made, ids and all. An id is
    /// never given to another object, so the one it named is the one it
    /// names again. Refused when an object holds the id or its name, or the
    /// document never gave the id.
    pub fn restore_object(
        &mut self,
        object: Object<D>,
        at: Option<usize>,
    ) -> Result<ObjectId, HistoryError> {
        let id = object.id;
        if id.0 == 0 || id.0 >= self.doc.next_id().0 {
            return Err(HistoryError::Refused(words::object_id_was_never_in_this(
                id.0,
            )));
        }
        if self.doc.get(id).is_some() {
            return Err(HistoryError::Refused(words::object_id_is_there_already(
                id.0,
            )));
        }
        if self.doc.by_name(&object.name).is_some() {
            return Err(HistoryError::NameTaken(object.name));
        }
        self.record(Change::Put {
            id,
            before: None,
            after: Some(Arc::new(object)),
        });
        if let Some(at) = at {
            let mut after = (*self.doc.order_arc().clone()).clone();
            after.insert(at.min(after.len()), id);
            self.set_order(after);
        }
        Ok(id)
    }

    /// Changes an object; a change that leaves it equal records nothing.
    pub fn set(
        &mut self,
        id: ObjectId,
        f: impl FnOnce(&mut Object<D>),
    ) -> Result<(), HistoryError> {
        let before = self.doc.get(id).cloned().ok_or(HistoryError::NoObject)?;
        let mut changed = (*before).clone();
        f(&mut changed);
        changed.id = id;
        // changed by the user (not by a configuration being shown), bound
        // to variables, in a document with configurations: its fields now
        // are what every configuration's are worked out from
        if !self.deriving && self.doc.variables().configurations.many() {
            if changed.bindings.exprs.is_empty() {
                changed.base = None;
            } else if changed.base.is_none()
                || changed.data != before.data
                || changed.bindings.exprs != before.bindings.exprs
            {
                changed.base = Some(Arc::new(changed.data.clone()));
            }
        }
        if changed == *before {
            return Ok(());
        }
        if changed.name != before.name
            && self.doc.by_name(&changed.name).is_some_and(|o| o.id != id)
        {
            return Err(HistoryError::NameTaken(changed.name));
        }
        self.record(Change::Put {
            id,
            before: Some(before),
            after: Some(Arc::new(changed)),
        });
        Ok(())
    }

    /// Shows or hides an object, outside the undo history.
    pub fn set_visible(&mut self, id: ObjectId, visible: bool) -> Result<(), HistoryError> {
        self.outside(|m| m.set(id, |o| o.visible = visible))
    }

    /// Removes an object, and its place in the timeline (the bar under it
    /// stays under what was above it). Links to it stay as they are:
    /// [`Model::delete`] moves them.
    pub fn remove(&mut self, id: ObjectId) -> Result<(), HistoryError> {
        let before = self.doc.get(id).cloned().ok_or(HistoryError::NoObject)?;
        if self.doc.tip() == Some(id) {
            let order = self.doc.order();
            let tip = order
                .iter()
                .position(|&o| o == id)
                .and_then(|i| i.checked_sub(1))
                .map(|i| order[i]);
            self.set_tip(tip);
        }
        if self.doc.order().contains(&id) {
            let after: Vec<ObjectId> = self
                .doc
                .order()
                .iter()
                .copied()
                .filter(|&o| o != id)
                .collect();
            self.set_order(after);
        }
        self.record(Change::Put {
            id,
            before: Some(before),
            after: None,
        });
        Ok(())
    }

    /// Deletes an object as a feature is deleted: what used it moves onto
    /// what it passed on ([`Data::passes`], none: they lose the link,
    /// [`Data::relink`]), found through its in-list; then it goes. Returns
    /// the objects relinked.
    pub fn delete(&mut self, id: ObjectId) -> Result<Vec<ObjectId>, HistoryError> {
        let o = self.doc.get(id).cloned().ok_or(HistoryError::NoObject)?;
        let to = o.data.passes().filter(|t| *t != id);
        let users: Vec<ObjectId> = self
            .doc
            .users(id)
            .iter()
            .map(|u| u.id)
            .filter(|u| *u != id)
            .collect();
        let mut moved = vec![];
        for u in users {
            let Some(user) = self.doc.get(u).cloned() else {
                continue;
            };
            let mut data = user.data.clone();
            if data.relink(id, to) {
                self.set(u, |x| x.data = data)?;
                moved.push(u);
            }
        }
        self.remove(id)?;
        Ok(moved)
    }

    /// Moves the rollback bar.
    pub fn set_tip(&mut self, tip: Option<ObjectId>) {
        let before = self.doc.tip();
        if before != tip {
            self.record(Change::Tip { before, after: tip });
        }
    }

    /// Reorders the timeline.
    pub fn set_order(&mut self, after: Vec<ObjectId>) {
        let before = self.doc.order_arc().clone();
        if *before != after {
            self.record(Change::Order {
                before,
                after: Arc::new(after),
            });
        }
    }

    /// Sets one of the document's attributes (none: takes it away).
    pub fn set_attr(&mut self, key: &str, value: Option<serde_json::Value>) {
        let before = self.doc.attr(key).cloned();
        if before != value {
            self.record(Change::Attr {
                key: key.to_owned(),
                before,
                after: value,
            });
        }
    }

    /// Sets the variables as a whole (no binding followed:
    /// [`Model::set_variable`] does).
    pub fn set_variables(&mut self, after: Variables) {
        let before = self.doc.variables_arc().clone();
        if *before != after {
            self.record(Change::Variables {
                before,
                after: Arc::new(after),
            });
        }
    }

    /// Makes the document what `to` is, in the open step: each object put,
    /// changed or taken away where the two differ, then the timeline, the
    /// bar, the attributes and the variables. `to` comes from this document
    /// (a copy of it changed apart), so what they share is not
    /// looked at.
    pub fn turn_into(&mut self, to: &Document<D>) {
        for id in to.changed_since(&self.doc).ids {
            let (before, after) = (self.doc.get(id).cloned(), to.get(id).cloned());
            if before != after {
                self.record(Change::Put { id, before, after });
            }
        }
        self.set_order(to.order().to_vec());
        self.set_tip(to.tip());
        let keys: std::collections::BTreeSet<String> = self
            .doc
            .attrs()
            .keys()
            .chain(to.attrs().keys())
            .cloned()
            .collect();
        for k in keys {
            self.set_attr(&k, to.attr(&k).cloned());
        }
        self.set_variables(to.variables().clone());
    }

    /// Takes back all the open step holds, the step still open.
    pub fn restart(&mut self) {
        self.rollback(Savepoint(0));
    }

    /// The document as it is, for a reader on another thread.
    pub fn snapshot(&self) -> Arc<Document<D>> {
        Arc::new(self.doc.clone())
    }
}

/// What [`Model::begin_outside`] began, for [`Model::end_outside`] to end.
#[must_use]
pub struct Outside<D: Data>(Option<Vec<Change<D>>>);

/// A place in the open step to come back to ([`Model::rollback`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Savepoint(usize);
