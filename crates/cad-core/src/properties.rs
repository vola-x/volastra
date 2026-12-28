//! A model's properties: metadata that drives nothing in
//! the model, read by drawings, the PDM and what is outside the app. Not
//! `crate::property`, which is the engine's typed view of an object's
//! fields for inspection.
//!
//! Four groups, the Properties panel's headings. *Core* ones every model
//! has: its title (the model's name, never kept here), part number and
//! description. *Template* ones come from the one template the model uses, *Model* ones are the model's own. *Physical* ones are
//! always worked out from the model (material, mass, volume, surface area,
//! centre of mass) and never typed, so they are not kept here either: only
//! their keys are, so that nothing else takes them.
//!
//! A property is shown by its name as typed (`Lead time`) and known to a
//! drawing's text and to the PDM by a key made from it (`lead_time`,
//! [`key_for`]). Keys share the names a drawing's text reads with the
//! variables, so a key a variable has is refused, and a variable cannot
//! take a property's key. A value is text whatever its kind, empty when it
//! is not set: a Number is a number (its unit the definition's, free text,
//! never one of the expression language's), a Choice one of its list, Yes
//! or No `yes` or `no`, and a Text may name variables in double braces as a
//! drawing's text does ([`Kind::shown`], through [`crate::text_vars`]).
//!
//! The model keeps one value of each; a configuration may have its own,
//! kept by the configuration by key, so what a property comes to in a
//! configuration is that one's, else the model's. That map is the model's
//! (`cad_model::Configuration::properties`); here, the list.

use crate::text_vars::{Problem, Rendered, Resolver, Scope};
use cad_words::Text;
use cad_words::core::properties as words;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The keys of the core properties: always defined, in this order. Title
/// is the model's name and is not kept with the others (its row is read
/// only); a configuration may still have a title of its own (the
/// protocol's, which nothing in the app sets).
pub const CORE: [&str; 3] = ["title", "part_number", "description"];

/// The core properties kept here, with the names they show by.
const KEPT_CORE: [(&str, &str); 2] = [
    ("part_number", "Part number"),
    ("description", "Description"),
];

/// The keys of the physical properties, worked out from the model and
/// never typed.
pub const PHYSICAL: [&str; 5] = [
    "material",
    "mass",
    "volume",
    "surface_area",
    "centre_of_mass",
];

/// Decimals a number named in a text shows with, as a new drawing's text
/// shows them (trailing zeros dropped).
pub const PRECISION: u8 = 2;

/// What kind of value a property takes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    /// Any text; `{{name}}` in it names a variable.
    #[default]
    Text,
    /// A number, with the unit the definition gives (`d`, `kg`), shown
    /// after it.
    Number {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        unit: String,
    },
    /// One of the definition's list.
    Choice {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        choices: Vec<String>,
    },
    /// Yes or No.
    YesNo,
}

/// A Yes or No property's value as text: what a drawing, a BOM and the
/// configuration table read. English, as a value a document prints is;
/// compare with these, never a typed word.
pub const YES_SHOWN: &str = "Yes";
pub const NO_SHOWN: &str = "No";

impl Kind {
    /// `value` as it is kept for this kind (empty: not set), or why it
    /// cannot be one: a Number that is not one, a Choice not in the list.
    pub fn check(&self, name: &str, value: &str) -> Result<String, PropertyError> {
        let v = value.trim();
        if v.is_empty() {
            return Ok(String::new());
        }
        match self {
            Kind::Text => Ok(v.to_owned()),
            Kind::Number { unit } => {
                // the unit typed after it, as it shows, is taken off
                let bare = match unit.trim() {
                    "" => v,
                    u => v.strip_suffix(u).map_or(v, str::trim_end),
                };
                match bare.parse::<f64>() {
                    Ok(n) if n.is_finite() => Ok(bare.to_owned()),
                    _ => refused(words::name_is_a_number_v_is(name, v)),
                }
            }
            Kind::Choice { choices } => {
                let lower = v.to_lowercase();
                match choices.iter().find(|c| c.to_lowercase() == lower) {
                    Some(c) => Ok(c.clone()),
                    None => refused(words::name_is_one_of_choices_v(
                        cad_words::or_list_text(choices),
                        name,
                        v,
                    )),
                }
            }
            Kind::YesNo => match v.to_lowercase().as_str() {
                "yes" | "y" | "true" | "1" => Ok("yes".into()),
                "no" | "n" | "false" | "0" => Ok("no".into()),
                _ => refused(words::name_is_yes_or_no_v(name, v)),
            },
        }
    }

    /// What a kept `value` comes to as text: a Text's `{{names}}` filled
    /// in by `names` (the variables as the configuration it is read in has
    /// them), a Number with its unit, Yes or No as said.
    pub fn shown(&self, value: &str, names: &Resolver) -> Rendered {
        if value.is_empty() {
            return Rendered::default();
        }
        let text = match self {
            Kind::Text => return names.render(value),
            Kind::Number { unit } if !unit.trim().is_empty() => {
                format!("{value} {}", unit.trim())
            }
            Kind::Number { .. } | Kind::Choice { .. } => value.to_owned(),
            Kind::YesNo => {
                if value == "yes" {
                    YES_SHOWN.into()
                } else {
                    NO_SHOWN.into()
                }
            }
        };
        Rendered {
            text,
            problems: vec![],
        }
    }

    /// The kind as the user sees it named.
    pub fn label(&self) -> &'static str {
        match self {
            Kind::Text => words::TEXT.text(),
            Kind::Number { .. } => words::NUMBER.text(),
            Kind::Choice { .. } => words::CHOICE.text(),
            Kind::YesNo => words::YES_OR_NO.text(),
        }
    }

    /// The kind as it is kept: a unit trimmed, a Choice's list trimmed,
    /// none empty, none twice, and at least one.
    pub fn tidied(&self) -> Result<Kind, PropertyError> {
        Ok(match self {
            Kind::Number { unit } => Kind::Number {
                unit: unit.trim().to_owned(),
            },
            Kind::Choice { choices } => {
                let mut list: Vec<String> = vec![];
                for c in choices.iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
                    if list.iter().any(|x| x.to_lowercase() == c.to_lowercase()) {
                        return refused(words::c_is_in_the_list_twice(c));
                    }
                    list.push(c.to_owned());
                }
                if list.is_empty() {
                    return refused(words::A_CHOICE_NEEDS_A_LIST_TO);
                }
                Kind::Choice { choices: list }
            }
            k => k.clone(),
        })
    }
}

/// Which of the panel's sections a property is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Every model has it.
    Core,
    /// From the template the model uses.
    Template,
    /// The model's own.
    #[default]
    Model,
}

