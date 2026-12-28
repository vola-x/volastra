//! One feature in three versions, compared a setting at a time.
//!
//! A feature is taken apart into units ([`units`]): each field of its own
//! that is asked for by itself (an extrude's end, its draft), its name,
//! whether it is suppressed; a sketch's dimensions each by itself, its curves
//! and relations as one, and what it is drawn on. What a rebuild works out
//! again is in none of them (what a feature builds on, where a reference was
//! last found, where a dimension took a sketch's curves), so a change before a
//! feature is no change of it.

use super::Decided;
use super::assembly::{Known, argument_field, join, split};
use crate::doc::Doc;
use cad_features::saved_ids::NOTES;
use cad_features::{Feature, Sketch, maker_of};
use cad_model::{Data, Object, ObjectId};
use cad_protocol::merge::{Answer, Change, Conflict, Follows, Side, Unit, UnitIs, Values};
use cad_protocol::sketch::{Constraint, GeoRef, Geometry};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) type Of = Object<Feature>;

const LABEL: &str = "label";
const SUPPRESSED: &str = "suppressed";
const CURVES: &str = "curves";
const PLACEMENT: &str = "placement";
const MOVED: &str = "moved";
const DIMENSION: &str = "dimension:";
const FIELD: &str = "field:";
const ATTR: &str = "attr:";

/// The objects `o` cannot be without: its sketches, datums and curves, and
/// the features that make the bodies it picks; not the ones it only builds
/// after, which a rebuild works out from the timeline.
pub(super) fn needs(o: &Of, known: &Known) -> BTreeSet<ObjectId> {
    if known.assembly {
        return known.stood_on(o);
    }
    let after = o.data.bases();
    let data = serde_json::to_value(&o.data).unwrap_or_default();
    let on: BTreeSet<ObjectId> = match &o.data {
        // what a sketch reads the model after is worked out too
        Feature::Sketch(s) => {
            s.on.iter()
                .filter_map(|x| x.base)
                .chain(s.links.iter().filter_map(|l| match &l.source {
                    cad_features::placed::LinkSource::Element { base, .. } => *base,
                    _ => None,
                }))
                .collect()
        }
        _ => BTreeSet::new(),
    };
    let mut out: BTreeSet<ObjectId> = o
        .data
        .links()
        .into_iter()
        .filter(|l| !after.contains(l) && !on.contains(l))
        .collect();
    out.extend(
        crate::features::bodies_named(&data)
            .into_iter()
            .map(|(b, _)| maker_of(b)),
    );
    out.remove(&o.id);
    out
}

/// The units in which `side` is not what `base` is.
pub(super) fn changed(base: &Of, side: &Of, known: &Known) -> BTreeSet<String> {
    if base.data == side.data
        && base.label == side.label
        && base.suppressed == side.suppressed
        && base.attrs == side.attrs
        && base.bindings.exprs == side.bindings.exprs
    {
        return BTreeSet::new();
    }
    let (a, b) = (units(base, base, known), units(side, base, known));
    // a dimension added or deleted is a change of the curves and relations
    let there = |k: &str| !k.starts_with(DIMENSION) || (a.contains_key(k) && b.contains_key(k));
    let mut out: BTreeSet<String> = a
        .keys()
        .chain(b.keys())
        .filter(|k| a.get(*k) != b.get(*k) && there(k))
        .cloned()
        .collect();
    // curves that moved with a dimension or a relation, or because what a
    // dimension follows changed, moved by themselves in neither
    let bound = !base.bindings.exprs.is_empty() || !side.bindings.exprs.is_empty();
    if bound || out.iter().any(|k| k != MOVED && k != LABEL) {
        out.remove(MOVED);
    }
    out
}

