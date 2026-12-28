//! A part's geometry as numbers, and how two of them compare:
//! what the geometry tests hold the engine to instead of pictures of the app
//! (`tests/geometry/README.md`). A change to the window cannot touch these
//! numbers, and they see what one camera does not: the back of a part, its
//! inside, and a change far under a pixel.
//!
//! The comparison reads JSON, not these types, so what a later answer adds
//! (an assembly's components and mates, a drawing's curves) is compared with
//! no code here.

use crate::methods::sketch::SketchPlacement;
use crate::sketch::{GeometryItem, SolveStatus, Space};
use cad_core::ids::DocId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

/// The part's geometry at the rollback bar, a preview in progress with it.
/// Changes nothing and makes no undo step. -> PartGeometry
pub const GEOMETRY: &str = "part.geometry";

/// The app's own drawing deflection (`TESSELLATION_MM`, cad-ui): the
/// answer's meshes are the ones the view draws, by the same keys, so a mesh
/// kept past its shape's change shows here too.
pub const MESH_DEFLECTION: f64 = 0.05;

/// How near two numbers must be. Counts and words match exactly, whatever this
/// says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// A number matches within this part of itself (or of the largest number
    /// of its list: a box, a centre, an inertia).
    pub part: f64,
    /// Under this, in the numbers' own units, two numbers are the same.
    pub floor: f64,
}

/// A replay's: its requests are exact (`float_roundtrip`), so it can be as
/// strict as the answers kept in `cad-baselines`, and all the floor is for is what is zero in one build and 1e-13 in another.
pub const REPLAY: Limits = Limits {
    part: 1e-6,
    floor: 1e-6,
};

/// Through the app: a click goes to the window's f32s and back, so where it
/// lands is known to about 1e-5 mm and moves with the layout.
/// Still far under anything a person could see: a pixel of
/// a part filling the view is about 0.1 mm.
pub const THROUGH_THE_APP: Limits = Limits {
    part: 1e-5,
    floor: 1e-4,
};

const FLOOR: f64 = 1e-6;
/// Under this an answer as kept says 0 (well under [`FLOOR`]).
const NOTHING: f64 = 1e-7;
/// A mesh's area and volume match within this part: they follow the shape,
/// and a mesh made another way may lie a little differently within its
/// deflection. A face gone or turned inside out is far outside it.
pub const MESH_TOLERANCE: f64 = 1e-3;
/// How far a mesh's area or volume may be from its shape's and still be its
/// shape's: a deflection's worth on small round faces, and far less than a
/// face gone or a stale mesh.
pub const MESH_OFF: f64 = 0.05;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeometryParams {
    pub doc: DocId,
    /// The check asking: a trace of the app's requests then says where in
    /// them each answer belongs, for a replay to compare it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartGeometry {
    /// The bodies at the rollback bar, in the part's order.
    pub bodies: Vec<BodyGeometry>,
    /// The timeline's rows and how each came out.
    pub features: Vec<FeatureGeometry>,
    /// The planes, axes and points made before the bar (never the standard
    /// ones, the same in every part).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planes: Vec<PlaneGeometry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub axes: Vec<AxisGeometry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<PointGeometry>,
    /// The curves no body holds, before the bar (a Projected Curve).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<CurveGeometry>,
    /// Every sketch as solved, where it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sketches: Vec<SketchGeometry>,
    /// Each sheet metal body as it lies flat: the folded body says nothing
    /// of a flat that came out wrong, and the flat is what gets cut.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flats: Vec<FlatGeometry>,
    /// An assembly's components, in the order inserted; `bodies` then holds
    /// their bodies where they are, each named `component › body`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ComponentGeometry>,
    /// An assembly's mates, in the order made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mates: Vec<MateGeometry>,
    /// How defined an assembly is, as its solver has it: `empty`, `fully`,
    /// `under <freedoms>`, `over` or `failed`. A part missing and a mate broken
    /// are said by their own rows, and the app's status bar says them over
    /// this. None for a part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
}

