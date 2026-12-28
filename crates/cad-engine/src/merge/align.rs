//! The three versions in one set of ids, the part's.
//!
//! A document gives its objects ids one after the other, so two branches give
//! their first new feature the same one. The other branch's are read into the
//! part under ids of their own; and as a face or an edge is named after the
//! feature that made it (`cad_topo`), every reference to one that is
//! named otherwise now is found by building the branch both ways and pairing
//! the two results, element by element: the same features make the same shape
//! in the same order, whatever their ids.

use super::assembly::copied;
use super::{notes, refuse, words};
use crate::doc::Doc;
use cad_core::ids::ConfigurationId;
use cad_features::saved_ids::SAVED_IDS;
use cad_features::{Body, Built, Feature, Library, maker_of};
use cad_model::{
    BuildError, Builder, Document, Inputs, Model, Object, ObjectId, Results, Run, ids_written_as,
};
use cad_occt::Cancel;
use cad_protocol::envelope::RpcError;
use cad_topo::NamedShape;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, RwLock};

pub(super) struct Aligned {
    pub base: Document<Feature>,
    pub ours: Document<Feature>,
    pub theirs: Document<Feature>,
    /// The other branch's objects given another id here, by the one they have
    /// there.
    pub given: BTreeMap<ObjectId, ObjectId>,
    /// The labels given to what the other branch added, by its id here.
    pub labels: BTreeMap<ObjectId, String>,
    /// What the common version's file and the other branch's name an object
    /// that goes by another name here, by its id here.
    pub named: [BTreeMap<ObjectId, String>; 2],
    /// The common version's objects have other ids here than in its file.
    pub base_moved: bool,
    /// The configuration the part showed, where the three are compared in
    /// another.
    pub showing: Option<ConfigurationId>,
    /// The other branch's configurations under other ids here than in its
    /// file: theirs, and the one here.
    pub configurations: Vec<(ConfigurationId, ConfigurationId)>,
}

/// The ids objects got as `through`, versions merged one after the other,
/// were, by the id each had before the first.
fn since(doc: &Document<Feature>, through: &[String]) -> BTreeMap<ObjectId, ObjectId> {
    let notes = notes(doc);
    let mut out: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    for version in through {
        let Some(n) = notes.iter().find(|n| n.merged.version == *version) else {
            continue;
        };
        for to in out.values_mut() {
            if let Some(next) = n.ids.get(&to.0) {
                *to = ObjectId(*next);
            }
        }
        for (a, b) in &n.ids {
            out.entry(ObjectId(*a)).or_insert(ObjectId(*b));
        }
    }
    out
}

/// The labels objects were given as `through` were merged, by their ids now.
fn labelled(doc: &Document<Feature>, through: &[String]) -> BTreeMap<ObjectId, String> {
    let notes = notes(doc);
    let mut out: BTreeMap<ObjectId, String> = BTreeMap::new();
    for version in through {
        let Some(n) = notes.iter().find(|n| n.merged.version == *version) else {
            continue;
        };
        out = out
            .into_iter()
            .map(|(id, l)| (n.ids.get(&id.0).map_or(id, |to| ObjectId(*to)), l))
            .collect();
        out.extend(n.labels.iter().map(|(id, l)| (ObjectId(*id), l.clone())));
    }
    out
}

