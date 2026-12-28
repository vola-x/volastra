//! Configurations: a flat list per document, one the
//! default, one showing.
//!
//! One rule: only what a configuration's row holds varies. A variable
//! that varies has a text in every configuration ([`Configuration::
//! values`]); an object is in every configuration unless one leaves it out
//! ([`Configuration::left_out`]). Nothing is nested or derived from
//! another.
//!
//! **The document is always the configuration showing.** Its variables'
//! texts are that configuration's, its bound fields what they come to
//! there, and each object's [`Object::left_out`] that configuration's
//! tick. Showing another ([`Model::show_configuration`]) sets those and
//! nothing else, so everything that reads a document (the rebuild, a
//! save, the tree, a field's value) needs to know nothing of
//! configurations, and a change to a configuration that is not showing
//! changes no object: nothing rebuilds for it. Another configuration is
//! built by showing it in a copy of the document, which costs a pointer
//! per 64 objects ([`crate::Document`]).
//!
//! They are kept with the variables ([`Variables::configurations`]), so a
//! change to them is an undo step, journaled and saved, as a variable's
//! is, and a rename or delete of a variable keeps them in step in the one
//! change. Each configuration is behind an `Arc`: a change to one of ten
//! thousand copies ten thousand pointers, never their values.

use crate::history::Model;
use crate::object::{Data, ObjectId};
use crate::variables::{Followed, Variables, check};
use cad_core::expr;
pub use cad_core::ids::ConfigurationId;
use cad_words::model::configurations as words;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What a document with no list calls its one configuration, once it has
/// a second.
pub const DEFAULT_NAME: &str = "Default";

/// One configuration: its name and what differs in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Configuration {
    pub id: ConfigurationId,
    pub name: String,
    /// The text here of each variable that varies. Every configuration
    /// holds the same names: a variable varies in all or in none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
    /// The objects left out here. An id whose object is gone stays (ids
    /// are never given twice, and an undo may bring the object back).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub left_out: BTreeSet<ObjectId>,
    /// The material here of each body whose material varies, by the
    /// body's lasting id (none: no material). Never its finish, which is
    /// a display state's and shows whatever the material. Every
    /// configuration holds the same bodies: it varies in all or in none.
    /// What a material is is its user's (the engine keeps each body's
    /// own, and sets it as a configuration shows). A body whose feature is
    /// deleted leaves it ([`Model::forget_bodies`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub materials: BTreeMap<ObjectId, Option<String>>,
    /// An assembly's: the configuration of its part each component whose
    /// choice varies uses here, by the component (none: the part's
    /// default). Every configuration holds the same components. What a
    /// component is is its user's (the engine gives each its own as a
    /// configuration shows).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub uses: BTreeMap<ObjectId, Option<ConfigurationId>>,
    /// The properties this configuration has of its own, by key (any the
    /// document defines, [`crate::Variables::properties`], and the
    /// protocol's `title`), each as its kind keeps it; one it lacks is the
    /// document's. Nothing is built from them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
    /// The part number and description this configuration gives a body of
    /// its own, by the body's lasting id: over the body's
    /// own rule and the part's ([`crate::BodyNumbers`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bodies: BTreeMap<ObjectId, crate::BodyText>,
    /// Made to show something (the boat's Cutaway), not a product: it needs no part number of its
    /// own, and only drawings and an assembly's own display-only
    /// configurations use it. Never the default, which a new use shows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub display_only: bool,
}

/// A document's configurations in the user's order. An empty list is a
/// document with one configuration and nothing said about it: what every
/// document is until a second is made.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Configurations {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<Arc<Configuration>>,
    /// The one a new use shows (an assembly's new component, a thumbnail).
    #[serde(default)]
    pub default: ConfigurationId,
    /// The one the document is now.
    #[serde(default)]
    pub showing: ConfigurationId,
    /// The next id to give.
    #[serde(default)]
    pub next: u64,
}

impl Configurations {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn get(&self, id: ConfigurationId) -> Option<&Configuration> {
        self.list.iter().find(|c| c.id == id).map(|c| &**c)
    }

    fn get_mut(&mut self, id: ConfigurationId) -> Option<&mut Configuration> {
        self.list.iter_mut().find(|c| c.id == id).map(Arc::make_mut)
    }

