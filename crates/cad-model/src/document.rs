//! The document: objects in an arena by their lasting ids, the timeline and
//! its rollback bar, the document's own attributes and variables, and the
//! indexes derived from them (names, in-lists).
//!
//! Every part of it is shared between copies (the arena's chunks, the
//! timeline, the attributes and variables behind `Arc`), so a copy (a
//! [`Snapshot`] for a reader, the document an edit session started from)
//! costs a pointer per 64 objects, and stays as it was whatever the
//! document does next. The derived indexes are maintained by the one
//! function that puts an object in place ([`Document::put`]): an object's
//! in-list is never kept by hand (FreeCAD keeps back-links by hand in
//! thirteen places, A.1).

use crate::arena::{Arena, CHUNK};
use crate::link::{External, Target, User};
use crate::object::{Attrs, Data, Object, ObjectId};
use crate::variables::Variables;
use cad_words::model::document as words;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// One place of the arena: the object there (none: never made, or gone),
/// and who links to it (kept for ids whose object is gone too, so an
/// undo that brings it back finds its users as they are).
struct Slot<D: Data> {
    object: Option<Arc<Object<D>>>,
    users: Option<Arc<[User]>>,
}

impl<D: Data> Clone for Slot<D> {
    fn clone(&self) -> Self {
        Slot {
            object: self.object.clone(),
            users: self.users.clone(),
        }
    }
}

impl<D: Data> Default for Slot<D> {
    fn default() -> Self {
        Slot {
            object: None,
            users: None,
        }
    }
}

/// The objects of a document, the timeline (the order its features build
/// in) and the rollback bar (`tip`: the last object built; none:
/// nothing), the document's attributes and its variables.
pub struct Document<D: Data> {
    slots: Arena<Slot<D>>,
    order: Arc<Vec<ObjectId>>,
    tip: Option<ObjectId>,
    /// The next id to give: never taken back by an undo, so no id is ever
    /// given twice (a result cached under an id stays that object's).
    next: u64,
    names: Arc<HashMap<String, ObjectId>>,
    count: usize,
    attrs: Arc<Attrs>,
    variables: Arc<Variables>,
    /// How many changes it has seen: not its content.
    version: u64,
}

/// The ids a document may give: a document read with an id or a next id
/// beyond them is damaged (the app gives ids one by one; 2^40 is a
/// million a second for twelve days), and an id never wraps.
pub const MAX_ID: u64 = 1 << 40;

/// What changed between two states of a document ([`Document::changed_since`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    /// Objects put, changed or taken away, by id.
    pub ids: Vec<ObjectId>,
    /// The timeline was reordered.
    pub order: bool,
    /// The bar moved.
    pub tip: bool,
}

/// A document as it was at one moment, for a reader on another thread (a
/// save, a mesh): it never changes, whatever the document does next.
pub type Snapshot<D> = Arc<Document<D>>;

impl<D: Data> Clone for Document<D> {
    fn clone(&self) -> Self {
        Document {
            slots: self.slots.clone(),
            order: self.order.clone(),
            tip: self.tip,
            next: self.next,
            names: self.names.clone(),
            count: self.count,
            attrs: self.attrs.clone(),
            variables: self.variables.clone(),
            version: self.version,
        }
    }
}

impl<D: Data> Default for Document<D> {
    fn default() -> Self {
        Document {
            slots: Arena::default(),
            order: Arc::new(vec![]),
            tip: None,
            next: 1,
            names: Arc::new(HashMap::new()),
            count: 0,
            attrs: Arc::new(Attrs::new()),
            variables: Arc::new(Variables::default()),
            version: 0,
        }
    }
}

impl<D: Data> std::fmt::Debug for Document<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("objects", &self.objects().collect::<Vec<_>>())
            .field("order", &self.order)
            .field("tip", &self.tip)
            .field("next", &self.next)
            .field("attrs", &self.attrs)
            .field("variables", &self.variables)
            .finish()
    }
}