pub(super) fn align(
    ours: &Document<Feature>,
    base: &mut Doc,
    theirs: &mut Doc,
    [through_ours, through_theirs]: [&[String]; 2],
    cancel: &Cancel,
) -> Result<Aligned, RpcError> {
    let mut mine = Model::of(ours.clone());
    same_lists([&mut mine, &mut base.model, &mut theirs.model]);
    let configurations = paired_configurations(&mine, &base.model, &mut theirs.model);
    let showing = same_configuration(&mut mine, &mut base.model, &mut theirs.model);
    same_variables(&mut mine, &mut base.model, &mut theirs.model);

    let to_ours = since(ours, through_ours);
    let to_theirs = since(&theirs.model.doc, through_theirs);
    let here = |id: ObjectId| to_ours.get(&id).copied().unwrap_or(id);
    let there = |id: ObjectId| to_theirs.get(&id).copied().unwrap_or(id);
    let common: BTreeMap<ObjectId, ObjectId> = base
        .model
        .doc
        .objects()
        .map(|o| (there(o.id), here(o.id)))
        .collect();
    let mut next = mine.doc.next_id().0.max(theirs.model.doc.next_id().0);
    let mut given: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    for o in theirs.model.doc.objects().filter(|o| !copied(o)) {
        let to = match common.get(&o.id) {
            Some(to) => *to,
            None => match mine.doc.get(o.id) {
                // added in both, the same: it came to each from a third branch
                Some(x) if x.name == o.name && x.data == o.data => o.id,
                Some(_) => {
                    next += 1;
                    ObjectId(next - 1)
                }
                None => o.id,
            },
        };
        if to != o.id {
            given.insert(o.id, to);
        }
    }
    // a component pattern's copies are the same copy where they are of the same
    // seed and place, whichever branch made each
    let mut paired: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    {
        let place = |doc: &Document<Feature>, o: &Object<Feature>| match &o.data {
            Feature::Component(c) => c.pattern.as_ref().and_then(|p| {
                let id = |n: &str| doc.by_name(n).map(|o| o.id);
                Some((id(p.pattern.as_str())?, id(p.seed.as_str())?, p.index))
            }),
            _ => None,
        };
        let held: BTreeMap<_, ObjectId> = (mine.doc.objects())
            .filter_map(|o| Some((place(&mine.doc, o)?, o.id)))
            .collect();
        for o in theirs.model.doc.objects().filter(|o| copied(o)) {
            let now = |id: ObjectId| {
                let to = common.get(&id).or_else(|| given.get(&id));
                to.copied().unwrap_or(id)
            };
            let same = place(&theirs.model.doc, o)
                .and_then(|(p, s, i)| held.get(&(now(p), now(s), i)).copied());
            let to = match (same, common.get(&o.id)) {
                (Some(to), _) => {
                    paired.insert(o.id, to);
                    to
                }
                (None, Some(to)) => *to,
                (None, None) if mine.doc.get(o.id).is_some() => {
                    next += 1;
                    ObjectId(next - 1)
                }
                (None, None) => o.id,
            };
            if to != o.id {
                given.insert(o.id, to);
            }
        }
    }
    // names of its own for what the other branch added: an object's name is
    // what the engine knows it by, its label what the user does
    let mut names: BTreeMap<ObjectId, (String, String)> = BTreeMap::new();
    let mut taken: BTreeSet<String> = mine.doc.objects().map(|o| o.name.clone()).collect();
    let mut labels: BTreeSet<String> = mine.doc.objects().map(|o| o.label.clone()).collect();
    taken.extend(theirs.model.doc.objects().map(|o| o.name.clone()));
    labels.extend(theirs.model.doc.objects().map(|o| o.label.clone()));
    for id in theirs.model.doc.order() {
        let Some(o) = theirs.model.doc.get(*id) else {
            continue;
        };
        if let Some(x) = paired.get(id).and_then(|to| mine.doc.get(*to)) {
            names.insert(*id, (x.name.clone(), x.label.clone()));
            continue;
        }
        if common.contains_key(id) || (mine.doc.get(*id).is_some() && !given.contains_key(id)) {
            continue;
        }
        let other = |f: &dyn Fn(&Object<Feature>) -> bool| mine.doc.objects().any(|x| f(x));
        let name = if other(&|x| x.name == o.name) {
            named(&o.name, &taken)
        } else {
            o.name.clone()
        };
        // components are called after their part, two of one alike
        let part = matches!(o.data, Feature::Component(_));
        let label = if !part && other(&|x| x.label == o.label) {
            numbered(&o.label, &labels)
        } else {
            o.label.clone()
        };
        taken.insert(name.clone());
        labels.insert(label.clone());
        if name != o.name || label != o.label {
            names.insert(*id, (name, label));
        }
    }
    let mut given_labels: BTreeMap<ObjectId, String> = BTreeMap::new();
    for (id, (_, label)) in &names {
        if theirs.model.doc.get(*id).is_some_and(|o| o.label != *label) {
            given_labels.insert(given.get(id).copied().unwrap_or(*id), label.clone());
        }
    }
    // what all three have goes by the part's name for it, so taking the other
    // branch's never takes a name of its own back with it; and a label an
    // earlier merge gave is nobody's change, the common version's and the
    // other branch's object having it too
    let mut base_names: BTreeMap<ObjectId, (String, String)> = BTreeMap::new();
    let labelled = labelled(ours, through_ours);
    for o in base.model.doc.objects() {
        let at = here(o.id);
        let (name, label) = match mine.doc.get(at) {
            Some(x) => (
                x.name.clone(),
                match labelled.get(&at) {
                    Some(l) if *l == x.label => l.clone(),
                    _ => o.label.clone(),
                },
            ),
            // deleted here, its name another's since
            None if mine.doc.objects().any(|x| x.name == o.name) => {
                let name = named(&o.name, &taken);
                taken.insert(name.clone());
                (name, o.label.clone())
            }
            None => (o.name.clone(), o.label.clone()),
        };
        if let Some(t) = theirs.model.doc.get(there(o.id))
            && !paired.contains_key(&t.id)
        {
            let label = if t.label == o.label {
                label.clone()
            } else {
                t.label.clone()
            };
            if name != t.name || label != t.label {
                names.insert(t.id, (name.clone(), label));
            }
        }
        if name != o.name || label != o.label {
            base_names.insert(o.id, (name, label));
        }
    }
    let base_given: BTreeMap<ObjectId, ObjectId> = to_ours
        .into_iter()
        .filter(|(a, b)| a != b && base.model.doc.get(*a).is_some())
        .collect();
    let was = |doc: &Document<Feature>,
               names: &BTreeMap<ObjectId, (String, String)>,
               given: &BTreeMap<ObjectId, ObjectId>| {
        names
            .iter()
            .filter_map(|(id, (name, _))| {
                let o = doc.get(*id).filter(|o| o.name != *name)?;
                Some((given.get(id).copied().unwrap_or(*id), o.name.clone()))
            })
            .collect()
    };
    let named = [
        was(&base.model.doc, &base_names, &base_given),
        was(&theirs.model.doc, &names, &given),
    ];
    let base = renumbered(base, &base_given, &base_names, cancel)?;
    let theirs = renumbered(theirs, &given, &names, cancel)?;
    Ok(Aligned {
        base,
        ours: mine.doc,
        theirs,
        given,
        labels: given_labels,
        named,
        base_moved: !base_given.is_empty(),
        showing,
        configurations,
    })
}