/// One sheet metal body flat, or that it does not lie flat. Why not is in words the app
/// shows and may change, so as with a failed row only that it does not is compared.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlatGeometry {
    /// The body, as the tree names it.
    pub name: String,
    pub lies_flat: bool,
    /// mm.
    pub thickness: f64,
    /// The flat solid, measured as a body is, its mesh the one the view draws. Its volume
    /// over the thickness is the area of metal the outline holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<BodyGeometry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bends: Vec<FlatBendGeometry>,
}

/// One bend as it lies in the flat and what it comes to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlatBendGeometry {
    /// Its line, in the middle of its length in the flat.
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// Towards the side the sheet is laid out from.
    pub up: bool,
    /// Degrees.
    pub angle: f64,
    /// mm, inner.
    pub radius: f64,
    /// mm.
    pub allowance: f64,
    /// mm; none from 179°.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deduction: Option<f64>,
    pub k: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentGeometry {
    /// As the tree names it: `Block<1>`.
    pub name: String,
    pub fixed: bool,
    pub visible: bool,
    /// Its part was not found.
    #[serde(default, skip_serializing_if = "is_false")]
    pub missing: bool,
    /// Freedoms its mates leave it.
    pub dof: u8,
    /// A mate on it over-defines the assembly.
    #[serde(default, skip_serializing_if = "is_false")]
    pub over: bool,
    /// Where it is: rows of rotation and move. Never a quaternion, whose sign
    /// means nothing and would read as a change.
    pub at: [[f64; 4]; 3],
    /// What inside it does not show in this assembly, this use's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
    /// Left out of the assembly's configuration showing:
    /// none of its bodies are among `bodies`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub left_out: bool,
    /// The configuration of its part it uses, by name, where its part has
    /// more than one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MateGeometry {
    pub name: String,
    pub kind: String,
    /// What each side takes, as `component › element` or `component › datum`.
    pub first: String,
    pub second: String,
    pub align: String,
    /// Distance (mm) or angle (degrees).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub suppressed: bool,
    /// `ok`, `redundant`, `conflicting` or `broken`; why it broke is the
    /// app's to word and not compared.
    pub state: String,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyGeometry {
    /// As the tree names it.
    pub name: String,
    pub solid: bool,
    /// OCCT's check of the shape.
    pub valid: bool,
    pub shells: u32,
    pub faces: u32,
    pub edges: u32,
    pub vertices: u32,
    /// How many faces lie on each kind of surface.
    pub surfaces: BTreeMap<String, u32>,
    /// mm³; 0 for a surface.
    pub volume: f64,
    /// mm².
    pub area: f64,
    /// Of the volume, of the area for a surface.
    pub centre: [f64; 3],
    /// At unit density, about `centre`, row by row.
    pub inertia: [[f64; 3]; 3],
    /// Its exact box: low corner, high corner.
    #[serde(rename = "box")]
    pub bbox: [[f64; 3]; 2],
    /// What the view draws of it.
    pub mesh: MeshGeometry,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MeshGeometry {
    pub area: f64,
    /// What its triangles enclose, signed: a face turned inside out takes
    /// away from it.
    pub volume: f64,
    /// Sides of its triangles with no triangle across them: none on a
    /// solid's mesh that closes.
    pub open_edges: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeatureGeometry {
    pub name: String,
    /// `ok`, `failed`, `suppressed` or `rolled_back`; a failure's words are
    /// the app's to change and not compared.
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaneGeometry {
    pub name: String,
    /// Origin, x axis, y axis and normal.
    pub frame: [[f64; 3]; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AxisGeometry {
    pub name: String,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointGeometry {
    pub name: String,
    pub at: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CurveGeometry {
    pub name: String,
    pub edges: u32,
    /// mm, along all of them.
    pub length: f64,
    #[serde(rename = "box")]
    pub bbox: [[f64; 3]; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SketchGeometry {
    pub name: String,
    pub placement: SketchPlacement,
    pub status: SolveStatus,
    /// Degrees of freedom left.
    pub dof: i32,
    pub curves: Vec<GeometryItem>,
    /// What it projects from the model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub external: Vec<GeometryItem>,
    /// A 3D sketch's curves where they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<Box<Space>>,
}

/// One thing that differs: where, and how, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// `bodies › Fillet1 › volume`.
    pub at: String,
    /// `6000 → 5914.2 (-1.43%)`.
    pub how: String,
}

impl std::fmt::Display for Difference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.at, self.how)
    }
}

/// What differs between an accepted answer and this run's, by [`REPLAY`]'s
/// limits. Both as JSON (rounded or not: within them, rounding is nothing).
pub fn differences(expected: &Value, actual: &Value) -> Vec<Difference> {
    differences_within(expected, actual, REPLAY)
}

/// The same by other limits.
pub fn differences_within(expected: &Value, actual: &Value, limits: Limits) -> Vec<Difference> {
    let mut out = vec![];
    walk(expected, actual, limits, &mut vec![], &mut out);
    out
}

fn walk(a: &Value, b: &Value, l: Limits, at: &mut Vec<String>, out: &mut Vec<Difference>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                at.push(k.clone());
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) => walk(p, q, l, at, out),
                    (Some(p), None) => say(at, out, format!("{} → gone", short(p))),
                    (None, Some(q)) => say(at, out, format!("new: {}", short(q))),
                    (None, None) => {}
                }
                at.pop();
            }
        }
        (Value::Array(x), Value::Array(y)) if is_numbers(a) && is_numbers(b) => {
            let scale = largest(a).max(largest(b));
            if x.len() != y.len() || !numbers_match(a, b, scale, limits_at(at, l)) {
                say(at, out, format!("{} → {}", short(a), short(b)));
            }
        }
        (Value::Array(x), Value::Array(y)) if named(x) && named(y) => {
            let (kept, new) = pair_by_name(x, y);
            for (name, p, q) in kept {
                at.push(name);
                match q {
                    Some(q) => walk(p, q, l, at, out),
                    None => say(at, out, "gone".to_owned()),
                }
                at.pop();
            }
            for (name, _) in new {
                at.push(name);
                say(at, out, "new".to_owned());
                at.pop();
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                at.push(format!("{}", i + 1));
                walk(p, q, l, at, out);
                at.pop();
            }
            if x.len() != y.len() {
                say(at, out, format!("{} → {} of them", x.len(), y.len()));
            }
        }
        (Value::Number(_), Value::Number(_)) => {
            let (p, q) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
            if !number_matches(p, q, p.abs().max(q.abs()), limits_at(at, l)) {
                let percent = if p != 0.0 {
                    format!(" ({:+.2}%)", (q - p) / p.abs() * 100.0)
                } else {
                    String::new()
                };
                say(at, out, format!("{} → {}{percent}", num(p), num(q)));
            }
        }
        _ if a == b => {}
        _ => say(at, out, format!("{} → {}", short(a), short(b))),
    }
}

fn say(at: &[String], out: &mut Vec<Difference>, how: String) {
    out.push(Difference {
        at: at.join(" › "),
        how,
    });
}

/// A mesh's numbers have a limit of their own, as loose whichever way it runs.
fn limits_at(at: &[String], l: Limits) -> Limits {
    if at.iter().any(|k| k == "mesh") {
        Limits {
            part: MESH_TOLERANCE,
            floor: l.floor,
        }
    } else {
        l
    }
}

fn number_matches(a: f64, b: f64, scale: f64, l: Limits) -> bool {
    (a - b).abs() <= l.part * scale + l.floor
}

fn numbers_match(a: &Value, b: &Value, scale: f64, l: Limits) -> bool {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| numbers_match(p, q, scale, l))
        }
        _ => number_matches(
            a.as_f64().unwrap_or(0.0),
            b.as_f64().unwrap_or(0.0),
            scale,
            l,
        ),
    }
}