/// One property: its definition and the model's value.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Property {
    /// What a drawing's text and the PDM know it by ([`key_for`] of its
    /// name).
    pub key: String,
    /// As the user typed it.
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub group: Group,
    /// Set before the model can be released; never stops a save or a
    /// commit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// What its value starts as when it is added (a template's).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub starts: String,
    /// The model's value, the same in every configuration that has none of
    /// its own; empty: not set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// The keys it had before a rename that no property has now: a
    /// drawing closed through the rename still says `{{old}}` and reads
    /// this one by it, as a variable's former names are read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former: Vec<String>,
}

impl Property {
    fn core(key: &str, name: &str) -> Property {
        Property {
            key: key.into(),
            name: name.into(),
            kind: Kind::Text,
            group: Group::Core,
            ..Default::default()
        }
    }

    pub fn is_core(&self) -> bool {
        self.group == Group::Core
    }

    /// Its name as it is shown: a core one's in the language showing, any
    /// other as it was typed.
    pub fn shown_name(&self) -> &str {
        match self.key.as_str() {
            "part_number" if self.is_core() => words::PART_NUMBER.text(),
            "description" if self.is_core() => words::DESCRIPTION.text(),
            _ => &self.name,
        }
    }

    /// A core property with nothing said of it: what every model has.
    fn is_plain(&self) -> bool {
        self.is_core() && self.value.is_empty() && !self.required && self.former.is_empty()
    }
}

/// A property as a document's state lists it (`Part::properties`,
/// `Assembly::properties`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PropertyState {
    #[serde(flatten)]
    pub property: Property,
    /// Its value in the configuration showing: that one's own, else the
    /// model's (`value`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub here: String,
    /// What `here` comes to as text ([`Kind::shown`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub shown: String,
    /// What could not be filled in of a text, in the app's words.
    #[serde(
        with = "cad_words::wire::vec",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub problems: Vec<cad_words::Text>,
    /// Some configuration has a value of its own: the model's is not what
    /// every configuration comes to, and it is changed in the table.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub varies: bool,
}

/// What a property's value comes to in one configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComesTo {
    /// The value as kept there: the configuration's own, else the model's.
    pub value: String,
    /// It is the configuration's own.
    pub own: bool,
    /// As text, braces filled in ([`Kind::shown`]).
    pub shown: String,
    /// What could not be filled in, in the app's words.
    pub problems: Vec<cad_words::Text>,
}

/// The variables a text reads, as one configuration has them: each with
/// its value (a number in internal units, as a drawing's text reads a
/// part's), or why it has none.
#[derive(Clone, Debug, Default)]
pub struct TextNames {
    resolver: Resolver,
    no_value: BTreeMap<String, cad_words::Text>,
}

impl TextNames {
    pub fn new(vars: impl IntoIterator<Item = (String, Result<f64, cad_words::Text>)>) -> Self {
        let mut scope = Scope::new(words::VARIABLES.text());
        let mut no_value = BTreeMap::new();
        for (name, v) in vars {
            match v {
                Ok(v) => {
                    scope.number(&name, v, "");
                }
                Err(why) => {
                    no_value.insert(name, why);
                }
            }
        }
        TextNames {
            resolver: Resolver::new(PRECISION).with(scope),
            no_value,
        }
    }

    /// A problem filling in a text, as the user reads it: a variable that
    /// has no value says so rather than that nothing is called so.
    fn said(&self, p: &Problem) -> cad_words::Text {
        // a sentence starts with a capital, a name's first letter too
        let capital = |s: &str| {
            let mut s = s.to_owned();
            if let Some(f) = s.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            s
        };
        match p {
            Problem::Unknown(n) => match self.no_value.get(n) {
                Some(why) => words::n_has_no_value_why(n, why.clone()),
                None => words::no_variable_is_called_n(n),
            },
            Problem::Cycle(n) => crate::text_vars::refers_to_itself(&capital(n)),
            Problem::Syntax(m) | Problem::Math(m) => cad_words::Text::verbatim(capital(m)),
        }
    }
}

impl Property {
    /// What it comes to in a configuration whose own value of it is
    /// `own` (none: the model's), a text's braces filled in by the
    /// variables `make` gives, made once in `names` for every property of
    /// that configuration and only when a text names any.
    pub fn comes_to(
        &self,
        own: Option<&str>,
        names: &mut Option<TextNames>,
        make: impl FnOnce() -> TextNames,
    ) -> ComesTo {
        let value = own.unwrap_or(&self.value).to_owned();
        let plain = TextNames::default();
        let reads = if self.kind == Kind::Text && value.contains("{{") {
            &*names.get_or_insert_with(make)
        } else {
            &plain
        };
        let Rendered { text, problems } = self.kind.shown(&value, &reads.resolver);
        ComesTo {
            own: own.is_some(),
            shown: text,
            problems: problems.iter().map(|x| reads.said(x)).collect(),
            value,
        }
    }
}

impl PropertyState {
    /// The listing's row of `property` in the configuration showing.
    pub fn of(property: &Property, here: ComesTo, varies: bool) -> PropertyState {
        PropertyState {
            property: property.clone(),
            here: here.value,
            shown: here.shown,
            problems: here.problems,
            varies,
        }
    }
}

/// Why a change to the properties is refused, in the app's words.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PropertyError(pub Text);

fn refused<T>(why: impl Into<Text>) -> Result<T, PropertyError> {
    Err(PropertyError(why.into()))
}

/// The key a property called `name` is known by: lower case, each run of
/// anything that cannot be in a name one `_`, none at either end
/// (`Lead time` is `lead_time`, `Weight (kg)` `weight_kg`); one that would
/// start with a digit starts with `_`. None for a name of no letters or
/// digits.
pub fn key_for(name: &str) -> Option<String> {
    let mut out = String::new();
    let mut gap = false;
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('_');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    if out.is_empty() {
        return None;
    }
    if out.starts_with(|c: char| c.is_ascii_digit() || !c.is_alphabetic()) {
        out.insert(0, '_');
    }
    Some(out)
}

/// Whether `key` is never a property's: a core or physical property's,
/// a unit, a function, `pi`, or what a drawing's text reads of the model.
pub fn reserved(key: &str) -> bool {
    CORE.contains(&key) || PHYSICAL.contains(&key) || crate::expr::name_problem(key).is_some()
}

/// A document's properties: the core ones first, in [`CORE`]'s order,
/// then the template's, then the model's own, each group in the user's
/// order. Kept with the document's variables (`cad_model::Variables`),
/// so every change is an undo step and saves with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Stored", into = "Stored")]
pub struct Properties {
    list: Vec<Property>,
    /// The model's copy of the template it uses: its
    /// properties are the list's Template ones. A copy, so a file opens
    /// anywhere, whoever has the template.
    template: Option<Template>,
}

impl Default for Properties {
    fn default() -> Self {
        Properties {
            list: KEPT_CORE
                .iter()
                .map(|(k, n)| Property::core(k, n))
                .collect(),
            template: None,
        }
    }
}