/// `name` with a number no other has, as the engine names what it makes.
fn named(name: &str, taken: &BTreeSet<String>) -> String {
    (1..)
        .map(|n| format!("{name}{n:03}"))
        .find(|n| !taken.contains(n))
        .expect("a name not taken")
}

/// `label` with the next number no other has: Fillet3 where there is a
/// Fillet2, Rib 2 for a second Rib.
fn numbered(label: &str, labels: &BTreeSet<String>) -> String {
    let word = label.trim_end_matches(|c: char| c.is_ascii_digit());
    let apart = if word.len() == label.len() { " " } else { "" };
    let from = label[word.len()..].parse::<u32>().unwrap_or(1);
    (from.saturating_add(1)..)
        .map(|n| format!("{word}{apart}{n}"))
        .find(|l| !labels.contains(l))
        .expect("a label not taken")
}

/// Gives a part of one configuration a list of it where another of the three
/// has several, what is suppressed in it left out of it, as the model does as
/// a second is made (`Model::add_configuration`): so a feature suppressed in
/// one branch is the same thing to the other.
fn same_lists(all: [&mut Model<Feature>; 3]) {
    let of = |m: &Model<Feature>| m.configurations().list.first().map(|c| c.id);
    let Some(first) = all.iter().filter_map(|m| of(m)).min() else {
        return;
    };
    if !all.iter().any(|m| m.configurations().many()) {
        return;
    }
    for m in all {
        if m.configurations().many() {
            continue;
        }
        let mut vars = m.doc.variables().clone();
        let suppressed: Vec<ObjectId> = m
            .doc
            .objects()
            .filter(|o| o.suppressed)
            .map(|o| o.id)
            .collect();
        let list = &mut vars.configurations;
        let mut one =
            list.list
                .first()
                .map(|c| (**c).clone())
                .unwrap_or_else(|| cad_model::Configuration {
                    id: first,
                    name: cad_model::DEFAULT_NAME.into(),
                    ..Default::default()
                });
        one.left_out.extend(suppressed.iter().copied());
        list.default = one.id;
        list.showing = one.id;
        list.next = list.next.max(one.id.0 + 1);
        list.list = vec![Arc::new(one)];
        m.outside(|m| {
            m.set_variables(vars);
            for id in suppressed {
                let _ = m.set(id, |o| {
                    o.suppressed = false;
                    o.left_out = true;
                });
            }
        });
    }
}

