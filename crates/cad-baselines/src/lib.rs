//! # cad-baselines
//!
//! The engine's own answers for some thousands of made-up cases, kept in
//! `baselines/`, and the engine held to them: a change that moves an answer
//! fails until somebody has looked at it and kept the new one.
//!
//! - `make baselines` runs every case and compares (as the tests here do);
//! - `make baselines-record` runs them, prints every difference and keeps the
//!   answers of now. Read the differences before you commit them;
//! - `make baselines-speed` times the engine against the times kept.
//!
//! A suite is a [`Baseline`]: what it keeps, how it is made, and how two are
//! compared. Beside it a suite's tests hold what must be true whatever was
//! kept: volumes worked out by hand, a mesh that closes, a joint that is met.

pub mod features;
pub mod geometry;
pub mod joints;
pub mod mesh;
pub mod mesh_checks;
pub mod model;
pub mod naming;
pub mod refgeom;
pub mod rematch;
pub mod script;
pub mod sketch_support;
pub mod sketches;
pub mod slice;
pub mod speed;
pub mod step;

use cad_occt::Shape;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A suite's answers: one file of `baselines/`.
pub trait Baseline: Serialize + DeserializeOwned {
    /// The file's name, without `.json`.
    const NAME: &'static str;

    /// How far apart two numbers are the same: this much, or this much of the
    /// larger.
    const TOLERANCE: f64 = 1e-7;

    /// Every case run on the engine now.
    fn now() -> Self;

    /// Every difference between these answers, kept, and `now`.
    fn differences(&self, now: &Self) -> Vec<Difference> {
        let value = |b: &Self| serde_json::to_value(b).expect("answers are JSON");
        let mut out = vec![];
        compare(
            Self::NAME,
            &value(self),
            &value(now),
            Self::TOLERANCE,
            &mut out,
        );
        out
    }
}

/// One difference between the answer kept and the engine's now.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    /// Which value: `slice/fillet.volume`.
    pub case: String,
    pub was: String,
    pub now: String,
}

impl Difference {
    pub fn new(case: impl Into<String>, was: impl ToString, now: impl ToString) -> Difference {
        Difference {
            case: case.into(),
            was: was.to_string(),
            now: now.to_string(),
        }
    }
}

impl std::fmt::Display for Difference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // a list of a thousand curves says nothing more than its start
        let short = |s: &str| match s.char_indices().nth(400) {
            Some((i, _)) => format!("{}…", &s[..i]),
            None => s.to_owned(),
        };
        write!(
            f,
            "{}\n    was: {}\n    now: {}",
            self.case,
            short(&self.was),
            short(&self.now)
        )
    }
}

fn path_of(name: &str) -> PathBuf {
    here().join(format!("baselines/{name}.json"))
}

/// This crate's folder.
pub fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A JSON file read.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The cases of `cases/<name>.json`.
pub fn cases<T: DeserializeOwned>(name: &str) -> T {
    read_json(&here().join(format!("cases/{name}.json"))).expect("the cases")
}

/// The answers kept.
pub fn kept<B: Baseline>() -> Result<B, String> {
    read_json(&path_of(B::NAME))
}

/// Keeps `answers`: a line to a case, so a change reads as the cases it
/// changed.
pub fn keep<B: Baseline>(answers: &B) -> Result<(), String> {
    let value = serde_json::to_value(answers).map_err(|e| e.to_string())?;
    let mut text = String::new();
    lines(&value, 0, &mut text);
    text.push('\n');
    std::fs::write(path_of(B::NAME), text).map_err(|e| e.to_string())
}

