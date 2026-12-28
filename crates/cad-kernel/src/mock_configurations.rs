//! The mock kernel's configurations, as the app's engine
//! keeps them (`cad_model::Configurations`, `configuration.*`): a
//! flat list, one the default, one showing, and the part is always the
//! one showing. Its variables' expressions are that configuration's, and
//! the features it leaves out are suppressed in the tree the mock answers
//! with, saying they are left out here only. A change to a configuration
//! that is not showing changes the table alone.
//!
//! The document's properties are kept here too, as the
//! engine keeps them with the variables beside the configurations: the
//! list is `cad_core::properties::Properties`, the engine's own, and
//! each configuration's values of its own are in its `properties`.

use crate::mock_variables::{self, Refusal};
use cad_core::document::{Configuration, Part, Variable};
use cad_core::expr;
use cad_core::ids::{ConfigurationId, ObjectName};
use cad_core::properties::{ComesTo, Kind, Properties, PropertyState, TextNames};
use cad_protocol::methods::configuration as pc;
use cad_protocol::sketch::SketchState;
use cad_words::kernel::mock_configurations as words;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The part itself where a body's name goes in `configuration.vary_material`
/// and `set_material`: its own material, as the engine
/// takes it.
const PART_ROW: &str = "Part";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub id: ConfigurationId,
    pub name: String,
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    #[serde(default)]
    pub left_out: BTreeSet<ObjectName>,
    /// The material here of each body whose material varies, by the
    /// body's lasting id (`Body::id`).
    #[serde(default)]
    pub materials: BTreeMap<ObjectName, Option<String>>,
    /// An assembly's: the configuration of its part each component whose
    /// choice varies uses here.
    #[serde(default)]
    pub uses: BTreeMap<ObjectName, Option<ConfigurationId>>,
    /// The properties it has of its own.
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
    /// Made to show something, not a product.
    #[serde(default)]
    pub display_only: bool,
}

/// A document's configurations: undone and saved with its tree.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Configs {
    #[serde(default)]
    pub list: Vec<Config>,
    #[serde(default)]
    pub default: ConfigurationId,
    #[serde(default)]
    pub showing: ConfigurationId,
    #[serde(default)]
    pub next: u64,
    /// Those built as the part now is (the mock builds nothing: it keeps
    /// which would be, as the engine's statuses read).
    #[serde(default)]
    pub built: BTreeSet<ConfigurationId>,
    /// The document's properties.
    #[serde(default)]
    pub properties: Properties,
    /// The part's rule for its solid bodies' part numbers and descriptions, each empty for the default. The mock builds no
    /// solids, so no body has a number and the part's state says none.
    #[serde(default)]
    pub body_rule: [String; 2],
}

const GONE: cad_words::Msg = words::THAT_CONFIGURATION_IS_NO_LONGER_IN;

impl Configs {
    pub fn varies(&self, name: &str) -> bool {
        self.list
            .first()
            .is_some_and(|c| c.values.contains_key(name))
    }

    fn get(&self, id: ConfigurationId) -> Result<&Config, Refusal> {
        self.list.iter().find(|c| c.id == id).ok_or(GONE.into())
    }

    fn get_mut(&mut self, id: ConfigurationId) -> Result<&mut Config, Refusal> {
        self.list.iter_mut().find(|c| c.id == id).ok_or(GONE.into())
    }

    pub fn status(&self, id: ConfigurationId) -> cad_core::document::ConfigurationStatus {
        if id == self.showing || self.built.contains(&id) {
            cad_core::document::ConfigurationStatus::Built
        } else {
            cad_core::document::ConfigurationStatus::OutOfDate
        }
    }

    /// Something every configuration is built from changed: only the one
    /// showing is built as the part now is.
    pub fn changed_everywhere(&mut self) {
        self.built.clear();
    }

    fn material_varies(&self, body: &ObjectName) -> bool {
        self.list
            .first()
            .is_some_and(|c| c.materials.contains_key(body))
    }

    /// Each body whose material varies takes the one the configuration
    /// showing says.
    fn apply_materials(&self, part: &mut Part) {
        // what every configuration names, as the engine says it
        let named: std::collections::BTreeSet<&String> = self
            .list
            .iter()
            .flat_map(|c| c.materials.values().flatten())
            .collect();
        part.configuration_materials = named.into_iter().cloned().collect();
        let Ok(c) = self.get(self.showing) else {
            return;
        };
        for b in &mut part.bodies {
            if let Some(m) = c.materials.get(&b.id) {
                b.material = m.clone();
            }
        }
        // the part's own material
        if let Some(m) = c.materials.get(&ObjectName::from(PART_ROW)) {
            part.material = m.clone();
        }
    }