/// The other branch's new configurations under ids the part's own have not:
/// one of the same name is the same configuration, made in both. Answers the
/// ids given, each after the one it had.
fn paired_configurations(
    ours: &Model<Feature>,
    base: &Model<Feature>,
    theirs: &mut Model<Feature>,
) -> Vec<(ConfigurationId, ConfigurationId)> {
    let mut vars = theirs.doc.variables().clone();
    let mine = ours.configurations();
    let list = &mut vars.configurations;
    let mut next = mine.next.max(list.next);
    let mut given: Vec<(ConfigurationId, ConfigurationId)> = vec![];
    for c in &mut list.list {
        if base.configurations().get(c.id).is_some() {
            continue;
        }
        let same = mine.list.iter().find(|x| {
            base.configurations().get(x.id).is_none()
                && x.name.to_lowercase() == c.name.to_lowercase()
        });
        let to = match same {
            Some(x) => x.id,
            None if mine.get(c.id).is_some() => {
                next += 1;
                ConfigurationId(next - 1)
            }
            None => c.id,
        };
        if to != c.id {
            given.push((c.id, to));
            Arc::make_mut(c).id = to;
        }
    }
    if given.is_empty() {
        return given;
    }
    list.next = next;
    let now = |id: ConfigurationId| given.iter().find(|(a, _)| *a == id).map_or(id, |(_, b)| *b);
    list.default = now(list.default);
    list.showing = now(list.showing);
    theirs.outside(|m| m.set_variables(vars));
    given
}

/// Shows the same configuration in the three: a part is always the one it
/// shows, so two showing different ones differ in every value that varies.
/// Answers the one the part showed where it is another.
fn same_configuration(
    ours: &mut Model<Feature>,
    base: &mut Model<Feature>,
    theirs: &mut Model<Feature>,
) -> Option<ConfigurationId> {
    let has = |m: &Model<Feature>, id| {
        let all = m.configurations();
        all.is_empty() || all.get(id).is_some()
    };
    let showing = ours.configurations().showing;
    let all: Vec<ConfigurationId> = std::iter::once(showing)
        .chain(ours.configurations().list.iter().map(|c| c.id))
        .collect();
    let id = all
        .into_iter()
        .find(|id| has(base, *id) && has(theirs, *id))?;
    for m in [&mut *ours, base, theirs] {
        if !m.configurations().is_empty() {
            m.outside(|m| {
                let _ = m.show_configuration(id);
                crate::assembly::apply_uses(m);
            });
        }
    }
    (id != showing).then_some(showing)
}

/// Gives a variable renamed in one of the three the same name in the others,
/// so a rename in one branch is no other variable to the other.
fn same_variables(
    ours: &mut Model<Feature>,
    base: &mut Model<Feature>,
    theirs: &mut Model<Feature>,
) {
    let renames = |m: &Model<Feature>, base: &Model<Feature>| -> Vec<(String, String)> {
        let (vars, was) = (m.doc.variables(), base.doc.variables());
        was.list
            .iter()
            .filter(|v| vars.get(&v.name).is_none())
            .filter_map(|v| {
                let now = vars.renamed.get(&v.name)?;
                vars.get(now)?;
                Some((v.name.clone(), now.clone()))
            })
            .collect()
    };
    for (from, to) in renames(ours, base) {
        for m in [&mut *base, &mut *theirs] {
            // one the other branch named otherwise takes the part's name
            let now = match m.doc.variables().get(&from) {
                Some(_) => from.clone(),
                None => match m.doc.variables().renamed.get(&from) {
                    Some(n) => n.clone(),
                    None => continue,
                },
            };
            let _ = m.outside(|m| m.rename_variable(&now, &to));
        }
    }
    for (from, to) in renames(theirs, base) {
        for m in [&mut *base, &mut *ours] {
            let _ = m.outside(|m| m.rename_variable(&from, &to));
        }
    }
}