/// `v` as JSON, the two outer levels a line to an entry.
fn lines(v: &Value, depth: usize, out: &mut String) {
    let pad = " ".repeat(depth + 1);
    let mut each = |open: char, close: char, items: Vec<(String, &Value)>| {
        out.push(open);
        for (k, (key, item)) in items.iter().enumerate() {
            out.push_str(if k == 0 { "\n" } else { ",\n" });
            out.push_str(&pad);
            out.push_str(key);
            lines(item, depth + 1, out);
        }
        out.push('\n');
        out.push_str(&pad[1..]);
        out.push(close);
    };
    match v {
        Value::Object(o) if depth < 2 && !o.is_empty() => each(
            '{',
            '}',
            o.iter()
                .map(|(k, v)| (format!("{}: ", Value::from(k.as_str())), v))
                .collect(),
        ),
        Value::Array(a) if depth < 2 && !a.is_empty() => {
            each('[', ']', a.iter().map(|v| (String::new(), v)).collect())
        }
        v => out.push_str(&v.to_string()),
    }
}

/// The engine run and held to the answers kept: what a suite's test calls.
pub fn check<B: Baseline>() {
    let was: B = kept().unwrap_or_else(|e| panic!("{e}: make baselines-record"));
    let differences = was.differences(&B::now());
    let list: Vec<String> = differences.iter().map(|d| d.to_string()).collect();
    assert!(
        list.is_empty(),
        "{} answers of {} are not the ones kept. If each is right, keep them: make \
         baselines-record SUITE={}\n{}",
        list.len(),
        B::NAME,
        B::NAME,
        list[..list.len().min(40)].join("\n")
    );
}

/// Every difference between two values, named by the way to it: numbers to
/// `tolerance`, entries that have a `name` each held to the one of its name,
/// all else as it is.
pub fn compare(at: &str, was: &Value, now: &Value, tolerance: f64, out: &mut Vec<Difference>) {
    /// The entries by their names, where each has one of its own.
    fn named(v: &[Value]) -> Option<BTreeMap<&str, &Value>> {
        let by: BTreeMap<&str, &Value> = (v.iter())
            .map(|x| Some((x.get("name")?.as_str()?, x)))
            .collect::<Option<_>>()?;
        (by.len() == v.len()).then_some(by)
    }
    type Entries<'a> = BTreeMap<&'a str, &'a Value>;
    let mut each = |a: Entries, b: Entries| {
        let keys: std::collections::BTreeSet<&str> = a.keys().chain(b.keys()).copied().collect();
        for k in keys {
            let at = format!("{at}/{k}");
            match (a.get(k), b.get(k)) {
                (Some(x), Some(y)) => compare(&at, x, y, tolerance, out),
                (Some(x), None) => out.push(Difference::new(at, x, "nothing")),
                (None, Some(y)) => out.push(Difference::new(at, "nothing kept", y)),
                (None, None) => {}
            }
        }
    };
    match (was, now) {
        (Value::Number(a), Value::Number(b)) => {
            let near = match (a.as_f64(), b.as_f64()) {
                (Some(x), Some(y)) if a.is_f64() || b.is_f64() => close(x, y, tolerance),
                _ => a == b,
            };
            if !near {
                out.push(Difference::new(at, a, b));
            }
        }
        (Value::Object(a), Value::Object(b)) => each(
            a.iter().map(|(k, v)| (k.as_str(), v)).collect(),
            b.iter().map(|(k, v)| (k.as_str(), v)).collect(),
        ),
        (Value::Array(a), Value::Array(b)) => match (named(a), named(b)) {
            (Some(x), Some(y)) if !a.is_empty() || !b.is_empty() => each(x, y),
            _ if a.len() == b.len() => {
                for (k, (x, y)) in a.iter().zip(b).enumerate() {
                    compare(&format!("{at}/{k}"), x, y, tolerance, out);
                }
            }
            _ => out.push(Difference::new(
                at,
                format!("{} entries: {was}", a.len()),
                format!("{} entries: {now}", b.len()),
            )),
        },
        _ if was == now => {}
        _ => out.push(Difference::new(at, was, now)),
    }
}

/// A folder of a run's own, gone when it is dropped.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(what: &str) -> Scratch {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("cad-baselines-{what}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder of its own");
        Scratch(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A case's timing: the median of its runs, each timed alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Time {
    pub median_ns: u64,
    pub runs: u32,
    pub min_ns: u64,
    pub max_ns: u64,
}

