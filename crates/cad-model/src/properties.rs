//! A document's properties as its model keeps them: the
//! list (`cad_core::properties::Properties`) with the variables
//! ([`Variables::properties`]), each configuration's own values in its
//! [`Configuration::properties`] by key. So every change is one undo step,
//! journaled and saved as a variable's is, a rename or delete of a
//! variable keeps the texts naming it in step in the one change, and none
//! of it is in [`crate::Document::fingerprint`]: a property builds nothing
//! and puts no configuration out of date.
//!
//! What a property comes to in a configuration: that one's own value, else
//! the model's; a Text's `{{names}}` filled from the variables as that
//! configuration has them, by the one resolver a drawing's text uses
//! (`cad_core::text_vars`).

use crate::configurations::{Configuration, ConfigurationError, ConfigurationId};
use crate::history::Model;
use crate::object::Data;
use crate::variables::Variables;
use cad_core::properties::{
    ComesTo, Kind, Missing, Properties, Property, PropertyError, PropertyState, Template, TextNames,
};
use cad_words::model::properties as words;
use std::sync::Arc;

impl Variables {
    /// The names a property's text reads, the variables as they are here
    /// (the configuration showing's; [`Variables::in_configuration`] for
    /// another's).
    pub fn text_names(&self) -> TextNames {
        TextNames::new(
            self.values()
                .into_iter()
                .map(|(n, v)| (n, v.map_err(|e| e.text()))),
        )
    }

    /// What property `key` comes to as these variables have it, in
    /// configuration `id` (none: the one showing, or the model alone with
    /// none). None: no such property.
    pub fn property_in(&self, key: &str, id: Option<ConfigurationId>) -> Option<ComesTo> {
        let p = self.properties.get(key)?;
        Some(self.comes_to(p, id, &mut None))
    }

    /// What every property comes to in configuration `id` (none: the one
    /// showing), in order: the variables worked out once for all of them,
    /// and only when a text names one.
    pub fn properties_in(&self, id: Option<ConfigurationId>) -> Vec<ComesTo> {
        let mut names = None;
        self.properties
            .list()
            .iter()
            .map(|p| self.comes_to(p, id, &mut names))
            .collect()
    }

    /// What every property comes to in configuration `id` (none: the one
    /// showing), by key, empty where it has no value:
    /// what a drawing's text, a file's manifest and a user of the part
    /// read. Every key is there, so an empty map says nothing was said.
    pub fn property_values(
        &self,
        id: Option<ConfigurationId>,
    ) -> std::collections::BTreeMap<String, String> {
        self.properties
            .list()
            .iter()
            .zip(self.properties_in(id))
            .map(|(p, c)| (p.key.clone(), c.shown))
            .collect()
    }

    /// What is missing: each required property and the
    /// configurations where it comes to nothing; with one configuration,
    /// those with no value in the model. Each configuration's names are
    /// worked out once, and only when a required text names variables.
    pub fn missing(&self) -> Vec<Missing> {
        let required: Vec<&Property> = self
            .properties
            .list()
            .iter()
            .filter(|p| p.required)
            .collect();
        if required.is_empty() {
            return vec![];
        }
        let mut out: Vec<Missing> = required
            .iter()
            .map(|p| Missing {
                key: p.key.clone(),
                name: p.name.clone(),
                configurations: vec![],
            })
            .collect();
        let all = &self.configurations;
        if !all.many() {
            let mut names = None;
            out.retain(|m| {
                let p = self.properties.get(&m.key).expect("listed");
                self.comes_to(p, None, &mut names).shown.trim().is_empty()
            });
            return out;
        }
        for c in &all.list {
            let mut names = None;
            for (m, p) in out.iter_mut().zip(&required) {
                if self
                    .comes_to(p, Some(c.id), &mut names)
                    .shown
                    .trim()
                    .is_empty()
                {
                    m.configurations.push(c.id);
                }
            }
        }
        out.retain(|m| !m.configurations.is_empty());
        out
    }