/// A list of numbers or of such lists: a point, a box, an inertia.
fn is_numbers(v: &Value) -> bool {
    match v {
        Value::Number(_) => true,
        Value::Array(a) => !a.is_empty() && a.iter().all(is_numbers),
        _ => false,
    }
}

fn largest(v: &Value) -> f64 {
    match v {
        Value::Array(a) => a.iter().map(largest).fold(0.0, f64::max),
        _ => v.as_f64().unwrap_or(0.0).abs(),
    }
}

fn named(list: &[Value]) -> bool {
    !list.is_empty()
        && list
            .iter()
            .all(|v| v.get("name").is_some_and(Value::is_string))
}

type Paired<'a> = (
    Vec<(String, &'a Value, Option<&'a Value>)>,
    Vec<(String, &'a Value)>,
);

/// Each of `x` with the one of `y` of its name, the n-th with the n-th where
/// names repeat; and what `y` has over. By name: a body made before them all
/// says one new body, not that every body changed.
fn pair_by_name<'a>(x: &'a [Value], y: &'a [Value]) -> Paired<'a> {
    let name = |v: &Value| v["name"].as_str().unwrap_or_default().to_owned();
    let mut left: HashMap<String, Vec<&'a Value>> = HashMap::new();
    for q in y.iter().rev() {
        left.entry(name(q)).or_default().push(q);
    }
    let kept = x
        .iter()
        .map(|p| {
            let n = name(p);
            let q = left.get_mut(&n).and_then(Vec::pop);
            (n, p, q)
        })
        .collect();
    let mut new = vec![];
    for q in y {
        let n = name(q);
        if left.get_mut(&n).is_some_and(|l| l.pop().is_some()) {
            new.push((n, q));
        }
    }
    (kept, new)
}