/// How the properties are kept: the list alone (as before templates), or
/// the list and the template's copy.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Stored {
    Full {
        list: Vec<Property>,
        template: Template,
    },
    List(Vec<Property>),
}

impl From<Stored> for Properties {
    fn from(s: Stored) -> Self {
        match s {
            Stored::List(list) => Properties::from(list),
            Stored::Full { list, template } => Properties {
                template: Some(template),
                ..Properties::from(list)
            },
        }
    }
}

impl From<Properties> for Stored {
    fn from(p: Properties) -> Self {
        let template = p.template.clone();
        let list = Vec::<Property>::from(p);
        match template {
            Some(template) => Stored::Full { list, template },
            None => Stored::List(list),
        }
    }
}

/// A list as read (a file, a journal): the core ones put first whatever
/// it says of them, each defined once.
impl From<Vec<Property>> for Properties {
    fn from(read: Vec<Property>) -> Self {
        let mut out = Properties::default();
        for p in read {
            if let Some(core) = out.list.iter_mut().find(|c| c.is_core() && c.key == p.key) {
                core.required = p.required;
                core.value = p.value;
                core.former = p.former;
                continue;
            }
            if p.is_core() || reserved(&p.key) || out.list.iter().any(|x| x.key == p.key) {
                continue;
            }
            out.list.push(p);
        }
        out.list.sort_by_key(|p| p.group);
        out
    }
}

/// As it is kept: the core ones only where something is said of them.
impl From<Properties> for Vec<Property> {
    fn from(p: Properties) -> Self {
        p.list.into_iter().filter(|p| !p.is_plain()).collect()
    }
}

impl Properties {
    /// Nothing said: the core ones as every model has them, no others, no
    /// template.
    pub fn is_empty(&self) -> bool {
        self.template.is_none() && self.list.iter().all(Property::is_plain)
    }

    /// The model's copy of the template it uses.
    pub fn template(&self) -> Option<&Template> {
        self.template.as_ref()
    }

    /// Every property, in order.
    pub fn list(&self) -> &[Property] {
        &self.list
    }

    pub fn get(&self, key: &str) -> Option<&Property> {
        self.list.iter().find(|p| p.key == key)
    }

    /// The property a drawing's text names by `key`: its own, or one it
    /// had before a rename.
    pub fn named(&self, key: &str) -> Option<&Property> {
        self.get(key)
            .or_else(|| self.list.iter().find(|p| p.former.iter().any(|f| f == key)))
    }

    fn get_mut(&mut self, key: &str) -> Result<&mut Property, PropertyError> {
        match self.list.iter_mut().find(|p| p.key == key) {
            Some(p) => Ok(p),
            None => refused(words::the_model_has_no_property_key(key)),
        }
    }

    /// Whether a variable may be called `name`: no property is known by
    /// it.
    pub fn takes(&self, name: &str) -> Option<cad_words::Text> {
        self.get(name)
            .map(|p| words::name_is_taken_by_the_property(name, &p.name))
    }

    /// Why `name` cannot be a property's (`of`: the one being renamed), as
    /// [`Properties::add`] and [`Properties::rename`] refuse it: what the
    /// app says under the field before anything is sent.
    pub fn name_problem(
        &self,
        name: &str,
        of: Option<&str>,
        variable: &dyn Fn(&str) -> bool,
    ) -> Option<Text> {
        self.key_checked(name, of, variable).err().map(|e| e.0)
    }

    /// The key a property called `name` is known by, checked: a name, of
    /// no other property (`of`: the one being renamed), its key no other
    /// property's nor reserved, nor a variable's (`variable`).
    fn key_checked(
        &self,
        name: &str,
        of: Option<&str>,
        variable: &dyn Fn(&str) -> bool,
    ) -> Result<(String, String), PropertyError> {
        let name = name.trim();
        if name.is_empty() {
            return refused(words::A_PROPERTY_NEEDS_A_NAME);
        }
        let Some(key) = key_for(name) else {
            return refused(words::name_is_not_a_name_it(name));
        };
        let lower = name.to_lowercase();
        if let Some(p) = self.list.iter().find(|p| {
            Some(p.key.as_str()) != of && (p.name.to_lowercase() == lower || p.key == key)
        }) {
            return refused(words::name_is_another_propertys_name(&p.name));
        }
        if reserved(&key) {
            return refused(words::name_is_taken_it_is_a(name));
        }
        if variable(&key) {
            return refused(words::name_is_taken_by_the_variable(&key, name));
        }
        Ok((name.to_owned(), key))
    }

    /// Adds a model property called `name`, last of the model's own: its
    /// value what it starts as. Answers its key. `variable` says whether a
    /// variable has a name.
    pub fn add(
        &mut self,
        name: &str,
        kind: &Kind,
        required: bool,
        starts: &str,
        variable: &dyn Fn(&str) -> bool,
    ) -> Result<String, PropertyError> {
        let (name, key) = self.key_checked(name, None, variable)?;
        let kind = kind.tidied()?;
        let starts = kind.check(&name, starts)?;
        // a key another had before is this one's now
        for p in &mut self.list {
            p.former.retain(|f| *f != key);
        }
        self.list.push(Property {
            key: key.clone(),
            name,
            kind,
            group: Group::Model,
            required,
            value: starts.clone(),
            starts,
            former: vec![],
        });
        Ok(key)
    }

    /// Renames a property; its key follows its name, the old one kept as
    /// a former one. Answers the new key. Core ones keep theirs.
    pub fn rename(
        &mut self,
        key: &str,
        name: &str,
        variable: &dyn Fn(&str) -> bool,
    ) -> Result<String, PropertyError> {
        let p = self.get(key).ok_or_else(|| gone(key))?;
        if p.is_core() {
            return refused(words::name_is_a_property_every_model(&p.name));
        }
        if p.group == Group::Template {
            return refused(words::name_is_the_templates_it_is(&p.name));
        }
        let (name, new) = self.key_checked(name, Some(key), variable)?;
        for p in &mut self.list {
            p.former.retain(|f| *f != new);
        }
        let p = self.get_mut(key)?;
        p.name = name;
        if new != key {
            p.former.push(key.to_owned());
            p.key = new.clone();
        }
        Ok(new)
    }

    /// Deletes a property; never a core one.
    pub fn remove(&mut self, key: &str) -> Result<Property, PropertyError> {
        let at = self
            .list
            .iter()
            .position(|p| p.key == key)
            .ok_or_else(|| gone(key))?;
        if self.list[at].is_core() {
            return refused(words::name_is_a_property_every_model_2(
                &(self.list[at].name),
            ));
        }
        if self.list[at].group == Group::Template {
            return refused(words::name_is_the_templates_remove_template(
                &(self.list[at].name),
            ));
        }
        Ok(self.list.remove(at))
    }

