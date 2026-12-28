//! What the solid features' hand-worked tests share: a part built from a
//! script of features (`cad_baselines::script`),
//! its bodies measured, and the closed forms they are held to. Not a test file.

#![allow(dead_code)]

use cad_baselines::naming::{CaseRun, Outcome, run_case};
use cad_baselines::script::{Case, Scripted, Spec};
use cad_features::{Bodies, Built};
use serde_json::{Value, json};

pub const XY: &str = r#"{"origin": [0, 0, 0], "x": [1, 0, 0], "normal": [0, 0, 1]}"#;

pub fn xy() -> Value {
    json!({"origin": [0, 0, 0], "x": [1, 0, 0], "normal": [0, 0, 1]})
}

/// The XY plane lifted to `z`.
pub fn at(z: f64) -> Value {
    json!({"origin": [0, 0, z], "x": [1, 0, 0], "normal": [0, 0, 1]})
}

/// The front plane, XZ: (u, v) is (x, z), the normal -y.
pub fn xz() -> Value {
    json!({"origin": [0, 0, 0], "x": [1, 0, 0], "normal": [0, -1, 0]})
}

pub fn line(tag: u64, a: [f64; 2], b: [f64; 2]) -> Value {
    json!({"tag": tag, "line": [a, b]})
}

pub fn circle(tag: u64, c: [f64; 2], r: f64) -> Value {
    json!({"tag": tag, "circle": [c, r]})
}

/// A rectangle's four lines from tag `tag`.
pub fn rect(tag: u64, x: f64, y: f64, w: f64, d: f64) -> Vec<Value> {
    poly(tag, &[[x, y], [x + w, y], [x + w, y + d], [x, y + d]])
}

/// A closed polyline through `p`, from tag `tag`.
pub fn poly(tag: u64, p: &[[f64; 2]]) -> Vec<Value> {
    (0..p.len())
        .map(|i| line(tag + i as u64, p[i], p[(i + 1) % p.len()]))
        .collect()
}

pub fn sketch(id: &str, curves: Vec<Value>, plane: Value) -> Value {
    json!({"id": id, "type": "sketch", "plane": plane, "curves": curves})
}

/// A blind extrude, added.
pub fn extrude(id: &str, profile: &str, length: f64) -> Value {
    json!({"id": id, "type": "extrude", "profile": profile, "op": "add", "end": {"blind": length}})
}

/// A blind extrude into a body of its own.
pub fn extrude_new(id: &str, profile: &str, length: f64) -> Value {
    json!({"id": id, "type": "extrude", "profile": profile, "op": "new", "end": {"blind": length}})
}

/// A `w` x `d` x `h` block at the origin: sketch s1, extrude e1.
pub fn block(w: f64, d: f64, h: f64) -> Vec<Value> {
    vec![
        sketch("s1", rect(1, 0.0, 0.0, w, d), xy()),
        extrude("e1", "s1", h),
    ]
}

/// A script's features, from JSON.
pub fn specs(features: Vec<Value>) -> Vec<Spec> {
    serde_json::from_value(Value::Array(features)).expect("a script of features")
}

/// The part the script builds; every feature has built.
pub fn built(features: Vec<Value>) -> Scripted {
    let list = specs(features);
    let mut part = Scripted::new();
    part.apply(&list).expect("the script applies");
    for f in &list {
        if let Some(why) = part.failure(f.id()) {
            panic!("{} did not build: {why}", f.id());
        }
    }
    part
}

/// The part the script builds, and why its last feature did not build.
pub fn refused(features: Vec<Value>) -> String {
    let list = specs(features);
    let mut part = Scripted::new();
    if let Err(e) = part.apply(&list) {
        return e;
    }
    let last = list.last().expect("a feature");
    part.failure(last.id())
        .unwrap_or_else(|| panic!("{} built, and was to be refused", last.id()))
}

/// Applies a later state of the same part and returns why its last
/// feature does not build, if it does not.
pub fn edit(part: &mut Scripted, features: Vec<Value>) -> Option<String> {
    let list = specs(features);
    part.apply(&list).expect("the script applies");
    list.iter().find_map(|f| part.failure(f.id()))
}

pub fn volume(b: &Bodies) -> f64 {
    b.iter()
        .map(|x| x.shape.shape.mass_properties().unwrap().volume)
        .sum()
}

pub fn area(b: &Bodies) -> f64 {
    b.iter()
        .map(|x| x.shape.shape.mass_properties().unwrap().area)
        .sum()
}

pub fn solids(b: &Bodies) -> u32 {
    b.iter().map(|x| x.shape.shape.solids()).sum()
}

pub fn valid(b: &Bodies) -> bool {
    b.iter().all(|x| x.shape.shape.is_valid().unwrap_or(false))
}

/// The box of all of the bodies.
pub fn bounds(b: &Bodies) -> ([f64; 3], [f64; 3]) {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for x in b.iter() {
        let m = x.shape.shape.mass_properties().unwrap();
        for k in 0..3 {
            lo[k] = lo[k].min(m.low[k]);
            hi[k] = hi[k].max(m.high[k]);
        }
    }
    (lo, hi)
}

/// The centre of mass of body `i`.
pub fn centre(b: &Bodies, i: usize) -> [f64; 3] {
    b.0[i].shape.shape.mass_properties().unwrap().centre
}

pub fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * (1.0 + a.abs().max(b.abs()))
}

#[track_caller]
pub fn assert_close(what: &str, got: f64, want: f64, rel: f64) {
    assert!(
        close(got, want, rel),
        "{what}: got {got}, worked out {want} (off by {})",
        got - want
    );
}

/// Every id of every body once, per kind.
#[track_caller]
pub fn assert_unique_ids(b: &Bodies) {
    for body in b.iter() {
        for kind in cad_occt::Kind::ALL {
            let mut ids: Vec<_> = body.shape.elements(kind).iter().map(|e| e.id).collect();
            let n = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), n, "{kind:?} ids of a body are unique");
        }
    }
}

/// The feature's tool, as built.
pub fn tool_of(part: &Scripted, id: &str) -> cad_topo::NamedShape {
    match part.results.ok(part.ids[id]).map(|b| (**b).clone()) {
        Some(Built::Solid {
            tool: Some(tool), ..
        }) => tool,
        other => panic!("{id} has no tool: {:?}", other.map(|_| "built")),
    }
}

/// A naming case: states of one part, references located by hand in each;
/// run on the engine, every outcome right (kept, followed, or gone and said
/// so). Returns the run for the callers that look closer.
#[track_caller]
pub fn naming(value: Value) -> CaseRun {
    let case: Case = serde_json::from_value(value).expect("a naming case");
    let run = run_case(&case);
    assert!(run.error.is_none(), "{}: {:?}", run.name, run.error);
    for r in &run.refs {
        assert!(
            r.outcomes.iter().all(|o| o.right()),
            "{} / {}: {:?} ({:?})",
            run.name,
            r.name,
            r.outcomes,
            r.verdicts
        );
    }
    run
}

pub fn outcomes<'a>(run: &'a CaseRun, reference: &str) -> &'a [Outcome] {
    &run.refs
        .iter()
        .find(|r| r.name == reference)
        .unwrap_or_else(|| panic!("no reference {reference}"))
        .outcomes
}