    /// `configuration.mesh`'s bodies: `part`'s, each with its
    /// material in configuration `id` and its own finish. A document of one
    /// configuration answers as it is.
    pub fn mesh_bodies(
        &self,
        part: &Part,
        id: ConfigurationId,
    ) -> Result<Vec<pc::MeshBody>, Refusal> {
        let here = if self.list.is_empty() {
            None
        } else {
            Some(self.get(id)?)
        };
        Ok(part
            .bodies
            .iter()
            .map(|b| pc::MeshBody {
                id: b.id.clone(),
                label: b.label.clone(),
                material: here
                    .and_then(|c| c.materials.get(&b.id).cloned())
                    .unwrap_or_else(|| b.material.clone()),
                finish: b.finish.clone(),
                from: b.from.clone(),
                component: None,
            })
            .collect())
    }

    /// [`Self::mesh_bodies`] of an assembly: one body of each
    /// component, by its name.
    pub fn component_bodies(
        &self,
        assembly: &cad_core::assembly::Assembly,
        id: ConfigurationId,
    ) -> Result<Vec<pc::MeshBody>, Refusal> {
        if !self.list.is_empty() {
            self.get(id)?;
        }
        Ok((assembly.components.iter())
            .filter(|c| !c.out())
            .map(|c| pc::MeshBody {
                id: ObjectName(format!("{}-body", c.name)),
                label: c.label.clone(),
                material: None,
                finish: None,
                from: None,
                component: Some(c.name.clone()),
            })
            .collect())
    }

    /// `part.set_bodies` gave bodies materials: for one that varies, that
    /// is its material in the configuration showing.
    pub fn bodies_changed(&mut self, part: &Part) {
        let showing = self.showing;
        let mut varying: Vec<(ObjectName, Option<String>)> = part
            .bodies
            .iter()
            .filter(|b| self.material_varies(&b.id))
            .map(|b| (b.id.clone(), b.material.clone()))
            .collect();
        let row = ObjectName::from(PART_ROW);
        if self.material_varies(&row) {
            varying.push((row, part.material.clone()));
        }
        if let Ok(c) = self.get_mut(showing) {
            c.materials.extend(varying);
        }
    }

    fn vary_material(
        &mut self,
        part: &Part,
        body: &ObjectName,
        varies: bool,
    ) -> Result<(), Refusal> {
        // the part itself, as the engine names it
        let now = if body.as_str() == PART_ROW {
            part.material.clone()
        } else {
            let Some(b) = part.bodies.iter().find(|b| &b.id == body) else {
                return Err(words::THAT_BODY_IS_NO_LONGER_IN.into());
            };
            b.material.clone()
        };
        if varies && self.list.len() < 2 {
            return Err(words::A_MATERIAL_CAN_VARY_ONCE_THERE.into());
        }
        for c in &mut self.list {
            if varies {
                c.materials
                    .entry(body.clone())
                    .or_insert_with(|| now.clone());
            } else {
                c.materials.remove(body);
            }
        }
        Ok(())
    }

    /// Suppress (`on`) or Unsuppress in the configuration showing, as the engine's `Model::suppress_here`: with more
    /// than one configuration, `names` left out of the one showing or put
    /// back there, and those of `own` (suppressed by their own flag, which
    /// the caller clears) left out of every other; with one, nothing, the
    /// caller setting the flag. Whether it did it.
    pub fn suppress_here(&mut self, names: &[ObjectName], on: bool, own: &[ObjectName]) -> bool {
        if self.list.len() < 2 {
            return false;
        }
        let showing = self.showing;
        for c in &mut self.list {
            if c.id == showing {
                for n in names {
                    if on {
                        c.left_out.insert(n.clone());
                    } else {
                        c.left_out.remove(n);
                    }
                }
            } else if !on && !own.is_empty() {
                c.left_out.extend(own.iter().cloned());
            }
        }
        self.built.clear();
        true
    }

    /// What the configuration showing leaves out.
    pub fn left_out_here(&self) -> BTreeSet<ObjectName> {
        self.get(self.showing)
            .map(|c| c.left_out.clone())
            .unwrap_or_default()
    }

    /// The part says the list and which of its variables vary.
    pub fn sync(&self, part: &mut Part) {
        part.configurations = self
            .list
            .iter()
            .map(|c| Configuration {
                id: c.id,
                name: c.name.clone(),
                default: c.id == self.default,
                showing: c.id == self.showing,
                status: Some(self.status(c.id)),
                properties: c.properties.clone(),
                shown: Default::default(),
                display_only: c.display_only,
            })
            .collect();
        for v in &mut part.variables {
            v.varies = self.varies(&v.name);
        }
        part.properties = self.property_listing(part);
        part.property_template = self.properties.template().cloned();
        part.missing = self.missing(part);
        // what the properties come to in each, as the engine says it for
        // the first of a list
        if self.list.len() > 1 {
            let shown: Vec<_> = self
                .list
                .iter()
                .take(64)
                .map(|c| self.property_values(part, Some(c.id)))
                .collect();
            for (c, s) in part.configurations.iter_mut().zip(shown) {
                c.shown = s;
            }
        }
    }