/// `o` taken apart, a value that follows a variable read as it is in `base`:
/// the variable is what changed, if it did.
fn units(o: &Of, base: &Of, known: &Known) -> BTreeMap<String, Value> {
    let mut out: BTreeMap<String, Value> = BTreeMap::new();
    out.insert(LABEL.into(), json!(o.label));
    out.insert(SUPPRESSED.into(), json!(o.suppressed));
    // what the engine notes, as which piece has which id, is nobody's change
    // (`align`)
    let noted = |k: &str| NOTES.contains(&k);
    for (k, v) in o.attrs.iter().filter(|(k, _)| !noted(k)) {
        out.insert(format!("{ATTR}{k}"), v.clone());
    }
    if let Feature::Sketch(s) = &o.data {
        sketch_units(s, &mut out);
        return out;
    }
    let mut data = o.data.clone();
    for path in o.bindings.exprs.keys() {
        if base.bindings.exprs.contains_key(path)
            && let Some(v) = base.data.number(path)
        {
            let _ = data.set_number(path, v);
        }
    }
    for (k, v) in fields(&data) {
        out.insert(format!("{FIELD}{k}"), clean(v));
    }
    for (path, text) in &o.bindings.exprs {
        let field = out
            .entry(format!("{FIELD}{}", field_of(&o.data, path)))
            .or_insert(Value::Null);
        *field = json!([field.take(), path, text]);
    }
    if known.assembly {
        known.settle(o, &mut out, FIELD);
    }
    out
}

/// A feature's own fields as they are kept, its kind among them.
fn fields(f: &Feature) -> Map<String, Value> {
    match serde_json::to_value(f) {
        Ok(Value::Object(mut m)) => {
            for derived in ["base", "bases", "neutral_base"] {
                m.remove(derived);
            }
            split(f, &mut m);
            m
        }
        _ => Map::new(),
    }
}

/// The field a bound number at `path` is in: the one that changes with it.
fn field_of(f: &Feature, path: &str) -> String {
    if let Some(argument) = argument_field(path) {
        return argument;
    }
    let first = path.split('.').next().unwrap_or(path);
    let before = fields(f);
    if before.contains_key(first) {
        return first.to_owned();
    }
    let mut other = f.clone();
    let v = f.number(path).unwrap_or(1.0);
    let _ = other.set_number(path, if v == 0.0 { 1.0 } else { v * 2.0 });
    let after = fields(&other);
    before
        .iter()
        .find(|(k, v)| after.get(*k) != Some(v))
        .map_or_else(|| first.to_owned(), |(k, _)| k.clone())
}

/// `v` without what a rebuild works out again: where a reference's element
/// was last found, and where a region's point is while its curves say which
/// it is.
fn clean(v: Value) -> Value {
    match v {
        Value::Object(mut m) => {
            if m.contains_key("id") && m.contains_key("signature") {
                for found in ["signature", "lineage", "turn", "beside"] {
                    m.remove(found);
                }
            }
            let held = m.get("bounds").and_then(Value::as_array).is_some_and(|b| {
                b.iter()
                    .any(|x| x.as_array().is_some_and(|x| !x.is_empty()))
            });
            if held && let Some(Value::Array(points)) = m.get("regions") {
                let n = points.len();
                m.insert("regions".into(), json!(n));
            }
            Value::Object(m.into_iter().map(|(k, v)| (k, clean(v))).collect())
        }
        Value::Array(a) => Value::Array(a.into_iter().map(clean).collect()),
        v => v,
    }
}

/// `v` with every number to a millionth, which is as near as a sketch solved
/// from another place comes to the same curves.
pub(super) fn rounded(v: Value) -> Value {
    match v {
        Value::Number(n) => match n.as_f64() {
            Some(x) => json!((x * 1e6).round() / 1e6 + 0.0),
            None => Value::Number(n),
        },
        Value::Array(a) => Value::Array(a.into_iter().map(rounded).collect()),
        Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, rounded(v))).collect()),
        v => v,
    }
}

fn sketch_units(s: &Sketch, out: &mut BTreeMap<String, Value>) {
    let on = s.on.as_ref().map(|o| (o.face.body, o.face.reference.id));
    out.insert(
        PLACEMENT.into(),
        if on.is_some() || s.on_plane.is_some() {
            json!([on, s.on_plane])
        } else {
            json!([s.support, rounded(json!(s.plane))])
        },
    );
    // a sketch in space is one thing: where its curves are is in no plane
    if s.state.space.is_some() {
        let mut state = s.state.clone();
        state.solve = Default::default();
        out.insert(CURVES.into(), rounded(clean(json!(state))));
        return;
    }
    let dims = dimensions(s);
    let relations: Vec<Value> = s
        .state
        .constraints
        .iter()
        .filter(|c| !c.is_dimension())
        .map(|c| json!([held(s, c), c.driving, c.active, c.value]))
        .collect();
    let curves: Vec<Value> = s
        .state
        .geometry
        .iter()
        .zip(&s.tags)
        .map(|(g, tag)| json!([tag, kind_of(&g.geometry), g.construction]))
        .collect();
    let links: Vec<Value> = s
        .links
        .iter()
        .map(|l| {
            let mut v = clean(json!(l));
            if let Some(source) = v.get_mut("source").and_then(Value::as_object_mut) {
                source.remove("base");
            }
            v
        })
        .collect();
    let named: Vec<&String> = dims.keys().collect();
    out.insert(
        CURVES.into(),
        json!([
            curves,
            relations,
            named,
            links,
            s.state.entities,
            s.state.templates
        ]),
    );
    for (key, c) in &dims {
        let value = match &c.expression {
            Some(text) => json!(text),
            None => rounded(json!(c.value)),
        };
        out.insert(
            format!("{DIMENSION}{key}"),
            json!([value, c.name, c.driving, c.active]),
        );
    }
    let at: Vec<Value> = s.state.geometry.iter().map(|g| json!(g.geometry)).collect();
    out.insert(MOVED.into(), rounded(json!(at)));
}