    /// Moves a property to place `to` among those of its group.
    pub fn move_to(&mut self, key: &str, to: usize) -> Result<(), PropertyError> {
        let at = self
            .list
            .iter()
            .position(|p| p.key == key)
            .ok_or_else(|| gone(key))?;
        let group = self.list[at].group;
        if group == Group::Core {
            return refused(words::THE_PROPERTIES_EVERY_MODEL_HAS_KEEP);
        }
        let p = self.list.remove(at);
        let first = self
            .list
            .iter()
            .position(|x| x.group == group)
            .unwrap_or_else(|| {
                // the group is empty now: where it goes among the others
                self.list
                    .iter()
                    .position(|x| x.group > group)
                    .unwrap_or(self.list.len())
            });
        let count = self.list.iter().filter(|x| x.group == group).count();
        self.list.insert(first + to.min(count), p);
        Ok(())
    }

    /// The model's value of a property, checked by its kind: answers it
    /// as kept.
    pub fn set_value(&mut self, key: &str, value: &str) -> Result<String, PropertyError> {
        let p = self.get_mut(key)?;
        let value = p.kind.check(&p.name, value)?;
        p.value = value.clone();
        Ok(value)
    }

    pub fn set_required(&mut self, key: &str, required: bool) -> Result<(), PropertyError> {
        self.get_mut(key)?.required = required;
        Ok(())
    }

    /// Changes the kind of a property: refused while one of its values (the
    /// model's, what it starts as, or `others`, the configurations' own, by
    /// the configuration's name) does not fit the new kind, naming it.
    /// Answers each value as the new kind keeps it (`yes` for `Yes`), the
    /// model's and what it starts as set here.
    pub fn set_kind<'a>(
        &mut self,
        key: &str,
        kind: &Kind,
        others: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<Vec<(String, String)>, PropertyError> {
        let p = self.get(key).ok_or_else(|| gone(key))?;
        if p.is_core() {
            return refused(words::name_is_text_in_every_model(&p.name));
        }
        if p.group == Group::Template {
            return refused(words::name_is_the_templates_its_kind(&p.name));
        }
        let kind = kind.tidied()?;
        let in_config = |there: &str, e: PropertyError| {
            PropertyError(words::trim_end_matches_in_configuration_there(
                there,
                e.0.to_string().trim_end_matches('.'),
            ))
        };
        let value = kind.check(&p.name, &p.value)?;
        let starts = kind.check(&p.name, &p.starts)?;
        let mut kept = vec![];
        for (there, v) in others {
            let v = kind.check(&p.name, v).map_err(|e| in_config(there, e))?;
            kept.push((there.to_owned(), v));
        }
        let p = self.get_mut(key)?;
        p.kind = kind;
        p.value = value;
        p.starts = starts;
        Ok(kept)
    }

    /// Every use of variable `from` in a text's braces names `to`: the
    /// model's values and what they start as (a configuration's own are
    /// its owner's to rename, with [`crate::text_vars::rename_in_text`]).
    pub fn rename_variable(&mut self, from: &str, to: &str) {
        for p in self.list.iter_mut().filter(|p| p.kind == Kind::Text) {
            p.value = crate::text_vars::rename_in_text(&p.value, from, to);
            p.starts = crate::text_vars::rename_in_text(&p.starts, from, to);
        }
    }

    /// The first property whose value (or what it starts as) names
    /// variable `name` in its braces.
    pub fn using(&self, name: &str) -> Option<&Property> {
        self.list.iter().find(|p| {
            p.kind == Kind::Text
                && (crate::text_vars::names_in(&p.value)
                    .iter()
                    .any(|n| n == name)
                    || crate::text_vars::names_in(&p.starts)
                        .iter()
                        .any(|n| n == name))
        })
    }
}

fn gone(key: &str) -> PropertyError {
    PropertyError(words::the_model_has_no_property_key(key))
}

/// A required property with no value somewhere: the
/// configurations where it comes to nothing, by id; none listed, the model
/// (it has one configuration). What the panel's line and the table's bar
/// count, and what stops a release.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Missing {
    pub key: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<crate::ids::ConfigurationId>,
}

impl Missing {
    /// How many values it lacks: one a configuration, or the model's.
    pub fn count(&self) -> usize {
        self.configurations.len().max(1)
    }
}

// ------------------------------------------------------------- templates

/// A property as a template lists it: its name (its key
/// made from it as a model property's is), kind, whether it is required and
/// what its value starts as. A core one (`Part number`, `Description`) is
/// always text and says only whether it is required and what it starts as.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateProperty {
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub starts: String,
}

impl TemplateProperty {
    /// The key a model knows it by.
    pub fn key(&self) -> Option<String> {
        key_for(&self.name)
    }

    /// One every model has.
    pub fn is_core(&self) -> bool {
        self.key()
            .is_some_and(|k| KEPT_CORE.iter().any(|(c, _)| *c == k))
    }
}

/// Where a template is kept: what a model's copy says it came from, so its
/// panel can say when the template has moved on (Update). Nothing follows
/// it by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum TemplateFrom {
    /// The user's own, in the library, by an id lasting through renames.
    Library { id: String },
    /// The organisation's in the PDM, at a revision.
    /// The PDM's id, as text: this crate does not know it.
    Shared { id: String, revision: u32 },
}

/// A named list of property definitions: a model using
/// it has them as its Template properties. The user's own are kept in the
/// library, the organisation's in the PDM as revisions; a model keeps a
/// copy of the one it uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<TemplateFrom>,
    #[serde(default)]
    pub properties: Vec<TemplateProperty>,
}

impl Template {
    /// As its pill says it: its name, a shared one's revision after it.
    pub fn label(&self) -> cad_words::Text {
        match &self.from {
            Some(TemplateFrom::Shared { revision, .. }) => {
                words::name_rev_revision(&self.name, revision)
            }
            _ => cad_words::Text::verbatim(self.name.clone()),
        }
    }

    /// Its definitions without where it came from: what a copy is compared
    /// with the template by.
    pub fn same_as(&self, other: &Template) -> bool {
        self.name == other.name && self.properties == other.properties
    }

    /// The template as it is kept: a name, each property named once (case
    /// aside) with a key no other has, never a physical one, a unit's or a
    /// function's; each kind tidied and each start of its kind; a core one
    /// text, under its own name.
    pub fn tidied(&self) -> Result<Template, PropertyError> {
        let name = self.name.trim();
        if name.is_empty() {
            return refused(words::A_TEMPLATE_NEEDS_A_NAME);
        }
        let mut out = Template {
            name: name.to_owned(),
            from: self.from.clone(),
            properties: vec![],
        };
        let mut keys: Vec<String> = vec![];
        for p in &self.properties {
            let pname = p.name.trim();
            if pname.is_empty() {
                return refused(words::EACH_OF_A_TEMPLATES_PROPERTIES_NEEDS);
            }
            let Some(key) = key_for(pname) else {
                return refused(words::pname_is_not_a_name_it(pname));
            };
            if keys.contains(&key) {
                return refused(words::pname_is_in_the_template_twice(pname));
            }
            let core = KEPT_CORE.iter().find(|(c, _)| *c == key);
            if core.is_none() && reserved(&key) {
                return refused(words::pname_is_taken_it_is_a(pname));
            }
            let kind = match core {
                Some(_) => Kind::Text,
                None => p.kind.tidied()?,
            };
            let starts = kind.check(pname, &p.starts)?;
            keys.push(key);
            out.properties.push(TemplateProperty {
                name: match core {
                    Some((_, n)) => (*n).to_owned(),
                    None => pname.to_owned(),
                },
                kind,
                required: p.required,
                starts,
            });
        }
        Ok(out)
    }