    /// The required properties with no value somewhere, and where, as the engine says them.
    pub fn missing(&self, part: &Part) -> Vec<cad_core::properties::Missing> {
        use cad_core::properties::Missing;
        let list = self.properties.list();
        let required: Vec<usize> = (0..list.len()).filter(|i| list[*i].required).collect();
        if required.is_empty() {
            return vec![];
        }
        let mut out: Vec<Missing> = required
            .iter()
            .map(|i| Missing {
                key: list[*i].key.clone(),
                name: list[*i].name.clone(),
                configurations: vec![],
            })
            .collect();
        if self.list.len() <= 1 {
            let here = self.properties_in(part, None);
            let keep: Vec<bool> = required
                .iter()
                .map(|i| here[*i].shown.trim().is_empty())
                .collect();
            let mut k = keep.into_iter();
            out.retain(|_| k.next().unwrap_or(false));
            return out;
        }
        for c in &self.list {
            let there = self.properties_in(part, Some(c.id));
            for (m, i) in out.iter_mut().zip(&required) {
                if there[*i].shown.trim().is_empty() {
                    m.configurations.push(c.id);
                }
            }
        }
        out.retain(|m| !m.configurations.is_empty());
        out
    }

    /// What every property comes to in configuration `id` (none: the one
    /// showing), by key, empty where it has no value.
    pub fn property_values(
        &self,
        part: &Part,
        id: Option<ConfigurationId>,
    ) -> BTreeMap<String, String> {
        self.properties
            .list()
            .iter()
            .zip(self.properties_in(part, id))
            .map(|(p, c)| (p.key.clone(), c.shown))
            .collect()
    }

    /// What every property comes to in configuration `id` (none: the one
    /// showing), the variables worked out once for its texts.
    fn properties_in(&self, part: &Part, id: Option<ConfigurationId>) -> Vec<ComesTo> {
        let id = id.unwrap_or(self.showing);
        let here = self.get(id).ok();
        let mut names = None;
        self.properties
            .list()
            .iter()
            .map(|p| {
                let own = here.and_then(|c| c.properties.get(&p.key));
                p.comes_to(own.map(String::as_str), &mut names, || {
                    if id == self.showing || here.is_none() {
                        return TextNames::new(part.variables.iter().map(|v| {
                            let value = match &v.error {
                                None => Ok(v.value),
                                Some(e) => Err(e.clone()),
                            };
                            (v.name.clone(), value)
                        }));
                    }
                    let there = self.variables_in(part, id).unwrap_or_default();
                    let src = mock_variables::source(&there);
                    TextNames::new(there.iter().map(|v| {
                        let value = expr::eval_variable(&v.name, &src).map_err(|e| e.text());
                        (v.name.clone(), value)
                    }))
                })
            })
            .collect()
    }

    /// The properties as the document's state lists them.
    pub fn property_listing(&self, part: &Part) -> Vec<PropertyState> {
        self.properties
            .list()
            .iter()
            .zip(self.properties_in(part, None))
            .map(|(p, here)| {
                let varies = self.list.iter().any(|c| c.properties.contains_key(&p.key));
                PropertyState::of(p, here, varies)
            })
            .collect()
    }

    /// Why a variable cannot be called `name`: a property is known by it.
    pub fn variable_name_taken(&self, name: &str) -> Option<Refusal> {
        self.properties.takes(name)
    }

    fn name_for(&self, name: &str, of: Option<ConfigurationId>) -> Result<String, Refusal> {
        let name = name.trim();
        if name.is_empty() {
            return Err(words::A_CONFIGURATION_NEEDS_A_NAME.into());
        }
        let lower = name.to_lowercase();
        match self.list.iter().find(|c| c.name.to_lowercase() == lower) {
            Some(c) if Some(c.id) != of => {
                Err(words::another_configuration_is_called_name(&c.name))
            }
            _ => Ok(name.to_owned()),
        }
    }

    /// The variables as configuration `id` has them.
    fn variables_in(&self, part: &Part, id: ConfigurationId) -> Result<Vec<Variable>, Refusal> {
        let c = self.get(id)?;
        let mut out = part.variables.clone();
        for v in &mut out {
            if let Some(t) = c.values.get(&v.name) {
                v.expression = t.clone();
            }
        }
        Ok(out)
    }

    /// `variable.set` on one that varies: its text in the one showing.
    pub fn variable_set(&mut self, part: &Part, name: &str) {
        if !self.varies(name) {
            return;
        }
        let text = part.variables.iter().find(|v| v.name == name);
        let showing = self.showing;
        if let (Some(v), Ok(c)) = (text, self.get_mut(showing)) {
            c.values.insert(name.to_owned(), v.expression.clone());
        }
    }