impl Time {
    /// Of runs timed already, in any order.
    pub fn of(mut ns: Vec<u64>) -> Time {
        ns.sort_unstable();
        Time {
            median_ns: ns[ns.len() / 2],
            runs: ns.len() as u32,
            min_ns: ns[0],
            max_ns: ns[ns.len() - 1],
        }
    }
}

/// The timing rule: a warm-up, then 7 runs each timed alone after `setup`;
/// 1,000 runs where one takes under a millisecond; the median.
pub fn timed(setup: impl FnMut(), run: impl FnMut()) -> Time {
    timed_with(setup, run, || {})
}

/// [`timed`] with what follows each run, outside the time (a transaction
/// taken back).
pub fn timed_with(
    mut setup: impl FnMut(),
    mut run: impl FnMut(),
    mut teardown: impl FnMut(),
) -> Time {
    let mut once = || {
        setup();
        let t0 = Instant::now();
        run();
        let d = t0.elapsed();
        teardown();
        d.as_nanos() as u64
    };
    once();
    let time = Time::of((0..7).map(|_| once()).collect());
    if Duration::from_nanos(time.median_ns) < Duration::from_millis(1) {
        return Time::of((0..1000).map(|_| once()).collect());
    }
    time
}

/// What is measured of a shape.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShapeRec {
    pub valid: bool,
    pub solids: usize,
    pub shells: usize,
    pub faces: usize,
    pub edges: usize,
    pub vertices: usize,
    pub volume: f64,
    pub area: f64,
    #[serde(rename = "box")]
    pub bbox: [[f64; 3]; 2],
    pub surfaces: Vec<String>,
    pub centre: [f64; 3],
    pub inertia: [[f64; 3]; 3],
    /// Where its first cylinder stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_at: Option<[f64; 2]>,
}

/// The kind of a face's surface, by OCCT's code for it.
fn surface_name(code: u8) -> &'static str {
    match code {
        0 => "plane",
        1 => "cylinder",
        2 => "cone",
        3 => "sphere",
        4 => "torus",
        5 => "bezier",
        6 => "b_spline",
        7 => "revolution",
        8 => "extrusion",
        9 => "offset",
        _ => "other",
    }
}

/// A shape measured.
pub fn measures(shape: &Shape) -> ShapeRec {
    let t = shape.describe().expect("described");
    let m = shape.mass_properties().expect("measured");
    let mut surfaces: Vec<String> = (t.faces.iter())
        .map(|f| surface_name(f.surface).to_owned())
        .collect();
    surfaces.sort();
    let i = m.inertia;
    let round_at = (t.faces.iter())
        .find(|f| f.surface == 1)
        .map(|f| [f.location[0], f.location[1]]);
    ShapeRec {
        valid: shape.is_valid().unwrap_or(false),
        solids: t.solids as usize,
        shells: t.shells as usize,
        faces: t.faces.len(),
        edges: t.edges.len(),
        vertices: t.vertices.len(),
        volume: m.volume,
        area: m.area,
        bbox: [m.low, m.high],
        surfaces,
        centre: m.centre,
        inertia: [[i[0], i[1], i[2]], [i[3], i[4], i[5]], [i[6], i[7], i[8]]],
        round_at,
    }
}

/// Whether two numbers are the same to `rel` of the larger (of 1, where both
/// are smaller).
pub fn close(a: f64, b: f64, rel: f64) -> bool {
    a == b || (a - b).abs() <= rel * (1.0 + a.abs().max(b.abs()))
}

impl ShapeRec {
    /// The diagonal of its box, 1 at least.
    pub fn size(&self) -> f64 {
        let d = |k: usize| self.bbox[1][k] - self.bbox[0][k];
        (d(0).powi(2) + d(1).powi(2) + d(2).powi(2)).sqrt().max(1.0)
    }