fn num(x: f64) -> String {
    let rounded = significant(x, 7);
    if rounded == rounded.trunc() && rounded.abs() < 1e15 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

fn short(v: &Value) -> String {
    match v {
        Value::Number(_) => num(v.as_f64().unwrap_or(0.0)),
        Value::Array(a) if is_numbers(v) => {
            format!("[{}]", a.iter().map(short).collect::<Vec<_>>().join(", "))
        }
        Value::String(s) => s.clone(),
        Value::Array(a) => format!("{} of them", a.len()),
        Value::Object(_) => "{…}".to_owned(),
        other => other.to_string(),
    }
}

fn significant(x: f64, digits: i32) -> f64 {
    // what is next to nothing is nothing: a centre at 1e-14 in one build and
    // -3e-15 in the next never shows in a diff
    if x.abs() < NOTHING || !x.is_finite() {
        return 0.0;
    }
    let scale = 10f64.powi(digits - 1 - x.abs().log10().floor() as i32);
    let r = (x * scale).round() / scale;
    // what was -1e-14 is a plain 0
    if r == 0.0 { 0.0 } else { r }
}

/// How a script's checks came out against what was accepted: both objects
/// of each check's answer by the check's name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Checks that match.
    pub alike: usize,
    /// Each check that differs, and how.
    pub changed: Vec<(String, Vec<Difference>)>,
    /// Checks answered with nothing accepted for them.
    pub new: Vec<String>,
    /// Checks accepted and not answered: the script no longer gets there.
    pub gone: Vec<String>,
    /// What is wrong in an answer, accepted or not ([`problems`]).
    pub problems: Vec<(String, Vec<String>)>,
}

impl Outcome {
    pub fn passed(&self) -> bool {
        self.changed.is_empty()
            && self.new.is_empty()
            && self.gone.is_empty()
            && self.problems.is_empty()
    }

    /// Lines to read, indented under the script's own.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![];
        for (check, ds) in &self.changed {
            out.push(format!("{check}:"));
            out.extend(ds.iter().map(|d| format!("  {d}")));
        }
        for (check, ps) in &self.problems {
            out.extend(ps.iter().map(|p| format!("{check}: {p}")));
        }
        out.extend(
            self.new
                .iter()
                .map(|c| format!("{c}: new, nothing accepted yet")),
        );
        out.extend(
            self.gone
                .iter()
                .map(|c| format!("{c}: accepted, and the script no longer gets there")),
        );
        out
    }
}

/// A script's answers against the accepted ones, by these limits.
pub fn compare_script(expected: &Value, actual: &Value, limits: Limits) -> Outcome {
    let mut o = Outcome::default();
    let empty = Map::new();
    let (e, a) = (
        expected.as_object().unwrap_or(&empty),
        actual.as_object().unwrap_or(&empty),
    );
    for (check, answer) in a {
        let wrong = problems(answer);
        if !wrong.is_empty() {
            o.problems.push((check.clone(), wrong));
        }
        match e.get(check) {
            None => o.new.push(check.clone()),
            Some(accepted) => {
                let ds = differences_within(accepted, answer, limits);
                if ds.is_empty() {
                    o.alike += 1;
                } else {
                    o.changed.push((check.clone(), ds));
                }
            }
        }
    }
    o.gone = e.keys().filter(|c| !a.contains_key(*c)).cloned().collect();
    o
}