/// Two documents are equal when they hold the same objects in the same
/// order with the same bar, attributes and variables: the ids they would
/// give next, and how many changes they saw, are not their content.
impl<D: Data> PartialEq for Document<D> {
    fn eq(&self, other: &Self) -> bool {
        if self.count != other.count
            || self.tip != other.tip
            || self.order != other.order
            || self.attrs != other.attrs
            || self.variables != other.variables
        {
            return false;
        }
        let object = |s: &[Slot<D>], k: usize| s.get(k).and_then(|s| s.object.clone());
        self.slots.zip(&other.slots).all(|(_, a, b, shared)| {
            shared
                || (0..CHUNK).all(|k| match (object(a, k), object(b, k)) {
                    (None, None) => true,
                    (Some(x), Some(y)) => Arc::ptr_eq(&x, &y) || x == y,
                    _ => false,
                })
        })
    }
}

impl<D: Data> Document<D> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, id: ObjectId) -> Option<&Arc<Object<D>>> {
        if id.0 == 0 {
            return None;
        }
        self.slots.get(id.slot()).and_then(|s| s.object.as_ref())
    }

    pub fn by_name(&self, name: &str) -> Option<&Arc<Object<D>>> {
        self.names.get(name).and_then(|id| self.get(*id))
    }

    /// Every object, by id.
    pub fn objects(&self) -> impl Iterator<Item = &Arc<Object<D>>> {
        self.slots.iter().filter_map(|(_, s)| s.object.as_ref())
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The timeline: the objects in the order they build.
    pub fn order(&self) -> &[ObjectId] {
        &self.order
    }

    pub fn tip(&self) -> Option<ObjectId> {
        self.tip
    }

    /// How many objects of the timeline are above the rollback bar.
    pub fn rollback_index(&self) -> usize {
        self.tip
            .and_then(|t| self.order.iter().position(|&o| o == t))
            .map_or(0, |i| i + 1)
    }

    /// The objects above the rollback bar, in order: what is built.
    pub fn built(&self) -> &[ObjectId] {
        &self.order[..self.rollback_index()]
    }

    /// Whether `id` is built: above the bar, or outside the timeline.
    pub fn is_built(&self, id: ObjectId) -> bool {
        match self.order.iter().position(|&o| o == id) {
            Some(i) => i < self.rollback_index(),
            None => self.get(id).is_some(),
        }
    }

    /// A name no object has: `base`, else `base001`, `base002`, ... as
    /// FreeCAD names objects (the protocol's names look the same).
    pub fn free_name(&self, base: &str) -> String {
        self.free_name_but(base, |_| false)
    }

    /// [`Self::free_name`], passing over the names `held` says are taken
    /// though no object has them (a body's the Base keeps).
    pub fn free_name_but(&self, base: &str, held: impl Fn(&str) -> bool) -> String {
        let taken = |n: &str| self.names.contains_key(n) || held(n);
        if !taken(base) {
            return base.to_owned();
        }
        (1..)
            .map(|n| format!("{base}{n:03}"))
            .find(|n| !taken(n))
            .expect("an unused name")
    }

    /// The next id this document gives.
    pub fn next_id(&self) -> ObjectId {
        ObjectId(self.next)
    }

    /// Who links to `id` (its in-list), each once, by id: derived from
    /// every object's links, the hidden ones too (`depends` false).
    pub fn users(&self, id: ObjectId) -> &[User] {
        if id.0 == 0 {
            return &[];
        }
        self.slots
            .get(id.slot())
            .and_then(|s| s.users.as_deref())
            .unwrap_or(&[])
    }

    /// The objects that depend on `id`, directly or not (what a change of
    /// it rebuilds), by id.
    pub fn dependents(&self, id: ObjectId) -> Vec<ObjectId> {
        let mut seen = BTreeSet::new();
        let mut todo = vec![id];
        while let Some(x) = todo.pop() {
            for u in self.users(x) {
                if u.depends && self.get(u.id).is_some() && seen.insert(u.id) {
                    todo.push(u.id);
                }
            }
        }
        seen.remove(&id);
        seen.into_iter().collect()
    }

    pub fn attrs(&self) -> &Attrs {
        &self.attrs
    }

    pub fn attr(&self, key: &str) -> Option<&serde_json::Value> {
        self.attrs.get(key)
    }

    pub fn variables(&self) -> &Variables {
        &self.variables
    }

    pub(crate) fn variables_arc(&self) -> &Arc<Variables> {
        &self.variables
    }

    pub(crate) fn order_arc(&self) -> &Arc<Vec<ObjectId>> {
        &self.order
    }

    /// What building the whole document depends on, hashed: every object's
    /// content ([`Object::content_hash`], each worked out once a version)
    /// in the order they build, and the bar. Two documents alike in it
    /// build alike, so a result kept under it is still the document's
    /// (a configuration's).
    pub fn fingerprint(&self) -> u128 {
        let mut bytes = Vec::with_capacity(24 * self.order.len() + 16);
        for id in self.order.iter() {
            bytes.extend_from_slice(&id.0.to_le_bytes());
            if let Some(o) = self.get(*id) {
                bytes.extend_from_slice(&o.content_hash().to_le_bytes());
            }
        }
        bytes.extend_from_slice(&self.tip.map_or(0, |t| t.0).to_le_bytes());
        xxhash_rust::xxh3::xxh3_128(&bytes)
    }

    /// How many changes it has seen (each put, reorder, bar move): a
    /// reader tells two states apart by it.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The other documents' results it takes (what it subscribes to).
    pub fn subscriptions(&self) -> BTreeSet<External> {
        self.objects()
            .flat_map(|o| o.data.other_links())
            .filter_map(|l| match l.target {
                Target::External(e) => Some(e),
                Target::Object(_) => None,
            })
            .collect()
    }

    /// What changed from `before` to this document, found by comparing
    /// the two chunk by chunk: a chunk both share costs one pointer
    /// compare, a changed one looks at its 64 slots, each by pointer. What
    /// a rebuild looks at after a change, never the whole document.
    pub fn changed_since(&self, before: &Document<D>) -> Changed {
        let mut ids = vec![];
        for (c, a, b, shared) in self.slots.zip(&before.slots) {
            if shared {
                continue;
            }
            for k in 0..CHUNK {
                let x = a.get(k).and_then(|s| s.object.as_ref());
                let y = b.get(k).and_then(|s| s.object.as_ref());
                let same = match (x, y) {
                    (None, None) => true,
                    (Some(x), Some(y)) => Arc::ptr_eq(x, y),
                    _ => false,
                };
                if !same {
                    ids.push(ObjectId((c * CHUNK + k) as u64 + 1));
                }
            }
        }
        Changed {
            ids,
            order: !Arc::ptr_eq(&self.order, &before.order) && self.order != before.order,
            tip: self.tip != before.tip,
        }
    }

    // ---------------------------------------------------------- mutators
    // The raw ones: `Model` records each as a change.

    pub(crate) fn mint(&mut self) -> ObjectId {
        let id = ObjectId(self.next);
        self.next += 1;
        id
    }

    pub(crate) fn raise_next(&mut self, next: u64) {
        self.next = self.next.max(next);
    }

    /// Puts `value` at `id` (none: takes the object away), keeping the
    /// names and every in-list it changes in step.
    pub(crate) fn put(&mut self, id: ObjectId, value: Option<Arc<Object<D>>>) {
        debug_assert!(id.0 > 0, "ids start at 1");
        self.version += 1;
        let old = self.get(id).cloned();
        if let Some(o) = &value {
            debug_assert_eq!(o.id, id);
            self.next = self.next.max(id.0 + 1);
        }
        // names
        let old_name = old.as_ref().map(|o| o.name.as_str());
        let new_name = value.as_ref().map(|o| o.name.as_str());
        if old_name != new_name {
            let names = Arc::make_mut(&mut self.names);
            if let Some(n) = old_name
                && names.get(n) == Some(&id)
            {
                names.remove(n);
            }
            if let Some(n) = new_name {
                names.insert(n.to_owned(), id);
            }
        }
        match (&old, &value) {
            (None, Some(_)) => self.count += 1,
            (Some(_), None) => self.count -= 1,
            _ => {}
        }
        // in-lists: what it linked before against what it links now
        let same_links = match (&old, &value) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.data == b.data,
            (None, None) => true,
            _ => false,
        };
        if !same_links {
            let (before, after) = (targets(old.as_deref()), targets(value.as_deref()));
            for (t, dep) in &before {
                if !after.contains(&(*t, *dep)) {
                    self.set_user(*t, id, None);
                }
            }
            for (t, dep) in &after {
                if !before.contains(&(*t, *dep)) {
                    self.set_user(*t, id, Some(*dep));
                }
            }
        }
        self.slots.get_mut(id.slot()).object = value;
    }

    /// `user`'s entry in `target`'s in-list set (`Some(depends)`) or taken
    /// out (`None`).
    fn set_user(&mut self, target: ObjectId, user: ObjectId, entry: Option<bool>) {
        if target.0 == 0 {
            return;
        }
        let slot = self.slots.get_mut(target.slot());
        let mut users: Vec<User> = slot.users.as_deref().unwrap_or(&[]).to_vec();
        users.retain(|u| u.id != user);
        if let Some(depends) = entry {
            let at = users.partition_point(|u| u.id < user);
            users.insert(at, User { id: user, depends });
        }
        slot.users = if users.is_empty() {
            None
        } else {
            Some(users.into())
        };
    }

    pub(crate) fn set_order(&mut self, order: Arc<Vec<ObjectId>>) {
        self.version += 1;
        self.order = order;
    }

    pub(crate) fn set_tip_raw(&mut self, tip: Option<ObjectId>) {
        self.version += 1;
        self.tip = tip;
    }

    /// The document with attribute `key` left out: what a file writes where
    /// it keeps that attribute as an entry of its own (an algorithmic part's
    /// script, `script.rb`).
    pub fn without_attr(&self, key: &str) -> Document<D> {
        let mut d = self.clone();
        if d.attrs.contains_key(key) {
            d.set_attr_raw(key, None);
        }
        d
    }

    pub(crate) fn set_attr_raw(&mut self, key: &str, value: Option<serde_json::Value>) {
        self.version += 1;
        let attrs = Arc::make_mut(&mut self.attrs);
        match value {
            Some(v) => {
                attrs.insert(key.to_owned(), v);
            }
            None => {
                attrs.remove(key);
            }
        }
    }

    pub(crate) fn set_variables_raw(&mut self, variables: Arc<Variables>) {
        self.version += 1;
        self.variables = variables;
    }

    // ---------------------------------------------------------- checking

    /// Whether everything that is derived agrees with what it is derived
    /// from, and the timeline with the objects: a reader's check that it
    /// was given a whole state. Says what is wrong first.
    pub fn check(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for id in self.order.iter() {
            if self.get(*id).is_none() {
                return Err(words::the_timeline_names_id_which_is(format!("{id:?}")).to_string());
            }
            if !seen.insert(*id) {
                return Err(words::id_is_twice_in_the_timeline(format!("{id:?}")).to_string());
            }
        }
        if let Some(t) = self.tip
            && !self.order.contains(&t)
        {
            return Err(words::the_bar_is_under_t_which(format!("{t:?}")).to_string());
        }
        let mut count = 0;
        let mut names: HashMap<&str, ObjectId> = HashMap::new();
        let mut users: BTreeMap<ObjectId, Vec<User>> = BTreeMap::new();
        for (slot, s) in self.slots.iter() {
            let Some(o) = &s.object else {
                continue;
            };
            count += 1;
            if o.id.slot() != slot {
                return Err(words::id_sits_in_slot_slot(format!("{:?}", o.id), slot).to_string());
            }
            if o.id.0 >= self.next {
                return Err(
                    words::id_is_not_below_the_next(format!("{:?}", o.id), self.next).to_string(),
                );
            }
            if let Some(other) = names.insert(o.name.as_str(), o.id) {
                return Err(words::other_and_id_are_both_name(
                    format!("{:?}", o.id),
                    &o.name,
                    format!("{other:?}"),
                )
                .to_string());
            }
            for (t, depends) in targets(Some(o)) {
                users.entry(t).or_default().push(User { id: o.id, depends });
            }
        }
        if count != self.count {
            return Err(words::count_objects_counted_count2(count, self.count).to_string());
        }
        if names.len() != self.names.len()
            || names.iter().any(|(n, id)| self.names.get(*n) != Some(id))
        {
            return Err(words::THE_NAMES_INDEX_IS_NOT_THE.text().into());
        }
        for (slot, s) in self.slots.iter() {
            let id = ObjectId(slot as u64 + 1);
            let have = s.users.as_deref().unwrap_or(&[]);
            let want = users.remove(&id).unwrap_or_default();
            if have != want.as_slice() {
                return Err(words::id_s_in_list_is_have(
                    format!("{have:?}"),
                    format!("{id:?}"),
                    format!("{want:?}"),
                )
                .to_string());
            }
        }
        if let Some((id, _)) = users.into_iter().next() {
            return Err(words::id_is_linked_beyond_the_arena(format!("{id:?}")).to_string());
        }
        Ok(())
    }
}