    /// Everything [`Template::tidied`] refuses, each where it is: the Property Templates dialog keeps what is typed
    /// as it is typed and says each of these under what is wrong, Save
    /// waiting until there are none. A template with none tidies.
    pub fn problems(&self) -> Vec<TemplateProblem> {
        let mut out = vec![];
        let mut say =
            |spot: TemplateSpot, text: cad_words::Text| out.push(TemplateProblem { spot, text });
        if self.name.trim().is_empty() {
            say(TemplateSpot::Name, words::NEEDS_A_NAME.into());
        }
        let mut keys: Vec<String> = vec![];
        for (i, p) in self.properties.iter().enumerate() {
            let pname = p.name.trim();
            let key = key_for(pname);
            let core = key
                .as_deref()
                .and_then(|k| KEPT_CORE.iter().find(|(c, _)| *c == k));
            match &key {
                _ if pname.is_empty() => {
                    say(TemplateSpot::PropertyName(i), words::NEEDS_A_NAME.into())
                }
                None => say(
                    TemplateSpot::PropertyName(i),
                    words::pname_is_not_a_name_it(pname),
                ),
                Some(k) if keys.contains(k) => say(
                    TemplateSpot::PropertyName(i),
                    words::pname_is_in_the_template_twice(pname),
                ),
                Some(k) if core.is_none() && reserved(k) => say(
                    TemplateSpot::PropertyName(i),
                    words::pname_is_taken_it_is_a(pname),
                ),
                _ => {}
            }
            if let Some(k) = key {
                keys.push(k);
            }
            let kind = match core {
                Some(_) => Kind::Text,
                None => match p.kind.tidied() {
                    Ok(kind) => kind,
                    Err(e) => {
                        say(TemplateSpot::Choices(i), e.0);
                        continue;
                    }
                },
            };
            let named = if pname.is_empty() {
                words::IT.text()
            } else {
                pname
            };
            if let Err(e) = kind.check(named, &p.starts) {
                say(TemplateSpot::Starts(i), e.0);
            }
        }
        out
    }
}

/// Where a template being edited has a problem ([`Template::problems`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplateSpot {
    /// The template's name.
    Name,
    /// A property's name, by its place in the template's list.
    PropertyName(usize),
    /// A Choice's list.
    Choices(usize),
    /// What a property starts as.
    Starts(usize),
}

/// A problem of a template being edited: where, and what is wrong, in
/// the words the dialog shows under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateProblem {
    pub spot: TemplateSpot,
    pub text: cad_words::Text,
}

impl Properties {
    /// The model uses `template`, in place of the one it
    /// used: its properties are the model's Template ones, in its order
    /// after the core ones, each starting as it says; a model property of
    /// the same key becomes the template's, keeping its value (refused
    /// while it does not fit the template's kind, naming it). One the old
    /// template had and this one has not stays as the model's own where
    /// `kept` says it has a value anywhere (the model's or a configuration's
    /// own), and goes otherwise. A core one is required as the template
    /// says. `variable` says whether a variable has a name. Answers each
    /// key whose kind the template changed, for the configurations' own
    /// values to be kept as it keeps them.
    pub fn use_template(
        &mut self,
        template: &Template,
        variable: &dyn Fn(&str) -> bool,
        kept: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<String>, PropertyError> {
        let t = template.tidied()?;
        let mut next = self.clone();
        next.drop_template(kept);
        let mut changed_kind = vec![];
        let mut order: Vec<String> = vec![];
        for tp in &t.properties {
            let key = tp.key().expect("tidied");
            if tp.is_core() {
                let p = next.get_mut(&key)?;
                p.required = tp.required;
                if p.value.is_empty() {
                    p.value = tp.starts.clone();
                }
                p.starts = tp.starts.clone();
                continue;
            }
            if variable(&key) {
                return refused(words::name_is_taken_by_the_variable(&key, &tp.name));
            }
            match next.list.iter_mut().find(|p| p.key == key) {
                Some(p) => {
                    let value = tp.kind.check(&tp.name, &p.value).map_err(|e| {
                        PropertyError(words::name_of_the_model_does_not(e.0, &p.name))
                    })?;
                    if p.kind != tp.kind {
                        changed_kind.push(key.clone());
                    }
                    p.name = tp.name.clone();
                    p.kind = tp.kind.clone();
                    p.group = Group::Template;
                    p.required = tp.required;
                    p.starts = tp.starts.clone();
                    p.value = value;
                }
                None => next.list.push(Property {
                    key: key.clone(),
                    name: tp.name.clone(),
                    kind: tp.kind.clone(),
                    group: Group::Template,
                    required: tp.required,
                    starts: tp.starts.clone(),
                    value: tp.starts.clone(),
                    former: vec![],
                }),
            }
            order.push(key);
        }
        // a key the template takes is no other's former one
        for p in next.list.iter_mut() {
            p.former.retain(|f| !order.contains(f));
        }
        // core, then the template's in its order, then the model's own
        let place = |p: &Property| match p.group {
            Group::Core => (0, 0),
            Group::Template => (1, order.iter().position(|k| *k == p.key).unwrap_or(0)),
            Group::Model => (2, 0),
        };
        next.list.sort_by_key(place);
        next.template = Some(t);
        *self = next;
        Ok(changed_kind)
    }

    /// The model uses no template: what the one it used had stays as the
    /// model's own where `kept` says it has a value anywhere, and goes
    /// otherwise; a core one it required is not required now.
    pub fn remove_template(&mut self, kept: &dyn Fn(&str) -> bool) {
        self.drop_template(kept);
    }

    /// [`Properties::remove_template`], answering the keys that went.
    fn drop_template(&mut self, kept: &dyn Fn(&str) -> bool) -> Vec<String> {
        let Some(old) = self.template.take() else {
            return vec![];
        };
        for tp in old.properties.iter().filter(|p| p.is_core()) {
            if let Some(p) = tp
                .key()
                .and_then(|k| self.list.iter_mut().find(|p| p.key == k))
            {
                p.required = false;
                p.starts.clear();
            }
        }
        let mut gone = vec![];
        self.list.retain_mut(|p| {
            if p.group != Group::Template {
                return true;
            }
            if kept(&p.key) || !p.value.is_empty() {
                p.group = Group::Model;
                return true;
            }
            gone.push(p.key.clone());
            false
        });
        gone
    }
}

/// Which of a body's two texts a rule or a typed value is for: every solid body of a part has a part number and a
/// description of its own, what a BOM lists for it once it is a part in an
/// assembly.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum BodyField {
    #[default]
    PartNumber,
    Description,
}