    pub fn variable_renamed(&mut self, from: &str, to: &str) {
        self.properties.rename_variable(from, to);
        let texts = self.text_keys();
        for c in &mut self.list {
            c.values = std::mem::take(&mut c.values)
                .into_iter()
                .map(|(k, t)| {
                    let k = if k == from { to.to_owned() } else { k };
                    (k, expr::rename(&t, from, to))
                })
                .collect();
            for (k, t) in c.properties.iter_mut() {
                if texts.contains(k) {
                    *t = cad_core::text_vars::rename_in_text(t, from, to);
                }
            }
        }
    }

    /// The keys of the properties that are text.
    fn text_keys(&self) -> Vec<String> {
        self.properties
            .list()
            .iter()
            .filter(|p| p.kind == Kind::Text)
            .map(|p| p.key.clone())
            .collect()
    }

    /// Why `name` cannot be deleted for the configurations' or the
    /// properties' sake.
    pub fn variable_used(&self, name: &str) -> Option<Refusal> {
        let named = |t: &str| cad_core::text_vars::names_in(t).iter().any(|n| n == name);
        if let Some(p) = self.properties.using(name) {
            return Some(words::name_is_used_by_name2_change(name, &p.name));
        }
        let texts = self.text_keys();
        for c in &self.list {
            for (k, t) in &c.properties {
                if texts.contains(k) && named(t) {
                    let user = self
                        .properties
                        .get(k)
                        .map_or(k.as_str(), |p| p.name.as_str());
                    return Some(words::name_is_used_by_user_in(name, &c.name, user));
                }
            }
        }
        self.list
            .iter()
            .filter(|c| c.id != self.showing)
            .find_map(|c| {
                c.values
                    .iter()
                    .find(|(k, t)| *k != name && expr::uses(t, name))
                    .map(|(k, _)| words::name_is_used_by_k_in(k, name, &c.name))
            })
    }

    pub fn variable_deleted(&mut self, name: &str) {
        for c in &mut self.list {
            c.values.remove(name);
        }
    }

    fn vary(&mut self, part: &Part, name: &str, varies: bool) -> Result<(), Refusal> {
        let Some(v) = part.variables.iter().find(|v| v.name == name) else {
            return Err(words::no_variable_is_called_name(name));
        };
        if varies && self.list.len() < 2 {
            return Err(words::name_can_vary_once_there_is(name));
        }
        for c in &mut self.list {
            if varies {
                c.values
                    .entry(name.to_owned())
                    .or_insert_with(|| v.expression.clone());
            } else {
                c.values.remove(name);
            }
        }
        Ok(())
    }

    /// Shows `id`: the part's variables take its texts.
    fn show(&mut self, part: &mut Part, id: ConfigurationId) -> Result<(), Refusal> {
        part.variables = self.variables_in(part, id)?;
        self.showing = id;
        Ok(())
    }
}