    /// [`Variables::property_in`], the names a text reads made once in
    /// `names` for every property of one configuration.
    fn comes_to(
        &self,
        p: &Property,
        id: Option<ConfigurationId>,
        names: &mut Option<TextNames>,
    ) -> ComesTo {
        let all = &self.configurations;
        let id = id.unwrap_or(all.showing);
        let own = all.get(id).and_then(|c| c.properties.get(&p.key));
        p.comes_to(own.map(String::as_str), names, || {
            match (id == all.showing, self.in_configuration(id)) {
                (false, Some(there)) => there.text_names(),
                _ => self.text_names(),
            }
        })
    }

    /// Whether some configuration has a value of its own for `key`.
    pub fn property_varies(&self, key: &str) -> bool {
        self.configurations
            .list
            .iter()
            .any(|c| c.properties.contains_key(key))
    }

    /// The properties as the document's state lists them, each in the
    /// configuration showing.
    pub fn property_listing(&self) -> Vec<PropertyState> {
        self.properties
            .list()
            .iter()
            .zip(self.properties_in(None))
            .map(|(p, here)| PropertyState::of(p, here, self.property_varies(&p.key)))
            .collect()
    }
}

fn refused(e: PropertyError) -> ConfigurationError {
    ConfigurationError(e.0)
}

impl<D: Data> Model<D> {
    pub fn properties(&self) -> &Properties {
        &self.doc.variables().properties
    }