    /// Every way `now` is another shape, each measure to `rel`.
    pub fn differences(&self, case: &str, now: &ShapeRec, rel: f64) -> Vec<Difference> {
        let mut out = vec![];
        let mut d = |what: &str, was: String, is: String| {
            out.push(Difference::new(format!("{case}.{what}"), was, is))
        };
        if self.valid != now.valid {
            d("valid", self.valid.to_string(), now.valid.to_string());
        }
        let counts = |s: &ShapeRec| {
            format!(
                "{} solids, {} shells, {} faces, {} edges, {} vertices",
                s.solids, s.shells, s.faces, s.edges, s.vertices
            )
        };
        if counts(self) != counts(now) {
            d("counts", counts(self), counts(now));
        }
        // an open shell's volume is an integral over its faces, which says
        // nothing of its geometry: the same face measures otherwise with its
        // boundary split
        let solid = self.solids > 0 || now.solids > 0;
        if solid && !close(self.volume, now.volume, rel) {
            d("volume", self.volume.to_string(), now.volume.to_string());
        }
        if !close(self.area, now.area, rel) {
            d("area", self.area.to_string(), now.area.to_string());
        }
        if self.surfaces != now.surfaces {
            d(
                "surfaces",
                format!("{:?}", self.surfaces),
                format!("{:?}", now.surfaces),
            );
        }
        let size = self.size();
        let apart =
            |a: &[f64], b: &[f64], tol: f64| a.iter().zip(b).any(|(x, y)| (x - y).abs() > tol);
        if (0..2).any(|k| apart(&self.bbox[k], &now.bbox[k], 1e-6 * size)) {
            d("box", format!("{:?}", self.bbox), format!("{:?}", now.bbox));
        }
        let far = (self.centre.iter()).fold(size, |m, x| m.max(x.abs()));
        if solid && apart(&self.centre, &now.centre, rel * (1.0 + far)) {
            d(
                "centre",
                format!("{:?}", self.centre),
                format!("{:?}", now.centre),
            );
        }
        let scale = (self.inertia.iter().flatten()).fold(1.0f64, |m, x| m.max(x.abs()));
        if solid && (0..3).any(|r| apart(&self.inertia[r], &now.inertia[r], rel * scale)) {
            d(
                "inertia",
                format!("{:?}", self.inertia),
                format!("{:?}", now.inertia),
            );
        }
        if let (Some(a), Some(b)) = (self.round_at, now.round_at)
            && apart(&a, &b, 1e-6 * size)
        {
            d("round_at", format!("{a:?}"), format!("{b:?}"));
        }
        out
    }
}

/// A sentence the engine sends, in English: a message's `en` (the engine
/// sends a summary, a message or a reason by id, `{id, args, en}`), else the
/// string itself; none where there is no sentence. What is kept is the
/// English, never the id.
pub fn english(v: &Value) -> Option<String> {
    (v.get("en").and_then(Value::as_str))
        .or(v.as_str())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_file_reads_back_and_has_a_line_to_a_case() {
        let v = serde_json::json!({"cases": [{"name": "a \"b\"", "at": [1.5, 2]}, {"name": "c"}], "none": []});
        let mut text = String::new();
        lines(&v, 0, &mut text);
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), v);
        assert_eq!(text.lines().count(), 7, "{text}");
    }

    #[test]
    fn what_differs_is_named_and_what_is_near_does_not_differ() {
        let was = serde_json::json!({"cases": [
            {"name": "a", "at": [1.0, 2.0], "n": 3}, {"name": "b"}, {"name": "same", "v": 100.0}]});
        let now = serde_json::json!({"cases": [
            {"name": "same", "v": 100.000001}, {"name": "a", "at": [1.0, 2.1], "n": 4}, {"name": "c"}]});
        let mut out = vec![];
        compare("s", &was, &now, 1e-7, &mut out);
        let named: Vec<&str> = out.iter().map(|d| d.case.as_str()).collect();
        assert_eq!(
            named,
            ["s/cases/a/at/1", "s/cases/a/n", "s/cases/b", "s/cases/c"]
        );
    }
}