/// One `configuration.*` change: the undo step's name.
pub fn change(
    configs: &mut Configs,
    part: &mut Part,
    sketches: &mut BTreeMap<ObjectName, SketchState>,
    labels: &BTreeMap<ObjectName, String>,
    method: &str,
    params: Value,
) -> Result<&'static str, Refusal> {
    fn read<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, Refusal> {
        // serde's own words, in English
        serde_json::from_value(params).map_err(|e| cad_words::Text::verbatim(e.to_string()))
    }
    let step = match method {
        pc::ADD => {
            let p: pc::AddParams = read(params)?;
            if configs.list.is_empty() {
                let first = ConfigurationId(configs.next.max(1));
                configs.next = first.0 + 1;
                configs.list.push(Config {
                    id: first,
                    name: "Default".into(),
                    ..Default::default()
                });
                configs.default = first;
                configs.showing = first;
            }
            let name = match configs.name_for(&p.name, None) {
                Ok(n) => n,
                Err(e) => {
                    // nothing made: not even the first's name
                    if configs.list.len() == 1 && part.configurations.is_empty() {
                        *configs = Configs {
                            next: configs.next - 1,
                            ..Default::default()
                        };
                    }
                    return Err(e);
                }
            };
            let id = ConfigurationId(configs.next.max(1));
            configs.next = id.0 + 1;
            // the second made: what is suppressed is suppressed in the one
            // there was, so the copy has it too, as the
            // engine does
            if configs.list.len() == 1 {
                let showing = configs.showing;
                for f in part.features.iter_mut().filter(|f| f.suppressed) {
                    f.suppressed = false;
                    configs.get_mut(showing)?.left_out.insert(f.name.clone());
                }
            }
            let mut copy = configs.get(configs.showing)?.clone();
            copy.id = id;
            copy.name = name;
            configs.list.push(copy);
            // a copy of the one showing: built as it is
            let was = configs.showing;
            configs.built.insert(was);
            configs.showing = id;
            "Add Configuration"
        }
        pc::RENAME => {
            let p: pc::RenameParams = read(params)?;
            let name = configs.name_for(&p.name, Some(p.id))?;
            configs.get_mut(p.id)?.name = name;
            "Rename Configuration"
        }
        pc::DELETE => {
            let p: pc::IdParams = read(params)?;
            configs.get(p.id)?;
            if configs.default == p.id {
                return Err(words::THE_DEFAULT_CONFIGURATION_CANNOT_BE_DELETED.into());
            }
            if configs.showing == p.id {
                configs.show(part, configs.default)?;
            }
            configs.list.retain(|c| c.id != p.id);
            if let [last] = configs.list.as_mut_slice() {
                last.values.clear();
                last.materials.clear();
                last.uses.clear();
                // what it had of its own is the model's, as it showed
                let keys: Vec<String> = last.properties.keys().cloned().collect();
                for key in keys {
                    if configs.properties.get(&key).is_some()
                        && let Some(v) = last.properties.remove(&key)
                    {
                        let _ = configs.properties.set_value(&key, &v);
                    }
                }
                for name in std::mem::take(&mut last.left_out) {
                    if let Some(f) = part.features.iter_mut().find(|f| f.name == name) {
                        f.suppressed = true;
                    }
                }
            }
            "Delete Configuration"
        }
        pc::SET_DEFAULT => {
            let p: pc::IdParams = read(params)?;
            if configs.get(p.id)?.display_only {
                return Err(cad_core::document::DEFAULT_NOT_DISPLAY.into());
            }
            configs.default = p.id;
            "Set Default Configuration"
        }
        pc::SET_DISPLAY_ONLY => {
            let p: pc::DisplayOnlyParams = read(params)?;
            if p.display_only && configs.default == p.id {
                return Err(cad_core::document::DEFAULT_NOT_DISPLAY.into());
            }
            configs.get_mut(p.id)?.display_only = p.display_only;
            if p.display_only {
                "Mark Display Only"
            } else {
                "Unmark Display Only"
            }
        }
        pc::MOVE => {
            let p: pc::MoveParams = read(params)?;
            let from = configs
                .list
                .iter()
                .position(|c| c.id == p.id)
                .ok_or(GONE.to_owned())?;
            let c = configs.list.remove(from);
            configs.list.insert(p.to.min(configs.list.len()), c);
            "Move Configuration"
        }
        pc::SHOW => {
            let p: pc::IdParams = read(params)?;
            let was = configs.showing;
            configs.show(part, p.id)?;
            configs.built.insert(was);
            "Show Configuration"
        }
        pc::VARY => {
            let p: pc::VaryParams = read(params)?;
            let known = part.variables.iter().any(|v| v.name == p.variable.trim());
            if p.varies && known && configs.list.len() < 2 {
                let name = (2..)
                    .map(|n| format!("Configuration {n}"))
                    .find(|n| configs.name_for(n, None).is_ok())
                    .unwrap_or_default();
                let add = json!({ "doc": p.doc, "name": name });
                change(configs, part, sketches, labels, pc::ADD, add)?;
                let first = configs.list[0].id;
                configs.show(part, first)?;
            }
            configs.vary(part, p.variable.trim(), p.varies)?;
            if p.varies {
                "Vary by Configuration"
            } else {
                "Same in Every Configuration"
            }
        }
        pc::SET_VALUE => {
            let p: pc::SetValueParams = read(params)?;
            let name = p.variable.trim();
            let was = configs.clone();
            configs.vary(part, name, true)?;
            let text = p.expression.trim().to_owned();
            let checked = configs
                .variables_in(part, p.id)
                .and_then(|there| mock_variables::check(&there, Some(name), &text));
            if let Err(e) = checked {
                *configs = was;
                return Err(e);
            }
            configs
                .get_mut(p.id)?
                .values
                .insert(name.to_owned(), text.clone());
            configs.built.remove(&p.id);
            if configs.showing == p.id
                && let Some(v) = part.variables.iter_mut().find(|v| v.name == name)
            {
                v.expression = text;
            }
            "Edit Variable"
        }
        pc::LEAVE_OUT => {
            let p: pc::LeaveOutParams = read(params)?;
            if p.features.is_empty() {
                return Err(words::WHICH_FEATURES.into());
            }
            if configs.list.len() < 2 {
                return Err(words::THERE_IS_ONE_CONFIGURATION_USE_SUPPRESS.into());
            }
            for f in &p.features {
                if !part.features.iter().any(|r| &r.name == f) {
                    return Err(words::THE_STANDARD_PLANES_AXES_AND_ORIGIN.into());
                }
            }
            configs.built.remove(&p.id);
            let c = configs.get_mut(p.id)?;
            for f in p.features {
                if p.left_out {
                    c.left_out.insert(f);
                } else {
                    c.left_out.remove(&f);
                }
            }
            if p.left_out { "Suppress" } else { "Unsuppress" }
        }
        pc::VARY_MATERIAL => {
            let p: pc::VaryMaterialParams = read(params)?;
            configs.vary_material(part, &p.body, p.varies)?;
            if p.varies {
                "Vary by Configuration"
            } else {
                "Same in Every Configuration"
            }
        }
        pc::SET_MATERIAL => {
            let p: pc::SetMaterialParams = read(params)?;
            configs.get(p.id)?;
            configs.vary_material(part, &p.body, true)?;
            configs
                .get_mut(p.id)?
                .materials
                .insert(p.body.clone(), p.material.clone());
            if p.material.is_some() {
                "Apply Material"
            } else {
                "Remove Material"
            }
        }
        pc::SET_PROPERTY => {
            let p: pc::SetPropertyParams = read(params)?;
            let key = p.property.trim().to_owned();
            let value = match configs.properties.get(&key) {
                Some(d) => d.kind.check(&d.name, &p.value).map_err(|e| e.0)?,
                None if key == "title" => p.value.trim().to_owned(),
                None => return Err(words::the_model_has_no_property_key(&key)),
            };
            let c = configs.get_mut(p.id)?;
            if value.is_empty() {
                c.properties.remove(&key);
            } else {
                c.properties.insert(key, value);
            }
            "Edit Configuration Properties"
        }
        // the mock builds no solids: no body is there to number
        pc::SET_BODY => return Err(words::THAT_BODY_IS_NO_LONGER_IN.into()),
        other => return Err(words::other_is_not_a_configuration_request(other)),
    };
    configs.apply_materials(part);
    mock_variables::refresh(part, sketches, labels);
    configs.sync(part);
    Ok(step)
}