    /// Applies `f` to the properties, one change of the variables.
    fn change_properties<T>(
        &mut self,
        f: impl FnOnce(&mut Variables) -> Result<T, PropertyError>,
    ) -> Result<T, ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        let out = f(&mut vars).map_err(refused)?;
        self.set_variables(vars);
        Ok(out)
    }

    /// Adds a model property (`cad_core::properties::Properties::
    /// add`): refused for a name another property has, or whose key is a
    /// variable's or reserved. Answers its key.
    pub fn add_property(
        &mut self,
        name: &str,
        kind: &Kind,
        required: bool,
        starts: &str,
    ) -> Result<String, ConfigurationError> {
        self.change_properties(|vars| {
            let names: Vec<String> = vars.list.iter().map(|v| v.name.clone()).collect();
            vars.properties.add(name, kind, required, starts, &|k| {
                names.iter().any(|n| n == k)
            })
        })
    }

    /// Renames a property: its key follows the name, and every
    /// configuration's own value moves with it. Answers the new key.
    pub fn rename_property(&mut self, key: &str, name: &str) -> Result<String, ConfigurationError> {
        self.change_properties(|vars| {
            let names: Vec<String> = vars.list.iter().map(|v| v.name.clone()).collect();
            let new = vars
                .properties
                .rename(key, name, &|k| names.iter().any(|n| n == k))?;
            if new != key {
                for c in &mut vars.configurations.list {
                    if let Some(v) = c.properties.get(key).cloned() {
                        let c = Arc::make_mut(c);
                        c.properties.remove(key);
                        c.properties.insert(new.clone(), v);
                    }
                }
            }
            Ok(new)
        })
    }

    /// Deletes a property and every configuration's value of it.
    pub fn remove_property(&mut self, key: &str) -> Result<(), ConfigurationError> {
        self.change_properties(|vars| {
            vars.properties.remove(key)?;
            forget(&mut vars.configurations.list, key);
            Ok(())
        })
    }

    pub fn move_property(&mut self, key: &str, to: usize) -> Result<(), ConfigurationError> {
        self.change_properties(|vars| vars.properties.move_to(key, to))
    }

    /// The model's value of a property, the same in every configuration
    /// without one of its own.
    pub fn set_property(&mut self, key: &str, value: &str) -> Result<(), ConfigurationError> {
        self.change_properties(|vars| vars.properties.set_value(key, value).map(|_| ()))
    }

    pub fn set_property_required(
        &mut self,
        key: &str,
        required: bool,
    ) -> Result<(), ConfigurationError> {
        self.change_properties(|vars| vars.properties.set_required(key, required))
    }

    /// Changes a property's kind (a Choice's list with it): refused while
    /// a value of it, the model's or a configuration's own, does not fit.
    pub fn set_property_kind(&mut self, key: &str, kind: &Kind) -> Result<(), ConfigurationError> {
        self.change_properties(|vars| {
            let others: Vec<(String, String)> = vars
                .configurations
                .list
                .iter()
                .filter_map(|c| Some((c.name.clone(), c.properties.get(key)?.clone())))
                .collect();
            let kept = vars.properties.set_kind(
                key,
                kind,
                others.iter().map(|(n, v)| (n.as_str(), v.as_str())),
            )?;
            for (name, v) in kept {
                if let Some(c) = vars.configurations.list.iter_mut().find(|c| c.name == name) {
                    Arc::make_mut(c).properties.insert(key.to_owned(), v);
                }
            }
            Ok(())
        })
    }

    /// The model uses `template` (`cad_core::properties::Properties::use_template`), in place of
    /// the one it used: one change. Refused while a configuration's own
    /// value of one of its properties does not fit the template's kind,
    /// naming the configuration; each is kept as that kind keeps it. What
    /// it no longer has stays as the model's own where it has a value in
    /// any configuration.
    pub fn use_template(&mut self, template: &Template) -> Result<(), ConfigurationError> {
        self.change_properties(|vars| {
            let t = template.tidied()?;
            let names: Vec<String> = vars.list.iter().map(|v| v.name.clone()).collect();
            // each configuration's own value, as the template's kind keeps it
            let mut kept_values: Vec<(ConfigurationId, String, String)> = vec![];
            for tp in t.properties.iter().filter(|p| !p.is_core()) {
                let key = tp.key().unwrap_or_default();
                for c in &vars.configurations.list {
                    if let Some(v) = c.properties.get(&key) {
                        let v = tp.kind.check(&tp.name, v).map_err(|e| {
                            PropertyError(words::trim_end_matches_in_configuration_name(
                                &c.name,
                                e.0.to_string().trim_end_matches('.'),
                            ))
                        })?;
                        kept_values.push((c.id, key.clone(), v));
                    }
                }
            }
            let configs = vars.configurations.clone();
            let has_own = |k: &str| {
                configs
                    .list
                    .iter()
                    .any(|c| c.properties.get(k).is_some_and(|v| !v.is_empty()))
            };
            vars.properties
                .use_template(&t, &|k| names.iter().any(|n| n == k), &has_own)?;
            for (id, key, v) in kept_values {
                if let Some(c) = vars.configurations.list.iter_mut().find(|c| c.id == id) {
                    Arc::make_mut(c).properties.insert(key, v);
                }
            }
            Ok(())
        })
    }

    /// The model uses no template: one change. What it
    /// had stays as the model's own where it has a value in any
    /// configuration, and goes otherwise.
    pub fn remove_template(&mut self) -> Result<(), ConfigurationError> {
        if self.properties().template().is_none() {
            return Err(ConfigurationError(words::THE_MODEL_USES_NO_TEMPLATE.into()));
        }
        self.change_properties(|vars| {
            let configs = vars.configurations.clone();
            let has_own = |k: &str| {
                configs
                    .list
                    .iter()
                    .any(|c| c.properties.get(k).is_some_and(|v| !v.is_empty()))
            };
            vars.properties.remove_template(&has_own);
            Ok(())
        })
    }

    /// Sets property `key` of configuration `id`, checked by its kind: its
    /// own value there; empty, none of its own (the model's again). The
    /// protocol's `title` of a configuration is taken too, as text.
    pub fn set_configuration_property(
        &mut self,
        id: ConfigurationId,
        key: &str,
        value: &str,
    ) -> Result<(), ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        let value = match vars.properties.get(key) {
            Some(p) => p.kind.check(&p.name, value).map_err(refused)?,
            None if key == "title" => value.trim().to_owned(),
            None => {
                return Err(ConfigurationError(words::the_model_has_no_property_key(
                    key,
                )));
            }
        };
        let Some(c) = vars.configurations.list.iter_mut().find(|c| c.id == id) else {
            return Err(ConfigurationError(
                words::THAT_CONFIGURATION_IS_NO_LONGER_IN.into(),
            ));
        };
        let c = Arc::make_mut(c);
        if value.is_empty() {
            c.properties.remove(key);
        } else {
            c.properties.insert(key.to_owned(), value);
        }
        self.set_variables(vars);
        Ok(())
    }

    /// The part number and description a file from before kept for
    /// the PDM in its own section become the model's where the model has
    /// none, outside the undo history (a file is read as what it says).
    pub fn adopt_properties(&mut self, given: &[(&str, &str)]) {
        let mut vars = self.doc.variables().clone();
        let mut changed = false;
        for (key, value) in given {
            let empty = vars.properties.get(key).is_some_and(|p| p.value.is_empty());
            if empty && !value.trim().is_empty() && vars.properties.set_value(key, value).is_ok() {
                changed = true;
            }
        }
        if changed {
            self.outside(|m| m.set_variables(vars));
        }
    }
}