/// What is wrong with an answer whatever was accepted before: a body OCCT
/// calls invalid, a mesh that is not its shape's. Each a sentence.
pub fn problems(answer: &Value) -> Vec<String> {
    let mut out = vec![];
    if let Some(why) = answer.get("refused").and_then(Value::as_str) {
        out.push(format!("the engine refused to say: {why}"));
    }
    for b in answer["bodies"].as_array().into_iter().flatten() {
        let name = b["name"].as_str().unwrap_or("A body");
        shape_problems(name, b, &mut out);
    }
    for f in answer["flats"].as_array().into_iter().flatten() {
        if let Some(shape) = f.get("shape") {
            let name = f["name"].as_str().unwrap_or("A body");
            shape_problems(&format!("{name}'s flat"), shape, &mut out);
        }
    }
    out
}

fn shape_problems(name: &str, b: &Value, out: &mut Vec<String>) {
    if b["valid"] == Value::Bool(false) {
        out.push(format!("{name} is not a valid shape"));
    }
    let off = |key: &str| {
        let (exact, mesh) = (b[key].as_f64()?, b["mesh"][key].as_f64()?);
        ((mesh - exact).abs() > MESH_OFF * exact.abs().max(FLOOR)).then(|| {
            format!(
                "{name}'s mesh has {key} {} and its shape {}",
                num(mesh),
                num(exact)
            )
        })
    };
    out.extend(off("area"));
    if b["solid"] == Value::Bool(true) {
        out.extend(off("volume"));
    }
}

/// An answer as it is kept: numbers to ten figures, so what a build's last
/// digits do never shows in a diff; in a list of numbers (a box, an inertia),
/// ten figures of its largest, so what is next to nothing beside it (an
/// inertia's product of 1e-5 by a diagonal of 1e6) is nothing.
pub fn rounded(v: &Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => number_value(significant(n.as_f64().unwrap_or(0.0), 10)),
        Value::Array(_) if is_numbers(v) => rounded_list(v, largest(v)),
        Value::Array(a) => Value::Array(a.iter().map(rounded).collect()),
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), rounded(x))).collect()),
        other => other.clone(),
    }
}

fn rounded_list(v: &Value, scale: f64) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(|x| rounded_list(x, scale)).collect()),
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap_or(0.0);
            // as many figures as ten of the largest leave it
            let digits = 10
                - (scale.max(NOTHING).log10().floor() - x.abs().max(NOTHING).log10().floor())
                    as i32;
            number_value(if digits < 1 {
                0.0
            } else {
                significant(x, digits)
            })
        }
        other => other.clone(),
    }
}

/// A whole number reads as one.
fn number_value(x: f64) -> Value {
    match serde_json::Number::from_f64(x) {
        Some(_) if x == x.trunc() && x.abs() < 1e15 => Value::from(x as i64),
        Some(n) => Value::Number(n),
        None => Value::Null,
    }
}

/// An answer as text: an object's keys on lines of their own, a short list
/// of plain values on one line, so a diff of it reads number by number.
pub fn to_text(v: &Value) -> String {
    let mut out = String::new();
    write_value(v, 0, &mut out);
    out.push('\n');
    out
}

fn is_plain(v: &Value) -> bool {
    !matches!(v, Value::Object(_) | Value::Array(_))
}

/// Short and of plain values (or of lists of them): one line.
fn one_line(v: &Value) -> bool {
    match v {
        Value::Array(a) => {
            a.iter().all(is_plain)
                || a.iter()
                    .all(|x| matches!(x, Value::Array(i) if i.iter().all(is_plain)))
        }
        Value::Object(m) => m.len() <= 4 && m.values().all(is_plain),
        _ => true,
    }
}

