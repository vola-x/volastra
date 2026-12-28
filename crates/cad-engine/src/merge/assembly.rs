//! What an assembly is made of, in a merge: its components, its mates and its
//! component patterns, which name each other where a part's features hold ids.
//!
//! - A mate, a pattern and a pattern's copies stand on their components: one
//!   deleted with the component it stood on comes back with it, and is no
//!   question of its own ([`Known::stood_on`]).
//! - A pattern's copies are the pattern's to make (`assembly::sync_copies`),
//!   so nothing is asked or said of them.
//! - A component's place is the user's only where nothing else says it: fixed,
//!   or in no mate ([`Known::placed`]). Any other moves with every solve.
//! - What is hidden and what number a use of a part has are no change.
//! - Where the parts of a flexible sub-assembly are is no change either, as
//!   their mates and its drags put them; it comes with its being flexible.

use super::objects::Of;
use crate::doc::Doc;
use cad_core::assembly::{MateKind, PartLink, PatternHow, ROW};
use cad_core::ids::ObjectName;
use cad_features::Feature;
use cad_features::assembly::Side as MateSide;
use cad_model::{Data as _, Document, ObjectId};
use cad_protocol::merge::{AssemblyField, Side, UnitIs, Values, What};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What the three versions are together, beside each object by itself. Of a
/// part, nothing.
#[derive(Default)]
pub(super) struct Known {
    pub assembly: bool,
    /// The components and patterns by what the assembly's own objects call
    /// them.
    names: HashMap<String, ObjectId>,
    /// The components whose place is the user's in every version that has them.
    placed: BTreeSet<ObjectId>,
    /// The components that are sub-assemblies.
    subs: BTreeSet<ObjectId>,
    /// The components all three have, where the assembly has several
    /// configurations: which of its part's each uses is said for each of them.
    pub uses: BTreeSet<ObjectId>,
    /// What the configurations of the parts used are called.
    called: BTreeMap<String, String>,
    /// What the script of each algorithmic part used declares, by the part.
    declared: BTreeMap<[Option<String>; 2], Vec<cad_core::algo::Declared>>,
    /// What each component is called: its label and which use of its part.
    labels: HashMap<String, String>,
}

/// The components `f` names, but what a pattern goes along, which it can lose.
fn stands_on(f: &Feature) -> Vec<&ObjectName> {
    match f {
        Feature::Component(c) => c
            .pattern
            .iter()
            .flat_map(|p| [&p.pattern, &p.seed])
            .collect(),
        Feature::Mate(m) => vec![&m.first.component, &m.second.component],
        Feature::ComponentPattern(p) => p.seeds.iter().collect(),
        _ => vec![],
    }
}

/// Gives what `f` names the name `now` says it has.
pub(super) fn rename(f: &mut Feature, now: &HashMap<String, String>) {
    let to = |n: &mut ObjectName| {
        if let Some(x) = now.get(n.as_str()) {
            n.0.clone_from(x);
        }
    };
    match f {
        Feature::Component(c) => {
            if let Some(p) = &mut c.pattern {
                to(&mut p.pattern);
                to(&mut p.seed);
            }
            c.part.flexible.iter_mut().for_each(to);
        }
        Feature::Mate(m) => {
            to(&mut m.first.component);
            to(&mut m.second.component);
        }
        Feature::ComponentPattern(p) => {
            p.seeds.iter_mut().for_each(to);
            p.ways_mut().for_each(|(_, s, _)| to(&mut s.component));
        }
        _ => {}
    }
}

/// What the user knows it by: a component by which use of its part it is too.
pub(super) fn name_of(o: &Of) -> String {
    match &o.data {
        Feature::Component(c) => format!("{}<{}>", o.label, c.instance),
        _ => o.label.clone(),
    }
}

/// An instance a component pattern skips, as its number: in a grid its
/// number along the first direction, then its row's (`3 × 2`).
fn skipped(index: &u32) -> String {
    let (along, row) = (index % ROW + 1, index / ROW + 1);
    match row {
        1 => along.to_string(),
        _ => format!("{along} × {row}"),
    }
}