/// Property `key` gone from every configuration.
pub(crate) fn forget(list: &mut [Arc<Configuration>], key: &str) {
    for c in list {
        if c.properties.contains_key(key) {
            Arc::make_mut(c).properties.remove(key);
        }
    }
}

/// Down to one configuration: what it had of its own is the model's, as
/// it showed (the protocol's `title` stays, having nowhere else to go).
pub(crate) fn last_one(props: &mut Properties, last: &mut Configuration) {
    let keys: Vec<String> = last.properties.keys().cloned().collect();
    for key in keys {
        if props.get(&key).is_some()
            && let Some(v) = last.properties.remove(&key)
        {
            let _ = props.set_value(&key, &v);
        }
    }
}

/// A rename of variable `from` in every property's text: the model's and
/// each configuration's own.
pub(crate) fn rename_variable(vars: &mut Variables, from: &str, to: &str) {
    vars.properties.rename_variable(from, to);
    crate::body_numbers::rename_variable(vars, from, to);
    let texts: Vec<String> = vars
        .properties
        .list()
        .iter()
        .filter(|p| p.kind == Kind::Text)
        .map(|p| p.key.clone())
        .collect();
    for c in &mut vars.configurations.list {
        let renamed: Vec<(String, String)> = c
            .properties
            .iter()
            .filter(|(k, _)| texts.contains(k))
            .map(|(k, t)| (k.clone(), cad_core::text_vars::rename_in_text(t, from, to)))
            .filter(|(k, t)| c.properties.get(k) != Some(t))
            .collect();
        if !renamed.is_empty() {
            Arc::make_mut(c).properties.extend(renamed);
        }
    }
}

/// The first property whose text names variable `name`, as a refusal to
/// delete it says it: the property's name, and the configuration whose
/// own value names it (none: the model's).
pub(crate) fn using(vars: &Variables, name: &str) -> Option<(String, Option<String>)> {
    let named = |t: &str| cad_core::text_vars::names_in(t).iter().any(|n| n == name);
    if let Some(p) = vars.properties.using(name) {
        return Some((p.name.clone(), None));
    }
    let texts: Vec<&Property> = vars
        .properties
        .list()
        .iter()
        .filter(|p| p.kind == Kind::Text)
        .collect();
    vars.configurations.list.iter().find_map(|c| {
        texts.iter().find_map(|p| {
            c.properties
                .get(&p.key)
                .filter(|t| named(t))
                .map(|_| (p.name.clone(), Some(c.name.clone())))
        })
    })
}

#[cfg(test)]
mod tests {
    use crate::Model;
    use crate::object::Data;
    use cad_core::properties::Kind;

    /// A feature library of one kind with one number field, enough for a
    /// document of variables and configurations.
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct Box1 {
        h: f64,
    }

    impl Data for Box1 {
        fn links(&self) -> Vec<crate::ObjectId> {
            vec![]
        }
        fn number(&self, path: &str) -> Option<f64> {
            (path == "h").then_some(self.h)
        }
        fn set_number(&mut self, path: &str, v: f64) -> Result<bool, cad_words::Text> {
            if path != "h" {
                return Err(cad_words::Text::verbatim(format!("no field {path}")));
            }
            let changed = self.h != v;
            self.h = v;
            Ok(changed)
        }
    }

    fn model() -> Model<Box1> {
        Model::new()
    }

    fn step<T>(m: &mut Model<Box1>, name: &str, f: impl FnOnce(&mut Model<Box1>) -> T) -> T {
        m.begin(name).unwrap();
        let out = f(m);
        m.commit().unwrap();
        out
    }

