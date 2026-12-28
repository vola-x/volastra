//! Each solid body's part number and description: what a
//! body is called once it goes into an assembly as a part of its own, and
//! what a BOM lists for it.
//!
//! Three places say it, each over the one before:
//! the part's rule, every body's default ([`BodyNumbers::rule`], the
//! Properties panel's Bodies section); a body's own rule for every
//! configuration ([`BodyNumbers::own`], the Configuration table's All
//! configurations column); and a configuration's own text for a body
//! ([`Configuration::bodies`], that configuration's cell). A rule is a
//! property's text: `{{names}}` in it are filled in as the configuration it
//! is read in has them, the variables, the properties (`part_number`,
//! `description`, `title`), `body` (the body's name) and `configuration`
//! (its name). So the uprights of a rack that only changes in length keep
//! one number (their own rule leaves the configuration out) while its
//! shelves carry it.
//!
//! Kept with the variables, so every change is one undo step and saves with
//! them, and none of it is in [`crate::Document::fingerprint`]: a number
//! builds nothing and puts no configuration out of date.

use crate::configurations::{Configuration, ConfigurationError, ConfigurationId, DEFAULT_NAME};
use crate::history::Model;
use crate::object::{Data, ObjectId};
use crate::variables::Variables;
use cad_core::properties::{BODY_ALONE, BodyComesTo, BodyField, BodyRole, BodySource, TextNames};
use cad_core::text_vars::Scope;
use cad_words::model::body_numbers as words;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A body's two texts as one place says them; none: that place says
/// nothing of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyText {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl BodyText {
    pub fn get(&self, field: BodyField) -> Option<&str> {
        match field {
            BodyField::PartNumber => self.part_number.as_deref(),
            BodyField::Description => self.description.as_deref(),
        }
    }

    /// Sets one text; empty or blank: none (the place says nothing of it).
    pub fn set(&mut self, field: BodyField, text: &str) {
        let t = text.trim();
        let v = (!t.is_empty()).then(|| t.to_owned());
        match field {
            BodyField::PartNumber => self.part_number = v,
            BodyField::Description => self.description = v,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.part_number.is_none() && self.description.is_none()
    }
}

/// The part's rule and each body's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyNumbers {
    /// The part's rule; a text it does not set is
    /// [`BodyField::default_rule`].
    #[serde(default, skip_serializing_if = "BodyText::is_empty")]
    pub rule: BodyText,
    /// A body's own rule for every configuration, by its lasting id. An id
    /// whose body is gone from the build stays (it may come back); one whose
    /// feature is deleted goes in the delete's step, which an undo takes back
    /// (`Model::forget_bodies`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub own: BTreeMap<ObjectId, BodyText>,
    /// What a body is where the user said it, by its
    /// lasting id; one not here is [`Variables::body_role`]'s default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub roles: BTreeMap<ObjectId, BodyRole>,
}

impl BodyNumbers {
    pub fn is_empty(&self) -> bool {
        self.rule.is_empty() && self.own.is_empty() && self.roles.is_empty()
    }

    /// The part's rule for `field`, its default where it sets none.
    pub fn rule(&self, field: BodyField) -> &str {
        self.rule.get(field).unwrap_or(field.default_rule())
    }
}

/// A body as its numbering reads it, in one configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedBody {
    pub id: ObjectId,
    /// What `{{body}}` is: its name, or the name of the body a pattern or
    /// Move/Copy copied it from where it has none of its own (the engine's
    /// to say).
    pub name: String,
}

/// What a body's rule reads in one configuration, worked out once for
/// every body read there ([`Variables::body_names`]).
pub struct BodyNames {
    id: ConfigurationId,
    /// The variables as that configuration has them; made when a rule
    /// first names anything.
    names: Option<TextNames>,
    /// The configuration's name, the model's (its title there) and every
    /// property as text there.
    configuration: String,
    title: String,
    properties: Option<BTreeMap<String, String>>,
}

impl Variables {
    /// What `body` is: as the user said, else its own
    /// part where it has a number or description of its own anywhere (a
    /// part numbered before roles were said keeps them), else a piece of
    /// the part.
    pub fn body_role(&self, body: ObjectId) -> BodyRole {
        if let Some(r) = self.bodies.roles.get(&body) {
            return *r;
        }
        let said = self.bodies.own.contains_key(&body)
            || self
                .configurations
                .list
                .iter()
                .any(|c| c.bodies.contains_key(&body));
        if said { BodyRole::Own } else { BodyRole::Part }
    }

