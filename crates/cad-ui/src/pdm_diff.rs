//! What changed between two versions of a part, feature by feature. A simple view of what was
//! added, changed and removed, side by side, as Commit lists what changed, and a detailed one with
//! each feature's settings and each sketch drawn, between any two versions. A version is described
//! from what the engine read of it (`Facts`: what `doc.tree`, `feature.get` and `sketch.get`
//! answer), kept beside it in the store at its commit (`features.json`) or, for one committed
//! before, read from its file (`pdm_compare`); what changed is a function of two descriptions
//! (`describe`, `diff`). Features pair by their internal name, which a rename never changes; a
//! sketch's curves pair by their shape, since the engine numbers them by position, so a curve that
//! moved shows as the old one gone and the new one there, as it looks. What is hidden or shown is
//! display-only and no part of a description, though `Facts` keeps the engine's answer raw. No
//! GPUI.

use cad_core::document::{BodyKind, DocumentState, FeatureKind};
use cad_core::ids::ObjectName;
use cad_core::materials::{Library, LookKind};
use cad_core::units::{Quantity, Units};
use cad_protocol::methods::feature::{OptValue, ToolCall};
use cad_protocol::methods::sketch::SketchPlacement;
use cad_protocol::sketch::{ConstraintKind, Geometry, SketchState};
use cad_words::Shown;
use cad_words::ui::pdm_diff as words;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// What [`Facts`] holds: the `format` of what this build writes. Another
/// reads none it does not know; changing what it holds is a migration of
/// the stores' `features.json`. 2: each feature's tool call where 1 kept
/// its spec; a version written in 1 is described from its file. 3: a
/// Freeform part's Base rows say each body's shape
/// (`FeatureBody::shape`); one written in 2 is read as it was, but a
/// Freeform part's from its file, whose Base the engine reads with them.
pub const FACTS_FORMAT: u32 = 3;

/// What the engine read of a part's version: its tree,
/// every feature's call and every sketch, as they came, kept raw so a
/// better [`describe`] reaches versions committed before it. Written at
/// the commit, while the part is open anyway, and read back to compare,
/// so comparing never opens a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    pub format: u32,
    pub tree: DocumentState,
    pub calls: Vec<(ObjectName, ToolCall)>,
    pub sketches: Vec<(ObjectName, SketchState, SketchPlacement)>,
}

impl Facts {
    /// What the engine answered, without what belongs to this computer or
    /// this session (the document's id and path, its undo).
    pub fn new(
        mut tree: DocumentState,
        calls: HashMap<ObjectName, ToolCall>,
        sketches: HashMap<ObjectName, (SketchState, SketchPlacement)>,
    ) -> Facts {
        tree.id = Default::default();
        tree.path = None;
        tree.modified = false;
        tree.undo.clear();
        tree.undo_steps.clear();
        tree.redo.clear();
        let mut calls: Vec<_> = calls.into_iter().collect();
        calls.sort_by(|a, b| a.0.cmp(&b.0));
        let mut sketches: Vec<_> = sketches.into_iter().map(|(n, (s, p))| (n, s, p)).collect();
        sketches.sort_by(|a, b| a.0.cmp(&b.0));
        Facts {
            format: FACTS_FORMAT,
            tree,
            calls,
            sketches,
        }
    }

    /// Read back from `features.json`; refused when written in a format
    /// this build does not know (a newer one's), so the file is read
    /// instead.
    pub fn from_json(bytes: &[u8]) -> Result<Facts, cad_words::Text> {
        #[derive(Deserialize)]
        struct Head {
            format: u32,
        }
        let head: Head =
            serde_json::from_slice(bytes).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
        if head.format != FACTS_FORMAT && head.format != 2 {
            return Err(words::features_json_is_format_format(&head.format));
        }
        let facts: Facts =
            serde_json::from_slice(bytes).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
        // 2 kept no shapes: a Freeform part's bodies could not be told apart
        let free = facts.tree.part.as_ref().is_some_and(|p| {
            p.features
                .iter()
                .any(|f| f.kind == FeatureKind::Base && !f.bodies.is_empty())
        });
        if head.format == 2 && free {
            return Err(words::FEATURES_JSON_IS_FORMAT_2_A.into());
        }
        Ok(facts)
    }

    /// The version described: `None`, not a part.
    /// `lib` names the bodies' materials and finishes.
    pub fn describe(&self, units: Units, lib: &Library) -> Option<Description> {
        let calls = self.calls.iter().cloned().collect();
        let sketches = self
            .sketches
            .iter()
            .map(|(n, s, p)| (n.clone(), (s.clone(), *p)))
            .collect();
        describe(&self.tree, &calls, &sketches, units, lib)
    }
}

/// A version of a part as the engine reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Description {
    /// The timeline, in order.
    pub features: Vec<FeatureDesc>,
    pub bodies: Vec<BodyDesc>,
    /// Part variables: name, then what it is set to.
    pub variables: Vec<(String, String)>,
}