    /// The configuration the document is now (none: it has no list).
    pub fn showing(&self) -> Option<&Configuration> {
        self.get(self.showing)
    }

    /// Whether variable `name` has a text per configuration.
    pub fn varies(&self, name: &str) -> bool {
        self.list
            .first()
            .is_some_and(|c| c.values.contains_key(name))
    }

    /// Whether body `body`'s material is said per configuration.
    pub fn material_varies(&self, body: ObjectId) -> bool {
        self.list
            .first()
            .is_some_and(|c| c.materials.contains_key(&body))
    }

    /// Whether anything can vary: there is more than one configuration.
    pub fn many(&self) -> bool {
        self.list.len() > 1
    }

    fn named(&self, name: &str) -> Option<&Configuration> {
        let lower = name.to_lowercase();
        self.list
            .iter()
            .find(|c| c.name.to_lowercase() == lower)
            .map(|c| &**c)
    }
}

impl Variables {
    /// The variables as configuration `id` has them: each that varies with
    /// its text there (none: no such configuration).
    pub fn in_configuration(&self, id: ConfigurationId) -> Option<Variables> {
        let c = self.configurations.get(id)?;
        let mut out = self.clone();
        for v in &mut out.list {
            if let Some(t) = c.values.get(&v.name) {
                v.text = t.clone();
            }
        }
        out.configurations.showing = id;
        Some(out)
    }
}

/// Why a change to the configurations is refused, in the app's words.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ConfigurationError(pub cad_words::Text);

fn refused<T>(why: impl Into<cad_words::Text>) -> Result<T, ConfigurationError> {
    Err(ConfigurationError(why.into()))
}

const GONE: cad_words::Msg = words::THAT_CONFIGURATION_IS_NO_LONGER_IN;
pub use cad_core::document::DEFAULT_NOT_DISPLAY;

/// A configuration's name as it is kept: trimmed, not empty, no other's.
fn name_for(
    all: &Configurations,
    name: &str,
    of: Option<ConfigurationId>,
) -> Result<String, ConfigurationError> {
    let name = name.trim();
    if name.is_empty() {
        return refused(words::A_CONFIGURATION_NEEDS_A_NAME);
    }
    match all.named(name) {
        Some(c) if Some(c.id) != of => {
            refused(words::another_configuration_is_called_name(&c.name))
        }
        _ => Ok(name.to_owned()),
    }
}

impl<D: Data> Model<D> {
    pub fn configurations(&self) -> &Configurations {
        &self.doc.variables().configurations
    }