impl BodyField {
    pub const ALL: [BodyField; 2] = [BodyField::PartNumber, BodyField::Description];

    /// The part's rule where it set none: a compound number, the
    /// part's number and the body's name.
    pub fn default_rule(self) -> &'static str {
        match self {
            BodyField::PartNumber => "{{part_number}}-{{body}}",
            BodyField::Description => "{{description}}, {{body}}",
        }
    }

    /// The property [`Self::default_rule`] starts with, the part's own text:
    /// where it comes to nothing, the default rule reads as the body's name
    /// alone ([`BODY_ALONE`]), never `-Extrude1`.
    pub fn property(self) -> &'static str {
        match self {
            BodyField::PartNumber => "part_number",
            BodyField::Description => "description",
        }
    }

    /// As a row names it.
    pub fn label(self) -> &'static str {
        match self {
            BodyField::PartNumber => words::PART_NUMBER.text(),
            BodyField::Description => words::DESCRIPTION.text(),
        }
    }
}

/// What a body of a part of several is. Most bodies are pieces of the one part they are modelled in:
/// they need no number of their own and are never used alone. A body marked
/// its own part is numbered, checked and offered by Split Part; a modelling
/// helper (a volume measured, a tool body) stays in its part's tab and goes
/// to no assembly, drawing, export or Imbrex.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyRole {
    /// A piece of the part it is modelled in.
    #[default]
    Part,
    /// A part of its own: numbered, and Split Part offers it.
    Own,
    /// Used only while modelling: left out of everything the part goes to.
    Helper,
}

impl BodyRole {
    pub const ALL: [BodyRole; 3] = [BodyRole::Part, BodyRole::Own, BodyRole::Helper];

    /// The default: a piece of its part (what a record need not say).
    pub fn is_piece(&self) -> bool {
        *self == BodyRole::Part
    }

    /// As its menu names it.
    pub fn label(self) -> cad_words::Msg {
        match self {
            BodyRole::Part => words::PART_OF_THIS_PART,
            BodyRole::Own => words::ITS_OWN_PART,
            BodyRole::Helper => words::MODELLING_HELPER,
        }
    }

    /// What it means, for its menu's tooltip and the Outliner's mark.
    pub fn means(self) -> cad_words::Msg {
        match self {
            BodyRole::Part => words::A_PIECE_OF_THIS_PART_IT,
            BodyRole::Own => words::A_PART_OF_ITS_OWN_IT,
            BodyRole::Helper => words::USED_ONLY_WHILE_MODELLING_ASSEMBLIES,
        }
    }
}

/// The names a body's rule reads beyond the variables and the properties.
pub const BODY_NAMES: [&str; 2] = ["body", "configuration"];

/// What the part's default rule reads as where the part's own text it starts
/// with comes to nothing (a new part has no part number): the body's name
/// alone, so a body's number is `Extrude1`, not `-Extrude1`, and its
/// description never starts with `, `.
pub const BODY_ALONE: &str = "{{body}}";

/// Where a body's text in a configuration comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodySource {
    /// The part's rule (the Properties panel's Bodies section).
    #[default]
    Part,
    /// The body's own rule, for every configuration (the table's All
    /// configurations column).
    Body,
    /// Typed for this configuration alone.
    Configuration,
}

/// What one of a body's texts comes to in one configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyComesTo {
    /// The text kept (a rule, or what was typed).
    pub value: String,
    #[serde(default)]
    pub source: BodySource,
    /// As text, braces filled in.
    pub shown: String,
    /// What could not be filled in, in the app's words.
    #[serde(
        with = "cad_words::wire::vec",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub problems: Vec<cad_words::Text>,
}

/// A solid body's part number and description in the configuration
/// showing, as a part's state lists them (`Part::body_numbers`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyNumber {
    /// The body's lasting id (`Body::id`).
    pub body: crate::ids::ObjectName,
    pub part_number: BodyComesTo,
    pub description: BodyComesTo,
}

impl BodyNumber {
    pub fn get(&self, field: BodyField) -> &BodyComesTo {
        match field {
            BodyField::PartNumber => &self.part_number,
            BodyField::Description => &self.description,
        }
    }
}

/// One number given to bodies of different shapes: two
/// different bodies in one configuration, or one body that changes shape
/// between configurations while its number does not. A release is refused
/// while there is one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyClash {
    pub number: String,
    /// The bodies given it, by their lasting ids.
    pub bodies: Vec<crate::ids::ObjectName>,
    /// The configurations it is given in (none: the part has one).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<crate::ids::ConfigurationId>,
}

/// One body the same shape in every configuration checked, under several
/// numbers: it could be one part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyAlike {
    pub body: crate::ids::ObjectName,
    pub numbers: Vec<String>,
}

/// What the checks of a part's body numbers found, over the configurations
/// built as the part now is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyChecks {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clashes: Vec<BodyClash>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alike: Vec<BodyAlike>,
    /// Configurations not built as the part now is, so not checked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchecked: Vec<crate::ids::ConfigurationId>,
}

impl TextNames {
    /// `text` filled in by these names with `scope`'s inside them (a
    /// body's name, a configuration's, the properties as text): what it
    /// comes to, and what could not be filled in, in the app's words.
    pub fn render_within(&self, text: &str, scope: Scope) -> (String, Vec<cad_words::Text>) {
        let r = self.resolver.inner(scope).render(text);
        let problems = r.problems.iter().map(|p| self.said(p)).collect();
        (r.text, problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_vars::Scope;

    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn a_key_is_made_from_the_name() {
        assert_eq!(key_for("Lead time").as_deref(), Some("lead_time"));
        assert_eq!(key_for("  Weight (kg) ").as_deref(), Some("weight_kg"));
        assert_eq!(key_for("RoHS").as_deref(), Some("rohs"));
        assert_eq!(key_for("3D printed").as_deref(), Some("_3d_printed"));
        assert_eq!(key_for("Länge").as_deref(), Some("länge"));
        assert_eq!(key_for("—"), None);
    }

    #[test]
    fn every_model_has_the_core_ones_and_keeps_only_what_is_said() {
        let p = Properties::default();
        assert!(p.is_empty());
        let keys: Vec<&str> = p.list().iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["part_number", "description"]);
        assert_eq!(serde_json::to_value(&p).unwrap(), serde_json::json!([]));
        // read with them missing, or after another: the core ones first
        let read: Properties = serde_json::from_value(serde_json::json!([
            {"key": "lead_time", "name": "Lead time", "kind": {"type": "number", "unit": "d"}},
            {"key": "description", "name": "Description", "group": "core", "value": "A bracket"},
        ]))
        .unwrap();
        let keys: Vec<&str> = read.list().iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["part_number", "description", "lead_time"]);
        assert_eq!(read.get("description").unwrap().value, "A bracket");
        let back: Properties =
            serde_json::from_value(serde_json::to_value(&read).unwrap()).unwrap();
        assert_eq!(back, read);
    }