fn write_value(v: &Value, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth + 1);
    let end = "  ".repeat(depth);
    match v {
        Value::Object(m) if !m.is_empty() && !one_line(v) => {
            out.push_str("{\n");
            write_members(m, &pad, depth, out);
            out.push_str(&end);
            out.push('}');
        }
        Value::Array(a) if !a.is_empty() && !one_line(v) => {
            out.push_str("[\n");
            for (i, x) in a.iter().enumerate() {
                out.push_str(&pad);
                write_value(x, depth + 1, out);
                if i + 1 < a.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&end);
            out.push(']');
        }
        // serde_json's own spacing, one line
        other => out.push_str(&plain_line(other)),
    }
}

/// An object's members by name: whether serde_json keeps them in order
/// depends on what else a binary links (its `preserve_order`), and a file
/// kept must read the same from all of them.
fn sorted(m: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut members: Vec<(&String, &Value)> = m.iter().collect();
    members.sort_by_key(|(k, _)| *k);
    members
}

fn write_members(m: &Map<String, Value>, pad: &str, depth: usize, out: &mut String) {
    let n = m.len();
    for (i, (k, x)) in sorted(m).into_iter().enumerate() {
        out.push_str(pad);
        out.push_str(&Value::String(k.clone()).to_string());
        out.push_str(": ");
        write_value(x, depth + 1, out);
        if i + 1 < n {
            out.push(',');
        }
        out.push('\n');
    }
}