/// What kind of curve it is.
fn kind_of(g: &Geometry) -> Value {
    let v = json!(g);
    v.get("type")
        .or_else(|| v.get("kind"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// What a relation or a dimension holds, by the lasting tags of its curves
/// (their numbers move as curves go).
fn held(s: &Sketch, c: &Constraint) -> Value {
    let of = |r: Option<GeoRef>| {
        r.map(|r| {
            let tag = usize::try_from(r.geo.0).ok().and_then(|i| s.tags.get(i));
            json!([tag, if tag.is_none() { Some(r.geo) } else { None }, r.pos])
        })
    };
    json!([c.kind, of(Some(c.first)), of(c.second), of(c.third)])
}

/// A sketch's dimensions, each by what it measures.
fn dimensions(s: &Sketch) -> BTreeMap<String, &Constraint> {
    let mut out: BTreeMap<String, &Constraint> = BTreeMap::new();
    for c in s.state.constraints.iter().filter(|c| c.is_dimension()) {
        let what = held(s, c).to_string();
        // two of one thing apart by which is first
        let key = (0..)
            .map(|n| {
                if n == 0 {
                    what.clone()
                } else {
                    format!("{what} {n}")
                }
            })
            .find(|k| !out.contains_key(k))
            .expect("a key not taken");
        out.insert(key, c);
    }
    out
}

/// What each changed unit of each feature is to the user.
pub(super) type Said = HashMap<ObjectId, BTreeMap<String, UnitIs>>;

/// A feature both branches may have changed.
pub(super) struct Both<'a> {
    known: &'a Known,
    b: &'a Of,
    o: &'a Of,
    t: &'a Of,
    pub ours: BTreeSet<String>,
    pub theirs: BTreeSet<String>,
    /// What each unit both or either changed is to the user; one that shows
    /// nowhere is in none.
    is: BTreeMap<String, UnitIs>,
}

impl<'a> Both<'a> {
    /// `base`: the common version, for its features' settings by name.
    /// `said`: what each unit is, once it was worked out.
    pub fn new(
        base: &mut Doc,
        said: &mut Said,
        known: &'a Known,
        [b, o, t]: [&'a Of; 3],
    ) -> Both<'a> {
        let (ours, theirs) = (changed(b, o, known), changed(b, t, known));
        let mut out = Both {
            known,
            b,
            o,
            t,
            ours,
            theirs,
            is: BTreeMap::new(),
        };
        if !out.ours.is_empty() && !out.theirs.is_empty() {
            // changed alike in both: no change of either
            let (a, c) = (units(o, b, known), units(t, b, known));
            let alike: Vec<String> = out
                .ours
                .intersection(&out.theirs)
                .filter(|k| a.get(*k) == c.get(*k))
                .cloned()
                .collect();
            for k in alike {
                out.theirs.remove(&k);
            }
        }
        // the three never change while they are merged, so it is asked once
        if let Some(is) = said.get(&b.id) {
            out.is = is.clone();
            return out;
        }
        let all: BTreeSet<String> = out.ours.union(&out.theirs).cloned().collect();
        for key in all {
            if let Some(is) = out.said(base, &key) {
                out.is.insert(key, is);
            }
        }
        said.insert(b.id, out.is.clone());
        out
    }

    /// Its changes that show, setting by setting.
    pub fn units(&self) -> Vec<Unit> {
        self.is
            .iter()
            .map(|(key, is)| Unit {
                key: key.clone(),
                ours: self.ours.contains(key),
                theirs: self.theirs.contains(key),
                is: is.clone(),
            })
            .collect()
    }

    /// Its settings that follow variables in any of the three.
    pub fn follows(&self, base: &Doc) -> Vec<Follows> {
        let three = [self.b, self.o, self.t];
        // an assembly's settings say their expressions themselves
        if self.known.assembly || three.iter().all(|x| x.bindings.exprs.is_empty()) {
            return vec![];
        }
        let id = self.b.id;
        let refs = crate::features::handle(base, id, None).2;
        let Some(tool) = crate::features::call_now(base, id, &refs)
            .and_then(|c| cad_tools::ALL.iter().find(|t| t.id == c.tool))
        else {
            return vec![];
        };
        let params: BTreeSet<&str> = tool.params.iter().map(|p| p.id).collect();
        params
            .into_iter()
            .filter_map(|p| {
                let path = self.b.data.path_of(p)?;
                let [base, ours, theirs] = three.map(|x| x.bindings.exprs.get(path).cloned());
                (base.is_some() || ours.is_some() || theirs.is_some()).then(|| Follows {
                    setting: format!("params.{p}"),
                    values: Values { base, ours, theirs },
                })
            })
            .collect()
    }

    /// What unit `key` is to the user; none where it shows nowhere.
    fn said(&self, base: &mut Doc, key: &str) -> Option<UnitIs> {
        Some(match key {
            LABEL | SUPPRESSED if self.known.assembly => {
                self.known.plain(key == LABEL, [self.b, self.o, self.t])
            }
            LABEL => UnitIs::Label,
            SUPPRESSED => UnitIs::Suppressed,
            CURVES => UnitIs::Curves,
            PLACEMENT => UnitIs::Placement,
            MOVED => UnitIs::Moved,
            _ => {
                if let Some(dim) = key.strip_prefix(DIMENSION) {
                    let of = |x: &Of| match &x.data {
                        Feature::Sketch(s) => dimensions(s).get(dim).map(|c| (*c).clone()),
                        _ => None,
                    };
                    let text = |c: &Constraint| {
                        c.expression
                            .clone()
                            .or_else(|| c.value.map(|v| v.to_string()))
                            .unwrap_or_default()
                    };
                    let (b, o, t) = (of(self.b), of(self.o), of(self.t));
                    let any = b.as_ref().or(o.as_ref()).or(t.as_ref())?;
                    return Some(UnitIs::Dimension {
                        kind: any.kind,
                        name: any.name.clone(),
                        values: Values {
                            base: b.as_ref().map(text),
                            ours: o.as_ref().map(text),
                            theirs: t.as_ref().map(text),
                        },
                    });
                }
                let field = key.strip_prefix(FIELD)?;
                if self.known.assembly {
                    return self.known.said(field, [self.b, self.o, self.t]);
                }
                let mut settings = BTreeSet::new();
                for side in [self.o, self.t] {
                    settings.extend(self.settings(base, side, field)?);
                }
                if settings.is_empty() {
                    return None;
                }
                UnitIs::Settings(settings.into_iter().collect())
            }
        })
    }

    /// The settings of the tool's contract that differ where the common
    /// version takes field `field` from `side`: asked of the feature's own
    /// call, the one place that says which setting a field is.
    fn settings(&self, base: &mut Doc, side: &Of, field: &str) -> Option<BTreeSet<String>> {
        let id = self.b.id;
        let call = |d: &Doc| {
            let refs = crate::features::handle(d, id, None).2;
            crate::features::call_now(d, id, &refs)
        };
        let before = call(base);
        let taken = take_fields(self.b, side, |k| k == field)?;
        let was = base.model.doc.get(id).cloned()?;
        base.model
            .outside(|m| m.set(id, |o| o.data = taken.data.clone()))
            .ok()?;
        let after = call(base);
        let _ = base.model.outside(|m| m.set(id, |o| *o = (*was).clone()));
        let (Some(a), Some(c)) = (before, after) else {
            // a feature no tool's call says (an Import): its field as it is
            return Some([format!("field.{field}")].into());
        };
        let mut out = BTreeSet::new();
        let ids = |x: &cad_protocol::methods::feature::ToolCall| -> Vec<String> {
            x.inputs
                .keys()
                .map(|k| format!("inputs.{k}"))
                .chain(x.params.keys().map(|k| format!("params.{k}")))
                .chain(x.options.keys().map(|k| format!("options.{k}")))
                .collect()
        };
        let value = |x: &cad_protocol::methods::feature::ToolCall, id: &str| {
            let (group, name) = id.split_once('.')?;
            Some(match group {
                "inputs" => json!(x.inputs.get(name)?),
                "params" => json!(x.params.get(name)?),
                _ => json!(x.options.get(name)?),
            })
        };
        for id in ids(&a).into_iter().chain(ids(&c)) {
            if value(&a, &id) != value(&c, &id) {
                out.insert(id);
            }
        }
        // a value that follows another variable reads the same number
        for x in [self.b, side] {
            for path in x.bindings.exprs.keys() {
                let other = if std::ptr::eq(x, self.b) {
                    side
                } else {
                    self.b
                };
                if field_of(&x.data, path) == field
                    && x.bindings.exprs.get(path) != other.bindings.exprs.get(path)
                    && let Some(p) = a
                        .params
                        .keys()
                        .find(|p| x.data.path_of(p) == Some(path.as_str()))
                {
                    out.insert(format!("params.{p}"));
                }
            }
        }
        Some(out)
    }

    /// The feature as `answer` makes it, and its question where it is one.
    pub fn answered(&self, answer: Option<&Answer>) -> (Decided, Option<(Option<Side>, Of)>) {
        let shows = |of: &BTreeSet<String>| of.iter().any(|k| self.is.contains_key(k));
        let taken = |from| {
            (
                Decided {
                    from: Some(from),
                    change: Some(Change::Changed),
                    units: self
                        .units()
                        .into_iter()
                        .filter(|u| u.changed_by() == Some(from))
                        .collect(),
                    ..Default::default()
                },
                Some((Some(Side::Theirs), self.made(&BTreeMap::new()))),
            )
        };
        // one branch's changes show nowhere (a region found again after its
        // sketch changed): the other's, with them
        match (shows(&self.ours), shows(&self.theirs)) {
            (_, false) => return taken(Side::Ours),
            (false, true) => return taken(Side::Theirs),
            (true, true) => {}
        }
        let kind = |o: &Of| std::mem::discriminant(&o.data);
        let one_kind = kind(self.o) == kind(self.t);
        let both = one_kind && self.is.len() > 1;
        let units = self.units();
        let answer = answer.filter(|a| both || matches!(a, Answer::One(_)));
        let answered = match answer {
            None => false,
            Some(Answer::One(_)) => true,
            Some(Answer::Both(picks)) => units
                .iter()
                .all(|u| !(u.ours && u.theirs) || picks.contains_key(&u.key)),
        };
        let object = match answer {
            None | Some(Answer::One(Side::Ours)) => (None, self.o.clone()),
            Some(Answer::One(Side::Theirs)) => (Some(Side::Theirs), self.as_theirs()),
            Some(Answer::Both(picks)) => (Some(Side::Theirs), self.made(picks)),
        };
        (
            Decided {
                conflict: Some(Conflict {
                    ours: Change::Changed,
                    theirs: Change::Changed,
                    both,
                    units,
                    values: None,
                    answer: answer.cloned(),
                    answered,
                }),
                ..Default::default()
            },
            Some(object),
        )
    }

    /// The other branch's, whole; in an assembly, all of it that is a setting:
    /// where a component was solved to, what is hidden in it and its number are
    /// the assembly's own.
    pub fn as_theirs(&self) -> Of {
        if !self.known.assembly {
            return self.t.clone();
        }
        let all = self.ours.union(&self.theirs);
        self.made(&all.map(|k| (k.clone(), Side::Theirs)).collect())
    }

    /// The feature with each setting from the branch `picks` says, else from
    /// the one that changed it (the part's own where both did).
    fn made(&self, picks: &BTreeMap<String, Side>) -> Of {
        let theirs = |key: &str| match picks.get(key) {
            Some(side) => *side == Side::Theirs,
            None => self.theirs.contains(key) && !self.ours.contains(key),
        };
        let mut out = match (&self.o.data, &self.t.data) {
            (Feature::Sketch(o), Feature::Sketch(t)) => {
                let (main, main_of, other, other_of) = if theirs(CURVES) {
                    (t, self.t, o, Side::Ours)
                } else {
                    (o, self.o, t, Side::Theirs)
                };
                let wanted = |key: &str| match other_of {
                    Side::Theirs => theirs(key),
                    // the part's own over the other's curves, but what is
                    // asked of the other
                    Side::Ours => {
                        (self.ours.contains(key) || self.theirs.contains(key)) && !theirs(key)
                    }
                };
                let mut x = main_of.clone();
                let s = joined(main, other, &wanted);
                crate::sketches::bind_dimensions(&mut x, &s.state);
                x.data = Feature::Sketch(s);
                x.label = self.o.label.clone();
                x.suppressed = self.o.suppressed;
                x.attrs = self.o.attrs.clone();
                x
            }
            _ => take_fields(self.o, self.t, |k| theirs(&format!("{FIELD}{k}")))
                .unwrap_or_else(|| self.o.clone()),
        };
        if theirs(LABEL) {
            out.label = self.t.label.clone();
        }
        if theirs(SUPPRESSED) {
            out.suppressed = self.t.suppressed;
        }
        for k in self.theirs.iter().filter_map(|k| k.strip_prefix(ATTR)) {
            if theirs(&format!("{ATTR}{k}")) {
                match self.t.attrs.get(k) {
                    Some(v) => out.attrs.insert(k.to_owned(), v.clone()),
                    None => out.attrs.remove(k),
                };
            }
        }
        for note in NOTES {
            if !out.attrs.contains_key(note)
                && let Some(v) = self.t.attrs.get(note)
            {
                out.attrs.insert(note.into(), v.clone());
            }
        }
        out
    }
}

/// `into` with the fields `take` says from `from`, the variables they follow
/// with them; none where the two do not make a feature.
fn take_fields(into: &Of, from: &Of, take: impl Fn(&str) -> bool) -> Option<Of> {
    let raw = |o: &Of| match serde_json::to_value(&o.data) {
        Ok(Value::Object(mut m)) => {
            split(&o.data, &mut m);
            Some(m)
        }
        _ => None,
    };
    let (mut data, theirs) = (raw(into)?, raw(from)?);
    let keys: BTreeSet<String> = data.keys().chain(theirs.keys()).cloned().collect();
    for k in keys.iter().filter(|k| take(k)) {
        match theirs.get(k) {
            Some(v) => data.insert(k.clone(), v.clone()),
            None => data.remove(k),
        };
    }
    let mut out = into.clone();
    if matches!(
        into.data,
        Feature::Component(_) | Feature::ComponentPattern(_)
    ) {
        join(&mut data);
    }
    out.data = serde_json::from_value(Value::Object(data)).ok()?;
    out.bindings
        .exprs
        .retain(|path, _| !take(&field_of(&into.data, path)));
    for (path, text) in &from.bindings.exprs {
        if take(&field_of(&from.data, path)) {
            out.bindings.exprs.insert(path.clone(), text.clone());
        }
    }
    out.bindings.failure = None;
    Some(out)
}

/// Sketch `main` with the dimensions and the placement `wanted` of `other`,
/// solved again where a dimension changed.
fn joined(main: &Sketch, other: &Sketch, wanted: &dyn Fn(&str) -> bool) -> Sketch {
    let mut out = main.clone();
    if wanted(PLACEMENT) {
        out.plane = other.plane;
        out.support = other.support.clone();
        out.on = other.on.clone();
        out.on_plane = other.on_plane;
    }
    if main.state.space.is_some() {
        return out;
    }
    let from = dimensions(other);
    let mut set = vec![];
    for (key, c) in dimensions(main) {
        if wanted(&format!("{DIMENSION}{key}"))
            && let Some(x) = from.get(&key)
        {
            set.push((c.id, (*x).clone()));
        }
    }
    let solve = !set.is_empty();
    for (id, x) in set {
        if let Some(c) = out.state.constraints.iter_mut().find(|c| c.id == id) {
            c.value = x.value;
            c.expression = x.expression;
            c.name = x.name;
            c.driving = x.driving;
            c.active = x.active;
        }
    }
    if solve {
        let tags = out.tags.clone();
        cad_gcs::solve_with(&mut cad_gcs::Solver::new(), &mut out.state, Some(&tags));
    } else if wanted(MOVED) && main.tags == other.tags {
        out.state.geometry = other.state.geometry.clone();
    }
    out
}