    /// What a body's rule reads in configuration `id` (none: the one
    /// showing), `title` the model's name.
    pub fn body_names(&self, id: Option<ConfigurationId>, title: &str) -> BodyNames {
        let all = &self.configurations;
        let id = id.unwrap_or(all.showing);
        let here = all.get(id);
        BodyNames {
            id,
            names: None,
            configuration: here.map_or(DEFAULT_NAME, |c| c.name.as_str()).to_owned(),
            // a configuration's own title over the model's name
            title: here
                .and_then(|c| c.properties.get("title"))
                .map_or(title, String::as_str)
                .to_owned(),
            properties: None,
        }
    }

    /// What `field` of `body` comes to in the configuration `names` are
    /// for: that configuration's own text for it, else the body's own rule,
    /// else the part's, filled in as that configuration has its names.
    pub fn body_text(
        &self,
        names: &mut BodyNames,
        body: &NamedBody,
        field: BodyField,
    ) -> BodyComesTo {
        let all = &self.configurations;
        let here = all.get(names.id);
        let (value, source) = match (
            here.and_then(|c| c.bodies.get(&body.id))
                .and_then(|t| t.get(field)),
            self.bodies.own.get(&body.id).and_then(|t| t.get(field)),
        ) {
            (Some(t), _) => (t.to_owned(), BodySource::Configuration),
            (None, Some(t)) => (t.to_owned(), BodySource::Body),
            (None, None) => (self.bodies.rule(field).to_owned(), BodySource::Part),
        };
        if !value.contains("{{") {
            return BodyComesTo {
                shown: value.clone(),
                value,
                source,
                problems: vec![],
            };
        }
        let id = names.id;
        let vars = names.names.get_or_insert_with(|| {
            match (id != all.showing)
                .then(|| self.in_configuration(id))
                .flatten()
            {
                Some(there) => there.text_names(),
                None => self.text_names(),
            }
        });
        let properties = names
            .properties
            .get_or_insert_with(|| self.property_values(Some(id)));
        // the part's default rule where the part's own text it starts with
        // comes to nothing in this configuration (a new part has no part
        // number): the body's name alone, not "-Extrude1". A
        // rule anyone wrote, the part's or a body's, reads as written; the
        // part's typed the same as the default is the default, as the
        // Properties panel shows the two alike.
        let alone = source == BodySource::Part
            && value == field.default_rule()
            && properties
                .get(field.property())
                .is_none_or(|v| v.trim().is_empty());
        let rule = if alone { BODY_ALONE } else { value.as_str() };
        let mut scope = Scope::new(words::BODY.text());
        for (key, shown) in properties.iter() {
            scope.text(key, shown.clone(), "");
        }
        scope.text("title", names.title.clone(), words::THE_MODELS_NAME.text());
        scope.text("body", body.name.clone(), words::THE_BODYS_NAME.text());
        scope.text(
            "configuration",
            names.configuration.clone(),
            words::THE_CONFIGURATIONS_NAME.text(),
        );
        let (shown, problems) = vars.render_within(rule, scope);
        BodyComesTo {
            value,
            source,
            shown,
            problems,
        }
    }
}

impl<D: Data> Model<D> {
    /// Says what `bodies` are; what they were typed
    /// stays, unread while they are not their own part.
    pub fn set_body_role(&mut self, bodies: &[ObjectId], role: BodyRole) {
        let mut vars = self.doc.variables().clone();
        for b in bodies {
            vars.bodies.roles.insert(*b, role);
        }
        self.set_variables(vars);
    }

    /// Sets the part's rule for `field`; empty: its default again.
    pub fn set_body_rule(&mut self, field: BodyField, text: &str) {
        let mut vars = self.doc.variables().clone();
        vars.bodies.rule.set(field, text);
        self.set_variables(vars);
    }