    fn shown(m: &Model<Box1>, key: &str, id: Option<crate::ConfigurationId>) -> String {
        m.doc.variables().property_in(key, id).unwrap().shown
    }

    #[test]
    fn add_rename_remove_and_reorder_each_one_undo_step() {
        let mut m = model();
        let k = step(&mut m, "Add Property", |m| {
            m.add_property("Lead time", &Kind::Number { unit: "d".into() }, false, "10")
        })
        .unwrap();
        assert_eq!(k, "lead_time");
        assert_eq!(shown(&m, "lead_time", None), "10 d");
        step(&mut m, "Add Property", |m| {
            m.add_property("Supplier", &Kind::Text, true, "")
        })
        .unwrap();
        let keys = |m: &Model<Box1>| -> Vec<String> {
            m.properties()
                .list()
                .iter()
                .map(|p| p.key.clone())
                .collect()
        };
        assert_eq!(
            keys(&m),
            ["part_number", "description", "lead_time", "supplier"]
        );
        step(&mut m, "Move Property", |m| m.move_property("supplier", 0)).unwrap();
        assert_eq!(
            keys(&m),
            ["part_number", "description", "supplier", "lead_time"]
        );
        let k = step(&mut m, "Rename Property", |m| {
            m.rename_property("lead_time", "Delivery")
        })
        .unwrap();
        assert_eq!(k, "delivery");
        assert_eq!(m.properties().get("delivery").unwrap().value, "10");
        step(&mut m, "Delete Property", |m| m.remove_property("supplier")).unwrap();
        assert_eq!(keys(&m), ["part_number", "description", "delivery"]);
        // each undone in turn, and done again
        for want in [
            vec!["part_number", "description", "supplier", "delivery"],
            vec!["part_number", "description", "supplier", "lead_time"],
            vec!["part_number", "description", "lead_time", "supplier"],
            vec!["part_number", "description", "lead_time"],
            vec!["part_number", "description"],
        ] {
            m.undo().unwrap();
            assert_eq!(keys(&m), want);
        }
        for _ in 0..5 {
            m.redo().unwrap();
        }
        assert_eq!(keys(&m), ["part_number", "description", "delivery"]);
    }

    #[test]
    fn a_configuration_has_its_own_value_or_the_models() {
        let mut m = model();
        step(&mut m, "Edit Property", |m| {
            m.set_property("part_number", "SO-4")
        })
        .unwrap();
        let first = step(&mut m, "Add Configuration", |m| m.add_configuration("Long")).unwrap();
        let all = m.configurations().clone();
        let default = all.default;
        assert_eq!(shown(&m, "part_number", Some(default)), "SO-4");
        assert_eq!(shown(&m, "part_number", Some(first)), "SO-4");
        step(&mut m, "Edit Configuration Properties", |m| {
            m.set_configuration_property(first, "part_number", "SO-4-L")
        })
        .unwrap();
        let here = m
            .doc
            .variables()
            .property_in("part_number", Some(first))
            .unwrap();
        assert!(here.own);
        assert_eq!(here.shown, "SO-4-L");
        assert_eq!(shown(&m, "part_number", Some(default)), "SO-4");
        let listed = m.doc.variables().property_listing();
        assert!(listed[0].varies && listed[0].here == "SO-4-L", "{listed:?}");
        // cleared: the model's again
        step(&mut m, "Edit Configuration Properties", |m| {
            m.set_configuration_property(first, "part_number", " ")
        })
        .unwrap();
        let here = m
            .doc
            .variables()
            .property_in("part_number", Some(first))
            .unwrap();
        assert!(!here.own);
        assert_eq!(here.shown, "SO-4");
        // refused: no such property, a value its kind does not take
        assert!(
            m.set_configuration_property(first, "colour", "red")
                .is_err()
        );
        step(&mut m, "Add Property", |m| {
            m.add_property("RoHS", &Kind::YesNo, true, "")
        })
        .unwrap();
        let e = m
            .set_configuration_property(first, "rohs", "perhaps")
            .unwrap_err();
        assert!(e.0.contains("Yes or No"), "{e}");
        // the protocol's own title of a configuration
        m.set_configuration_property(first, "title", "Long one")
            .unwrap();
    }