/// `configuration.table`.
pub fn table(configs: &Configs, part: &Part, p: pc::TableParams) -> Result<pc::Table, Refusal> {
    let ids: Vec<ConfigurationId> = if p.configurations.is_empty() {
        configs.list.iter().map(|c| c.id).collect()
    } else {
        p.configurations
    };
    let mut out = pc::Table {
        configurations: ids.clone(),
        ..Default::default()
    };
    out.statuses = ids.iter().map(|id| configs.status(*id)).collect();
    out.variables = part
        .variables
        .iter()
        .filter(|v| configs.varies(&v.name))
        .map(|v| pc::VariableRow {
            name: v.name.clone(),
            cells: vec![],
        })
        .collect();
    for id in &ids {
        let c = configs.get(*id)?;
        let there = configs.variables_in(part, *id)?;
        let src = mock_variables::source(&there);
        for row in &mut out.variables {
            let (value, error) = match expr::eval_variable(&row.name, &src) {
                Ok(v) => (v, None),
                Err(e) => (0.0, Some(e.text())),
            };
            row.cells.push(pc::Cell {
                expression: c.values.get(&row.name).cloned().unwrap_or_default(),
                value,
                error,
            });
        }
    }
    for f in &part.features {
        if !configs.list.iter().any(|c| c.left_out.contains(&f.name)) {
            continue;
        }
        out.features.push(pc::FeatureRow {
            name: f.name.clone(),
            label: f.label.clone(),
            left_out: ids
                .iter()
                .map(|id| configs.get(*id).is_ok_and(|c| c.left_out.contains(&f.name)))
                .collect(),
        });
    }
    if let Some(first) = configs.list.first() {
        for body in first.materials.keys() {
            let label = match part.bodies.iter().find(|b| &b.id == body) {
                _ if body.as_str() == PART_ROW => part.label.clone(),
                Some(b) => b.label.clone(),
                None => body.to_string(),
            };
            out.materials.push(pc::MaterialRow {
                body: body.clone(),
                label,
                cells: ids
                    .iter()
                    .map(|id| {
                        configs
                            .get(*id)
                            .ok()
                            .and_then(|c| c.materials.get(body).cloned().flatten())
                    })
                    .collect(),
            });
        }
    }
    out.properties = configs
        .properties
        .list()
        .iter()
        .map(|p| pc::PropertyRow {
            property: p.key.clone(),
            cells: Vec::with_capacity(ids.len()),
            shown: Vec::with_capacity(ids.len()),
        })
        .collect();
    for id in &ids {
        for (row, here) in out
            .properties
            .iter_mut()
            .zip(configs.properties_in(part, Some(*id)))
        {
            row.cells
                .push(if here.own { here.value } else { String::new() });
            row.shown.push(here.shown);
        }
    }
    if configs
        .list
        .iter()
        .any(|c| c.properties.contains_key("title"))
    {
        let cells: Vec<String> = ids
            .iter()
            .map(|id| {
                configs
                    .get(*id)
                    .ok()
                    .and_then(|c| c.properties.get("title").cloned())
                    .unwrap_or_default()
            })
            .collect();
        out.properties.push(pc::PropertyRow {
            property: "title".into(),
            shown: cells.clone(),
            cells,
        });
    }
    Ok(out)
}

// ------------------------------------------------------------ assemblies

use cad_core::assembly::Assembly;
use cad_core::document::{Feature, FeatureKind, ObjectStatus};