    #[test]
    fn names_and_keys_clash_with_nothing() {
        let mut p = Properties::default();
        let width = |n: &str| n == "width";
        assert_eq!(
            p.add("Lead time", &Kind::Text, false, "", &width).unwrap(),
            "lead_time"
        );
        for (name, why) in [
            ("lead TIME", "Another property"),
            ("Lead-time", "Another property"),
            ("Part number", "Another property"),
            ("Mass", "already"),
            ("Title", "already"),
            ("mm", "already"),
            ("Width", "variable width"),
            ("", "needs a name"),
            ("!!", "not a valid name"),
        ] {
            let e = p.add(name, &Kind::Text, false, "", &width).unwrap_err();
            assert!(e.0.contains(why), "{name}: {e}");
        }
    }

    #[test]
    fn values_are_checked_by_kind() {
        let n = Kind::Number { unit: "d".into() };
        assert_eq!(n.check("Lead time", " 10 ").unwrap(), "10");
        assert_eq!(n.check("Lead time", "10 d").unwrap(), "10");
        assert!(
            n.check("Lead time", "ten")
                .unwrap_err()
                .0
                .contains("must be")
        );
        let c = Kind::Choice {
            choices: vec!["Plain".into(), "Anodised".into()],
        };
        assert_eq!(c.check("Finish", "anodised").unwrap(), "Anodised");
        let e = c.check("Finish", "Painted").unwrap_err();
        assert_eq!(
            e.0,
            "Finish must be one of Plain or Anodised, not “Painted”"
        );
        assert_eq!(Kind::YesNo.check("RoHS", "Yes").unwrap(), "yes");
        assert!(Kind::YesNo.check("RoHS", "maybe").is_err());
        assert_eq!(Kind::YesNo.check("RoHS", "").unwrap(), "");
        assert!(
            Kind::Choice { choices: vec![] }.tidied().is_err(),
            "a choice with nothing to choose"
        );
    }

    #[test]
    fn what_a_value_comes_to() {
        let mut vars = Scope::new("Part");
        vars.number("d", 4.0, "").number("length", 15.0, "");
        let r = Resolver::new(PRECISION).with(vars);
        let out = Kind::Text.shown("Hex standoff M{{d}} × {{length}}", &r);
        assert_eq!(out.text, "Hex standoff M4 × 15");
        let out = Kind::Text.shown("M{{dd}}", &r);
        assert_eq!(out.text, "M{{dd}}");
        assert_eq!(out.problems.len(), 1);
        let n = Kind::Number { unit: "d".into() };
        assert_eq!(n.shown("10", &r).text, "10 d");
        assert_eq!(Kind::YesNo.shown("no", &r).text, "No");
        assert_eq!(Kind::YesNo.shown("", &r).text, "");
    }

    #[test]
    fn a_variable_with_no_value_says_why() {
        let p = Property {
            key: "description".into(),
            name: "Description".into(),
            value: "M{{d}} {{q}}".into(),
            ..Default::default()
        };
        let mut names = None;
        let make = || {
            TextNames::new([(
                "d".to_owned(),
                Err(cad_words::Text::verbatim("Division by zero")),
            )])
        };
        let out = p.comes_to(None, &mut names, make);
        assert_eq!(out.shown, "M{{d}} {{q}}");
        assert_eq!(
            out.problems,
            [
                "d does not have a value: Division by zero",
                "No variable is called q"
            ]
        );
        let out = p.comes_to(Some("plain"), &mut names, TextNames::default);
        assert!(out.own && out.problems.is_empty() && out.shown == "plain");
    }

    #[test]
    fn rename_keeps_the_old_key_as_a_former_one() {
        let mut p = Properties::default();
        p.add("Supplier", &Kind::Text, false, "Acme", &none)
            .unwrap();
        assert_eq!(p.rename("supplier", "Vendor", &none).unwrap(), "vendor");
        let v = p.get("vendor").unwrap();
        assert_eq!(
            (v.value.as_str(), v.former.clone()),
            ("Acme", vec!["supplier".to_owned()])
        );
        assert_eq!(p.named("supplier").unwrap().key, "vendor");
        // the old key taken by a new one is that one's
        p.add("Supplier", &Kind::Text, false, "", &none).unwrap();
        assert!(p.get("vendor").unwrap().former.is_empty());
        assert!(p.rename("part_number", "Number", &none).is_err());
        assert!(p.remove("description").is_err());
    }