    #[test]
    fn a_text_naming_a_variable_that_varies_comes_to_each_configurations_text() {
        let mut m = model();
        step(&mut m, "Add Variable", |m| {
            m.set_variable("d", Some("4"), None)
        })
        .unwrap();
        step(&mut m, "Add Variable", |m| {
            m.set_variable("length", Some("15"), None)
        })
        .unwrap();
        step(&mut m, "Edit Property", |m| {
            m.set_property("description", "Hex standoff M{{d}} × {{length}}")
        })
        .unwrap();
        let six = step(&mut m, "Add Configuration", |m| m.add_configuration("M6")).unwrap();
        let four = m.configurations().default;
        step(&mut m, "Edit Variable", |m| {
            m.set_configuration_value(six, "d", "6")
        })
        .unwrap();
        step(&mut m, "Edit Variable", |m| {
            m.set_configuration_value(six, "length", "=d*5")
        })
        .unwrap();
        assert_eq!(shown(&m, "description", Some(four)), "Hex standoff M4 × 15");
        assert_eq!(shown(&m, "description", Some(six)), "Hex standoff M6 × 30");
        // showing the other changes nothing of what each comes to
        step(&mut m, "Show Configuration", |m| m.show_configuration(four)).unwrap();
        assert_eq!(shown(&m, "description", None), "Hex standoff M4 × 15");
        assert_eq!(shown(&m, "description", Some(six)), "Hex standoff M6 × 30");
        // a name no variable has stays as written, and is said
        step(&mut m, "Edit Property", |m| {
            m.set_property("description", "M{{dia}}")
        })
        .unwrap();
        let here = m.doc.variables().property_in("description", None).unwrap();
        assert_eq!(here.shown, "M{{dia}}");
        assert_eq!(here.problems, ["No variable is called dia"]);
    }

    #[test]
    fn variables_and_properties_keep_out_of_each_others_names() {
        let mut m = model();
        step(&mut m, "Add Variable", |m| {
            m.set_variable("width", Some("40"), None)
        })
        .unwrap();
        let e = m.add_property("Width", &Kind::Text, false, "").unwrap_err();
        assert!(e.0.contains("variable width"), "{e}");
        step(&mut m, "Add Property", |m| {
            m.add_property("Lead time", &Kind::Text, false, "")
        })
        .unwrap();
        let e = m.set_variable("lead_time", Some("3"), None).unwrap_err();
        assert!(e.0.contains("property Lead time"), "{e}");
        let e = m.rename_variable("width", "lead_time").unwrap_err();
        assert!(e.0.contains("property Lead time"), "{e}");
    }

    #[test]
    fn a_variables_rename_and_delete_follow_the_texts_naming_it() {
        let mut m = model();
        step(&mut m, "Add Variable", |m| {
            m.set_variable("d", Some("4"), None)
        })
        .unwrap();
        step(&mut m, "Edit Property", |m| {
            m.set_property("description", "M{{d}}")
        })
        .unwrap();
        let other = step(&mut m, "Add Configuration", |m| m.add_configuration("B")).unwrap();
        step(&mut m, "Show Configuration", |m| {
            m.show_configuration(m.configurations().default)
        })
        .unwrap();
        step(&mut m, "Edit Configuration Properties", |m| {
            m.set_configuration_property(other, "description", "B{{d}}")
        })
        .unwrap();
        step(&mut m, "Rename Variable", |m| {
            m.rename_variable("d", "thread")
        })
        .unwrap();
        assert_eq!(
            m.properties().get("description").unwrap().value,
            "M{{thread}}"
        );
        let c = m.configurations().get(other).unwrap().clone();
        assert_eq!(c.properties["description"], "B{{thread}}");
        let e = m.delete_variable("thread").unwrap_err();
        assert!(e.0.contains("Description"), "{e}");
        assert!(m.variable_users()["thread"].contains(&"Description".to_owned()));
        // the model's no longer names it: the configuration's still does,
        // and says so in what uses it
        step(&mut m, "Edit Property", |m| {
            m.set_property("description", "M4")
        })
        .unwrap();
        let e = m.delete_variable("thread").unwrap_err();
        assert!(e.0.contains("configuration B"), "{e}");
        assert!(m.variable_users()["thread"].contains(&"Description".to_owned()));
    }