/// An assembly as the part the configurations' rules read: its variables,
/// and its components and mates as the rows that can be left out.
pub fn proxy(a: &Assembly) -> Part {
    // each row's own flag: the second configuration made
    // turns it into left out of both, as the engine does
    let row = |name: &ObjectName, label: String, kind: FeatureKind, suppressed: bool| Feature {
        name: name.clone(),
        label,
        kind,
        status: ObjectStatus::Ok,
        suppressed,
        visible: true,
        children: vec![],
        bodies: vec![],
        uses: vec![],
    };
    let mut features: Vec<Feature> = a
        .components
        .iter()
        .map(|c| {
            row(
                &c.name,
                c.display_name(),
                FeatureKind::Component,
                c.suppressed,
            )
        })
        .collect();
    features.extend(
        a.mates
            .iter()
            .map(|m| row(&m.name, m.label.clone(), FeatureKind::Mate, m.suppressed)),
    );
    Part {
        variables: a.variables.clone(),
        configurations: a.configurations.clone(),
        properties: a.properties.clone(),
        property_template: a.property_template.clone(),
        missing: a.missing.clone(),
        features,
        ..Default::default()
    }
}

/// The assembly as its configuration showing has it, after a change made
/// through [`proxy`]: its variables and list, what is left out, and which
/// configuration of its part each component whose choice varies uses. A
/// mate one deleted down to one configuration left out is suppressed.
pub fn settle(configs: &Configs, a: &mut Assembly, proxy: Part) {
    a.variables = proxy.variables;
    a.configurations = proxy.configurations;
    a.properties = proxy.properties;
    a.property_template = proxy.property_template;
    a.missing = proxy.missing;
    // how each stands follows its parts: `parts_again` says it
    for c in &mut a.configurations {
        c.status = None;
    }
    // each row's own flag as the change left it: set down to one
    // configuration, cleared as the second is made
    for f in &proxy.features {
        if let Some(m) = a.mates.iter_mut().find(|m| m.name == f.name) {
            m.suppressed = f.suppressed;
        }
        if let Some(c) = a.components.iter_mut().find(|c| c.name == f.name) {
            c.suppressed = f.suppressed;
        }
    }
    let here = configs.get(configs.showing).ok();
    let left = here.map(|c| c.left_out.clone()).unwrap_or_default();
    for c in &mut a.components {
        c.left_out = left.contains(&c.name);
        if let Some(uses) = here.and_then(|h| h.uses.get(&c.name)) {
            c.part.configuration = *uses;
        }
    }
    let out: Vec<ObjectName> = a
        .components
        .iter()
        .filter(|c| c.left_out)
        .map(|c| c.name.clone())
        .collect();
    for m in &mut a.mates {
        m.left_out = left.contains(&m.name)
            || out.contains(&m.first.component)
            || out.contains(&m.second.component);
    }
}

/// `configuration.set_use` on an assembly: the undo step's name.
pub fn set_use(
    configs: &mut Configs,
    a: &mut Assembly,
    p: pc::SetUseParams,
) -> Result<&'static str, Refusal> {
    if p.components.is_empty() {
        return Err(words::WHICH_COMPONENTS.into());
    }
    for name in &p.components {
        let Some(c) = a.components.iter().find(|c| &c.name == name) else {
            return Err(words::THAT_COMPONENT_IS_NO_LONGER_IN.into());
        };
        let now = c.part.configuration;
        if configs.list.len() < 2 {
            continue;
        }
        let id = p.id.unwrap_or(configs.showing);
        configs.get(id)?;
        for c in &mut configs.list {
            if c.id == id {
                c.uses.insert(name.clone(), p.configuration);
            } else {
                c.uses.entry(name.clone()).or_insert(now);
            }
        }
    }
    if configs.list.len() < 2 || p.id.is_none_or(|id| id == configs.showing) {
        for c in &mut a.components {
            if p.components.contains(&c.name) {
                c.part.configuration = p.configuration;
            }
        }
    }
    Ok("Use Configuration")
}

/// The table's rows of the components whose part's configuration varies.
pub fn use_rows(configs: &Configs, a: &Assembly, ids: &[ConfigurationId]) -> Vec<pc::UseRow> {
    let Some(first) = configs.list.first() else {
        return vec![];
    };
    a.components
        .iter()
        .filter(|c| first.uses.contains_key(&c.name))
        .map(|c| pc::UseRow {
            component: c.name.clone(),
            label: c.display_name(),
            cells: ids
                .iter()
                .map(|id| {
                    configs
                        .get(*id)
                        .ok()
                        .and_then(|x| x.uses.get(&c.name).copied().flatten())
                })
                .collect(),
            choices: a
                .parts
                .get(&c.part.key())
                .map(|p| p.configurations.clone())
                .unwrap_or_default(),
        })
        .collect()
}

// ------------------------------------------------------------ properties