/// `d`'s document with the objects of `given` under those ids and the names
/// of `names`, every reference among them to what they make following.
fn renumbered(
    d: &mut Doc,
    given: &BTreeMap<ObjectId, ObjectId>,
    names: &BTreeMap<ObjectId, (String, String)>,
    cancel: &Cancel,
) -> Result<Document<Feature>, RpcError> {
    if given.is_empty() && names.is_empty() {
        return Ok(d.model.doc.clone());
    }
    let mut read = Read {
        ids: Arc::new(given.iter().map(|(a, b)| (*a, *b)).collect()),
        ..Read::default()
    };
    let assembly = d.assembly.is_some();
    // what an assembly's objects make is their parts', whatever their ids are
    if !given.is_empty() && !assembly {
        // both ways: as it is, then under its new ids, each feature's
        // references read as it comes to it
        d.rebuild(cancel);
        let doc = read.document(&d.model.doc, names)?;
        let mut results: Results<Built> = Results::default();
        for (id, b) in &d.results.built {
            if let Ok(built) = &b.result
                && !given.contains_key(id)
            {
                results.insert(*id, b.fingerprint, built.clone());
            }
        }
        let mut library = Library::after(cancel.clone(), &results);
        library.imports = d.imports.clone();
        let renaming = Renaming {
            library,
            was: &d.results,
            there: given.iter().map(|(a, b)| (*b, *a)).collect(),
            given,
            read: RwLock::default(),
        };
        let stopped = || cancel.is_cancelled();
        let mut go = || {
            cad_model::run(
                &doc,
                &renaming,
                &mut results,
                &Run {
                    cancelled: &stopped,
                    ..Run::default()
                },
            )
        };
        match &d.pool {
            Some(pool) => pool.install(&mut go),
            None => go(),
        };
        let found = renaming
            .read
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let ids = Arc::make_mut(&mut read.ids);
        ids.extend(found.ids.iter().map(|(a, b)| (*a, *b)));
        read.elements = found.elements;
        read.pieces = found.pieces;
    }
    let doc = read.document(&d.model.doc, names)?;
    if !assembly {
        return Ok(doc);
    }
    // its objects name each other
    let now: HashMap<String, String> = names
        .iter()
        .filter_map(|(id, (name, _))| {
            let was = &d.model.doc.get(*id)?.name;
            (was != name).then(|| (was.clone(), name.clone()))
        })
        .collect();
    let ids: Vec<ObjectId> = doc.objects().map(|o| o.id).collect();
    let mut m = Model::of(doc);
    m.outside(|m| {
        for id in ids {
            let _ = m.set(id, |o| super::assembly::rename(&mut o.data, &now));
        }
    });
    Ok(m.doc)
}

/// What a value is read as: ids and elements' names by what they were.
#[derive(Default)]
struct Read {
    ids: cad_model::WrittenAs,
    elements: HashMap<String, String>,
    /// The [`SAVED_IDS`] of each object that keeps its pieces by other ids
    /// than before, by its new id; none where it needs none any more.
    pieces: BTreeMap<ObjectId, Option<Value>>,
}

impl Read {
    fn value(&self, of: &impl serde::Serialize) -> Result<Value, serde_json::Error> {
        let mut v = ids_written_as(self.ids.clone(), || serde_json::to_value(of))?;
        self.rename(&mut v);
        Ok(v)
    }