/// Whether it is a copy a component pattern made.
pub(super) fn copied(o: &Of) -> bool {
    matches!(&o.data, Feature::Component(c) if c.pattern.is_some())
}

impl Known {
    pub fn of(docs: [&Document<Feature>; 3], read: [&Doc; 3]) -> Known {
        let mut out = Known {
            assembly: read[0].assembly.is_some(),
            ..Known::default()
        };
        if !out.assembly {
            return out;
        }
        for d in docs {
            for o in d.objects() {
                if matches!(o.data, Feature::Component(_) | Feature::ComponentPattern(_)) {
                    out.names.insert(o.name.clone(), o.id);
                }
            }
        }
        for d in read {
            out.called
                .extend(crate::assembly::merged::configuration_names(d));
            for (part, declared) in crate::assembly::merged::declared(d) {
                out.declared.entry(source_of(&part)).or_insert(declared);
            }
        }
        let mut loose: BTreeSet<ObjectId> = BTreeSet::new();
        for d in docs {
            let mated: BTreeSet<&str> = d
                .objects()
                .filter(|o| matches!(o.data, Feature::Mate(_)))
                .flat_map(|o| stands_on(&o.data))
                .map(ObjectName::as_str)
                .collect();
            for o in d.objects() {
                if let Feature::Component(c) = &o.data {
                    out.placed.insert(o.id);
                    out.labels
                        .insert(o.name.clone(), format!("{}<{}>", o.label, c.instance));
                    if !c.fixed && mated.contains(o.name.as_str()) {
                        loose.insert(o.id);
                    }
                }
            }
        }
        out.placed.retain(|id| !loose.contains(id));
        if docs.iter().any(|d| d.variables().configurations.many()) {
            out.uses = docs[0]
                .objects()
                .filter(|o| matches!(o.data, Feature::Component(_)) && !copied(o))
                .map(|o| o.id)
                .filter(|id| docs.iter().all(|d| d.get(*id).is_some()))
                .collect();
        }
        out
    }

    /// The sub-assemblies among the components of `d`, whose object `id` is
    /// `here(id)` in the merge.
    pub fn note_subs(&mut self, d: &Doc, here: impl Fn(ObjectId) -> ObjectId) {
        self.subs
            .extend(crate::assembly::merged::subs(d).into_iter().map(here));
    }

    /// What `o` stands on, as the ids of the merge.
    pub fn stood_on(&self, o: &Of) -> BTreeSet<ObjectId> {
        stands_on(&o.data)
            .into_iter()
            .filter_map(|n| self.names.get(n.as_str()).copied())
            .collect()
    }

    /// Whether `id` goes or stays with what it stands on, and the branch that
    /// deleted it (none: a pattern's copy, which its pattern has or has not).
    #[allow(clippy::option_option)]
    pub fn stands(&self, three: &super::Aligned, id: ObjectId) -> Option<Option<Side>> {
        if !self.assembly {
            return None;
        }
        let (b, o, t) = (three.base.get(id), three.ours.get(id), three.theirs.get(id));
        if [b, o, t].into_iter().flatten().any(|x| copied(x)) {
            return (o.is_some() != t.is_some()).then_some(None);
        }
        let gone = match (b, o, t) {
            (Some(_), Some(_), None) => (Side::Theirs, &three.theirs),
            (Some(_), None, Some(_)) => (Side::Ours, &three.ours),
            _ => return None,
        };
        let with = |n: &ObjectId| three.base.get(*n).is_some() && gone.1.get(*n).is_none();
        self.stood_on(b?).iter().any(with).then_some(Some(gone.0))
    }

    /// `ids`, and what a pattern's copy among them is a copy of.
    pub fn under(&self, three: &super::Aligned, ids: BTreeSet<ObjectId>) -> BTreeSet<ObjectId> {
        let mut out = ids.clone();
        if !self.assembly {
            return out;
        }
        for id in ids {
            let of = [&three.ours, &three.theirs]
                .into_iter()
                .find_map(|d| d.get(id));
            if let Some(o) = of.filter(|o| copied(o)) {
                out.extend(self.stood_on(o));
            }
        }
        out
    }