/// What a row is: a part's feature, or what an assembly has
/// (`pdm_diff_assembly`).
#[derive(Clone, Debug, PartialEq)]
pub enum Is {
    Feature(FeatureKind),
    Component { assembly: bool, algorithmic: bool },
    Pattern { circular: bool },
    Mate(cad_core::assembly::MateKind),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FeatureDesc {
    /// The engine's name: the same in every version, whatever its label.
    pub name: ObjectName,
    pub label: String,
    pub kind: Is,
    pub suppressed: bool,
    /// The feature it is absorbed under in the tree (an extrude's
    /// sketch), listed just before it.
    pub parent: Option<ObjectName>,
    /// Its settings in the app's words, in the order they show.
    pub settings: Vec<Setting>,
    pub sketch: Option<SketchDesc>,
}

/// One setting of a feature: what it is called and its value as shown;
/// `raw` is what is compared (three edges and three other edges read
/// alike).
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub value: String,
    pub raw: Value,
    /// A mate's side: which face or edge, by the engine's number for it, and
    /// what that number is of. Compared where that is the same in both: in a
    /// part that changed, the same face has another number.
    pub element: Option<(Value, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SketchDesc {
    /// Its own curves (not what it projects), construction or not.
    pub curves: Vec<(Geometry, bool)>,
    pub dimensions: Vec<Dim>,
    /// How many of each relation, in `ConstraintKind`'s order.
    pub relations: Vec<(ConstraintKind, usize)>,
    /// What its dimensions read in.
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dim {
    pub kind: ConstraintKind,
    pub name: Option<String>,
    pub value: f64,
    pub driving: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BodyDesc {
    /// Lasting through versions (`Body::id`), else its name.
    pub id: ObjectName,
    pub label: String,
    pub kind: BodyKind,
    pub material: Option<String>,
    pub finish: Option<String>,
    /// A Freeform body's shape as its content hash (`FeatureBody::shape`):
    /// another in the other version, the body changed. None where the
    /// engine keeps none (a feature's body: its features say).
    pub shape: Option<String>,
    /// The tool that made it, while it is as that tool left it (`Body::made`).
    pub made: Option<String>,
}

/// A part's version described: its tree, each feature's call and each
/// sketch's state as the engine answered them (a feature missing from
/// `calls` has no settings: the engine could not say). `None`: not a part.
pub fn describe(
    tree: &DocumentState,
    calls: &HashMap<ObjectName, ToolCall>,
    sketches: &HashMap<ObjectName, (SketchState, SketchPlacement)>,
    units: Units,
    lib: &Library,
) -> Option<Description> {
    let part = tree.part.as_ref()?;
    // what a spec names, as the user sees it
    let mut labels: HashMap<String, String> = HashMap::new();
    for f in &part.features {
        labels.insert(f.name.0.clone(), f.label.clone());
    }
    for p in &part.planes {
        labels.insert(p.name.0.clone(), p.shown_label().to_owned());
    }
    for a in &part.axes {
        labels.insert(a.name.0.clone(), a.shown_label());
    }
    for p in &part.points {
        labels.insert(p.name.0.clone(), p.shown_label().to_owned());
    }
    for b in &part.bodies {
        labels.insert(b.name.0.clone(), b.label.clone());
        if !b.id.0.is_empty() {
            labels.insert(b.id.0.clone(), b.label.clone());
        }
    }
    let label_of = |name: &str| labels.get(name).cloned();
    // a face or edge "of" a feature is of the part as built through it:
    // said without the feature's name, which the user never picked
    let built: std::collections::HashSet<&str> = part
        .features
        .iter()
        .filter(|f| f.kind != FeatureKind::Sketch)
        .map(|f| f.name.0.as_str())
        .collect();
    let part_state = |name: &str| built.contains(name);
    let one = |name: &ObjectName,
               label: &str,
               kind: &FeatureKind,
               suppressed: bool,
               parent: Option<&ObjectName>| FeatureDesc {
        name: name.clone(),
        label: label.to_owned(),
        kind: Is::Feature(kind.clone()),
        suppressed,
        parent: parent.cloned(),
        settings: match sketches.get(name) {
            Some((_, at)) => placement_settings(at),
            None => calls
                .get(name)
                .map(|c| settings(c, &label_of, &part_state, units))
                .unwrap_or_default(),
        },
        sketch: sketches.get(name).map(|(s, _)| sketch_desc(s, units)),
    };
    let mut features = Vec::new();
    for f in &part.features {
        // its absorbed sketches first, as the tree lists them under it
        for c in absorbed_sketches(tree, f) {
            let label = tree
                .objects
                .get(c)
                .map_or(c.0.as_str(), |o| o.label.as_str());
            features.push(one(c, label, &FeatureKind::Sketch, false, Some(&f.name)));
        }
        features.push(one(&f.name, &f.label, &f.kind, f.suppressed, None));
    }
    // a Freeform body's shape, as the Base's row says it
    let shapes: HashMap<&ObjectName, &String> = part
        .features
        .iter()
        .filter(|f| f.kind == FeatureKind::Base)
        .flat_map(|f| &f.bodies)
        .filter_map(|r| Some((&r.id, r.shape.as_ref()?)))
        .collect();
    let bodies = part
        .bodies
        .iter()
        .map(|b| BodyDesc {
            id: if b.id.0.is_empty() {
                b.name.clone()
            } else {
                b.id.clone()
            },
            label: b.label.clone(),
            kind: b.kind,
            // by name: what the compare says
            material: b
                .material
                .as_deref()
                .map(|m| lib.name_of(LookKind::Material, m).unwrap_or(m).to_owned()),
            finish: b
                .finish
                .as_deref()
                .map(|f| lib.name_of(LookKind::Finish, f).unwrap_or(f).to_owned()),
            shape: shapes
                .get(&b.id)
                .or_else(|| shapes.get(&b.name))
                .map(|s| (*s).clone()),
            made: b.made.clone(),
        })
        .collect();
    Some(Description {
        features,
        bodies,
        variables: variables(&part.variables, units),
    })
}

/// Each variable: its name, then what it is set to.
pub(crate) fn variables(
    list: &[cad_core::document::Variable],
    units: Units,
) -> Vec<(String, String)> {
    list.iter()
        .map(|v| {
            let value = units.number(v.value, Quantity::Number);
            let shown = if value == v.expression.trim() || v.expression.is_empty() {
                value
            } else {
                Shown::new(format!("{} = {}", v.expression, value.kept()))
            };
            (v.name.clone(), shown.to_string())
        })
        .collect()
}

/// The sketches absorbed under a feature in the tree.
pub fn absorbed_sketches<'a>(
    tree: &'a DocumentState,
    f: &'a cad_core::document::Feature,
) -> impl Iterator<Item = &'a ObjectName> {
    f.children.iter().filter(|c| {
        tree.objects
            .get(*c)
            .is_some_and(|o| o.kind == FeatureKind::Sketch)
    })
}

fn sketch_desc(s: &SketchState, units: Units) -> SketchDesc {
    let curves = s
        .geometry
        .iter()
        .map(|g| (g.geometry.clone(), g.construction))
        .collect();
    let mut dimensions = Vec::new();
    let mut counts: BTreeMap<u8, (ConstraintKind, usize)> = BTreeMap::new();
    for c in &s.constraints {
        if c.kind.is_dimensional() {
            if let Some(value) = c.value {
                dimensions.push(Dim {
                    kind: c.kind,
                    name: c.name.clone().filter(|n| !n.is_empty()),
                    value,
                    driving: c.driving,
                });
            }
        } else if c.kind != ConstraintKind::InternalAlignment {
            counts.entry(c.kind as u8).or_insert((c.kind, 0)).1 += 1;
        }
    }
    SketchDesc {
        curves,
        dimensions,
        relations: counts.into_values().collect(),
        units,
    }
}

/// A sketch's plane as a setting: which way it faces. Where it is is
/// left out: a sketch on a face moves with the face when anything before
/// it changes (a thicker plate lifts the sketches on its top), which is
/// not a change of the sketch.
fn placement_settings(at: &SketchPlacement) -> Vec<Setting> {
    let n = at.normal;
    let facing = ["X", "Y", "Z"]
        .iter()
        .enumerate()
        .find(|(i, _)| (n[*i].abs() - 1.0).abs() < 1e-9)
        .map(|(i, axis)| format!("{}{axis}", if n[i] > 0.0 { "+" } else { "−" }))
        .unwrap_or_else(|| point_text(&round_all(&n), Quantity::Number, Units::MM));
    vec![Setting {
        key: "plane".into(),
        label: words::FACING.text().into(),
        raw: Value::String(facing.clone()),
        value: facing,
        element: None,
    }]
}

pub(crate) fn round_all(p: &[f64; 3]) -> [f64; 3] {
    p.map(|x| (x * 1e6).round() / 1e6)
}

/// A point or a direction, `(1, 2, 3) in`, through `units` as what `q`
/// measures.
pub(crate) fn point_text(p: &[f64], q: Quantity, units: Units) -> String {
    let point = Shown::list(p.iter().map(|x| units.number(*x, q)));
    match units.suffix(q) {
        u if u.is_empty() => format!("({point})"),
        u => format!("({point}) {u}"),
    }
}

// ------------------------------------------------------------ settings

/// What a key of a feature's spec is called, in the order its rows show
/// (the spec's own order is not kept by JSON).
const KEYS: &[(&str, cad_words::Msg)] = &[
    ("profile", words::PROFILE),
    ("profiles", words::PROFILES),
    ("of", words::PATTERN_OF),
    ("features", words::FEATURES),
    ("bodies", words::BODIES),
    ("main", words::MAIN_BODY),
    ("operation", words::OPERATION),
    ("method", words::METHOD),
    ("refs", words::REFERENCES),
    ("positions", words::POSITIONS),
    ("on", words::PLACED_ON),
    ("sketch", words::SKETCH),
    ("face", words::FACE),
    ("points", words::POINTS),
    ("hole", words::TYPE),
    ("size", words::SIZE),
    ("fit", words::FIT),
    ("end", words::END),
    ("length", words::DEPTH),
    ("depth", words::DEPTH),
    ("angle", words::ANGLE),
    ("second", words::SECOND_ANGLE),
    ("radius", words::RADIUS),
    ("thickness", words::THICKNESS),
    ("value", words::VALUE),
    ("edges", words::EDGES),
    ("guides", words::GUIDES),
    ("faces", words::FACES),
    ("first", words::DIRECTION_1),
    ("direction", words::DIRECTION),
    ("spacing", words::SPACING),
    ("count", words::INSTANCES),
    ("equal", words::EQUAL_SPACING),
    ("axis", words::AXIS),
    ("plane", words::MIRROR_PLANE),
    ("neutral", words::NEUTRAL_PLANE),
    ("path", words::PATH),
    ("twist", words::TWIST),
    ("tool", words::TOOL),
    ("how", words::MOVE),
    ("translate", words::TRANSLATE),
    ("along", words::ALONG),
    ("distance", words::DISTANCE),
    ("from", words::FROM),
    ("to", words::TO),
    ("about", words::ABOUT),
    ("centre", words::CENTRE),
    ("copy", words::COPY),
    ("fill", words::FILL),
    ("contact", words::CONTACT),
    ("solver", words::SOLVED_BY),
    ("regions", words::REGIONS),
    ("skip", words::SKIPPED_INSTANCES),
    ("solid", words::MAKE_SOLID),
    ("surface", words::SURFACE_BODY),
    ("outward", words::OUTWARD),
    ("ruled", words::RULED),
    ("closed", words::CLOSED),
    ("reversed", words::REVERSE_DIRECTION),
    ("merge", words::MERGE_RESULT),
    ("make", words::MAKE),
    ("hidden", words::HIDDEN_BODIES),
    ("sew", words::SEW),
    ("update_from_file", words::UPDATE_FROM_FILE),
];

/// Keys whose numbers are angles (degrees), counts, or else lengths (mm).
const ANGLES: &[&str] = &["angle", "second"];
const COUNTS: &[&str] = &["count"];
/// The tools whose lengths and angles show with their sign, a place and not a
/// size (a move's ΔX, a plane's offset); any other's sign is the way it goes
/// (`feature_ops::Minus`).
const SIGNED: &[&str] = &["feature.move_bodies", "feature.plane"];
/// Keys that name which variant an object is (`{"end": "blind", ...}`).
const TAGS: &[&str] = &["end", "on", "of"];

fn key_label(key: &str) -> String {
    KEYS.iter()
        .find(|(k, _)| *k == key)
        .map(|(_, l)| l.to_string())
        .unwrap_or_else(|| humanise(key))
}

fn key_rank(key: &str) -> usize {
    KEYS.iter()
        .position(|(k, _)| *k == key)
        .unwrap_or(KEYS.len())
}

/// `through_all` as `Through all`.
fn humanise(s: &str) -> String {
    let words = s.replace('_', " ");
    let mut c = words.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// A feature's settings, as rows: every input, value and option of its
/// call, labelled and worded as its contract has them, names given as the
/// user sees them (`label_of`); `part_state`: an object that is the part as
/// built through a feature. Faces, edges and vertices compare by what they
/// are and how many, not by the engine's numbering of them, which moves
/// when anything before them changes (a thicker plate renumbers the faces a
/// later shell takes).
pub fn settings(
    call: &ToolCall,
    label_of: &dyn Fn(&str) -> Option<String>,
    part_state: &dyn Fn(&str) -> bool,
    units: Units,
) -> Vec<Setting> {
    use cad_tools::{OptKind, ParamKind};
    let Some(tool) = cad_tools::ALL.iter().find(|t| t.id == call.tool) else {
        return Vec::new();
    };
    let f = Flatten {
        label_of,
        part_state,
        plane_angle: false,
        units,
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // its picks, input by input in its contract's order: regions counted on
    // their sketch, faces, edges and vertices by what they are and how many,
    // whole objects by name
    for input in tool.inputs.iter().filter(|i| seen.insert(i.id)) {
        let picks = call.input(input.id);
        if picks.is_empty() {
            continue;
        }
        let path = format!("inputs.{}", input.id);
        let regions = picks.iter().filter(|p| p.inside.is_some()).count();
        if regions > 0 {
            let sketch = f.name(picks[0].object.as_str());
            let text = words::n_regions_of_sketch(&regions, &sketch).to_string();
            f.push(
                &mut out,
                &path,
                input.label.text(),
                text.clone(),
                &Value::String(text),
            );
            continue;
        }
        let items: Vec<Value> = picks
            .iter()
            .map(|p| {
                if p.element.as_str().is_empty() {
                    Value::String(p.object.to_string())
                } else {
                    serde_json::json!({"object": p.object, "element": p.element})
                }
            })
            .collect();
        f.value(
            input.id,
            &path,
            input.label.text(),
            &Value::Array(items),
            &mut out,
        );
    }
    // its values, each in its unit
    let mut seen = std::collections::HashSet::new();
    for p in tool.params.iter().filter(|p| seen.insert(p.id)) {
        let Some(v) = call.param(p.id) else {
            continue;
        };
        // which way it goes is a setting of its own, as in its tool's panel,
        // where a length has no sign
        let turned = v < 0.0 && !SIGNED.contains(&tool.id);
        let v = if turned { -v } else { v };
        let text = match p.kind {
            ParamKind::Length => units.show(v, Quantity::Length).to_string(),
            ParamKind::Angle => units.show(v, Quantity::Angle).to_string(),
            ParamKind::Count => format!("{}", v.round() as i64),
            ParamKind::Factor => units.number(v, Quantity::Number).to_string(),
        };
        let raw = serde_json::json!(v);
        f.push(
            &mut out,
            &format!("params.{}", p.id),
            p.label.text(),
            text,
            &raw,
        );
        if turned {
            f.push(
                &mut out,
                &format!("params.{}.reversed", p.id),
                words::REVERSE_DIRECTION.text(),
                words::ON.text().to_owned(),
                &Value::Bool(true),
            );
        }
    }
    // its options as chosen: a choice in its own words, a switch on or off,
    // a file by its name
    let mut seen = std::collections::HashSet::new();
    for o in tool.options.iter().filter(|o| seen.insert(o.id)) {
        let Some(v) = call.options.get(o.id) else {
            continue;
        };
        let text = match (&o.kind, v) {
            (OptKind::OneOf { choices, .. }, OptValue::Choice(c)) => choices
                .iter()
                .find(|x| x.id == c)
                .map_or_else(|| humanise(c), |x| x.label.text().to_owned()),
            (OptKind::Text, OptValue::Choice(c)) => std::path::Path::new(c)
                .file_name()
                .map_or_else(|| c.clone(), |n| n.to_string_lossy().into_owned()),
            (_, OptValue::Switch(on)) => if *on {
                words::ON.text()
            } else {
                words::OFF.text()
            }
            .to_owned(),
            (_, OptValue::Choice(c)) => humanise(c),
        };
        let raw = serde_json::to_value(v).unwrap_or(Value::Null);
        f.push(
            &mut out,
            &format!("options.{}", o.id),
            o.label.text(),
            text,
            &raw,
        );
    }
    out
}

struct Flatten<'a> {
    label_of: &'a dyn Fn(&str) -> Option<String>,
    part_state: &'a dyn Fn(&str) -> bool,
    plane_angle: bool,
    units: Units,
}

impl Flatten<'_> {
    fn name(&self, s: &str) -> String {
        (self.label_of)(s).unwrap_or_else(|| s.to_owned())
    }

    fn push(&self, out: &mut Vec<Setting>, path: &str, label: &str, value: String, raw: &Value) {
        out.push(Setting {
            key: path.to_owned(),
            label: label.to_owned(),
            value,
            raw: raw.clone(),
            element: None,
        });
    }

    /// One value at `path` (`end.length`), shown as `label`; `key` is its
    /// own key.
    fn value(&self, key: &str, path: &str, label: &str, v: &Value, out: &mut Vec<Setting>) {
        match v {
            Value::Null => {}
            Value::Bool(b) => self.push(
                out,
                path,
                label,
                if *b { words::ON } else { words::OFF }.text().into(),
                v,
            ),
            Value::Number(n) => {
                let x = n.as_f64().unwrap_or_default();
                let text = if COUNTS.contains(&key) {
                    format!("{}", x.round() as i64)
                } else if ANGLES.contains(&key) || (key == "value" && self.plane_angle) {
                    self.units.show(x, Quantity::Angle).to_string()
                } else {
                    self.units.show(x, Quantity::Length).to_string()
                };
                self.push(out, path, label, text, v);
            }
            Value::String(s) => {
                let text = if key == "path" {
                    std::path::Path::new(s)
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_else(|| s.clone())
                } else if key == "size" {
                    s.clone()
                } else {
                    (self.label_of)(s).unwrap_or_else(|| humanise(s))
                };
                self.push(out, path, label, text, v);
            }
            Value::Array(items) => {
                if let Some((text, by_words)) = self.list(key, items) {
                    let raw = if by_words {
                        Value::String(text.clone())
                    } else {
                        v.clone()
                    };
                    self.push(out, path, label, text, &raw);
                }
            }
            Value::Object(m) => {
                if let Some(text) = self.reference(m) {
                    let raw = Value::String(text.clone());
                    return self.push(out, path, label, text, &raw);
                }
                // a profile: a sketch (its regions), or a face
                if m.get("from").and_then(Value::as_str) == Some("sketch") {
                    let name = m.get("sketch").and_then(Value::as_str).unwrap_or("");
                    self.push(out, path, label, self.name(name), v);
                    if let Some(Value::Array(r)) = m.get("regions")
                        && !r.is_empty()
                    {
                        let text = words::count_picked(&r.len()).to_string();
                        let raw = Value::Array(r.clone());
                        self.push(
                            out,
                            &format!("{path}.regions"),
                            words::REGIONS.text(),
                            text,
                            &raw,
                        );
                    }
                    return;
                }
                // a variant by its tag, then its own fields
                let tag = TAGS
                    .iter()
                    .find_map(|t| m.get(*t).and_then(Value::as_str).map(|s| (*t, s)));
                if let Some((t, s)) = tag {
                    self.push(out, path, label, humanise(s), &Value::String(s.into()));
                    let mut rest: Vec<(&String, &Value)> =
                        m.iter().filter(|(k, _)| k.as_str() != t).collect();
                    rest.sort_by_key(|(k, _)| key_rank(k));
                    for (k, x) in rest {
                        self.value(k, &format!("{path}.{k}"), &key_label(k), x, out);
                    }
                    return;
                }
                // a group (a pattern's direction): its fields under its name
                let mut rest: Vec<(&String, &Value)> = m.iter().collect();
                rest.sort_by_key(|(k, _)| key_rank(k));
                for (k, x) in rest {
                    let l = if k == "direction" {
                        label.to_owned()
                    } else {
                        words::label_key(&key_label(k), &label).to_string()
                    };
                    self.value(k, &format!("{path}.{k}"), &l, x, out);
                }
            }
        }
    }

    /// A face, edge or vertex (`{object, element}`) as words; `None`: not
    /// one.
    fn reference(&self, m: &serde_json::Map<String, Value>) -> Option<String> {
        let object = m.get("object")?.as_str()?;
        let element = m.get("element")?.as_str()?;
        let of = self.name(object);
        Some(match element_noun(element) {
            None => of,
            Some((one, _)) if (self.part_state)(object) => one.to_owned(),
            Some((one, _)) => words::one_of_of(&of, &one).to_string(),
        })
    }

    /// A list as words, and whether it compares by them (references:
    /// see `settings`).
    fn list(&self, key: &str, items: &[Value]) -> Option<(String, bool)> {
        if items.is_empty() {
            return None;
        }
        // faces, edges or vertices: how many
        let refs: Vec<&str> = items
            .iter()
            .filter_map(|x| x.get("element").and_then(Value::as_str))
            .collect();
        if refs.len() == items.len() {
            return Some((count_refs(&refs), true));
        }
        // a boundary's curves, a fill's edges: how many
        let held: Vec<&str> = items
            .iter()
            .filter_map(|x| {
                x.get("curve")
                    .or_else(|| x.get("edge"))
                    .and_then(|r| r.get("element"))
                    .and_then(Value::as_str)
            })
            .collect();
        if held.len() == items.len() {
            return Some((count_refs(&held), true));
        }
        // profiles: their sketches, by name
        let profiles: Vec<String> = items
            .iter()
            .filter_map(|x| match x.get("from").and_then(Value::as_str) {
                Some("sketch") => x
                    .get("sketch")
                    .and_then(Value::as_str)
                    .map(|s| self.name(s)),
                Some(_) => Some(words::A_FACE.text().to_owned()),
                None => None,
            })
            .collect();
        if profiles.len() == items.len() {
            return Some((profiles.join(cad_words::app::LIST_SEPARATOR.text()), true));
        }
        // names: bodies, features
        let names: Vec<String> = items
            .iter()
            .filter_map(|x| x.as_str().map(|s| self.name(s)))
            .collect();
        if names.len() == items.len() {
            return Some((names.join(cad_words::app::LIST_SEPARATOR.text()), false));
        }
        // a point
        let nums: Vec<f64> = items.iter().filter_map(Value::as_f64).collect();
        if nums.len() == items.len() && (2..=3).contains(&nums.len()) && key != "skip" {
            return Some((point_text(&nums, Quantity::Length, self.units), false));
        }
        // points, regions, skipped instances: how many
        let text = match key {
            "points" => words::n_positions(items.len()).to_string(),
            "skip" => words::n_instances(items.len()).to_string(),
            "regions" => words::count_picked(&items.len()).to_string(),
            _ => format!("{}", items.len()),
        };
        Some((text, false))
    }
}

/// What a reference picks, to count several of one kind by.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Noun {
    Face,
    Edge,
    Vertex,
    Point,
    Curve,
}

/// `Face3` as ("a face", a face); a whole object (no element): `None`.
/// A sketch's point (`StartN`, `EndN`: a fill's guide)
/// is a point, a sketch's curve (`GeoN`) a curve.
pub(crate) fn element_noun(element: &str) -> Option<(&'static str, Noun)> {
    if element.is_empty() {
        return None;
    }
    let name = cad_core::ids::ElementName(element.to_owned());
    Some(if element.starts_with("Face") {
        (words::A_FACE.text(), Noun::Face)
    } else if element.starts_with("Edge") {
        (words::AN_EDGE.text(), Noun::Edge)
    } else if element.starts_with("Vertex") {
        (words::A_VERTEX.text(), Noun::Vertex)
    } else if cad_protocol::sketch::GeoRef::of_element(&name).is_some() {
        (words::A_POINT.text(), Noun::Point)
    } else {
        (words::A_CURVE.text(), Noun::Curve)
    })
}

/// "3 faces" where every one is a face, else "3 references".
fn count_refs(elements: &[&str]) -> String {
    let mut nouns: Vec<Option<Noun>> = elements
        .iter()
        .map(|e| element_noun(e).map(|n| n.1))
        .collect();
    nouns.dedup();
    let n = elements.len();
    match nouns.as_slice() {
        [Some(Noun::Face)] => words::n_faces(n),
        [Some(Noun::Edge)] => words::n_edges(n),
        [Some(Noun::Vertex)] => words::n_vertices(n),
        [Some(Noun::Curve)] => words::n_curves(n),
        [Some(Noun::Point)] => words::n_points(n),
        _ => cad_words::app::n_references(n),
    }
    .to_string()
}

// ------------------------------------------------------------ the diff

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Added,
    Removed,
    Changed,
    Same,
}