    #[test]
    fn a_kind_change_keeps_each_configurations_value_as_the_kind_has_it() {
        let mut m = model();
        step(&mut m, "Add Property", |m| {
            m.add_property("RoHS", &Kind::Text, false, "Yes")
        })
        .unwrap();
        let b = step(&mut m, "Add Configuration", |m| m.add_configuration("B")).unwrap();
        step(&mut m, "Edit Configuration Properties", |m| {
            m.set_configuration_property(b, "rohs", "n")
        })
        .unwrap();
        step(&mut m, "Edit Property", |m| {
            m.set_property_kind("rohs", &Kind::YesNo)
        })
        .unwrap();
        assert_eq!(m.properties().get("rohs").unwrap().value, "yes");
        assert_eq!(m.configurations().get(b).unwrap().properties["rohs"], "no");
        step(&mut m, "Edit Configuration Properties", |m| {
            m.set_configuration_property(b, "rohs", "")
        })
        .unwrap();
        step(&mut m, "Edit Property", |m| {
            m.set_property_kind("rohs", &Kind::Text)
        })
        .unwrap();
        step(&mut m, "Edit Configuration Properties", |m| {
            m.set_configuration_property(b, "rohs", "partly")
        })
        .unwrap();
        let e = m.set_property_kind("rohs", &Kind::YesNo).unwrap_err();
        assert!(e.0.contains("configuration B"), "{e}");
        step(&mut m, "Required", |m| {
            m.set_property_required("rohs", true)
        })
        .unwrap();
        assert!(m.properties().get("rohs").unwrap().required);
        m.undo().unwrap();
        assert!(!m.properties().get("rohs").unwrap().required);
    }

    #[test]
    fn down_to_one_configuration_its_own_values_are_the_models() {
        let mut m = model();
        let b = step(&mut m, "Add Configuration", |m| m.add_configuration("B")).unwrap();
        let first = m.configurations().default;
        step(&mut m, "Edit Configuration Properties", |m| {
            m.set_configuration_property(first, "part_number", "PN-1")
        })
        .unwrap();
        step(&mut m, "Delete Configuration", |m| {
            m.delete_configuration(b)
        })
        .unwrap();
        assert_eq!(m.properties().get("part_number").unwrap().value, "PN-1");
        assert!(m.configurations().get(first).unwrap().properties.is_empty());
    }

    #[test]
    fn a_property_puts_no_configuration_out_of_date() {
        let mut m = model();
        step(&mut m, "Add", |m| {
            m.add("Box1", "Box1", Box1 { h: 1.0 }, None)
        });
        let before = m.doc.fingerprint();
        step(&mut m, "Edit Property", |m| {
            m.set_property("description", "A box")
        })
        .unwrap();
        assert_eq!(m.doc.fingerprint(), before);
    }

    #[test]
    fn a_file_from_before_reads_as_it_did() {
        // a configuration's part number and description kept by name
        let read: crate::Variables = serde_json::from_value(serde_json::json!({
            "configurations": {
                "list": [
                    {"id": 1, "name": "Default"},
                    {"id": 2, "name": "Long", "properties": {"part_number": "SO-L", "description": "Long one"}}
                ],
                "default": 1, "showing": 1, "next": 3
            }
        }))
        .unwrap();
        assert!(read.properties.is_empty());
        let long = read
            .property_in("part_number", Some(crate::ConfigurationId(2)))
            .unwrap();
        assert_eq!((long.shown.as_str(), long.own), ("SO-L", true));
        let mut m = model();
        m.adopt_properties(&[("part_number", "P-1"), ("description", "")]);
        assert_eq!(m.properties().get("part_number").unwrap().value, "P-1");
        assert_eq!(m.undo().unwrap(), None, "outside the history");
        // the model's own are never replaced
        m.adopt_properties(&[("part_number", "P-2")]);
        assert_eq!(m.properties().get("part_number").unwrap().value, "P-1");
    }
}