/// The objects of this document an object links to, each once, with
/// whether any of its links to it is a dependency.
fn targets<D: Data>(o: Option<&Object<D>>) -> Vec<(ObjectId, bool)> {
    let mut out: Vec<(ObjectId, bool)> = vec![];
    if let Some(o) = o {
        for l in o.all_links() {
            if let Some(t) = l.object()
                && t.0 > 0
            {
                match out.iter_mut().find(|(x, _)| *x == t) {
                    Some(e) => e.1 |= l.depends(),
                    None => out.push((t, l.depends())),
                }
            }
        }
    }
    out
}

/// The document as a file holds it: its objects by id (the derived
/// indexes are not written; they are derived again when it is read).
#[derive(Serialize)]
#[serde(bound(serialize = "D: Data"))]
struct Written<'a, D: Data> {
    objects: BTreeMap<ObjectId, &'a Object<D>>,
    order: &'a [ObjectId],
    tip: Option<ObjectId>,
    next: u64,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    attrs: &'a Attrs,
    #[serde(skip_serializing_if = "Variables::is_empty")]
    variables: &'a Variables,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "D: Data"))]
struct Read<D: Data> {
    objects: BTreeMap<ObjectId, Object<D>>,
    #[serde(default)]
    order: Vec<ObjectId>,
    #[serde(default)]
    tip: Option<ObjectId>,
    #[serde(default)]
    next: u64,
    #[serde(default)]
    attrs: Attrs,
    #[serde(default)]
    variables: Variables,
}