    #[test]
    fn moves_stay_in_their_group() {
        let mut p = Properties::default();
        for n in ["A", "B", "C"] {
            p.add(n, &Kind::Text, false, "", &none).unwrap();
        }
        p.move_to("c", 0).unwrap();
        let keys: Vec<&str> = p.list().iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["part_number", "description", "c", "a", "b"]);
        p.move_to("c", 9).unwrap();
        let keys: Vec<&str> = p.list().iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["part_number", "description", "a", "b", "c"]);
        assert!(p.move_to("description", 0).is_err());
    }

    #[test]
    fn a_kind_changes_only_where_every_value_fits() {
        let mut p = Properties::default();
        p.add("Lead time", &Kind::Text, false, "10", &none).unwrap();
        let n = Kind::Number { unit: "d".into() };
        let e = p
            .set_kind("lead_time", &n, [("40 mm", "soon")])
            .unwrap_err();
        assert_eq!(
            e.0,
            "Lead time must be a number, not “soon” (configuration 40 mm)"
        );
        assert_eq!(p.get("lead_time").unwrap().kind, Kind::Text);
        let kept = p.set_kind("lead_time", &n, [("40 mm", "12 d")]).unwrap();
        assert_eq!(kept, [("40 mm".to_owned(), "12".to_owned())]);
        assert_eq!(p.get("lead_time").unwrap().kind, n);
        assert!(p.set_kind("description", &n, []).is_err());
    }

    #[test]
    fn a_text_naming_a_variable_follows_its_rename() {
        let mut p = Properties::default();
        p.set_value("description", "M{{d}} × {{length}}").unwrap();
        assert_eq!(p.using("d").unwrap().key, "description");
        p.rename_variable("d", "thread");
        assert_eq!(
            p.get("description").unwrap().value,
            "M{{thread}} × {{length}}"
        );
        assert!(p.using("d").is_none());
    }

    fn tp(name: &str, kind: Kind, required: bool, starts: &str) -> TemplateProperty {
        TemplateProperty {
            name: name.into(),
            kind,
            required,
            starts: starts.into(),
        }
    }

    fn machined() -> Template {
        Template {
            name: "Machined".into(),
            from: Some(TemplateFrom::Library { id: "p1".into() }),
            properties: vec![
                tp("Part number", Kind::Text, true, ""),
                tp(
                    "Finish",
                    Kind::Choice {
                        choices: vec!["Plain".into(), "Anodised".into()],
                    },
                    true,
                    "Plain",
                ),
                tp("Supplier", Kind::Text, false, ""),
            ],
        }
    }

    fn keys_groups(p: &Properties) -> Vec<(String, Group)> {
        p.list().iter().map(|x| (x.key.clone(), x.group)).collect()
    }

    /// A template applied: its properties are the model's Template ones,
    /// starting as it says, after the core ones and before the model's own;
    /// a model property of a key it has becomes its, keeping its value; a
    /// core one is required as it says.
    #[test]
    fn a_template_applied_gives_the_model_its_properties() {
        let mut p = Properties::default();
        let none = |_: &str| false;
        p.add("Customer ref", &Kind::Text, false, "", &none)
            .unwrap();
        p.add("Supplier", &Kind::Text, false, "Acme", &none)
            .unwrap();
        let changed = p.use_template(&machined(), &none, &none).unwrap();
        assert!(changed.is_empty());
        assert_eq!(
            keys_groups(&p),
            [
                ("part_number".into(), Group::Core),
                ("description".into(), Group::Core),
                ("finish".into(), Group::Template),
                ("supplier".into(), Group::Template),
                ("customer_ref".into(), Group::Model),
            ]
        );
        assert_eq!(p.get("finish").unwrap().value, "Plain");
        assert_eq!(p.get("supplier").unwrap().value, "Acme", "kept");
        assert!(p.get("part_number").unwrap().required);
        assert_eq!(p.template().unwrap().name, "Machined");
        // the template's own are not renamed, re-kinded or deleted here
        assert!(p.rename("finish", "Coating", &none).is_err());
        assert!(p.remove("finish").is_err());
        assert!(p.set_kind("finish", &Kind::Text, []).is_err());
        // a variable of a key it has: refused, nothing changed
        let before = p.clone();
        let mut other = machined();
        other.properties.push(tp("D", Kind::Text, false, ""));
        assert!(p.use_template(&other, &|k| k == "d", &none).is_err());
        assert_eq!(p, before);
        // a value that does not fit its kind: refused, naming it
        let mut q = Properties::default();
        q.add("Finish", &Kind::Text, false, "Painted", &none)
            .unwrap();
        let why = q.use_template(&machined(), &none, &none).unwrap_err();
        assert!(why.0.contains("Finish"), "{why}");
    }

    /// Changed or removed: what the template no longer has stays as the
    /// model's own where it has a value anywhere, and goes otherwise; the
    /// core one is no longer required.
    #[test]
    fn a_template_changed_or_removed_keeps_what_has_a_value() {
        let none = |_: &str| false;
        let mut p = Properties::default();
        p.use_template(&machined(), &none, &none).unwrap();
        // Supplier has no value; Finish has
        let mut slimmer = machined();
        slimmer.properties.retain(|x| x.name == "Part number");
        p.use_template(&slimmer, &none, &none).unwrap();
        assert_eq!(p.get("finish").map(|x| x.group), Some(Group::Model));
        assert!(p.get("supplier").is_none());
        // Supplier with a configuration's own value stays too
        let mut p = Properties::default();
        p.use_template(&machined(), &none, &none).unwrap();
        p.remove_template(&|k| k == "supplier");
        assert_eq!(p.get("supplier").map(|x| x.group), Some(Group::Model));
        assert!(!p.get("part_number").unwrap().required);
        assert!(p.template().is_none());
    }

    /// Kept with the template's copy, read back as written; a list from
    /// before templates reads as it did.
    #[test]
    fn properties_with_a_template_round_trip_and_a_list_from_before_reads() {
        let none = |_: &str| false;
        let mut p = Properties::default();
        p.use_template(&machined(), &none, &none).unwrap();
        let text = serde_json::to_string(&p).unwrap();
        let back: Properties = serde_json::from_str(&text).unwrap();
        assert_eq!(back, p);
        let old: Properties =
            serde_json::from_str(r#"[{"key": "lead_time", "name": "Lead time"}]"#).unwrap();
        assert!(old.template().is_none());
        assert!(old.get("lead_time").is_some());
        // without a template it is kept as before: a list
        let plain = serde_json::to_value(&old).unwrap();
        assert!(plain.is_array());
    }

    /// A template's problems are what tidying it refuses, all of them, each
    /// where it is; one with none tidies.
    #[test]
    fn a_templates_problems_are_what_tidying_refuses() {
        let p = |name: &str, kind: Kind, starts: &str| TemplateProperty {
            name: name.into(),
            kind,
            starts: starts.into(),
            ..Default::default()
        };
        let bad = Template {
            name: " ".into(),
            from: None,
            properties: vec![
                p("", Kind::Text, ""),
                p("Finish", Kind::Choice { choices: vec![] }, ""),
                p("Lead time", Kind::Number { unit: "d".into() }, "ten"),
                p("finish", Kind::Text, ""),
                p("Mass", Kind::Text, ""),
                p("--", Kind::Text, ""),
                p(
                    "Part number",
                    Kind::Number {
                        unit: String::new(),
                    },
                    "A-1",
                ),
            ],
        };
        let spots: Vec<TemplateSpot> = bad.problems().iter().map(|x| x.spot).collect();
        assert_eq!(
            spots,
            [
                TemplateSpot::Name,
                TemplateSpot::PropertyName(0),
                TemplateSpot::Choices(1),
                TemplateSpot::Starts(2),
                TemplateSpot::PropertyName(3),
                TemplateSpot::PropertyName(4),
                TemplateSpot::PropertyName(5),
            ],
            "a core one is text whatever its kind says"
        );
        assert!(bad.tidied().is_err());
        // each alone is refused by tidying too
        for i in 0..bad.properties.len() {
            let one = Template {
                name: "Machined".into(),
                from: None,
                properties: vec![bad.properties[i].clone()],
            };
            let refused = one.tidied().is_err();
            let problems = one.problems();
            assert_eq!(refused, !problems.is_empty(), "{i}: {problems:?}");
        }
        let good = Template {
            name: "Machined".into(),
            from: None,
            properties: vec![
                p(
                    "Finish",
                    Kind::Choice {
                        choices: vec!["Plain".into()],
                    },
                    "plain",
                ),
                p("Lead time", Kind::Number { unit: "d".into() }, "10 d"),
            ],
        };
        assert!(good.problems().is_empty());
        assert!(good.tidied().is_ok());
    }
}