/// One `property.*` change, as the engine makes it: the
/// undo step's name. The part (or an assembly's [`proxy`]) says its
/// variables, which a property's key keeps clear of.
pub fn property_change(
    configs: &mut Configs,
    part: &mut Part,
    method: &str,
    params: Value,
) -> Result<&'static str, Refusal> {
    use cad_protocol::methods::property as pp;
    fn read<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, Refusal> {
        // serde's own words, in English
        serde_json::from_value(params).map_err(|e| cad_words::Text::verbatim(e.to_string()))
    }
    let names: Vec<String> = part.variables.iter().map(|v| v.name.clone()).collect();
    let variable = |k: &str| names.iter().any(|n| n == k);
    let props = &mut configs.properties;
    let step = match method {
        pp::ADD => {
            let p: pp::AddParams = read(params)?;
            props
                .add(&p.name, &p.kind, p.required, &p.starts, &variable)
                .map_err(|e| e.0)?;
            "Add Property"
        }
        pp::RENAME => {
            let p: pp::RenameParams = read(params)?;
            let key = p.key.trim();
            let new = props.rename(key, &p.name, &variable).map_err(|e| e.0)?;
            if new != key {
                for c in &mut configs.list {
                    if let Some(v) = c.properties.remove(key) {
                        c.properties.insert(new.clone(), v);
                    }
                }
            }
            "Rename Property"
        }
        pp::DELETE => {
            let p: pp::KeyParams = read(params)?;
            let key = p.key.trim();
            props.remove(key).map_err(|e| e.0)?;
            for c in &mut configs.list {
                c.properties.remove(key);
            }
            "Delete Property"
        }
        pp::MOVE => {
            let p: pp::MoveParams = read(params)?;
            props.move_to(p.key.trim(), p.to).map_err(|e| e.0)?;
            "Move Property"
        }
        pp::SET => {
            let p: pp::SetParams = read(params)?;
            props.set_value(p.key.trim(), &p.value).map_err(|e| e.0)?;
            "Edit Property"
        }
        pp::SET_REQUIRED => {
            let p: pp::SetRequiredParams = read(params)?;
            props
                .set_required(p.key.trim(), p.required)
                .map_err(|e| e.0)?;
            if p.required {
                "Make Property Required"
            } else {
                "Make Property Optional"
            }
        }
        pp::SET_KIND => {
            let p: pp::SetKindParams = read(params)?;
            let key = p.key.trim();
            let others: Vec<(String, String)> = configs
                .list
                .iter()
                .filter_map(|c| Some((c.name.clone(), c.properties.get(key)?.clone())))
                .collect();
            let kept = configs
                .properties
                .set_kind(
                    key,
                    &p.kind,
                    others.iter().map(|(n, v)| (n.as_str(), v.as_str())),
                )
                .map_err(|e| e.0)?;
            for (name, v) in kept {
                if let Some(c) = configs.list.iter_mut().find(|c| c.name == name) {
                    c.properties.insert(key.to_owned(), v);
                }
            }
            "Change Property Kind"
        }
        pp::USE_TEMPLATE => {
            let p: pp::UseTemplateParams = read(params)?;
            let t = p.template.tidied().map_err(|e| e.0)?;
            // each configuration's own value, as the template's kind keeps it
            let mut kept_values = vec![];
            for tp in t.properties.iter().filter(|x| !x.is_core()) {
                let key = tp.key().unwrap_or_default();
                for c in &configs.list {
                    if let Some(v) = c.properties.get(&key) {
                        let v = tp
                            .kind
                            .check(&tp.name, v)
                            .map_err(|e| words::e_in_configuration_name(e.0, &c.name))?;
                        kept_values.push((c.id, key.clone(), v));
                    }
                }
            }
            let list = configs.list.clone();
            let has_own = |k: &str| {
                list.iter()
                    .any(|c| c.properties.get(k).is_some_and(|v| !v.is_empty()))
            };
            configs
                .properties
                .use_template(&t, &variable, &has_own)
                .map_err(|e| e.0)?;
            for (id, key, v) in kept_values {
                if let Some(c) = configs.list.iter_mut().find(|c| c.id == id) {
                    c.properties.insert(key, v);
                }
            }
            "Use Template"
        }
        pp::REMOVE_TEMPLATE => {
            if configs.properties.template().is_none() {
                return Err(words::THE_MODEL_USES_NO_TEMPLATE.into());
            }
            let list = configs.list.clone();
            let has_own = |k: &str| {
                list.iter()
                    .any(|c| c.properties.get(k).is_some_and(|v| !v.is_empty()))
            };
            configs.properties.remove_template(&has_own);
            "Remove Template"
        }
        pp::SET_BODY_RULE => {
            let p: pp::SetBodyRuleParams = read(params)?;
            let at = match p.field {
                cad_core::properties::BodyField::PartNumber => 0,
                cad_core::properties::BodyField::Description => 1,
            };
            configs.body_rule[at] = p.text.trim().to_owned();
            "Edit Body Rule"
        }
        // the mock builds no solids: no body to name
        pp::SET_BODY_ROLE => return Err(words::THAT_BODY_IS_NO_LONGER_IN.into()),
        other => return Err(words::other_is_not_a_property_request(other)),
    };
    configs.sync(part);
    Ok(step)
}