fn plain_line(v: &Value) -> String {
    match v {
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(plain_line).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(m) if !m.is_empty() => format!(
            "{{ {} }}",
            sorted(m)
                .into_iter()
                .map(|(k, x)| format!("{}: {}", Value::String(k.clone()), plain_line(x)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(volume: f64) -> Value {
        json!({"name": "Boss1", "solid": true, "valid": true, "faces": 6, "volume": volume,
               "area": 100.0, "centre": [0.0, 0.0, 5.0], "mesh": {"area": 100.0, "volume": volume}})
    }

    #[test]
    fn the_last_digits_of_a_build_are_no_difference() {
        let a = json!({"bodies": [body(6000.0)]});
        let b = json!({"bodies": [body(6000.000001)]});
        assert_eq!(differences(&a, &b), vec![]);
    }

    #[test]
    fn a_change_is_said_where_it_is_and_by_how_much() {
        let a = json!({"bodies": [body(6000.0)]});
        let b = json!({"bodies": [body(5914.2)]});
        let d = differences(&a, &b);
        // the shape's volume; the mesh's is 1.4% out too, over its own limit
        assert_eq!(d.len(), 2, "{d:?}");
        assert_eq!(d[1].at, "bodies › Boss1 › volume");
        assert_eq!(d[1].how, "6000 → 5914.2 (-1.43%)");
    }

    #[test]
    fn zero_in_one_build_and_almost_in_another_match_in_a_list_too() {
        let a = json!({"centre": [0.0, 1e-13, 5.0], "box": [[0.0, 0.0, 0.0], [10.0, 20.0, 5.0]]});
        let b =
            json!({"centre": [1e-13, 0.0, 5.0], "box": [[0.0, -1e-12, 0.0], [10.0, 20.0, 5.0]]});
        assert_eq!(differences(&a, &b), vec![]);
    }

    #[test]
    fn a_list_of_numbers_is_scaled_by_its_largest() {
        // an inertia's small products beside its large diagonal
        let a = json!({"inertia": [[1e8, 0.002], [0.002, 2e8]]});
        let b = json!({"inertia": [[1e8, 0.5], [-0.3, 2e8]]});
        assert_eq!(differences(&a, &b), vec![]);
        let c = json!({"inertia": [[1.1e8, 0.0], [0.0, 2e8]]});
        assert_eq!(differences(&a, &c).len(), 1);
    }

    #[test]
    fn through_the_app_a_click_is_known_only_so_well() {
        // a click's rounding through the window's f32s, as a layout moves it
        let a = json!({"centre": [4.589225, -5.0, 4.004045]});
        let b = json!({"centre": [4.589234, -5.0, 4.004044]});
        assert_eq!(differences(&a, &b).len(), 1);
        assert_eq!(differences_within(&a, &b, THROUGH_THE_APP), vec![]);
        // and a thousandth of a millimetre is still a difference
        let c = json!({"centre": [4.590225, -5.0, 4.004045]});
        assert_eq!(differences_within(&a, &c, THROUGH_THE_APP).len(), 1);
    }

    #[test]
    fn a_new_body_before_the_others_says_one_new_body() {
        let a = json!({"bodies": [body(1.0)]});
        let mut other = body(5.0);
        other["name"] = json!("Boss2");
        let b = json!({"bodies": [other, body(1.0)]});
        let d = differences(&a, &b);
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].to_string(), "bodies › Boss2: new");
    }

    #[test]
    fn a_mesh_may_lie_a_little_differently() {
        let a = json!({"mesh": {"area": 100.0}});
        let b = json!({"mesh": {"area": 100.05}});
        assert_eq!(differences(&a, &b), vec![]);
        let c = json!({"mesh": {"area": 101.0}});
        assert_eq!(differences(&a, &c).len(), 1);
    }

    #[test]
    fn a_mesh_that_is_not_its_shapes_is_a_problem_whatever_was_accepted() {
        let mut b = body(6000.0);
        assert_eq!(
            problems(&json!({"bodies": [b.clone()]})),
            Vec::<String>::new()
        );
        b["mesh"]["volume"] = json!(4000.0);
        b["valid"] = json!(false);
        let said = problems(&json!({"bodies": [b]}));
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].contains("not a valid shape"));
        assert!(said[1].contains("mesh has volume 4000"));
    }

    #[test]
    fn a_flat_is_held_as_a_body_is_and_a_refusal_is_no_problem() {
        let mut b = body(6000.0);
        let good = json!({"flats": [{"name": "Sheet", "lies_flat": true, "thickness": 2.0, "shape": b.clone()}]});
        assert_eq!(problems(&good), Vec::<String>::new());
        b["valid"] = json!(false);
        let bad =
            json!({"flats": [{"name": "Sheet", "lies_flat": true, "thickness": 2.0, "shape": b}]});
        let said = problems(&bad);
        assert_eq!(said, vec!["Sheet's flat is not a valid shape"]);
        // staying folded is an answer to compare, as a failed row is, not a broken one
        let folded = json!({"flats": [{"name": "Sheet", "lies_flat": false, "thickness": 2.0}]});
        assert_eq!(problems(&folded), Vec::<String>::new());
        let d = differences(&good, &folded);
        assert!(
            d.iter()
                .any(|x| x.to_string() == "flats › Sheet › lies_flat: true → false"),
            "{d:?}"
        );
    }

    #[test]
    fn a_script_says_what_changed_what_is_new_and_what_it_no_longer_reaches() {
        let accepted =
            json!({"s": {"bodies": [body(1.0)]}, "s.a": {"bodies": []}, "s.b": {"bodies": []}});
        let answers =
            json!({"s": {"bodies": [body(1.5)]}, "s.a": {"bodies": []}, "s.c": {"bodies": []}});
        let o = compare_script(&accepted, &answers, REPLAY);
        assert_eq!(o.alike, 1);
        assert_eq!(o.changed.len(), 1);
        assert_eq!(o.changed[0].0, "s");
        assert_eq!(o.new, vec!["s.c"]);
        assert_eq!(o.gone, vec!["s.b"]);
        assert!(!o.passed());
        assert!(compare_script(&accepted, &accepted, REPLAY).passed());
    }

    #[test]
    fn rounding_keeps_ten_figures_and_whole_numbers_whole() {
        let v = rounded(&json!({"a": 1234.56789012345, "b": 6000.0000000001, "c": -1e-20}));
        assert_eq!(v["a"], json!(1234.56789));
        assert_eq!(v["b"], json!(6000));
        assert_eq!(v["c"], json!(0));
        // beside its diagonal, an inertia's product of next to nothing is nothing
        let i = rounded(&json!([
            [1234567.891, -8.845231306e-05],
            [-8.845257352e-05, 2e6]
        ]));
        assert_eq!(i, json!([[1234567.891, 0], [0, 2000000]]));
    }

    #[test]
    fn text_reads_back_as_the_same_answer() {
        let v = json!({"bodies": [body(6000.0)], "features": [{"name": "Boss1", "state": "ok"}]});
        let text = to_text(&v);
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), v);
        assert!(text.contains("\"centre\": [0.0, 0.0, 5.0]"), "{text}");
    }
}