    /// The order what stands on something is settled in: a pattern, its
    /// copies, the mates.
    pub fn rank(&self, three: &super::Aligned, id: ObjectId) -> u8 {
        let of = [&three.ours, &three.theirs]
            .into_iter()
            .find_map(|d| d.get(id));
        match of.map(|o| &o.data) {
            Some(Feature::ComponentPattern(_)) => 0,
            Some(Feature::Component(_)) => 1,
            _ => 2,
        }
    }

    /// Takes what is no change of `o` out of its settings, each read as it is
    /// compared.
    pub fn settle(&self, o: &Of, units: &mut BTreeMap<String, Value>, field: &str) {
        let mut key = |k: &str| units.remove(&format!("{field}{k}"));
        key("kind");
        match &o.data {
            Feature::Component(c) => {
                for k in ["instance", "hidden", "pattern"] {
                    key(k);
                }
                let place = key("placement").filter(|_| self.placed.contains(&o.id));
                let source = key("part.source");
                key(FLEXIBLE);
                if self.uses.contains(&o.id) {
                    key("part.configuration");
                }
                if c.pattern.is_some() {
                    units.clear();
                    return;
                }
                if let Some(p) = place {
                    units.insert(format!("{field}placement"), super::objects::rounded(p));
                }
                if source.is_some() {
                    units.insert(format!("{field}part.source"), json!(source_of(&c.part)));
                }
                if c.part.flexible.is_some() {
                    units.insert(format!("{field}{FLEXIBLE}"), json!(true));
                }
            }
            Feature::Mate(m) => {
                for (k, side) in [("first", &m.first), ("second", &m.second)] {
                    units.insert(format!("{field}{k}"), picked(side));
                }
                let hold = m.relative.filter(|_| m.kind == MateKind::Lock);
                units.insert(
                    format!("{field}relative"),
                    super::objects::rounded(json!(hold)),
                );
            }
            Feature::ComponentPattern(p) => {
                units.insert(format!("{field}along"), picked(&p.along));
                if let Some(across) = &p.across {
                    units.insert(format!("{field}across"), picked(across));
                }
            }
            _ => {}
        }
    }

    /// The name of an assembly's object, or whether it is suppressed.
    pub fn plain(&self, name: bool, three: [&Of; 3]) -> UnitIs {
        let [base, ours, theirs] = three.map(|o| {
            Some(if name {
                o.label.clone()
            } else {
                o.suppressed.to_string()
            })
        });
        UnitIs::Assembly {
            field: if name {
                AssemblyField::Name
            } else {
                AssemblyField::Suppressed
            },
            values: Values { base, ours, theirs },
        }
    }

