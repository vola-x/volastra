//! What is no feature, merged a value at a time: variables, configurations,
//! properties, bodies' names and looks, and whatever else a part keeps by
//! name.
//!
//! Each of the three is laid out as one map of values ([`flat`]), the maps
//! merged a key at a time, and the part's variables and attributes made of the
//! result. A variable or a material that varies by configuration in any of
//! the three is read by configuration in all, so one branch's new value and
//! the other's Vary by Configuration are both kept.

use super::assembly::Known;
use super::{MERGES, refuse, texts};
use crate::assembly::CONFIGURATION_NAMES;
use crate::bodies::{PART_KEY, PART_MATERIAL, PREFIX, Record};
use cad_core::ids::ConfigurationId;
use cad_core::properties::{BodyRole, Properties, Property};
use cad_features::{Feature, maker_of};
use cad_model::{BodyText, Configuration, Document, Model, ObjectId, Variable, Variables};
use cad_protocol::envelope::RpcError;
use cad_protocol::merge::{Answer, Change, Conflict, Row, Side, Values, What};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One value of a part. Its JSON is what an answer names it by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Key {
    Variable(String),
    Property(String),
    /// The model's copy of the property template it uses.
    PropertyTemplate,
    /// A configuration as a whole, asked where one branch deleted it.
    Whole(u64),
    Configuration(u64, Of),
    DefaultConfiguration,
    PartMaterial,
    /// The rule every body's part number or description follows.
    Rule(Text),
    Body(u64, Field),
    /// A bend's own rule, by the bend.
    Bend(String),
    /// A sketch template the part keeps, by its identity.
    Template(String),
    /// An attribute of the document this knows nothing of.
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Of {
    Name,
    DisplayOnly,
    Value(String),
    Suppressed(u64),
    Material(u64),
    Property(String),
    Body(u64, Text),
    /// Which configuration of its part a component is.
    Use(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Text {
    PartNumber,
    Description,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Field {
    Label,
    Material,
    Finish,
    Mass,
    PartNumber,
    Description,
    Role,
}

/// How the app names the fields of [`What::Configuration`] and [`What::Body`].
fn field(of: &impl Serialize) -> String {
    match json!(of) {
        Value::String(s) => s,
        Value::Object(m) => m.keys().next().cloned().unwrap_or_default(),
        _ => String::new(),
    }
}

const BENDS: &str = "sheet.bends";
const TEMPLATES: &str = "templates";

type Flat = BTreeMap<Key, Value>;

/// What varies by configuration in any of the three.
struct Vary {
    names: BTreeSet<String>,
    materials: BTreeSet<ObjectId>,
    /// The components whose use of their part is said by configuration.
    uses: BTreeSet<ObjectId>,
}

fn vary(docs: [&Document<Feature>; 3], known: &Known) -> Vary {
    let all = |d: &Document<Feature>| d.variables().configurations.list.clone();
    let lists: Vec<Arc<Configuration>> = docs.into_iter().flat_map(all).collect();
    Vary {
        names: lists
            .iter()
            .flat_map(|c| c.values.keys().cloned())
            .collect(),
        materials: lists
            .iter()
            .flat_map(|c| c.materials.keys().copied())
            .collect(),
        uses: known.uses.clone(),
    }
}

/// The configuration of its part component `id` is in configuration `c` of
/// `doc`.
fn used(doc: &Document<Feature>, c: &Configuration, id: ObjectId) -> Option<ConfigurationId> {
    c.uses
        .get(&id)
        .copied()
        .unwrap_or_else(|| match doc.get(id).map(|o| &o.data) {
            Some(Feature::Component(x)) => x.part.configuration,
            _ => None,
        })
}

fn some(out: &mut Flat, key: Key, v: Option<impl Serialize>) {
    if let Some(v) = v {
        out.insert(key, json!(v));
    }
}

fn flat(doc: &Document<Feature>, vary: &Vary) -> Flat {
    let mut out = Flat::new();
    let vars = doc.variables();
    for v in &vars.list {
        let text = (!vary.names.contains(&v.name)).then_some(&v.text);
        out.insert(Key::Variable(v.name.clone()), json!([text, v.comment]));
    }
    for p in Vec::<Property>::from(vars.properties.clone()) {
        out.insert(Key::Property(p.key.clone()), json!(p));
    }
    some(&mut out, Key::PropertyTemplate, vars.properties.template());
    let text = |out: &mut Flat, key: &dyn Fn(Text) -> Key, t: &BodyText| {
        some(out, key(Text::PartNumber), t.part_number.as_ref());
        some(out, key(Text::Description), t.description.as_ref());
    };
    let record = |id: ObjectId| -> Record {
        doc.attr(&format!("{PREFIX}{}", id.0))
            .and_then(|v| Record::deserialize(v).ok())
            .unwrap_or_default()
    };
    let part_material = doc.attr(PART_MATERIAL).cloned();
    let all = &vars.configurations;
    for c in &all.list {
        let key = |of| Key::Configuration(c.id.0, of);
        out.insert(key(Of::Name), json!(c.name));
        some(
            &mut out,
            key(Of::DisplayOnly),
            c.display_only.then_some(true),
        );
        for name in &vary.names {
            let v = c.values.get(name).map(String::as_str);
            some(
                &mut out,
                key(Of::Value(name.clone())),
                v.or(vars.text(name)),
            );
        }
        for id in &c.left_out {
            out.insert(key(Of::Suppressed(id.0)), json!(true));
        }
        for body in &vary.materials {
            let own = || match *body {
                PART_KEY => part_material.clone(),
                b => record(b).material.map(Value::String),
            };
            let v = c.materials.get(body).map(|m| json!(m));
            out.insert(
                key(Of::Material(body.0)),
                v.or_else(own).unwrap_or_default(),
            );
        }
        for id in &vary.uses {
            out.insert(key(Of::Use(id.0)), json!(used(doc, c, *id)));
        }
        for (k, v) in &c.properties {
            out.insert(key(Of::Property(k.clone())), json!(v));
        }
        for (b, t) in &c.bodies {
            text(&mut out, &|f| key(Of::Body(b.0, f)), t);
        }
    }
    if !all.list.is_empty() {
        out.insert(Key::DefaultConfiguration, json!(all.default));
    }
    text(&mut out, &Key::Rule, &vars.bodies.rule);
    for (b, t) in &vars.bodies.own {
        let key = |f| match f {
            Text::PartNumber => Key::Body(b.0, Field::PartNumber),
            Text::Description => Key::Body(b.0, Field::Description),
        };
        text(&mut out, &key, t);
    }
    for (b, r) in &vars.bodies.roles {
        out.insert(Key::Body(b.0, Field::Role), json!(r));
    }
    for (k, v) in doc.attrs() {
        if kept_apart(k) {
            continue;
        }
        if let Some(id) = k.strip_prefix(PREFIX).and_then(|x| x.parse::<u64>().ok()) {
            let r = record(ObjectId(id));
            let material = r
                .material
                .filter(|_| !vary.materials.contains(&ObjectId(id)));
            some(&mut out, Key::Body(id, Field::Label), r.label);
            some(&mut out, Key::Body(id, Field::Material), material);
            some(&mut out, Key::Body(id, Field::Finish), r.finish);
            some(&mut out, Key::Body(id, Field::Mass), r.mass);
        } else if k == PART_MATERIAL {
            if !vary.materials.contains(&PART_KEY) {
                out.insert(Key::PartMaterial, v.clone());
            }
        } else if let (BENDS, Value::Object(rules)) = (k.as_str(), v) {
            for (bend, rule) in rules {
                out.insert(Key::Bend(bend.clone()), rule.clone());
            }
        } else if let (TEMPLATES, Value::Array(list)) = (k.as_str(), v) {
            for t in list {
                let uid = t.get("uid").and_then(Value::as_str).unwrap_or_default();
                out.insert(Key::Template(uid.to_owned()), t.clone());
            }
        } else {
            out.insert(Key::Other(k.clone()), v.clone());
        }
    }
    out
}

/// An attribute no branch changes: worked out again, or merged by itself.
fn kept_apart(k: &str) -> bool {
    k == MERGES || k == crate::objects::LIBRARY_STEP || k == CONFIGURATION_NAMES
}

/// The variables and attributes of `m` (the part's own as it starts) merged,
/// with a row for each value that differs.
pub(super) fn merge(
    m: &mut Model<Feature>,
    base: &Document<Feature>,
    ours: &Document<Feature>,
    theirs: &Document<Feature>,
    answers: &BTreeMap<String, Answer>,
    known: &Known,
) -> Result<Vec<Row>, RpcError> {
    let docs = [base, ours, theirs];
    let vary = vary(docs, known);
    let flats = docs.map(|d| flat(d, &vary));
    let [b, o, t] = &flats;
    let mut out = Flat::new();
    let mut rows = vec![];
    // configurations first: one a branch added or deleted goes whole, or is
    // asked of whole
    let mut done: BTreeSet<Key> = BTreeSet::new();
    let ids: BTreeSet<u64> = docs
        .iter()
        .flat_map(|d| d.variables().configurations.list.iter().map(|c| c.id.0))
        .collect();
    for id in ids {
        let whole = |f: &Flat| -> Option<Value> {
            f.contains_key(&Key::Configuration(id, Of::Name)).then(|| {
                let of: Vec<(&Key, &Value)> = f.iter().filter(|(k, _)| in_it(k, id)).collect();
                json!(of)
            })
        };
        let three = [whole(b), whole(o), whole(t)];
        if three[1].is_some() == three[2].is_some() {
            continue;
        }
        let key = Key::Whole(id);
        let took = one(&key, [&three[0], &three[1], &three[2]], answers);
        let from = if took.side == Side::Ours { o } else { t };
        out.extend(
            from.iter()
                .filter(|(k, _)| in_it(k, id))
                .map(|(k, v)| (k.clone(), v.clone())),
        );
        done.extend(
            flats
                .iter()
                .flat_map(|f| f.keys().filter(|k| in_it(k, id)).cloned()),
        );
        // the user reads its name, not all it holds
        let mut row = took.row;
        if let Some(r) = &mut row {
            r.values = None;
            if let Some(c) = &mut r.conflict {
                c.values = None;
            }
        }
        rows.extend(row.map(|r| said(r, &key, docs, known)));
    }
    let keys: BTreeSet<&Key> = flats.iter().flat_map(|f| f.keys()).collect();
    for key in keys.into_iter().filter(|k| !done.contains(k)) {
        let three = flats.each_ref().map(|f| f.get(key).cloned());
        let took = one(key, [&three[0], &three[1], &three[2]], answers);
        let v = match took.side {
            Side::Ours => &three[1],
            Side::Theirs => &three[2],
        };
        if let Some(v) = v {
            out.insert(key.clone(), v.clone());
        }
        // whether a feature is in it is said on the feature's own row
        if matches!(key, Key::Configuration(_, Of::Suppressed(_))) {
            continue;
        }
        let same = match key {
            Key::Configuration(_, of) if !matches!(of, Of::Name) => {
                Some(json!([of, three]).to_string())
            }
            _ => None,
        };
        rows.extend(took.row.map(|r| Row {
            same,
            ..said(r, key, docs, known)
        }));
    }
    put(m, out, docs, &vary)?;
    Ok(rows)
}

fn in_it(k: &Key, id: u64) -> bool {
    matches!(k, Key::Configuration(c, _) if *c == id)
}

struct Took {
    side: Side,
    row: Option<Row>,
}

/// One value merged: whose it is, and its row where the two differ from what
/// they came from.
fn one(key: &Key, three: [&Option<Value>; 3], answers: &BTreeMap<String, Answer>) -> Took {
    let [b, o, t] = three;
    let named = json!(key).to_string();
    let change = |side: &Option<Value>| match (b, side) {
        (None, _) => Change::Added,
        (_, None) => Change::Deleted,
        _ => Change::Changed,
    };
    let row = |from, change, conflict| Row {
        key: named.clone(),
        what: What::Variable,
        label: String::new(),
        from,
        change,
        conflict,
        values: None,
        units: vec![],
        follows: vec![],
        suppressed: None,
        same: None,
        called: None,
        gone_in: None,
        dropped: false,
        fails: None,
    };
    let values = || Some(texts([b.as_ref(), o.as_ref(), t.as_ref()], &text_of));
    if o == t {
        return Took {
            side: Side::Ours,
            row: None,
        };
    }
    if b == t || b == o {
        let side = if b == t { Side::Ours } else { Side::Theirs };
        let c = change(if side == Side::Ours { o } else { t });
        return Took {
            side,
            row: Some(Row {
                values: values(),
                ..row(Some(side), Some(c), None)
            }),
        };
    }
    let side = match answers.get(&named) {
        Some(Answer::One(s)) => Some(*s),
        _ => None,
    };
    let conflict = Conflict {
        ours: change(o),
        theirs: change(t),
        both: false,
        units: vec![],
        values: values(),
        answer: side.map(Answer::One),
        answered: side.is_some(),
    };
    Took {
        side: side.unwrap_or(Side::Ours),
        row: Some(row(None, None, Some(conflict))),
    }
}

/// A value as a row shows it.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        // a variable: its text, its comment after it
        Value::Array(a) => a
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  "),
        Value::Object(m) => match m.get("value").or_else(|| m.get("name")) {
            Some(Value::String(s)) => s.clone(),
            Some(v) => v.to_string(),
            None => String::new(),
        },
        v => v.to_string(),
    }
}

/// `row` with what `key` is to the user.
fn said(mut row: Row, key: &Key, docs: [&Document<Feature>; 3], known: &Known) -> Row {
    let configuration = |id: u64| {
        docs.iter()
            .rev()
            .find_map(|d| d.variables().configurations.get(ConfigurationId(id)))
            .map_or_else(String::new, |c| c.name.clone())
    };
    let property = |key: &str| {
        docs.iter()
            .rev()
            .find_map(|d| d.variables().properties.get(key))
            .map_or_else(|| key.to_owned(), |p| p.name.clone())
    };
    let body = |id: u64| {
        if ObjectId(id) == PART_KEY {
            return String::new();
        }
        let given = docs.iter().rev().find_map(|d| {
            let r = d.attr(&format!("{PREFIX}{id}"))?;
            r.get("label")?.as_str().map(str::to_owned)
        });
        let maker = || {
            let id = maker_of(ObjectId(id));
            docs.iter()
                .rev()
                .find_map(|d| Some(d.get(id)?.label.clone()))
        };
        given.or_else(maker).unwrap_or_default()
    };
    let object = |id: u64| {
        docs.iter()
            .rev()
            .find_map(|d| Some(d.get(ObjectId(id))?.label.clone()))
            .unwrap_or_default()
    };
    // a configuration by its name, in the part it is of
    if let Key::Configuration(_, Of::Use(id)) = key {
        let of_conflict = row.conflict.as_mut().and_then(|c| c.values.as_mut());
        for Values { base, ours, theirs } in of_conflict.into_iter().chain(&mut row.values) {
            for (v, d) in [base, ours, theirs].into_iter().zip(docs) {
                let part = match d.get(ObjectId(*id)).map(|o| &o.data) {
                    Some(Feature::Component(c)) => c.part.clone(),
                    _ => continue,
                };
                let configuration = v.as_ref().and_then(|x| x.parse().ok()).map(ConfigurationId);
                *v = Some(known.called(&cad_core::assembly::PartLink {
                    configuration,
                    ..part
                }));
            }
        }
    }
    (row.what, row.label) = match key {
        Key::Variable(name) => (What::Variable, name.clone()),
        Key::Property(k) => (What::Property, property(k)),
        Key::Whole(id) => (
            What::Configuration {
                id: ConfigurationId(*id),
                name: configuration(*id),
                field: "whole".into(),
            },
            configuration(*id),
        ),
        Key::Configuration(id, of) => (
            What::Configuration {
                id: ConfigurationId(*id),
                name: configuration(*id),
                field: field(of),
            },
            match of {
                Of::Name | Of::DisplayOnly => configuration(*id),
                Of::Value(name) => name.clone(),
                Of::Suppressed(o) => object(*o),
                Of::Use(o) => known.component(ObjectId(*o)).unwrap_or_else(|| object(*o)),
                Of::Material(b) | Of::Body(b, _) => body(*b),
                Of::Property(k) => property(k),
            },
        ),
        Key::DefaultConfiguration => {
            let of_conflict = row.conflict.as_mut().and_then(|c| c.values.as_mut());
            for Values { base, ours, theirs } in of_conflict.into_iter().chain(&mut row.values) {
                for v in [base, ours, theirs] {
                    *v = v
                        .as_ref()
                        .and_then(|x| Some(configuration(x.parse().ok()?)));
                }
            }
            (
                What::Other {
                    name: "default_configuration".into(),
                },
                String::new(),
            )
        }
        Key::PartMaterial => (
            What::Body {
                field: "material".into(),
            },
            String::new(),
        ),
        Key::Rule(f) => (What::Body { field: field(f) }, String::new()),
        Key::Body(b, f) => (What::Body { field: field(f) }, body(*b)),
        Key::PropertyTemplate => (
            What::Other {
                name: "property_template".into(),
            },
            String::new(),
        ),
        Key::Bend(_) => (What::Other { name: BENDS.into() }, String::new()),
        Key::Template(uid) => {
            let of = |d: &&Document<Feature>| {
                d.attr(TEMPLATES)?
                    .as_array()?
                    .iter()
                    .find(|t| t.get("uid").and_then(Value::as_str) == Some(uid))?
                    .get("name")?
                    .as_str()
                    .map(str::to_owned)
            };
            (
                What::Other {
                    name: TEMPLATES.into(),
                },
                docs.iter().rev().find_map(of).unwrap_or_default(),
            )
        }
        Key::Other(k) => (What::Other { name: k.clone() }, String::new()),
    };
    row
}

/// Makes `m`'s variables and attributes the merged values.
fn put(
    m: &mut Model<Feature>,
    all: Flat,
    docs: [&Document<Feature>; 3],
    vary: &Vary,
) -> Result<(), RpcError> {
    let [_, ours, theirs] = docs;
    let failed =
        |e: serde_json::Error| refuse(super::words::the_branch_could_not_be_read(e.to_string()));
    let mut vars: Variables = ours.variables().clone();
    let mut configurations: BTreeMap<u64, Configuration> = BTreeMap::new();
    let mut variables: BTreeMap<String, (Option<String>, String)> = BTreeMap::new();
    let mut properties: BTreeMap<String, Value> = BTreeMap::new();
    let mut template = None;
    let mut records: BTreeMap<u64, Record> = BTreeMap::new();
    let mut attrs: BTreeMap<String, Value> = BTreeMap::new();
    let mut bends = serde_json::Map::new();
    let mut templates: BTreeMap<String, Value> = BTreeMap::new();
    let mut default = None;
    vars.bodies = Default::default();
    let string = |v: Value| match v {
        Value::String(s) => Some(s),
        _ => None,
    };
    let set = |t: &mut BodyText, f: Text, v: Value| match f {
        Text::PartNumber => t.part_number = string(v),
        Text::Description => t.description = string(v),
    };
    for (key, v) in all {
        match key {
            Key::Variable(name) => {
                let of = serde_json::from_value(v).map_err(failed)?;
                variables.insert(name, of);
            }
            Key::Property(k) => {
                properties.insert(k, v);
            }
            Key::PropertyTemplate => template = Some(v),
            Key::Whole(_) => {}
            Key::Configuration(id, of) => {
                let c = configurations.entry(id).or_default();
                c.id = ConfigurationId(id);
                match of {
                    Of::Name => c.name = string(v).unwrap_or_default(),
                    Of::DisplayOnly => c.display_only = true,
                    Of::Value(name) => {
                        c.values.insert(name, string(v).unwrap_or_default());
                    }
                    Of::Suppressed(o) => {
                        c.left_out.insert(ObjectId(o));
                    }
                    Of::Material(b) => {
                        c.materials.insert(ObjectId(b), string(v));
                    }
                    Of::Property(k) => {
                        c.properties.insert(k, string(v).unwrap_or_default());
                    }
                    Of::Body(b, f) => set(c.bodies.entry(ObjectId(b)).or_default(), f, v),
                    Of::Use(o) => {
                        c.uses.insert(ObjectId(o), v.as_u64().map(ConfigurationId));
                    }
                }
            }
            Key::DefaultConfiguration => default = v.as_u64(),
            Key::PartMaterial => {
                attrs.insert(PART_MATERIAL.into(), v);
            }
            Key::Rule(f) => set(&mut vars.bodies.rule, f, v),
            Key::Body(b, f) => {
                let id = ObjectId(b);
                let r = records.entry(b).or_default();
                match f {
                    Field::Label => r.label = string(v),
                    Field::Material => r.material = string(v),
                    Field::Finish => r.finish = string(v),
                    Field::Mass => r.mass = serde_json::from_value(v).map_err(failed)?,
                    Field::PartNumber => {
                        set(vars.bodies.own.entry(id).or_default(), Text::PartNumber, v);
                    }
                    Field::Description => {
                        set(vars.bodies.own.entry(id).or_default(), Text::Description, v);
                    }
                    Field::Role => {
                        let role: BodyRole = serde_json::from_value(v).map_err(failed)?;
                        vars.bodies.roles.insert(id, role);
                    }
                }
            }
            Key::Bend(k) => {
                bends.insert(k, v);
            }
            Key::Template(uid) => {
                templates.insert(uid, v);
            }
            Key::Other(k) => {
                attrs.insert(k, v);
            }
        }
    }

    // the variables in the part's order, then the other branch's new ones
    let mut list: Vec<Variable> = vec![];
    for v in ours.variables().list.iter().chain(&theirs.variables().list) {
        if let Some((text, comment)) = variables.remove(&v.name) {
            list.push(Variable {
                name: v.name.clone(),
                text: text.unwrap_or_else(|| v.text.clone()),
                comment,
            });
        }
    }

    // the configurations the same way, and what varies in them
    let mut kept: Vec<Configuration> = vec![];
    for c in [ours, theirs]
        .into_iter()
        .flat_map(|d| &d.variables().configurations.list)
    {
        if let Some(mut x) = configurations.remove(&c.id.0) {
            x.values
                .retain(|name, _| list.iter().any(|v| v.name == *name));
            // two renamed alike, or one added under the other's new name
            let taken = |n: &str| {
                kept.iter()
                    .any(|k| k.name.to_lowercase() == n.to_lowercase())
            };
            if taken(&x.name) {
                x.name = (2..)
                    .map(|n| format!("{} {n}", x.name))
                    .find(|n| !taken(n))
                    .expect("a name not taken");
            }
            kept.push(x);
        }
    }
    let known = |id: ConfigurationId| kept.iter().any(|c| c.id == id);
    let first = kept.first().map(|c| c.id).unwrap_or_default();
    let conf = &mut vars.configurations;
    conf.default = default
        .map(ConfigurationId)
        .filter(|id| known(*id))
        .unwrap_or(first);
    if !known(conf.showing) {
        conf.showing = conf.default;
    }
    conf.next = conf.next.max(theirs.variables().configurations.next);
    let showing = kept.iter().find(|c| c.id == conf.showing).cloned();
    if let Some(shown) = &showing {
        for v in &mut list {
            if let Some(t) = shown.values.get(&v.name) {
                v.text = t.clone();
            }
        }
        for body in &vary.materials {
            let material = shown.materials.get(body).cloned().flatten();
            if *body == PART_KEY {
                if let Some(m) = material {
                    attrs.insert(PART_MATERIAL.into(), json!(m));
                }
            } else {
                records.entry(body.0).or_default().material = material;
            }
        }
    }
    // one value in every configuration varies in none, unless a branch that
    // had it vary still does
    let varies = |of: &dyn Fn(&Document<Feature>) -> bool| {
        let [b, o, t] = docs.map(of);
        if o == b { t } else { o }
    };
    let same =
        |of: &dyn Fn(&Configuration) -> Value| kept.windows(2).all(|w| of(&w[0]) == of(&w[1]));
    let still: BTreeSet<String> = vary
        .names
        .iter()
        .filter(|n| {
            kept.len() > 1
                && (varies(&|d| d.variables().configurations.varies(n))
                    || !same(&|c| json!(c.values.get(*n))))
        })
        .cloned()
        .collect();
    let still_materials: BTreeSet<ObjectId> = vary
        .materials
        .iter()
        .filter(|b| {
            kept.len() > 1
                && (varies(&|d| d.variables().configurations.material_varies(**b))
                    || !same(&|c| json!(c.materials.get(*b))))
        })
        .copied()
        .collect();
    for c in &mut kept {
        c.values.retain(|n, _| still.contains(n));
        c.materials.retain(|b, _| still_materials.contains(b));
        // every configuration says the same names: one a branch added
        // knows nothing of what the other made vary
        for n in &still {
            if let Some(v) = list.iter().find(|v| v.name == *n) {
                c.values.entry(n.clone()).or_insert_with(|| v.text.clone());
            }
        }
        for b in &still_materials {
            let own = match *b {
                PART_KEY => attrs
                    .get(PART_MATERIAL)
                    .and_then(|v| v.as_str().map(str::to_owned)),
                b => records.get(&b.0).and_then(|r| r.material.clone()),
            };
            c.materials.entry(*b).or_insert(own);
        }
    }
    uses(&mut kept, [ours, theirs], vary);
    conf.list = kept.into_iter().map(Arc::new).collect();
    vars.list = list;
    for (from, to) in &theirs.variables().renamed {
        vars.renamed
            .entry(from.clone())
            .or_insert_with(|| to.clone());
    }
    let there: BTreeSet<&String> = vars.list.iter().map(|v| &v.name).collect();
    vars.renamed
        .retain(|from, to| there.contains(to) && !there.contains(from));

    // the properties as either has them, in the part's order
    let mut ordered: Vec<Value> = vec![];
    for p in [ours, theirs]
        .into_iter()
        .flat_map(|d| d.variables().properties.list())
    {
        ordered.extend(properties.remove(&p.key));
    }
    let kept = match template {
        Some(t) => json!({"list": ordered, "template": t}),
        None => json!(ordered),
    };
    vars.properties = serde_json::from_value::<Properties>(kept).map_err(failed)?;
    m.set_variables(vars);

    // the attributes
    for (id, r) in records {
        if r != Record::default() {
            attrs.insert(format!("{PREFIX}{id}"), json!(r));
        }
    }
    if !bends.is_empty() {
        attrs.insert(BENDS.into(), Value::Object(bends));
    }
    let mut kept_templates: Vec<Value> = vec![];
    for t in [ours, theirs]
        .into_iter()
        .filter_map(|d| d.attr(TEMPLATES)?.as_array())
        .flatten()
    {
        let uid = t.get("uid").and_then(Value::as_str).unwrap_or_default();
        kept_templates.extend(templates.remove(uid));
    }
    if !kept_templates.is_empty() {
        attrs.insert(TEMPLATES.into(), Value::Array(kept_templates));
    }
    let gone: Vec<String> = m
        .doc
        .attrs()
        .keys()
        .filter(|k| !kept_apart(k) && !attrs.contains_key(*k))
        .cloned()
        .collect();
    for k in gone {
        m.set_attr(&k, None);
    }
    for (k, v) in attrs {
        m.set_attr(&k, Some(v));
    }
    Ok(())
}

/// Each configuration of an assembly says which of its part's every component
/// uses, for those whose use varies: one a branch added as that branch has it,
/// and one of a configuration a branch added as the component is.
fn uses(kept: &mut [Configuration], docs: [&Document<Feature>; 2], vary: &Vary) {
    for d in docs {
        let other = |id: &ObjectId| !vary.uses.contains(id);
        let varies: BTreeSet<ObjectId> = d
            .variables()
            .configurations
            .list
            .iter()
            .flat_map(|c| c.uses.keys().copied())
            .filter(other)
            .collect();
        for id in varies {
            for c in kept.iter_mut() {
                let here = d.variables().configurations.get(c.id);
                let v = match here {
                    Some(x) => used(d, x, id),
                    None => used(d, &Configuration::default(), id),
                };
                c.uses.entry(id).or_insert(v);
            }
        }
    }
}

/// Each component is its part's configuration that the assembly's says, and
/// one that is the same in every one varies in none.
pub(super) fn settle_uses(m: &mut Model<Feature>, docs: [&Document<Feature>; 3], known: &Known) {
    let mut vars = m.doc.variables().clone();
    let list = &mut vars.configurations.list;
    let mut same: Vec<(ObjectId, Option<ConfigurationId>)> = vec![];
    for id in &known.uses {
        let all: Vec<Option<ConfigurationId>> = list
            .iter()
            .filter_map(|c| c.uses.get(id).copied())
            .collect();
        let varied = docs.iter().any(|d| {
            let all = &d.variables().configurations.list;
            all.iter().any(|c| c.uses.contains_key(id))
        });
        if let Some(first) = all.first()
            && !varied
            && all.iter().all(|x| x == first)
        {
            same.push((*id, *first));
        }
    }
    let there: BTreeSet<ObjectId> = m.doc.objects().map(|o| o.id).collect();
    for c in list.iter_mut() {
        let gone = |id: &ObjectId| !there.contains(id) || same.iter().any(|(s, _)| s == id);
        if c.uses.keys().any(gone) {
            Arc::make_mut(c).uses.retain(|id, _| !gone(id));
        }
    }
    m.set_variables(vars);
    for (id, to) in same {
        let _ = m.set(id, |o| {
            if let Feature::Component(c) = &mut o.data {
                c.part.configuration = to;
            }
        });
    }
    crate::assembly::apply_uses(m);
}

/// Each feature left out or in as the configuration showing says, in a part
/// with one configuration by its own flag, as the model keeps them
/// (`Model::suppress_here`).
pub(super) fn settle_suppressed(m: &mut Model<Feature>) {
    let mut vars = m.doc.variables().clone();
    let all = &mut vars.configurations;
    if all.list.is_empty() {
        return;
    }
    let left_out = all
        .showing()
        .map(|c| c.left_out.clone())
        .unwrap_or_default();
    let many = all.many();
    if !many && let Some(c) = all.list.first_mut() {
        Arc::make_mut(c).left_out.clear();
        m.set_variables(vars);
    }
    let ids: Vec<ObjectId> = m.doc.objects().map(|o| o.id).collect();
    for id in ids {
        let out = left_out.contains(&id);
        let _ = m.set(id, |o| {
            o.left_out = many && out;
            o.suppressed |= !many && out;
        });
    }
}

/// Puts back each variable the merge took out that something in it still
/// follows: deleted in one branch, used by what the other added.
pub(super) fn used_again(
    m: &mut Model<Feature>,
    ours: &Document<Feature>,
    theirs: &Document<Feature>,
) {
    loop {
        let vars = m.doc.variables();
        let missing: Vec<Variable> = m
            .variable_users()
            .into_keys()
            .filter(|n| vars.get(n).is_none())
            .filter_map(|n| {
                [ours, theirs]
                    .iter()
                    .find_map(|d| d.variables().get(&n))
                    .cloned()
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        let mut vars = vars.clone();
        vars.list.extend(missing);
        m.set_variables(vars);
    }
}