    /// Every element named in `v`, by its new name.
    fn rename(&self, v: &mut Value) {
        match v {
            Value::String(s) => {
                if let Some(to) = self.elements.get(s) {
                    s.clone_from(to);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.rename(x)),
            Value::Object(m) => m.values_mut().for_each(|x| self.rename(x)),
            _ => {}
        }
    }

    fn document(
        &self,
        doc: &Document<Feature>,
        names: &BTreeMap<ObjectId, (String, String)>,
    ) -> Result<Document<Feature>, RpcError> {
        let failed =
            |e: serde_json::Error| refuse(words::the_branch_could_not_be_read(e.to_string()));
        let mut v = self.value(doc).map_err(failed)?;
        for (id, (name, label)) in names {
            let at = self.ids.get(id).unwrap_or(id).0.to_string();
            if let Some(o) = v
                .get_mut("objects")
                .and_then(|o| o.get_mut(&at))
                .and_then(Value::as_object_mut)
            {
                o.insert("name".into(), name.clone().into());
                o.insert("label".into(), label.clone().into());
            }
        }
        for (id, table) in &self.pieces {
            let Some(o) = v
                .get_mut("objects")
                .and_then(|o| o.get_mut(id.0.to_string()))
                .and_then(Value::as_object_mut)
            else {
                continue;
            };
            let attrs = o
                .entry("attrs")
                .or_insert_with(|| Value::Object(serde_json::Map::default()));
            if let Value::Object(attrs) = attrs {
                match table {
                    Some(t) => attrs.insert(SAVED_IDS.into(), t.clone()),
                    None => attrs.remove(SAVED_IDS),
                };
            }
        }
        // what the user gave a body is kept under the body's id
        if let Some(Value::Object(attrs)) = v.get_mut("attrs") {
            *attrs = std::mem::take(attrs)
                .into_iter()
                .map(|(k, v)| (self.body_key(&k).unwrap_or(k), v))
                .collect();
        }
        serde_json::from_value(v).map_err(failed)
    }

    fn body_key(&self, key: &str) -> Option<String> {
        let id = key.strip_prefix(crate::bodies::PREFIX)?.parse().ok()?;
        let to = self.ids.get(&ObjectId(id))?;
        Some(format!("{}{}", crate::bodies::PREFIX, to.0))
    }
}

/// Builds a document under new ids, each feature's references read from what
/// the features before it came to under both.
struct Renaming<'a> {
    library: Library,
    was: &'a Results<Built>,
    /// Each renumbered object's id in `was`, and its new one by that.
    there: HashMap<ObjectId, ObjectId>,
    given: &'a BTreeMap<ObjectId, ObjectId>,
    read: RwLock<Read>,
}

impl Builder<Feature> for Renaming<'_> {
    type Output = Built;

    fn without(
        &self,
        doc: &Document<Feature>,
        object: &Object<Feature>,
        inputs: &Inputs<'_, Built>,
    ) -> Option<Arc<Built>> {
        self.library.without(doc, object, inputs)
    }

    fn build(
        &self,
        doc: &Document<Feature>,
        object: &Object<Feature>,
        inputs: &Inputs<'_, Built>,
    ) -> Result<Built, BuildError> {
        let mut object = object.clone();
        {
            let read = self
                .read
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Ok(data) = read
                .value(&object.data)
                .and_then(serde_json::from_value::<Feature>)
            {
                object.data = data;
            }
        }
        let there = self.there.get(&object.id).copied().unwrap_or(object.id);
        let Some(was) = self.was.ok(there) else {
            return self.library.build(doc, &object, inputs);
        };
        // the pieces a feature leaves of a body are told by ids that are
        // others now, so they may come in another order, and another of them
        // be the body: each is given back what it was
        let kept = object.attrs.remove(SAVED_IDS);
        let mut built = self.library.build(doc, &object, inputs)?;
        let pieces = self.pieces(&object, there, was, &built);
        if let Some(table) = &pieces {
            object.attrs.insert(SAVED_IDS.into(), table.clone());
            built = self.library.build(doc, &object, inputs)?;
        }
        if pieces != kept {
            self.read
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .pieces
                .insert(object.id, pieces);
        }
        self.pair(was, &built);
        Ok(built)
    }
}