    /// Makes a configuration called `name`, a copy of the one showing, and
    /// shows it: the same in everything, so nothing rebuilds. The first
    /// made names the document's one configuration too ([`DEFAULT_NAME`]),
    /// which stays the default.
    pub fn add_configuration(&mut self, name: &str) -> Result<ConfigurationId, ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        let all = &mut vars.configurations;
        if all.list.is_empty() {
            let first = ConfigurationId(all.next.max(1));
            all.next = first.0 + 1;
            all.list.push(Arc::new(Configuration {
                id: first,
                name: DEFAULT_NAME.into(),
                ..Default::default()
            }));
            all.default = first;
            all.showing = first;
        }
        let name = name_for(all, name, None)?;
        let id = ConfigurationId(all.next.max(1));
        all.next = id.0 + 1;
        let first = !self.doc.variables().configurations.many();
        // the second made: what is suppressed is suppressed in the one there
        // was (Suppress is always the configuration showing's), so the copy
        // has it too, and Unsuppress in one leaves the other as it is; the
        // reverse of deleting down to one
        let suppressed: Vec<ObjectId> = if first {
            self.doc
                .order()
                .iter()
                .copied()
                .filter(|o| self.doc.get(*o).is_some_and(|x| x.suppressed))
                .collect()
        } else {
            vec![]
        };
        if let Some(c) = all.get_mut(all.showing) {
            c.left_out.extend(suppressed.iter().copied());
        }
        let mut copy = all.showing().cloned().unwrap_or_default();
        copy.id = id;
        copy.name = name;
        all.list.push(Arc::new(copy));
        all.showing = id;
        self.set_variables(vars);
        for o in suppressed {
            let _ = self.set(o, |x| {
                x.suppressed = false;
                x.left_out = true;
            });
        }
        // the second made: each bound object as it is now is what its
        // fields are worked out from in every configuration
        if first {
            self.adopt_bases(true);
        }
        Ok(id)
    }

    /// Where there is one configuration, makes a second beside it, a copy of it
    /// named by number, so that something can vary; the one there was still
    /// shows. What it made, if anything.
    pub fn second_configuration(&mut self) -> Result<Option<ConfigurationId>, ConfigurationError> {
        let all = self.configurations();
        if all.many() {
            return Ok(None);
        }
        let name = (2..)
            .map(|n| format!("Configuration {n}"))
            .find(|n| all.named(n).is_none())
            .unwrap_or_default();
        let made = self.add_configuration(&name)?;
        let mut vars = self.doc.variables().clone();
        let all = &mut vars.configurations;
        // both are the same in everything, so nothing else changes with it
        if let Some(first) = all.list.iter().map(|c| c.id).find(|id| *id != made) {
            all.showing = first;
        }
        self.set_variables(vars);
        Ok(Some(made))
    }

    /// Suppress (`on`) or Unsuppress, always in the configuration showing: with one
    /// configuration, each object's own flag, which is that configuration's;
    /// with more, left out of the one showing or put back there. One whose
    /// own flag is set there (from before this rule, or the Terminal's) is
    /// put back here alone: the flag cleared, and left out of every other
    /// configuration, as it was.
    pub fn suppress_here(
        &mut self,
        objects: &[ObjectId],
        on: bool,
    ) -> Result<(), ConfigurationError> {
        let all = self.configurations();
        if !all.many() {
            for o in objects {
                self.set(*o, |x| x.suppressed = on)
                    .map_err(|e| ConfigurationError(e.text()))?;
            }
            return Ok(());
        }
        let showing = all.showing;
        if !on {
            let own: Vec<ObjectId> = objects
                .iter()
                .copied()
                .filter(|o| self.doc.get(*o).is_some_and(|x| x.suppressed))
                .collect();
            if !own.is_empty() {
                let others: Vec<ConfigurationId> = all
                    .list
                    .iter()
                    .map(|c| c.id)
                    .filter(|i| *i != showing)
                    .collect();
                for id in others {
                    self.leave_out(id, &own, true)?;
                }
                for o in &own {
                    self.set(*o, |x| x.suppressed = false)
                        .map_err(|e| ConfigurationError(e.text()))?;
                }
            }
        }
        self.leave_out(showing, objects, on)?;
        Ok(())
    }

    pub fn rename_configuration(
        &mut self,
        id: ConfigurationId,
        name: &str,
    ) -> Result<(), ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        let name = name_for(&vars.configurations, name, Some(id))?;
        match vars.configurations.get_mut(id) {
            Some(c) => c.name = name,
            None => return refused(GONE),
        }
        self.set_variables(vars);
        Ok(())
    }

    /// Makes `id` the default: what a new use of the document shows.
    pub fn set_default_configuration(
        &mut self,
        id: ConfigurationId,
    ) -> Result<(), ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        match vars.configurations.get(id) {
            None => return refused(GONE),
            Some(c) if c.display_only => return refused(DEFAULT_NOT_DISPLAY),
            Some(_) => {}
        }
        vars.configurations.default = id;
        self.set_variables(vars);
        Ok(())
    }

    /// Marks `id` display only, or a product again.
    /// The default never is.
    pub fn set_configuration_display_only(
        &mut self,
        id: ConfigurationId,
        display_only: bool,
    ) -> Result<(), ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        if display_only && vars.configurations.default == id {
            return refused(DEFAULT_NOT_DISPLAY);
        }
        match vars.configurations.get_mut(id) {
            Some(c) => c.display_only = display_only,
            None => return refused(GONE),
        }
        self.set_variables(vars);
        Ok(())
    }

    /// Moves `id` to place `to` of the list.
    pub fn move_configuration(
        &mut self,
        id: ConfigurationId,
        to: usize,
    ) -> Result<(), ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        let list = &mut vars.configurations.list;
        let Some(from) = list.iter().position(|c| c.id == id) else {
            return refused(GONE);
        };
        let c = list.remove(from);
        list.insert(to.min(list.len()), c);
        self.set_variables(vars);
        Ok(())
    }

    /// Deletes a configuration; the default never (as a display state's
    /// default). Showing, the default shows in its place. Down to one,
    /// nothing varies any more: the variables keep the texts they have,
    /// and what the last configuration leaves out is suppressed, which is
    /// what leaving out of the only configuration is.
    pub fn delete_configuration(
        &mut self,
        id: ConfigurationId,
    ) -> Result<Followed, ConfigurationError> {
        let all = self.configurations();
        if all.get(id).is_none() {
            return refused(GONE);
        }
        if all.default == id {
            return refused(words::THE_DEFAULT_CONFIGURATION_CANNOT_BE_DELETED);
        }
        let default = all.default;
        let followed = if all.showing == id {
            self.show_configuration(default)?
        } else {
            Followed::default()
        };
        let mut vars = self.doc.variables().clone();
        vars.configurations.list.retain(|c| c.id != id);
        let mut suppress = vec![];
        if let [last] = vars.configurations.list.as_mut_slice() {
            let last = Arc::make_mut(last);
            last.values.clear();
            last.materials.clear();
            last.uses.clear();
            crate::properties::last_one(&mut vars.properties, last);
            suppress = std::mem::take(&mut last.left_out).into_iter().collect();
        }
        self.set_variables(vars);
        for o in suppress {
            if self.doc.get(o).is_some() {
                let _ = self.set(o, |x| {
                    x.left_out = false;
                    x.suppressed = true;
                });
            }
        }
        Ok(followed)
    }

    /// Shows configuration `id`: the document becomes it. The variables
    /// that vary take their texts there, every bound field follows, and
    /// each object is left out or in as it says. What changed is what a
    /// rebuild builds; what the two configurations share is not touched.
    pub fn show_configuration(
        &mut self,
        id: ConfigurationId,
    ) -> Result<Followed, ConfigurationError> {
        let was = self.configurations().showing;
        if was == id {
            return Ok(Followed::default());
        }
        let Some(vars) = self.doc.variables().in_configuration(id) else {
            return refused(GONE);
        };
        let all = &vars.configurations;
        // the objects whose tick differs between the two
        let none = BTreeSet::new();
        let before = all.get(was).map_or(&none, |c| &c.left_out);
        let after = all.get(id).map_or(&none, |c| &c.left_out);
        let ticks: Vec<(ObjectId, bool)> = before
            .symmetric_difference(after)
            .map(|o| (*o, after.contains(o)))
            .collect();
        self.set_variables(vars);
        let mut out = Followed::default();
        for (o, left_out) in ticks {
            if self.doc.get(o).is_some_and(|x| x.left_out != left_out) {
                let _ = self.set(o, |x| x.left_out = left_out);
                out.changed.push(o);
            }
        }
        let followed = self.follow_variables();
        for o in followed.changed {
            if !out.changed.contains(&o) {
                out.changed.push(o);
            }
        }
        out.failed = followed.failed;
        Ok(out)
    }

    /// The document as configuration `id` is before it is built (none:
    /// the one showing): a copy with that configuration's texts, every
    /// bound field at what it comes to there and nothing failing yet, and
    /// its objects left out. Costs a pointer per 64 objects and the bound
    /// fields; builds nothing. Its [`Document::fingerprint`] says whether
    /// a result kept for the configuration is still its.
    pub fn configuration_fresh(&self, id: Option<ConfigurationId>) -> Option<crate::Document<D>> {
        let mut copy = Model::of(self.doc.clone());
        if let Some(id) = id {
            copy.show_configuration(id).ok()?;
        }
        copy.follow_variables();
        Some(copy.doc)
    }

    /// Makes variable `name` vary (every configuration takes the text it
    /// has now) or the same in every configuration again (it keeps the
    /// text of the one showing).
    pub fn vary_variable(&mut self, name: &str, varies: bool) -> Result<(), ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        let Some(text) = vars.text(name).map(str::to_owned) else {
            return refused(words::no_variable_is_called_name(name));
        };
        if varies && !vars.configurations.many() {
            return refused(words::name_can_vary_once_there_is(name));
        }
        if vars.configurations.varies(name) == varies {
            return Ok(());
        }
        for c in &mut vars.configurations.list {
            let c = Arc::make_mut(c);
            if varies {
                c.values.insert(name.to_owned(), text.clone());
            } else {
                c.values.remove(name);
            }
        }
        self.set_variables(vars);
        Ok(())
    }

    /// Sets what variable `name` is in configuration `id`, making it vary
    /// if it did not. Refused as a variable's text is ([`Model::
    /// set_variable`]), read with that configuration's other texts. In the
    /// configuration showing, every bound field follows; in another,
    /// nothing in the document changes but the table.
    pub fn set_configuration_value(
        &mut self,
        id: ConfigurationId,
        name: &str,
        text: &str,
    ) -> Result<Followed, ConfigurationError> {
        self.vary_variable(name, true)?;
        let mut vars = self.doc.variables().clone();
        let Some(there) = vars.in_configuration(id) else {
            return refused(GONE);
        };
        let text = text.trim();
        check(&there, name, text).map_err(|e| ConfigurationError(e.0))?;
        if let Some(c) = vars.configurations.get_mut(id) {
            c.values.insert(name.to_owned(), text.to_owned());
        }
        let showing = vars.configurations.showing == id;
        if showing && let Some(v) = vars.list.iter_mut().find(|v| v.name == name) {
            v.text = text.to_owned();
        }
        self.set_variables(vars);
        Ok(if showing {
            self.follow_variables()
        } else {
            Followed::default()
        })
    }

    /// Makes body `body`'s material vary (every configuration takes
    /// `now`, the one it has) or the same in every configuration again
    /// (the body keeps the one showing).
    pub fn vary_material(
        &mut self,
        body: ObjectId,
        now: Option<&str>,
        varies: bool,
    ) -> Result<(), ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        if varies && !vars.configurations.many() {
            return refused(words::A_MATERIAL_CAN_VARY_ONCE_THERE);
        }
        if vars.configurations.material_varies(body) == varies {
            return Ok(());
        }
        for c in &mut vars.configurations.list {
            let c = Arc::make_mut(c);
            if varies {
                c.materials.insert(body, now.map(str::to_owned));
            } else {
                c.materials.remove(&body);
            }
        }
        self.set_variables(vars);
        Ok(())
    }

    /// Every configuration's cell naming material `from` names `to` instead
    /// (none: no material), in the open step: what `part.library_step`'s
    /// renames say of a material, so a configuration not showing follows as
    /// the bodies do. A material is no part of what a
    /// configuration builds, so none goes out of date for it.
    pub fn rename_configuration_material(&mut self, from: &str, to: Option<&str>) {
        let mut vars = self.doc.variables().clone();
        let mut changed = false;
        for c in &mut vars.configurations.list {
            if c.materials.values().any(|m| m.as_deref() == Some(from)) {
                let c = Arc::make_mut(c);
                c.materials
                    .values_mut()
                    .filter(|m| m.as_deref() == Some(from))
                    .for_each(|m| *m = to.map(str::to_owned));
                changed = true;
            }
        }
        if changed {
            self.set_variables(vars);
        }
    }

    /// Forgets what is said of each body `gone` names, in the open step: its
    /// material in every configuration, its part number and description
    /// there and its own rule for them. For bodies that left the part with
    /// their features deleted: an undo of that step brings
    /// both back. A body only gone from the build keeps them (it may come
    /// back without an undo).
    pub fn forget_bodies(&mut self, gone: impl Fn(ObjectId) -> bool) {
        let mut vars = self.doc.variables().clone();
        for c in &mut vars.configurations.list {
            if c.materials.keys().chain(c.bodies.keys()).any(|b| gone(*b)) {
                let c = Arc::make_mut(c);
                c.materials.retain(|b, _| !gone(*b));
                c.bodies.retain(|b, _| !gone(*b));
            }
        }
        vars.bodies.own.retain(|b, _| !gone(*b));
        vars.bodies.roles.retain(|b, _| !gone(*b));
        self.set_variables(vars);
    }

    /// Sets body `body`'s material in configuration `id`, making it vary
    /// if it did not (`now`: the one it has). Whether `id` is showing:
    /// the caller then gives the body its own.
    pub fn set_configuration_material(
        &mut self,
        id: ConfigurationId,
        body: ObjectId,
        material: Option<&str>,
        now: Option<&str>,
    ) -> Result<bool, ConfigurationError> {
        self.vary_material(body, now, true)?;
        let mut vars = self.doc.variables().clone();
        let showing = vars.configurations.showing == id;
        let Some(c) = vars.configurations.get_mut(id) else {
            return refused(GONE);
        };
        c.materials.insert(body, material.map(str::to_owned));
        self.set_variables(vars);
        Ok(showing)
    }

    /// Sets which configuration of its part component `object` uses in
    /// configuration `id` (none: the part's default), every other
    /// configuration keeping `now`, the one it uses. With one
    /// configuration nothing is kept: the component's own is all there
    /// is. Whether `id` is showing (or the only one): the caller then
    /// gives the component its own.
    pub fn set_configuration_use(
        &mut self,
        id: Option<ConfigurationId>,
        object: ObjectId,
        uses: Option<ConfigurationId>,
        now: Option<ConfigurationId>,
    ) -> Result<bool, ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        if !vars.configurations.many() {
            return Ok(true);
        }
        let id = id.unwrap_or(vars.configurations.showing);
        if vars.configurations.get(id).is_none() {
            return refused(GONE);
        }
        let showing = vars.configurations.showing == id;
        for c in &mut vars.configurations.list {
            let c = Arc::make_mut(c);
            if c.id == id {
                c.uses.insert(object, uses);
            } else {
                c.uses.entry(object).or_insert(now);
            }
        }
        self.set_variables(vars);
        Ok(showing)
    }

    /// Leaves `objects` out of configuration `id`, or puts them back.
    /// Answers those whose build changes: the ones of the configuration
    /// showing.
    pub fn leave_out(
        &mut self,
        id: ConfigurationId,
        objects: &[ObjectId],
        left_out: bool,
    ) -> Result<Vec<ObjectId>, ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        if !vars.configurations.many() {
            return refused(words::THERE_IS_ONE_CONFIGURATION_USE_SUPPRESS);
        }
        let showing = vars.configurations.showing == id;
        let Some(c) = vars.configurations.get_mut(id) else {
            return refused(GONE);
        };
        for o in objects {
            if left_out {
                c.left_out.insert(*o);
            } else {
                c.left_out.remove(o);
            }
        }
        self.set_variables(vars);
        let mut changed = vec![];
        if showing {
            for o in objects {
                if self.doc.get(*o).is_some_and(|x| x.left_out != left_out) {
                    let _ = self.set(*o, |x| x.left_out = left_out);
                    changed.push(*o);
                }
            }
        }
        Ok(changed)
    }
}