    /// Sets `field` of `body` in configuration `id` (none: its own rule,
    /// for every configuration); empty: none there, so the place before
    /// it says it again.
    pub fn set_body_text(
        &mut self,
        id: Option<ConfigurationId>,
        body: ObjectId,
        field: BodyField,
        text: &str,
    ) -> Result<(), ConfigurationError> {
        let mut vars = self.doc.variables().clone();
        match id {
            None => {
                let own = vars.bodies.own.entry(body).or_default();
                own.set(field, text);
                if own.is_empty() {
                    vars.bodies.own.remove(&body);
                }
            }
            Some(id) => {
                let Some(c) = vars.configurations.list.iter_mut().find(|c| c.id == id) else {
                    return Err(ConfigurationError(
                        words::THAT_CONFIGURATION_IS_NO_LONGER_IN.into(),
                    ));
                };
                let c: &mut Configuration = Arc::make_mut(c);
                let t = c.bodies.entry(body).or_default();
                t.set(field, text);
                if t.is_empty() {
                    c.bodies.remove(&body);
                }
            }
        }
        self.set_variables(vars);
        Ok(())
    }
}

/// A rename of variable `from` in every body text: the part's rule, each
/// body's own and each configuration's own.
pub(crate) fn rename_variable(vars: &mut Variables, from: &str, to: &str) {
    let renamed = |t: &mut BodyText| {
        for f in BodyField::ALL {
            if let Some(v) = t.get(f) {
                let r = cad_core::text_vars::rename_in_text(v, from, to);
                t.set(f, &r);
            }
        }
    };
    renamed(&mut vars.bodies.rule);
    vars.bodies.own.values_mut().for_each(renamed);
    for c in &mut vars.configurations.list {
        if c.bodies.is_empty() {
            continue;
        }
        Arc::make_mut(c).bodies.values_mut().for_each(renamed);
    }
}

#[cfg(test)]
mod tests {
    use super::NamedBody;
    use crate::object::{Data, ObjectId};
    use crate::{ConfigurationId, Model};
    use cad_core::properties::BodyField;

    /// A feature library of one kind, enough for a document's variables.
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct Box1;

    impl Data for Box1 {
        fn links(&self) -> Vec<ObjectId> {
            vec![]
        }
    }

    fn step<T>(m: &mut Model<Box1>, f: impl FnOnce(&mut Model<Box1>) -> T) -> T {
        m.begin("Edit").unwrap();
        let out = f(m);
        m.commit().unwrap();
        out
    }

    fn text(m: &Model<Box1>, id: Option<ConfigurationId>, field: BodyField) -> String {
        let vars = m.doc.variables();
        let mut names = vars.body_names(id, "Rack");
        let body = NamedBody {
            id: ObjectId(7),
            name: "Extrude1".into(),
        };
        vars.body_text(&mut names, &body, field).shown
    }

    /// With no part number the default rule's number is the
    /// body's name alone, never "-Extrude1", and its description never
    /// starts with ", "; with one, the compound number. Read per
    /// configuration, and a rule anyone wrote reads as written.
    #[test]
    fn the_default_rule_with_no_part_number_is_the_body_s_name() {
        let mut m: Model<Box1> = Model::new();
        assert_eq!(text(&m, None, BodyField::PartNumber), "Extrude1");
        assert_eq!(text(&m, None, BodyField::Description), "Extrude1");
        // a configuration with a number of its own, the model none
        let long = step(&mut m, |m| m.add_configuration("Long")).unwrap();
        step(&mut m, |m| {
            m.set_configuration_property(long, "part_number", "R-2")
        })
        .unwrap();
        let default = m.configurations().default;
        assert_eq!(text(&m, Some(long), BodyField::PartNumber), "R-2-Extrude1");
        assert_eq!(text(&m, Some(default), BodyField::PartNumber), "Extrude1");
        step(&mut m, |m| m.set_property("part_number", "R-1")).unwrap();
        step(&mut m, |m| m.set_property("description", "Rack")).unwrap();
        assert_eq!(
            text(&m, Some(default), BodyField::PartNumber),
            "R-1-Extrude1"
        );
        assert_eq!(
            text(&m, Some(default), BodyField::Description),
            "Rack, Extrude1"
        );
        // the part's own rule, written: as written, dash and all
        step(&mut m, |m| m.set_property("part_number", "")).unwrap();
        step(&mut m, |m| {
            m.set_body_rule(BodyField::PartNumber, "{{part_number}}/{{body}}")
        });
        assert_eq!(text(&m, Some(default), BodyField::PartNumber), "/Extrude1");
    }
}