/// Something in both versions or one: its value before and after.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub label: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub differs: bool,
}

/// Which way a feature moved in the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    Up,
    Down,
}

/// One feature's row: the feature as it was and as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct FeatureRow {
    pub name: ObjectName,
    pub before: Option<FeatureDesc>,
    pub after: Option<FeatureDesc>,
    pub change: Change,
    pub renamed: bool,
    /// Its place in the timeline changed: earlier or later among the
    /// features kept in order.
    pub moved: Option<Moved>,
    /// Every setting of either, paired by key.
    pub settings: Vec<Pair>,
    pub sketch: Option<SketchDiff>,
}

impl FeatureRow {
    /// What the row says the change was, in a few words ("Depth, End";
    /// "Renamed"), for the simple view.
    pub fn what(&self) -> String {
        let mut words: Vec<String> = Vec::new();
        if self.renamed {
            words.push(words::RENAMED.text().into());
        }
        match self.moved {
            Some(Moved::Up) => words.push(words::MOVED_UP.text().into()),
            Some(Moved::Down) => words.push(words::MOVED_DOWN.text().into()),
            None => {}
        }
        if let (Some(a), Some(b)) = (&self.before, &self.after)
            && a.suppressed != b.suppressed
        {
            words.push(
                if b.suppressed {
                    words::SUPPRESSED
                } else {
                    words::UNSUPPRESSED
                }
                .text()
                .into(),
            );
        }
        for s in self.settings.iter().filter(|s| s.differs) {
            if !words.contains(&s.label) {
                words.push(s.label.clone());
            }
        }
        if let Some(sk) = &self.sketch {
            let (added, removed) = sk.curve_counts();
            if added + removed > 0 {
                words.push(words::GEOMETRY.text().into());
            }
            if sk.dimensions.iter().any(|d| d.differs) {
                words.push(words::DIMENSIONS.text().into());
            }
            if sk.relations.iter().any(|r| r.before != r.after) {
                words.push(words::RELATIONS.text().into());
            }
        }
        words.join(cad_words::app::LIST_SEPARATOR.text())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SketchDiff {
    /// The sketch before, each curve kept (`Same`) or gone (`Removed`).
    pub before: Vec<Curve>,
    /// After, each kept or new (`Added`).
    pub after: Vec<Curve>,
    pub dimensions: Vec<Pair>,
    pub relations: Vec<Count>,
}

impl SketchDiff {
    /// Curves added and curves removed.
    pub fn curve_counts(&self) -> (usize, usize) {
        (
            self.after
                .iter()
                .filter(|c| c.change == Change::Added)
                .count(),
            self.before
                .iter()
                .filter(|c| c.change == Change::Removed)
                .count(),
        )
    }

    fn differs(&self) -> bool {
        let (a, r) = self.curve_counts();
        a + r > 0
            || self.dimensions.iter().any(|d| d.differs)
            || self.relations.iter().any(|r| r.before != r.after)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub geometry: Geometry,
    pub construction: bool,
    pub change: Change,
}

/// How many of a relation before and after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Count {
    pub kind: ConstraintKind,
    pub before: usize,
    pub after: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diff {
    /// Every feature of either, in the newer one's order, those removed
    /// where they were.
    pub features: Vec<FeatureRow>,
    pub bodies: Vec<Pair>,
    pub variables: Vec<Pair>,
    /// The bodies a Freeform part's Base keeps (those with a shape), added,
    /// changed in shape, renamed or given another look, or removed: what a
    /// Freeform part's change is, having no features to say it. A
    /// feature's body is left out: its name follows its last feature, and
    /// the features say what changed.
    pub kept_bodies: Vec<Pair>,
}

impl Diff {
    /// Features added, changed and removed.
    pub fn counts(&self) -> (usize, usize, usize) {
        let n = |c: Change| self.features.iter().filter(|f| f.change == c).count();
        (n(Change::Added), n(Change::Changed), n(Change::Removed))
    }

    /// Nothing differs: the same part.
    pub fn is_empty(&self) -> bool {
        self.features.iter().all(|f| f.change == Change::Same)
            && self.bodies.iter().all(|b| !b.differs)
            && self.variables.iter().all(|v| !v.differs)
    }
}

/// What changed from `a` (the older, usually) to `b`.
pub fn diff(a: &Description, b: &Description) -> Diff {
    let an: Vec<&ObjectName> = a.features.iter().map(|f| &f.name).collect();
    let bn: Vec<&ObjectName> = b.features.iter().map(|f| &f.name).collect();
    // the features in both, in the same order: the rest of those in both moved
    let kept = lcs(&an, &bn);
    let in_order: std::collections::HashSet<&ObjectName> =
        kept.iter().map(|(i, _)| an[*i]).collect();
    let in_b: HashMap<&ObjectName, &FeatureDesc> =
        b.features.iter().map(|f| (&f.name, f)).collect();
    let in_a: HashMap<&ObjectName, &FeatureDesc> =
        a.features.iter().map(|f| (&f.name, f)).collect();
    let mut rows = Vec::new();
    let mut ai = 0;
    for f in &b.features {
        // before a feature kept in order, the old features up to its old
        // place that are gone
        if in_order.contains(&f.name)
            && let Some(at) = an.iter().position(|n| *n == &f.name)
        {
            while ai < at {
                if !in_b.contains_key(an[ai]) {
                    rows.push(removed(&a.features[ai]));
                }
                ai += 1;
            }
            ai = at + 1;
        }
        match in_a.get(&f.name) {
            Some(old) => {
                let moved = (!in_order.contains(&f.name)).then(|| moved(&kept, &an, &bn, &f.name));
                rows.push(pair(old, f, moved))
            }
            None => rows.push(added(f)),
        }
    }
    for old in &a.features[ai.min(a.features.len())..] {
        if !in_b.contains_key(&old.name) {
            rows.push(removed(old));
        }
    }
    Diff {
        features: rows,
        bodies: bodies(&a.bodies, &b.bodies),
        kept_bodies: bodies(&a.bodies, &b.bodies)
            .into_iter()
            .zip(b.bodies.iter().map(|x| x.shape.is_some()))
            .filter(|(_, kept)| *kept)
            .map(|(p, _)| p)
            .chain(
                a.bodies
                    .iter()
                    .filter(|o| o.shape.is_some() && !b.bodies.iter().any(|x| x.id == o.id))
                    .map(|o| Pair {
                        label: o.label.clone(),
                        before: Some(o.label.clone()),
                        after: None,
                        differs: true,
                    }),
            )
            .collect(),
        variables: by_name(&a.variables, &b.variables),
    }
}

/// Which way `name`, out of order, moved: up when fewer of the features
/// kept in order come before it now than did. Never as many: it would
/// then fit in among them, and be kept in order itself.
fn moved(
    kept: &[(usize, usize)],
    an: &[&ObjectName],
    bn: &[&ObjectName],
    name: &ObjectName,
) -> Moved {
    let (Some(i), Some(j)) = (
        an.iter().position(|n| *n == name),
        bn.iter().position(|n| *n == name),
    ) else {
        return Moved::Down;
    };
    let before_a = kept.iter().filter(|(ki, _)| *ki < i).count();
    let before_b = kept.iter().filter(|(_, kj)| *kj < j).count();
    if before_b < before_a {
        Moved::Up
    } else {
        Moved::Down
    }
}

fn added(f: &FeatureDesc) -> FeatureRow {
    FeatureRow {
        name: f.name.clone(),
        before: None,
        after: Some(f.clone()),
        change: Change::Added,
        renamed: false,
        moved: None,
        settings: pairs(&[], &f.settings),
        sketch: f
            .sketch
            .as_ref()
            .map(|s| sketch_diff(&SketchDesc::default(), s)),
    }
}

fn removed(f: &FeatureDesc) -> FeatureRow {
    FeatureRow {
        name: f.name.clone(),
        before: Some(f.clone()),
        after: None,
        change: Change::Removed,
        renamed: false,
        moved: None,
        settings: pairs(&f.settings, &[]),
        sketch: f
            .sketch
            .as_ref()
            .map(|s| sketch_diff(s, &SketchDesc::default())),
    }
}

pub(crate) fn pair(a: &FeatureDesc, b: &FeatureDesc, moved: Option<Moved>) -> FeatureRow {
    let settings = pairs(&a.settings, &b.settings);
    let sketch = match (&a.sketch, &b.sketch) {
        (None, None) => None,
        (x, y) => Some(sketch_diff(
            x.as_ref().unwrap_or(&SketchDesc::default()),
            y.as_ref().unwrap_or(&SketchDesc::default()),
        )),
    };
    let renamed = a.label != b.label;
    let changed = renamed
        || moved.is_some()
        || a.suppressed != b.suppressed
        || a.kind != b.kind
        || settings.iter().any(|s| s.differs)
        || sketch.as_ref().is_some_and(SketchDiff::differs);
    FeatureRow {
        name: b.name.clone(),
        before: Some(a.clone()),
        after: Some(b.clone()),
        change: if changed {
            Change::Changed
        } else {
            Change::Same
        },
        renamed,
        moved,
        settings,
        sketch,
    }
}

/// Settings paired by key, in the newer one's order, those it lost after.
fn pairs(a: &[Setting], b: &[Setting]) -> Vec<Pair> {
    use crate::pdm_diff_assembly::{changed_alike, in_both};
    let one_side = |s: &Setting, other: &[Setting]| {
        in_both(&s.key) && !other.is_empty() && !other.iter().any(|x| x.key == s.key)
    };
    let mut out: Vec<Pair> = b
        .iter()
        .filter(|s| !one_side(s, a))
        .map(|s| {
            let old = a.iter().find(|x| x.key == s.key);
            let mut after = s.value.clone();
            let another = |o: &Setting| match (&o.element, &s.element) {
                (Some(x), Some(y)) => x.0 == y.0 && x.1 != y.1,
                _ => false,
            };
            let differs = old.is_none_or(|o| o.raw != s.raw || another(o));
            // the same words for something else: say so
            if let Some(o) = old
                && differs
                && o.value == s.value
            {
                after = changed_alike(&s.key, &after)
                    .unwrap_or_else(|| words::after_others(&after).to_string());
            }
            Pair {
                label: s.label.clone(),
                before: old.map(|o| o.value.clone()),
                after: Some(after),
                differs: differs && !a.is_empty(),
            }
        })
        .collect();
    let gone = |s: &&Setting| !b.iter().any(|x| x.key == s.key) && !one_side(s, b);
    for s in a.iter().filter(gone) {
        out.push(Pair {
            label: s.label.clone(),
            before: Some(s.value.clone()),
            after: None,
            differs: !b.is_empty(),
        });
    }
    out
}

fn sketch_diff(a: &SketchDesc, b: &SketchDesc) -> SketchDiff {
    const TOL: f64 = 1e-6;
    let mut used = vec![false; b.curves.len()];
    let mut before = Vec::new();
    for (g, cons) in &a.curves {
        let found = b.curves.iter().enumerate().position(|(j, (h, c))| {
            !used[j] && c == cons && (h == g || cad_sketch::geometry::same_curve(g, h, TOL))
        });
        if let Some(j) = found {
            used[j] = true;
        }
        before.push(Curve {
            geometry: g.clone(),
            construction: *cons,
            change: if found.is_some() {
                Change::Same
            } else {
                Change::Removed
            },
        });
    }
    let after = b
        .curves
        .iter()
        .zip(&used)
        .map(|((g, cons), kept)| Curve {
            geometry: g.clone(),
            construction: *cons,
            change: if *kept { Change::Same } else { Change::Added },
        })
        .collect();
    SketchDiff {
        before,
        after,
        dimensions: dimensions(&a.dimensions, &b.dimensions, b.units),
        relations: relations(&a.relations, &b.relations),
    }
}

fn dim_text(d: &Dim, units: Units) -> String {
    let text = match d.kind {
        ConstraintKind::Angle => units.show(d.value, Quantity::Angle).to_string(),
        ConstraintKind::Radius => format!("R{}", units.show(d.value, Quantity::Length)),
        ConstraintKind::Diameter => format!("⌀{}", units.show(d.value, Quantity::Length)),
        _ => units.show(d.value, Quantity::Length).to_string(),
    };
    if d.driving { text } else { format!("({text})") }
}

fn dim_noun(k: ConstraintKind) -> &'static str {
    match k {
        ConstraintKind::DistanceX => words::HORIZONTAL_DISTANCE.text(),
        ConstraintKind::DistanceY => words::VERTICAL_DISTANCE.text(),
        ConstraintKind::Radius => words::RADIUS.text(),
        ConstraintKind::Diameter => words::DIAMETER.text(),
        ConstraintKind::Angle => words::ANGLE.text(),
        _ => words::DISTANCE.text(),
    }
}

/// Dimensions paired in order by kind (a named one by its name): a value
/// typed anew keeps its place, so it pairs with itself.
fn dimensions(a: &[Dim], b: &[Dim], units: Units) -> Vec<Pair> {
    let key = |d: &Dim| {
        d.name
            .clone()
            .unwrap_or_else(|| dim_noun(d.kind).to_owned())
    };
    let ak: Vec<String> = a.iter().map(key).collect();
    let bk: Vec<String> = b.iter().map(key).collect();
    let kept = lcs(&ak, &bk);
    // each one's label: its name, else its kind and its count of that kind
    let labels = |ds: &[Dim]| -> Vec<String> {
        let mut seen: HashMap<&'static str, usize> = HashMap::new();
        ds.iter()
            .map(|d| match &d.name {
                Some(n) => n.clone(),
                None => {
                    let n = seen.entry(dim_noun(d.kind)).or_insert(0);
                    *n += 1;
                    format!("{} {n}", dim_noun(d.kind))
                }
            })
            .collect()
    };
    let (al, bl) = (labels(a), labels(b));
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (ki, kj) in kept
        .iter()
        .copied()
        .chain(std::iter::once((a.len(), b.len())))
    {
        while i < ki {
            out.push(Pair {
                label: al[i].clone(),
                before: Some(dim_text(&a[i], units)),
                after: None,
                differs: true,
            });
            i += 1;
        }
        while j < kj {
            out.push(Pair {
                label: bl[j].clone(),
                before: None,
                after: Some(dim_text(&b[j], units)),
                differs: true,
            });
            j += 1;
        }
        if ki < a.len() && kj < b.len() {
            let (x, y) = (dim_text(&a[ki], units), dim_text(&b[kj], units));
            out.push(Pair {
                label: bl[kj].clone(),
                differs: x != y,
                before: Some(x),
                after: Some(y),
            });
            i = ki + 1;
            j = kj + 1;
        }
    }
    out
}

fn relations(a: &[(ConstraintKind, usize)], b: &[(ConstraintKind, usize)]) -> Vec<Count> {
    let mut out: Vec<Count> = Vec::new();
    for (k, n) in a {
        out.push(Count {
            kind: *k,
            before: *n,
            after: 0,
        });
    }
    for (k, n) in b {
        match out.iter_mut().find(|c| c.kind == *k) {
            Some(c) => c.after = *n,
            None => out.push(Count {
                kind: *k,
                before: 0,
                after: *n,
            }),
        }
    }
    out.sort_by_key(|c| c.kind as u8);
    out
}

fn bodies(a: &[BodyDesc], b: &[BodyDesc]) -> Vec<Pair> {
    let text = |x: &BodyDesc| {
        let mut s = x.label.clone();
        match (&x.material, &x.finish) {
            (Some(m), Some(f)) => s.push_str(&format!(" · {m}, {f}")),
            (Some(m), None) => s.push_str(&format!(" · {m}")),
            (None, Some(f)) => s.push_str(&format!(" · {f}")),
            (None, None) => {}
        }
        s
    };
    let mut out: Vec<Pair> = b
        .iter()
        .map(|x| {
            let old = a.iter().find(|o| o.id == x.id);
            let after = text(x);
            // its shape, where both versions say it
            let reshaped =
                old.is_some_and(|o| matches!((&o.shape, &x.shape), (Some(p), Some(q)) if p != q));
            Pair {
                label: x.label.clone(),
                differs: old.is_none_or(|o| text(o) != after) || reshaped,
                before: old.map(text),
                after: Some(after),
            }
        })
        .collect();
    for o in a.iter().filter(|o| !b.iter().any(|x| x.id == o.id)) {
        out.push(Pair {
            label: o.label.clone(),
            before: Some(text(o)),
            after: None,
            differs: true,
        });
    }
    out
}

fn by_name(a: &[(String, String)], b: &[(String, String)]) -> Vec<Pair> {
    let mut out: Vec<Pair> = b
        .iter()
        .map(|(n, v)| {
            let old = a.iter().find(|(m, _)| m == n).map(|(_, x)| x.clone());
            Pair {
                label: n.clone(),
                differs: old.as_ref() != Some(v),
                before: old,
                after: Some(v.clone()),
            }
        })
        .collect();
    for (n, v) in a.iter().filter(|(n, _)| !b.iter().any(|(m, _)| m == n)) {
        out.push(Pair {
            label: n.clone(),
            before: Some(v.clone()),
            after: None,
            differs: true,
        });
    }
    out
}

/// What the server knows of two versions without reading them: title,
/// part number, the item's own properties, mass, what it uses.
pub fn manifest_pairs(
    a: &pdm_protocol::Manifest,
    b: &pdm_protocol::Manifest,
    units: Units,
) -> Vec<Pair> {
    let p = |label: &str, x: String, y: String| Pair {
        label: label.to_owned(),
        differs: x != y,
        before: Some(x),
        after: Some(y),
    };
    let none = || "—".to_owned();
    let mut out = vec![
        p(words::TITLE.text(), a.title.clone(), b.title.clone()),
        p(
            words::PART_NUMBER.text(),
            a.part_number.clone().unwrap_or_else(none),
            b.part_number.clone().unwrap_or_else(none),
        ),
    ];
    let mut keys: Vec<&String> = a.properties.keys().chain(b.properties.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        out.push(p(
            &humanise(k),
            a.properties.get(k).cloned().unwrap_or_else(none),
            b.properties.get(k).cloned().unwrap_or_else(none),
        ));
    }
    if a.mass_kg.is_some() || b.mass_kg.is_some() {
        let kg =
            |m: Option<f64>| m.map_or_else(none, |v| units.show(v, Quantity::Mass).to_string());
        out.push(p(words::MASS.text(), kg(a.mass_kg), kg(b.mass_kg)));
    }
    let uses = |m: &pdm_protocol::Manifest| words::n_items(m.references.len()).to_string();
    out.push(p(words::USES.text(), uses(a), uses(b)));
    out
}

/// The longest run of items in both, in order: index pairs, ascending.
fn lcs<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let mut t = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[at(i, j)] = if a[i] == b[j] {
                t[at(i + 1, j + 1)] + 1
            } else {
                t[at(i + 1, j)].max(t[at(i, j + 1)])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        if a[i] == b[j] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if t[at(i + 1, j)] > t[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::methods::feature::PickRef;

    fn pick(o: &str, e: &str) -> PickRef {
        PickRef::of(ObjectName(o.into()), e)
    }

    /// An extrude's call of Sketch whole, `distance` long, adding or cutting.
    fn extrude(distance: f64, operation: &str) -> ToolCall {
        ToolCall::of(&cad_tools::EXTRUDE)
            .with_picks("profile", [PickRef::whole(ObjectName("Sketch".into()))])
            .with_param("distance", distance)
            .with_choice("operation", operation)
            .with_choice("end", "blind")
    }

    fn feature(name: &str, label: &str, kind: FeatureKind, settings: Vec<Setting>) -> FeatureDesc {
        FeatureDesc {
            name: ObjectName(name.into()),
            label: label.into(),
            kind: Is::Feature(kind),
            suppressed: false,
            parent: None,
            settings,
            sketch: None,
        }
    }

    fn setting(key: &str, value: &str) -> Setting {
        Setting {
            key: key.into(),
            label: key_label(key),
            value: value.into(),
            raw: Value::String(value.into()),
            element: None,
        }
    }

    fn line(x0: f64, y0: f64, x1: f64, y1: f64) -> (Geometry, bool) {
        (
            Geometry::Line {
                start: [x0, y0],
                end: [x1, y1],
            },
            false,
        )
    }

    #[test]
    fn an_extrude_reads_as_its_panel_does() {
        let labels = |s: &str| (s == "Sketch").then(|| "Sketch1".to_owned());
        let rows: Vec<(String, String)> = settings(
            &extrude(12.5, "cut"),
            &labels,
            &|_| false,
            cad_core::units::Units::MM,
        )
        .into_iter()
        .map(|s| (s.label, s.value))
        .collect();
        assert_eq!(
            rows,
            [
                ("Profile", "Sketch1"),
                ("Distance", "12.5 mm"),
                ("Operation", "Cut"),
                ("End condition", "Blind"),
            ]
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
        );
        let fillet = |a: &str, b: &str| {
            ToolCall::of(&cad_tools::FILLET)
                .with_picks("edges", [pick("Pad", a), pick("Pad", b)])
                .with_param("radius", 2.0)
                .with_choice("type", "fillet")
        };
        let rows: Vec<String> = settings(
            &fillet("Edge1", "Edge4"),
            &|_| None,
            &|_| true,
            cad_core::units::Units::MM,
        )
        .into_iter()
        .map(|s| format!("{}: {}", s.label, s.value))
        .collect();
        assert_eq!(rows, ["Edges: 2 edges", "Radius: 2 mm", "Type: Fillet"]);
        // other edges, renumbered by a change before the fillet: the same
        assert_eq!(
            settings(
                &fillet("Edge1", "Edge4"),
                &|_| None,
                &|_| true,
                cad_core::units::Units::MM
            ),
            settings(
                &fillet("Edge7", "Edge9"),
                &|_| None,
                &|_| true,
                cad_core::units::Units::MM
            )
        );
        // a fill's guides, after its edges: a sketch's
        // points are points
        let fill = |guides: Vec<PickRef>| {
            ToolCall::of(&cad_tools::VELAR)
                .with_picks("edges", [pick("Pad", "Edge1")])
                .with_picks("guides", guides)
        };
        let rows = |call: &ToolCall| -> Vec<String> {
            settings(call, &|_| None, &|_| true, cad_core::units::Units::MM)
                .into_iter()
                .map(|s| format!("{}: {}", s.label, s.value))
                .collect()
        };
        assert_eq!(
            rows(&fill(vec![
                pick("Sketch2", "Start0"),
                pick("Sketch3", "End4")
            ])),
            ["Edges: 1 edge", "Guides: 2 points"]
        );
        assert_eq!(
            rows(&fill(vec![pick("Sketch2", "Start0")]))[1],
            "Guides: 1 point"
        );
        assert_eq!(rows(&fill(vec![])), ["Edges: 1 edge"], "none: not said");
        // an Import's file by its name, regions counted on their sketch
        let import = ToolCall::of(&cad_tools::IMPORT).with_text("file", "/w/glider.step");
        assert_eq!(rows(&import), ["File: glider.step"]);
        let regions = ToolCall::of(&cad_tools::EXTRUDE).with_picks(
            "profile",
            [1.0, 2.0].map(|x| PickRef {
                inside: Some([x, x]),
                ..pick("Sketch", "Region1")
            }),
        );
        assert_eq!(rows(&regions), ["Profile: 2 regions of Sketch"]);
    }

    #[test]
    fn facts_kept_beside_a_version_read_back_as_written_and_a_newer_format_is_refused() {
        let tree = DocumentState {
            path: Some("/a/cache/item.vola".into()),
            modified: true,
            undo: vec!["Undo Extrude".into()],
            ..Default::default()
        };
        let f = Facts::new(
            tree,
            HashMap::from([(ObjectName("Pad".into()), extrude(10.0, "add"))]),
            HashMap::new(),
        );
        // nothing of the computer or the session it was read in
        assert_eq!(f.tree.path, None);
        assert!(!f.tree.modified && f.tree.undo.is_empty());
        let json = serde_json::to_vec(&f).unwrap();
        assert_eq!(Facts::from_json(&json).unwrap(), f);
        let mut newer: Value = serde_json::from_slice(&json).unwrap();
        newer["format"] = (FACTS_FORMAT + 1).into();
        assert!(Facts::from_json(&serde_json::to_vec(&newer).unwrap()).is_err());
        // no part in it: nothing to describe
        assert_eq!(
            f.describe(cad_core::units::Units::MM, &Library::builtin()),
            None
        );
    }

    /// A body or plane hidden is display-only:
    /// two versions differing only in that compare as the same part.
    #[test]
    fn what_is_hidden_or_shown_is_no_difference() {
        let tree = |visible: bool| DocumentState {
            part: Some(cad_core::document::Part {
                bodies: vec![cad_core::document::Body {
                    role: Default::default(),
                    name: ObjectName("Pad".into()),
                    id: ObjectName("Pad".into()),
                    label: "Base".into(),
                    kind: cad_core::document::BodyKind::Solid,
                    visible,
                    material: None,
                    finish: None,
                    mass: None,
                    sheet: None,
                    from: None,
                    made: None,
                }],
                ..Default::default()
            }),
            ..Default::default()
        };
        let read = |t: DocumentState| {
            describe(
                &t,
                &HashMap::new(),
                &HashMap::new(),
                cad_core::units::Units::MM,
                &Library::builtin(),
            )
            .unwrap()
        };
        assert!(diff(&read(tree(true)), &read(tree(false))).is_empty());
    }

    #[test]
    fn added_changed_removed_and_moved_features_pair_by_name() {
        let a = Description {
            features: vec![
                feature("Sketch", "Sketch1", FeatureKind::Sketch, vec![]),
                feature(
                    "Pad",
                    "Boss-Extrude1",
                    FeatureKind::Extrude,
                    vec![setting("length", "10 mm")],
                ),
                feature("Chamfer", "Chamfer1", FeatureKind::Chamfer, vec![]),
                feature("Plane", "Plane1", FeatureKind::Plane, vec![]),
                feature(
                    "Fillet",
                    "Fillet1",
                    FeatureKind::Fillet,
                    vec![setting("radius", "1 mm")],
                ),
            ],
            ..Default::default()
        };
        let b = Description {
            features: vec![
                feature("Sketch", "Sketch1", FeatureKind::Sketch, vec![]),
                feature("Plane", "Plane1", FeatureKind::Plane, vec![]),
                feature(
                    "Pad",
                    "Base",
                    FeatureKind::Extrude,
                    vec![setting("length", "15 mm")],
                ),
                feature(
                    "Fillet",
                    "Fillet1",
                    FeatureKind::Fillet,
                    vec![setting("radius", "1 mm")],
                ),
                feature("Hole", "Hole1", FeatureKind::Hole, vec![]),
            ],
            ..Default::default()
        };
        let d = diff(&a, &b);
        let rows: Vec<(&str, Change, Option<Moved>)> = d
            .features
            .iter()
            .map(|r| (r.name.0.as_str(), r.change, r.moved))
            .collect();
        // Plane moved up past Pad: one of them is out of order, the other kept
        assert_eq!(
            rows,
            [
                ("Sketch", Change::Same, None),
                ("Plane", Change::Changed, Some(Moved::Up)),
                ("Pad", Change::Changed, None),
                ("Chamfer", Change::Removed, None),
                ("Fillet", Change::Same, None),
                ("Hole", Change::Added, None),
            ]
        );
        assert_eq!(d.features[1].what(), "Moved up");
        // and back: one of the two moved, the way it went (either may be
        // the one out of order)
        let back = diff(&b, &a);
        let moved: Vec<(&str, Moved)> = back
            .features
            .iter()
            .filter_map(|r| Some((r.name.0.as_str(), r.moved?)))
            .collect();
        assert!(
            moved == [("Plane", Moved::Down)] || moved == [("Pad", Moved::Up)],
            "{moved:?}"
        );
        assert_eq!(d.counts(), (1, 2, 1));
        let pad = &d.features[2];
        assert!(pad.renamed);
        assert_eq!(pad.what(), "Renamed, Depth");
        assert_eq!(
            pad.settings,
            [Pair {
                label: "Depth".into(),
                before: Some("10 mm".into()),
                after: Some("15 mm".into()),
                differs: true,
            }]
        );
        assert!(!d.is_empty());
        assert!(diff(&a, &a).is_empty());
    }

    #[test]
    fn a_sketch_shows_curves_gone_and_new_and_its_dimensions_paired() {
        let a = SketchDesc {
            curves: vec![
                line(0., 0., 40., 0.),
                line(40., 0., 40., 20.),
                line(0., 0., 0., 20.),
            ],
            dimensions: vec![
                Dim {
                    kind: ConstraintKind::Distance,
                    name: None,
                    value: 40.0,
                    driving: true,
                },
                Dim {
                    kind: ConstraintKind::Distance,
                    name: None,
                    value: 20.0,
                    driving: true,
                },
            ],
            relations: vec![
                (ConstraintKind::Horizontal, 1),
                (ConstraintKind::Vertical, 2),
            ],
            units: cad_core::units::Units::MM,
        };
        let b = SketchDesc {
            // the width typed anew: the bottom line and the right one moved
            curves: vec![
                line(0., 0., 45., 0.),
                line(45., 0., 45., 20.),
                line(0., 0., 0., 20.),
            ],
            dimensions: vec![
                Dim {
                    kind: ConstraintKind::Distance,
                    name: None,
                    value: 45.0,
                    driving: true,
                },
                Dim {
                    kind: ConstraintKind::Distance,
                    name: None,
                    value: 20.0,
                    driving: true,
                },
                Dim {
                    kind: ConstraintKind::Radius,
                    name: None,
                    value: 3.0,
                    driving: true,
                },
            ],
            relations: vec![
                (ConstraintKind::Horizontal, 1),
                (ConstraintKind::Vertical, 2),
            ],
            units: cad_core::units::Units::MM,
        };
        let d = sketch_diff(&a, &b);
        let changes = |cs: &[Curve]| cs.iter().map(|c| c.change).collect::<Vec<_>>();
        assert_eq!(
            changes(&d.before),
            [Change::Removed, Change::Removed, Change::Same]
        );
        assert_eq!(
            changes(&d.after),
            [Change::Added, Change::Added, Change::Same]
        );
        let dims: Vec<(String, Option<String>, Option<String>, bool)> = d
            .dimensions
            .iter()
            .map(|p| {
                (
                    p.label.clone(),
                    p.before.clone(),
                    p.after.clone(),
                    p.differs,
                )
            })
            .collect();
        assert_eq!(
            dims,
            [
                (
                    "Distance 1".into(),
                    Some("40 mm".into()),
                    Some("45 mm".into()),
                    true
                ),
                (
                    "Distance 2".into(),
                    Some("20 mm".into()),
                    Some("20 mm".into()),
                    false
                ),
                ("Radius 1".into(), None, Some("R3 mm".into()), true),
            ]
        );
        assert!(d.relations.iter().all(|r| r.before == r.after));
        assert!(d.differs());
    }

    #[test]
    fn bodies_pair_by_their_lasting_id_and_variables_by_name() {
        let body = |id: &str, label: &str, material: Option<&str>| BodyDesc {
            id: ObjectName(id.into()),
            label: label.into(),
            kind: BodyKind::Solid,
            material: material.map(str::to_owned),
            finish: None,
            shape: None,
            made: None,
        };
        let a = Description {
            bodies: vec![body("b1", "Body", None), body("b2", "Lid", None)],
            variables: vec![("width".into(), "40".into())],
            ..Default::default()
        };
        let b = Description {
            bodies: vec![body("b1", "Body", Some("Aluminium"))],
            variables: vec![("width".into(), "45".into()), ("wall".into(), "2".into())],
            ..Default::default()
        };
        let d = diff(&a, &b);
        let bodies: Vec<(String, Option<String>, Option<String>)> = d
            .bodies
            .iter()
            .map(|p| (p.label.clone(), p.before.clone(), p.after.clone()))
            .collect();
        assert_eq!(
            bodies,
            [
                (
                    "Body".into(),
                    Some("Body".into()),
                    Some("Body · Aluminium".into())
                ),
                ("Lid".into(), Some("Lid".into()), None),
            ]
        );
        assert!(d.variables.iter().all(|v| v.differs));
        assert!(!d.is_empty());
    }
}