    /// What `field` of an assembly's object is to the user: none where it
    /// shows nowhere.
    pub fn said(&self, field: &str, three: [&Of; 3]) -> Option<UnitIs> {
        let text = |f: &dyn Fn(&Of) -> Option<String>| {
            let [base, ours, theirs] = three.map(f);
            Values { base, ours, theirs }
        };
        let bound = |o: &Of, path: &str, n: Option<f64>| {
            o.bindings
                .exprs
                .get(path)
                .cloned()
                .or_else(|| n.map(|n| n.to_string()))
        };
        let part = |o: &Of| match &o.data {
            Feature::Component(c) => Some(c.part.clone()),
            _ => None,
        };
        let is = |field, values| Some(UnitIs::Assembly { field, values });
        let switch = |f: &dyn Fn(&Of) -> bool| text(&|o| Some(f(o).to_string()));
        match (&three[0].data, field) {
            (Feature::Component(_), "part.source") => {
                let uids: BTreeSet<Option<String>> = three
                    .iter()
                    .filter_map(|o| part(o))
                    .map(|p| p.uid)
                    .collect();
                if uids.len() == 1 && !uids.contains(&None) {
                    let path = |o: &Of| Some(part(o)?.path?.display().to_string());
                    return is(AssemblyField::Version, text(&path));
                }
                is(AssemblyField::Part, text(&|o| Some(part(o)?.label)))
            }
            (Feature::Component(_), "part.configuration") => {
                let of = |o: &Of| Some(self.called(&part(o)?));
                is(AssemblyField::Configuration, text(&of))
            }
            (Feature::Component(_), _) if field.starts_with(ARGUMENTS) => {
                let name = &field[ARGUMENTS.len()..];
                let path = format!("{}{name}", cad_features::assembly::ARGUMENT);
                let of = |o: &Of| match o.bindings.exprs.get(&path) {
                    Some(e) => Some(format!("={}", e.trim_start_matches('='))),
                    None => Some(part(o)?.arguments.get(name)?.to_string()),
                };
                let declared = three.iter().find_map(|o| {
                    let of = self.declared.get(&source_of(&part(o)?))?;
                    of.iter().find(|d| d.name == name).cloned()
                });
                Some(UnitIs::Argument {
                    name: name.to_owned(),
                    declared,
                    values: text(&of),
                })
            }
            (Feature::Component(_), "placement") | (Feature::Mate(_), "relative") => {
                is(AssemblyField::Position, Values::default())
            }
            (Feature::Component(_), FLEXIBLE) => is(
                AssemblyField::Flexible,
                switch(&|o| matches!(&o.data, Feature::Component(c) if c.part.flexible.is_some())),
            ),
            (Feature::Component(_), "fixed") => is(
                AssemblyField::Fixed,
                switch(&|o| matches!(&o.data, Feature::Component(c) if c.fixed)),
            ),
            (Feature::Component(_), "mesh") => is(
                AssemblyField::MeshQuality,
                text(&|o| match &o.data {
                    Feature::Component(c) => json!(c.mesh).as_str().map(str::to_owned),
                    _ => None,
                }),
            ),
            (Feature::Component(_), "body") => is(
                AssemblyField::Body,
                text(&|o| match &o.data {
                    Feature::Component(c) => {
                        Some(c.body.as_ref().map_or_else(String::new, |b| b.0.clone()))
                    }
                    _ => None,
                }),
            ),
            (Feature::Mate(_), _) => {
                let of = |f: &dyn Fn(&cad_features::assembly::Mate) -> Option<String>| {
                    text(&|o| match &o.data {
                        Feature::Mate(m) => f(m),
                        _ => None,
                    })
                };
                let on =
                    |f: fn(&cad_features::assembly::Mate) -> bool| of(&|m| Some(f(m).to_string()));
                match field {
                    "mate" => is(
                        AssemblyField::Mate,
                        of(&|m| json!(m.kind).as_str().map(str::to_owned)),
                    ),
                    "first" => is(AssemblyField::First, of(&|m| Some(self.side(&m.first)))),
                    "second" => is(AssemblyField::Second, of(&|m| Some(self.side(&m.second)))),
                    "align" => is(
                        AssemblyField::Alignment,
                        of(&|m| json!(m.align).as_str().map(str::to_owned)),
                    ),
                    "value" => {
                        let angle = three.iter().any(
                            |o| matches!(&o.data, Feature::Mate(m) if m.kind == MateKind::Angle),
                        );
                        let path = cad_features::assembly::VALUE;
                        is(
                            if angle {
                                AssemblyField::Angle
                            } else {
                                AssemblyField::Distance
                            },
                            text(&|o| bound(o, path, o.data.number(path))),
                        )
                    }
                    "flip" => is(AssemblyField::Flip, on(|m| m.flip)),
                    "limits" => {
                        let angle = three.iter().any(
                            |o| matches!(&o.data, Feature::Mate(m) if m.kind == MateKind::Angle),
                        );
                        let end =
                            |o: &Of, path| bound(o, path, o.data.number(path)).unwrap_or_default();
                        is(
                            if angle {
                                AssemblyField::AngleLimits
                            } else {
                                AssemblyField::DistanceLimits
                            },
                            text(&|o| match &o.data {
                                Feature::Mate(m) if m.limits.is_some() => {
                                    use cad_features::assembly::{LEAST, MOST};
                                    Some(format!("{}..{}", end(o, LEAST), end(o, MOST)))
                                }
                                _ => None,
                            }),
                        )
                    }
                    "align_axes" => is(AssemblyField::AlignAxes, on(|m| m.align_axes)),
                    _ => None,
                }
            }
            (Feature::ComponentPattern(_), _) => {
                use cad_features::assembly::{
                    ANGLE, COUNT, COUNT_ACROSS, ComponentPattern, SPACING, SPACING_ACROSS,
                };
                let of = |f: &dyn Fn(&ComponentPattern) -> Option<String>| {
                    text(&|o| match &o.data {
                        Feature::ComponentPattern(p) => f(p),
                        _ => None,
                    })
                };
                let number = |path: &str| text(&|o| bound(o, path, o.data.number(path)));
                match field {
                    "seeds" => {
                        let names = |p: &ComponentPattern| {
                            let all: Vec<String> = p.seeds.iter().map(|s| self.name(s)).collect();
                            Some(all.join(", "))
                        };
                        is(AssemblyField::Components, of(&names))
                    }
                    "along" => is(AssemblyField::Direction, of(&|p| Some(self.side(&p.along)))),
                    "across" => is(
                        AssemblyField::Direction2,
                        of(&|p| p.across.as_ref().map(|s| self.side(s))),
                    ),
                    "how.spacing" => is(AssemblyField::Spacing, number(SPACING)),
                    // one setting: half of it from each side makes no pattern
                    "how.rows" => is(
                        AssemblyField::Rows,
                        text(&|o| {
                            let of = |path: &str| bound(o, path, o.data.number(path));
                            Some(format!("{} × {}", of(COUNT_ACROSS)?, of(SPACING_ACROSS)?))
                        }),
                    ),
                    "how.angle" => is(AssemblyField::Angle, number(ANGLE)),
                    "how.count" => is(AssemblyField::Instances, number(COUNT)),
                    "how.equal" => is(
                        AssemblyField::EqualSpacing,
                        of(&|p| {
                            let on = matches!(p.how, PatternHow::Circular { equal: true, .. });
                            Some(on.to_string())
                        }),
                    ),
                    "flip" => is(AssemblyField::Flip, of(&|p| Some(p.flip.to_string()))),
                    "flip_across" => is(
                        AssemblyField::Flip2,
                        of(&|p| p.across.as_ref().map(|_| p.flip_across.to_string())),
                    ),
                    "skip" => is(
                        AssemblyField::Skipped,
                        of(&|p| {
                            let all: Vec<String> = p.skip.iter().map(skipped).collect();
                            Some(all.join(", "))
                        }),
                    ),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// What the configuration a component's part is used as is called.
    pub fn called(&self, part: &PartLink) -> String {
        crate::assembly::merged::called(&self.called, part)
    }

    /// Component `id` as it is called: its label and which use of its part.
    pub fn component(&self, id: ObjectId) -> Option<String> {
        let (name, _) = self.names.iter().find(|(_, x)| **x == id)?;
        self.labels.get(name).cloned()
    }

    /// The component a mate's side is of, as it is called.
    fn side(&self, side: &MateSide) -> String {
        self.name(&side.component)
    }

    fn name(&self, name: &ObjectName) -> String {
        self.labels.get(name.as_str()).cloned().unwrap_or_default()
    }

    /// What `o`'s row says it is; none of a part's feature.
    pub fn what(
        &self,
        o: &Of,
        in_base: Option<ObjectName>,
        in_theirs: Option<ObjectName>,
    ) -> Option<What> {
        let name = ObjectName(o.name.clone());
        Some(match &o.data {
            Feature::Component(c) => What::Component {
                name,
                instance: c.instance,
                assembly: self.subs.contains(&o.id),
                algorithmic: self.declared.contains_key(&source_of(&c.part)),
                in_base,
                in_theirs,
            },
            Feature::Mate(m) => What::Mate {
                name,
                mate: m.kind,
                of: [&m.first, &m.second]
                    .into_iter()
                    .map(|s| self.side(s))
                    .filter(|s| !s.is_empty())
                    .collect(),
                in_base,
                in_theirs,
            },
            Feature::ComponentPattern(p) => What::ComponentPattern {
                name,
                circular: matches!(p.how, PatternHow::Circular { .. }),
                in_base,
                in_theirs,
            },
            _ => return None,
        })
    }
}

/// Which document a component's part is: its file, where it has one.
fn source_of(part: &PartLink) -> [Option<String>; 2] {
    match &part.path {
        Some(p) => [Some(p.display().to_string()), None],
        None => [None, part.uid.clone().or_else(|| Some(part.label.clone()))],
    }
}

/// What a side of a mate is, but the number its element has now.
fn picked(side: &MateSide) -> Value {
    let by = side
        .reference
        .as_ref()
        .map(|r| (r.body, r.reference.id.hex()));
    let element = (by.is_none() && side.datum.is_none()).then_some(&side.element);
    json!([side.component, side.datum, by, element])
}

/// A component's and a pattern's settings that lie one level down, each a field
/// of its own: which part, which configuration of it and each of its arguments;
/// how many copies and how far apart.
const NESTED: [&str; 2] = ["part", "how"];

/// Each argument of an algorithmic part is a field of its own under this: one
/// branch may set the length and the other the holes.
const ARGUMENTS: &str = "part.arguments.";

/// Whether a sub-assembly is flexible, with where it keeps what is inside it.
const FLEXIBLE: &str = "part.flexible";
const KEPT: &str = "kept";

/// The field the bound value at `path` is in, where it is an argument's.
pub(super) fn argument_field(path: &str) -> Option<String> {
    let name = path.strip_prefix(cad_features::assembly::ARGUMENT)?;
    Some(format!("{ARGUMENTS}{name}"))
}

/// The fields of `f` as they are kept, `m`, with [`NESTED`] laid out.
pub(super) fn split(f: &Feature, m: &mut Map<String, Value>) {
    if !matches!(f, Feature::Component(_) | Feature::ComponentPattern(_)) {
        return;
    }
    let kept = m.remove(KEPT);
    for whole in NESTED {
        let Some(Value::Object(of)) = m.remove(whole) else {
            continue;
        };
        let mut source = Map::new();
        for (k, v) in of {
            match (whole, k.as_str()) {
                ("part", "arguments") => {
                    if let Value::Object(each) = v {
                        m.extend(
                            each.into_iter()
                                .map(|(k, v)| (format!("{ARGUMENTS}{k}"), v)),
                        );
                    }
                }
                ("part", "flexible") => {
                    m.insert(FLEXIBLE.into(), json!([v, kept]));
                }
                ("part", "configuration") | ("how", _) => {
                    m.insert(format!("{whole}.{k}"), v);
                }
                _ => {
                    source.insert(k, v);
                }
            }
        }
        if !source.is_empty() {
            m.insert(format!("{whole}.source"), Value::Object(source));
        }
    }
}

/// [`split`], the other way.
pub(super) fn join(m: &mut Map<String, Value>) {
    if let Some(Value::Array(of)) = m.get_mut(FLEXIBLE)
        && let Some(kept) = of.pop()
        && let Some(flexible) = of.pop()
    {
        m.insert(FLEXIBLE.into(), flexible);
        m.insert(KEPT.into(), kept);
    }
    for whole in NESTED {
        let mut of = Map::new();
        let start = format!("{whole}.");
        let keys: Vec<String> = m
            .keys()
            .filter(|k| k.starts_with(&start))
            .cloned()
            .collect();
        let mut arguments = Map::new();
        for k in keys {
            let v = m.remove(&k).unwrap_or_default();
            if let Some(name) = k.strip_prefix(ARGUMENTS) {
                arguments.insert(name.to_owned(), v);
                continue;
            }
            match (&k[start.len()..], v) {
                ("source", Value::Object(x)) => of.extend(x),
                (k, v) => {
                    of.insert(k.to_owned(), v);
                }
            }
        }
        if !arguments.is_empty() {
            of.insert("arguments".into(), Value::Object(arguments));
        }
        if !of.is_empty() {
            m.insert(whole.to_owned(), Value::Object(of));
        }
    }
}