impl Configurations {
    /// The list as a document's state says it.
    pub fn listing(&self) -> Vec<cad_core::document::Configuration> {
        self.list
            .iter()
            .map(|c| cad_core::document::Configuration {
                id: c.id,
                name: c.name.clone(),
                default: c.id == self.default,
                showing: c.id == self.showing,
                status: None,
                properties: c.properties.clone(),
                shown: Default::default(),
                display_only: c.display_only,
            })
            .collect()
    }
}

/// A rename of variable `from` in every configuration: its key, and each
/// text that uses it.
pub(crate) fn rename_in(all: &mut Configurations, from: &str, to: &str) {
    for c in &mut all.list {
        if !c.values.contains_key(from) && !c.values.values().any(|t| expr::uses(t, from)) {
            continue;
        }
        let c = Arc::make_mut(c);
        c.values = std::mem::take(&mut c.values)
            .into_iter()
            .map(|(k, t)| {
                let k = if k == from { to.to_owned() } else { k };
                (k, expr::rename(&t, from, to))
            })
            .collect();
    }
}

/// The first configuration other than the one showing where a variable's
/// text uses `name`: (the variable, the configuration's name).
pub(crate) fn used_in(all: &Configurations, name: &str) -> Option<(String, String)> {
    all.list
        .iter()
        .filter(|c| c.id != all.showing)
        .find_map(|c| {
            c.values
                .iter()
                .find(|(k, t)| *k != name && expr::uses(t, name))
                .map(|(k, _)| (k.clone(), c.name.clone()))
        })
}

/// Variable `name` gone from every configuration.
pub(crate) fn forget(all: &mut Configurations, name: &str) {
    for c in &mut all.list {
        if c.values.contains_key(name) {
            Arc::make_mut(c).values.remove(name);
        }
    }
}