impl<D: Data> Serialize for Document<D> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Written {
            objects: self.objects().map(|o| (o.id, &**o)).collect(),
            order: &self.order,
            tip: self.tip,
            next: self.next,
            attrs: &self.attrs,
            variables: &self.variables,
        }
        .serialize(s)
    }
}

impl<'de, D: Data> Deserialize<'de> for Document<D> {
    /// A document read: refused when its objects are not filed under their
    /// ids, two share a name, or its timeline names what it does not hold,
    /// never half taken.
    fn deserialize<De: serde::Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
        use serde::de::Error;
        let r = Read::<D>::deserialize(d)?;
        let mut doc = Document::default();
        if r.next > MAX_ID {
            return Err(De::Error::custom(
                words::its_next_id_next_is_not(r.next).to_string(),
            ));
        }
        for (id, o) in r.objects {
            if id.0 > MAX_ID {
                return Err(De::Error::custom(
                    words::object_id_is_not_an_id(id.0).to_string(),
                ));
            }
            if id.0 == 0 || o.id != id {
                return Err(De::Error::custom(
                    words::object_id_is_filed_under_id2(o.id.0, id.0).to_string(),
                ));
            }
            if doc.names.contains_key(&o.name) {
                return Err(De::Error::custom(
                    words::two_objects_are_named_name(&o.name).to_string(),
                ));
            }
            doc.put(id, Some(Arc::new(o)));
        }
        doc.order = Arc::new(r.order);
        doc.tip = r.tip;
        doc.next = doc.next.max(r.next);
        doc.attrs = Arc::new(r.attrs);
        doc.variables = Arc::new(r.variables);
        doc.version = 0;
        doc.check().map_err(De::Error::custom)?;
        Ok(doc)
    }
}