/// What tells a body's shape from another's of the same build: how many
/// faces, edges and corners it has, and the box round it.
fn shape_of(b: &Body) -> ([usize; 3], [f64; 6]) {
    let t = &b.shape.topology;
    let mut round = [f64::INFINITY; 6];
    for f in &t.faces {
        for k in 0..3 {
            round[k] = round[k].min(f.low[k]);
            round[k + 3] = round[k + 3].min(-f.high[k]);
        }
    }
    ([t.faces.len(), t.edges.len(), t.vertices.len()], round)
}

impl Renaming<'_> {
    /// The [`SAVED_IDS`] by which each body `object` left is the one it was in
    /// `was`, built there as `there`: which is which told by their shapes, the
    /// same in both. None where they are so without it.
    fn pieces(
        &self,
        object: &Object<Feature>,
        there: ObjectId,
        was: &Built,
        now: &Built,
    ) -> Option<Value> {
        let left = |all: &Built, by: ObjectId| -> Vec<Body> {
            let all = all.bodies().into_iter().flat_map(|b| b.iter());
            all.filter(|b| b.changed_by == by).cloned().collect()
        };
        let (was, now) = (left(was, there), left(now, object.id));
        if was.len() != now.len() {
            return None;
        }
        let shapes: Vec<_> = now.iter().map(shape_of).collect();
        let mut free: Vec<bool> = vec![true; now.len()];
        let mut is: Vec<usize> = Vec::with_capacity(was.len());
        for (i, b) in was.iter().enumerate() {
            let (counts, round) = shape_of(b);
            let off = |j: usize| -> f64 {
                let other = &shapes[j].1;
                (0..6).map(|k| (round[k] - other[k]).abs()).sum()
            };
            let j = (0..now.len())
                .filter(|j| free[*j] && shapes[*j].0 == counts)
                .min_by(|a, b| {
                    off(*a)
                        .total_cmp(&off(*b))
                        .then(a.abs_diff(i).cmp(&b.abs_diff(i)))
                })?;
            free[j] = false;
            is.push(j);
        }
        // what each is to be called: a body there before as it is called now,
        // one made here by any of the ids it makes that no other has
        let to: Vec<Option<ObjectId>> = {
            let read = self
                .read
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            was.iter()
                .map(|b| {
                    let known = read.ids.get(&b.id).or_else(|| self.given.get(&b.id));
                    let as_it_is = maker_of(b.id) != there || there == object.id;
                    known.copied().or_else(|| as_it_is.then_some(b.id))
                })
                .collect()
        };
        let mut used: BTreeSet<ObjectId> = to.iter().flatten().copied().collect();
        let mut out: Vec<(ObjectId, ObjectId)> = vec![];
        for (j, to) in is.iter().zip(to) {
            let id = match to {
                Some(id) => id,
                None => {
                    let own = std::iter::once(now[*j].id).chain(now.iter().map(|b| b.id));
                    let id = { own }.find(|id| !used.contains(id))?;
                    used.insert(id);
                    id
                }
            };
            out.push((now[*j].id, id));
        }
        let same = out.iter().all(|(a, b)| a == b) && is.is_sorted();
        (!same).then(|| {
            out.iter()
                .map(|(now, was)| serde_json::json!([now.0, was.0]))
                .collect()
        })
    }

    /// Notes what each body and element of `was` is called in `now`.
    fn pair(&self, was: &Built, now: &Built) {
        let mut read = self
            .read
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut shapes: Vec<(&NamedShape, &NamedShape)> = vec![];
        if let (Some(a), Some(b)) = (was.wires(), now.wires()) {
            shapes.push((a, b));
        }
        if let (Some(a), Some(b)) = (was.bodies(), now.bodies())
            && a.len() == b.len()
        {
            for (x, y) in a.iter().zip(b.iter()) {
                if x.id != y.id {
                    Arc::make_mut(&mut read.ids).insert(x.id, y.id);
                }
                shapes.push((&x.shape, &y.shape));
            }
        }
        for (a, b) in shapes {
            for (x, y) in [
                (&a.faces, &b.faces),
                (&a.edges, &b.edges),
                (&a.vertices, &b.vertices),
            ] {
                if x.len() != y.len() {
                    continue;
                }
                for (x, y) in x.iter().zip(y.iter()) {
                    if x.id != y.id {
                        read.elements.insert(x.id.hex(), y.id.hex());
                    }
                }
            }
        }
    }
}
