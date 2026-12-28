//! The document model and the part's file on big generated parts: one feature
//! changed and the part rebuilt, undo, redo, a delete, a feature that fails, a
//! save and an open, with what each leaves and builds ([`run_part`]), and how
//! long each takes ([`speeds`]).

use crate::{Baseline, Scratch, Time, timed};
use cad_core::ids::{DocId, ObjectName};
use cad_engine::Engine;
use cad_engine::part::Upto;
use cad_features::Feature;
use cad_model::ObjectId;
use cad_occt::Cancel;
use cad_protocol::sketch::Geometry;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// What is kept of a body here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BodyRec {
    pub valid: bool,
    pub solids: usize,
    pub faces: usize,
    pub edges: usize,
    pub vertices: usize,
    pub volume: f64,
    pub area: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    #[serde(skip)]
    pub time: Option<Time>,
    #[serde(default)]
    pub bodies: Vec<BodyRec>,
    /// How many objects the rebuild after it built.
    #[serde(default)]
    pub recomputed: Option<i64>,
    /// Objects built when it was asked for again: none.
    #[serde(default)]
    pub touched: Option<i64>,
    #[serde(default)]
    pub same_as_change: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Partial {
    pub state: String,
    pub message: String,
}

/// A fillet made to fail, and what then shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Failed {
    pub state: String,
    pub message: String,
    /// It still shows its old shape: never.
    pub kept_old_shape: bool,
    /// After a rebuild of something else.
    pub after_partial: Partial,
    pub undone: String,
}

/// One generated part's cases.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartRec {
    pub objects: usize,
    pub bodies: Vec<BodyRec>,
    pub change: Step,
    pub undo: Step,
    pub redo: Step,
    pub delete: Step,
    pub failed: Failed,
    pub save: Step,
    pub open: Step,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Literal {
    pub text: String,
    pub value: f64,
}

/// The model alone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelRec {
    pub undo_kept_of_30: usize,
    pub long_literal: Literal,
}

/// What each generated part's cases leave, and the model alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Models {
    pub parts: BTreeMap<String, PartRec>,
    pub model: ModelRec,
}

impl Baseline for Models {
    const NAME: &'static str = "model";
    const TOLERANCE: f64 = 1e-9;

    fn now() -> Models {
        let scratch = Scratch::new("model");
        let part = |k: &Kind| (k.name().to_owned(), run_part(*k, scratch.path(), false));
        Models {
            parts: Kind::ALL.par_iter().map(part).collect(),
            model: run_model(),
        }
    }
}

// ---------------------------------------------------------------- parts

/// Which generated part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Big,
    Perf,
    /// A comb plate and 24 fillets one on the one before, and a spare box.
    Chain,
    /// One sketch and 150 extrusions of it, the first ten filleted.
    Fan,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Big, Kind::Perf, Kind::Chain, Kind::Fan];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Big => "big",
            Kind::Perf => "perf",
            Kind::Chain => "chain",
            Kind::Fan => "fan",
        }
    }

    /// What its cases change, delete and break: the
    /// role of the feature whose length (the fan's: the sketch whose width)
    /// is changed, of the fillet deleted, of the fillet made too big.
    fn roles(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Kind::Big => ("extrude145", "fillet140", "fillet150"),
            Kind::Perf => ("extrude30", "fillet5", "fillet3"),
            Kind::Chain => ("plate", "fillet23", "fillet16"),
            Kind::Fan => ("sketch", "fillet5", "fillet3"),
        }
    }
}

/// The comb the chain's plate is: a base 4 deep and
/// `teeth` teeth 2 wide and 3 high.
pub fn comb(teeth: usize) -> Vec<[f64; 2]> {
    let n = 4.0 * teeth as f64;
    let mut p = vec![[0.0, 0.0], [n, 0.0], [n, 4.0]];
    for i in (0..teeth).rev() {
        let x = 4.0 * i as f64;
        p.extend([
            [x + 3.0, 4.0],
            [x + 3.0, 7.0],
            [x + 1.0, 7.0],
            [x + 1.0, 4.0],
        ]);
    }
    p.push([0.0, 4.0]);
    p
}

/// The chain's teeth, and where its fillets go: the teeth's convex top
/// corners, in order.
pub const CHAIN_TEETH: usize = 12;
pub const FAN_BODIES: usize = 150;

pub fn chain_corners() -> Vec<[f64; 2]> {
    (0..CHAIN_TEETH)
        .flat_map(|i| {
            let x = 4.0 * i as f64;
            [[x + 1.0, 7.0], [x + 3.0, 7.0]]
        })
        .collect()
}

/// The big part's bodies.
pub const BIG_BODIES: usize = 290;

/// Box `k` of the big part: x, y, width, height, length.
pub fn big_box(k: usize) -> (f64, f64, f64, f64, f64) {
    let (col, row) = (k % 20, k / 20);
    (
        15.0 * col as f64,
        12.0 * row as f64,
        10.0 + (k % 3) as f64,
        8.0,
        3.0 + (k % 5) as f64,
    )
}

/// Box `k` of the perf part.
pub fn perf_box(k: usize) -> (f64, f64, f64, f64, f64) {
    (
        20.0 * (k % 15) as f64,
        -40.0 - 30.0 * (k / 15) as f64,
        12.0,
        20.0,
        8.0 + (k % 5) as f64,
    )
}

/// The perf part's plate: 500 teeth, 1,000 lines.
pub fn teeth() -> Vec<[f64; 2]> {
    (0..1000)
        .map(|k| {
            let a = 2.0 * std::f64::consts::PI * k as f64 / 1000.0;
            let r = if k % 2 == 0 { 150.0 } else { 146.0 };
            [150.0 + r * a.cos(), 150.0 + r * a.sin()]
        })
        .collect()
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<[f64; 2]> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

pub(crate) fn call(e: &mut Engine, method: &str, params: Value) -> Value {
    match e.handle(method, params.clone()) {
        Ok((v, _)) => v,
        Err(err) => panic!("{method}: {err:?}"),
    }
}

/// A part built: its document, its bodies' final features in order, and
/// the features the cases use, by role (`extrude145`, `fillet140`).
pub struct Made {
    pub doc: DocId,
    pub bodies: Vec<String>,
    pub roles: BTreeMap<String, String>,
}

fn sketch(e: &mut Engine, doc: DocId, points: &[[f64; 2]]) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let name = made["sketch"].as_str().unwrap().to_owned();
    let n = points.len();
    let ops: Vec<Value> = (0..n)
        .map(|i| json!({"op": "add_geometry", "geometry": Geometry::Line {start: points[i], end: points[(i + 1) % n]}}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": name, "name": "Geometry", "ops": ops}),
    );
    name
}

fn boss(e: &mut Engine, doc: DocId, points: &[[f64; 2]], length: f64) -> String {
    let s = sketch(e, doc, points);
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": s}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    r["feature"].as_str().unwrap().to_owned()
}

/// The part's edge (its number on the part at the bar) whose two ends
/// `at` takes.
fn edge_where(e: &Engine, doc: DocId, at: impl Fn([f64; 3], [f64; 3]) -> bool) -> String {
    let d = &e.docs[&doc];
    let mut n = 0;
    for b in d.bodies(Upto::Bar).iter() {
        for (k, info) in b.shape.topology.edges.iter().enumerate() {
            if info.curve == 0 && at(info.start, info.end) {
                return format!("Edge{}", n + k + 1);
            }
        }
        n += b.shape.edges.len();
    }
    panic!("no such edge")
}

fn round(e: &mut Engine, doc: DocId, edge: String, r: f64) -> String {
    let made = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": r}, "options": {"type": "fillet"}}}),
    );
    made["feature"].as_str().unwrap().to_owned()
}

/// The part's edge in its `body`-th body (its number on the part at the
/// bar) whose two ends `at` takes.
fn edge_in_body(
    e: &Engine,
    doc: DocId,
    body: usize,
    at: impl Fn([f64; 3], [f64; 3]) -> bool,
) -> String {
    let d = &e.docs[&doc];
    let mut n = 0;
    for (j, b) in d.bodies(Upto::Bar).iter().enumerate() {
        if j == body {
            for (k, info) in b.shape.topology.edges.iter().enumerate() {
                if info.curve == 0 && at(info.start, info.end) {
                    return format!("Edge{}", n + k + 1);
                }
            }
            panic!("no such edge in body {body}");
        }
        n += b.shape.edges.len();
    }
    panic!("no body {body}")
}

/// Builds `kind` through the engine's protocol.
pub fn build(e: &mut Engine, kind: Kind) -> Made {
    let info = call(e, "doc.new", json!({"label": kind.name(), "part": true}));
    let doc: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let mut roles = BTreeMap::new();
    let mut bodies = vec![];
    let near = |a: f64, b: f64| (a - b).abs() < 1e-7;
    match kind {
        Kind::Chain => {
            let plate = boss(e, doc, &comb(CHAIN_TEETH), 10.0);
            let spare = boss(e, doc, &rect(-30.0, 0.0, 10.0, 10.0), 6.0);
            roles.insert("plate".into(), plate.clone());
            roles.insert("extrude1".into(), spare.clone());
            for (k, [x, y]) in chain_corners().into_iter().enumerate() {
                let edge = edge_in_body(e, doc, 0, |a, b| {
                    near(a[0], x) && near(a[1], y) && near(b[0], x) && near(b[1], y)
                });
                let f = round(e, doc, edge, 0.3);
                roles.insert(format!("fillet{k}"), f);
            }
            // the bodies: the plate (the last fillet changed it), the spare
            bodies.push(roles["fillet23"].clone());
            bodies.push(spare);
        }
        Kind::Fan => {
            let shared = sketch(e, doc, &rect(0.0, 0.0, 10.0, 8.0));
            roles.insert("sketch".into(), shared.clone());
            for k in 0..FAN_BODIES {
                let r = call(
                    e,
                    "feature.create",
                    json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": shared}]}, "params": {"distance": 3.0 + (k % 5) as f64}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
                );
                let f = r["feature"].as_str().unwrap().to_owned();
                roles.insert(format!("extrude{k}"), f.clone());
                bodies.push(f);
            }
            for (k, body) in bodies.iter_mut().enumerate().take(10) {
                let edge = edge_in_body(e, doc, k, |a, b| {
                    near(a[0], 10.0) && near(a[1], 0.0) && near(b[0], 10.0) && near(b[1], 0.0)
                });
                let f = round(e, doc, edge, 1.0);
                roles.insert(format!("fillet{k}"), f.clone());
                *body = f;
            }
        }
        Kind::Big => {
            for k in 0..BIG_BODIES {
                let (x, y, w, h, l) = big_box(k);
                let f = boss(e, doc, &rect(x, y, w, h), l);
                roles.insert(format!("extrude{k}"), f.clone());
                bodies.push(f);
            }
            for k in (0..BIG_BODIES).step_by(10) {
                let (x, y, w, _, _) = big_box(k);
                let edge = edge_where(e, doc, |a, b| {
                    near(a[0], x + w) && near(a[1], y) && near(b[0], x + w) && near(b[1], y)
                });
                let f = round(e, doc, edge, 1.0);
                roles.insert(format!("fillet{k}"), f.clone());
                bodies[k] = f;
            }
        }
        Kind::Perf => {
            let plate = boss(e, doc, &teeth(), 10.0);
            roles.insert("plate".into(), plate.clone());
            bodies.push(plate);
            for k in 0..60 {
                let (x, y, w, h, l) = perf_box(k);
                let f = boss(e, doc, &rect(x, y, w, h), l);
                roles.insert(format!("extrude{k}"), f.clone());
                bodies.push(f);
            }
            for k in 0..10 {
                let (x, y, _, _, l) = perf_box(k);
                let edge = edge_where(e, doc, |a, b| {
                    near(a[2], l)
                        && near(b[2], l)
                        && near(a[1], y)
                        && near(b[1], y)
                        && a[0].min(b[0]) > x - 1e-7
                        && near((a[0] - b[0]).abs(), 12.0)
                });
                let f = round(e, doc, edge, 1.0);
                roles.insert(format!("fillet{k}"), f.clone());
                bodies[1 + k] = f;
            }
        }
    }
    Made { doc, bodies, roles }
}

// ---------------------------------------------------------------- the cases

fn body_recs(e: &Engine, doc: DocId) -> Vec<BodyRec> {
    e.docs[&doc]
        .bodies(Upto::Bar)
        .iter()
        .map(|b| {
            let t = b.shape.shape.describe().expect("described");
            let m = b.shape.shape.mass_properties().expect("measured");
            BodyRec {
                valid: b.shape.shape.is_valid().unwrap_or(false),
                solids: t.solids as usize,
                faces: t.faces.len(),
                edges: t.edges.len(),
                vertices: t.vertices.len(),
                volume: m.volume,
                area: m.area,
            }
        })
        .collect()
}

fn id_of(e: &Engine, doc: DocId, name: &str) -> ObjectId {
    e.docs[&doc]
        .object_id(&ObjectName(name.into()))
        .unwrap_or_else(|_| panic!("{name}"))
}

fn length_of(e: &Engine, doc: DocId, id: ObjectId) -> f64 {
    match &e.docs[&doc].model.doc.get(id).unwrap().data {
        Feature::Extrude(x) => match x.end {
            cad_features::End::Blind { length } => length,
            _ => panic!("not a blind extrude"),
        },
        _ => panic!("not an extrude"),
    }
}

/// One step of the model (what a request does, its protocol's answer
/// aside), then the rebuild: what the cases time.
fn step(
    e: &mut Engine,
    doc: DocId,
    name: &str,
    f: impl FnOnce(&mut cad_model::Model<Feature>),
) -> cad_model::RebuildReport {
    let cancel = Cancel::new();
    let d = e.docs.get_mut(&doc).unwrap();
    d.model.begin(name).unwrap();
    f(&mut d.model);
    d.model.commit().unwrap();
    d.rebuild(&cancel)
}

/// The shared sketch's rectangle made `w` wide: its right side moved (the
/// fan's change).
fn set_width(m: &mut cad_model::Model<Feature>, id: ObjectId, w: f64) {
    m.set(id, |o| {
        if let Feature::Sketch(s) = &mut o.data {
            let c = [[0.0, 0.0], [w, 0.0], [w, 8.0], [0.0, 8.0]];
            for (i, item) in s.state.geometry.iter_mut().enumerate() {
                item.geometry = Geometry::Line {
                    start: c[i],
                    end: c[(i + 1) % 4],
                };
            }
        }
    })
    .unwrap();
}

fn set_length(m: &mut cad_model::Model<Feature>, id: ObjectId, l: f64) {
    m.set(id, |o| {
        if let Feature::Extrude(x) = &mut o.data {
            x.end = cad_features::End::Blind { length: l };
        }
    })
    .unwrap();
}

fn undo(e: &mut Engine, doc: DocId) -> cad_model::RebuildReport {
    let cancel = Cancel::new();
    let d = e.docs.get_mut(&doc).unwrap();
    d.model.undo().unwrap();
    d.rebuild(&cancel)
}

fn redo(e: &mut Engine, doc: DocId) -> cad_model::RebuildReport {
    let cancel = Cancel::new();
    let d = e.docs.get_mut(&doc).unwrap();
    d.model.redo().unwrap();
    d.rebuild(&cancel)
}

fn status(e: &Engine, doc: DocId, id: ObjectId) -> Partial {
    match e.docs[&doc].results.get(id).map(|b| &b.result) {
        Some(Err(err)) if !err.cancelled => Partial {
            state: "error".into(),
            message: err.message.english(),
        },
        _ => Partial {
            state: "ok".into(),
            message: String::new(),
        },
    }
}

/// Every case of one generated part; with `time`, each timed too.
pub fn run_part(kind: Kind, folder: &Path, time: bool) -> PartRec {
    let mut e = Engine::with_options(0, cad_engine::Options::default());
    let made = build(&mut e, kind);
    let doc = made.doc;
    let mut out = PartRec {
        objects: e.docs[&doc].model.doc.len(),
        bodies: body_recs(&e, doc),
        ..PartRec::default()
    };
    // one feature changed: a body in the middle (the chain's plate, the
    // fan's sketch), a new length each run
    let (target_role, victim_role, bad_role) = kind.roles();
    let target = id_of(&e, doc, &made.roles[target_role]);
    let base = if kind == Kind::Fan {
        10.0
    } else {
        length_of(&e, doc, target)
    };
    let change_to = move |m: &mut cad_model::Model<Feature>, v: f64| {
        if kind == Kind::Fan {
            set_width(m, target, v)
        } else {
            set_length(m, target, v)
        }
    };
    let mut n = 0;
    let ec = std::cell::RefCell::new(&mut e);
    if time {
        out.change.time = Some(timed(
            || {},
            || {
                n += 1;
                let l = base + 0.5 + 0.001 * n as f64;
                step(&mut ec.borrow_mut(), doc, "Length", |m| change_to(m, l));
            },
        ));
    }
    let e = ec.into_inner();
    let report = step(e, doc, "Length", |m| change_to(m, base + 0.5));
    out.change.recomputed = Some((report.built.len() + report.failed.len()) as i64);
    out.change.bodies = body_recs(e, doc);
    let changed = out.change.bodies.clone();
    // back to the length it had, then the change again,
    // the step the undo and redo take back and make again
    step(e, doc, "Back", |m| change_to(m, base));
    step(e, doc, "Length", |m| change_to(m, base + 0.5));
    // undo and redo of that change: results from the cache
    if time {
        let ec = std::cell::RefCell::new(&mut *e);
        out.undo.time = Some(timed(
            || {
                let mut e = ec.borrow_mut();
                if e.docs[&doc].model.redo_count() > 0 {
                    redo(&mut e, doc);
                }
            },
            || {
                undo(&mut ec.borrow_mut(), doc);
            },
        ));
        out.redo.time = Some(timed(
            || {
                let mut e = ec.borrow_mut();
                if e.docs[&doc].model.redo_count() == 0 {
                    undo(&mut e, doc);
                }
            },
            || {
                redo(&mut ec.borrow_mut(), doc);
            },
        ));
        if e.docs[&doc].model.redo_count() > 0 {
            redo(e, doc);
        }
    }
    let report = undo(e, doc);
    out.undo.bodies = body_recs(e, doc);
    out.undo.recomputed = Some(report.built.len() as i64);
    out.undo.touched = Some(0);
    redo(e, doc);
    out.redo.bodies = body_recs(e, doc);
    out.redo.same_as_change = Some(out.redo.bodies == changed);
    undo(e, doc);
    // a fillet deleted, nothing using it
    let victim = id_of(e, doc, &made.roles[victim_role]);
    let delete = |e: &mut Engine| {
        step(e, doc, "Delete", |m| {
            m.delete(victim).unwrap();
            cad_engine::part::rechain(m);
        });
    };
    if time {
        let ec = std::cell::RefCell::new(&mut *e);
        out.delete.time = Some(timed(
            || {
                let mut e = ec.borrow_mut();
                if e.docs[&doc].model.doc.get(victim).is_none() {
                    undo(&mut e, doc);
                }
            },
            || delete(&mut ec.borrow_mut()),
        ));
    }
    if e.docs[&doc].model.doc.get(victim).is_some() {
        delete(e);
    }
    out.delete.bodies = body_recs(e, doc);
    undo(e, doc);
    // a fillet made to fail
    let bad = id_of(e, doc, &made.roles[bad_role]);
    step(e, doc, "Too big", |m| {
        m.set(bad, |o| {
            if let Feature::Fillet(f) = &mut o.data {
                f.radius = 50.0;
            }
        })
        .unwrap()
    });
    let s = status(e, doc, bad);
    out.failed.state = s.state;
    out.failed.message = s.message;
    out.failed.kept_old_shape = e.docs[&doc].results.ok(bad).is_some();
    let other = id_of(e, doc, &made.roles["extrude1"]);
    let l1 = length_of(e, doc, other);
    step(e, doc, "Other", |m| set_length(m, other, l1 + 1.0));
    out.failed.after_partial = status(e, doc, bad);
    undo(e, doc);
    undo(e, doc);
    out.failed.undone = status(e, doc, bad).state;
    // saved and opened
    let path = folder.join(format!("{}.vola", kind.name()));
    call(e, "doc.save", json!({"doc": doc, "path": path}));
    if time {
        let ec = std::cell::RefCell::new(&mut *e);
        out.save.time = Some(timed(
            || {},
            || {
                call(&mut ec.borrow_mut(), "doc.save", json!({"doc": doc}));
            },
        ));
    }
    call(e, "doc.close", json!({"doc": doc}));
    if time {
        let opened: std::cell::RefCell<Option<DocId>> = std::cell::RefCell::new(None);
        let ec = std::cell::RefCell::new(&mut *e);
        out.open.time = Some(timed(
            || {
                if let Some(d) = opened.borrow_mut().take() {
                    call(&mut ec.borrow_mut(), "doc.close", json!({"doc": d}));
                }
            },
            || {
                let info = call(&mut ec.borrow_mut(), "doc.open", json!({"path": path}));
                *opened.borrow_mut() = serde_json::from_value(info["id"].clone()).ok();
            },
        ));
        if let Some(d) = opened.into_inner() {
            call(e, "doc.close", json!({"doc": d}));
        }
    }
    let info = call(e, "doc.open", json!({"path": path}));
    let opened: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    out.open.bodies = body_recs(e, opened);
    let cancel = Cancel::new();
    let again = e.docs.get_mut(&opened).unwrap().rebuild(&cancel);
    out.open.touched = Some((again.built.len() + again.failed.len()) as i64);
    out
}

/// The model alone: how many undo steps it keeps of 30, and a long
/// literal's value.
pub fn run_model() -> ModelRec {
    let mut m: cad_model::Model<Feature> = cad_model::Model::new();
    m.begin("Make").unwrap();
    let mut s = cad_features::Sketch::new(
        cad_features::Plane::of(cad_core::document::OriginPlane::Top.frame()),
        Value::Null,
    );
    s.tags = vec![];
    let sk = m.add("S", "S", Feature::Sketch(s), Some(0));
    let ext = m.add(
        "E",
        "E",
        Feature::Extrude(cad_features::Extrude::blind(sk, 5.0)),
        Some(1),
    );
    m.commit().unwrap();
    let before = m.undo_count();
    for k in 0..30 {
        m.begin(&format!("Step {k}")).unwrap();
        set_length(&mut m, ext, 6.0 + k as f64);
        m.commit().unwrap();
    }
    let text = format!("0.1{}1", "0".repeat(41));
    let vars = cad_model::Variables::default();
    ModelRec {
        undo_kept_of_30: m.undo_count() - before,
        long_literal: Literal {
            value: vars.evaluate(&text).unwrap_or(f64::NAN),
            text,
        },
    }
}

/// Each case of a generated part, timed.
pub fn speeds(kind: Kind) -> Vec<(String, Time)> {
    let scratch = Scratch::new("model-speed");
    let r = run_part(kind, scratch.path(), true);
    let steps = [
        ("change", r.change.time),
        ("undo", r.undo.time),
        ("redo", r.redo.time),
        ("delete", r.delete.time),
        ("save", r.save.time),
        ("open", r.open.time),
    ];
    let name = |what| format!("model/{}/{what}", kind.name());
    (steps.into_iter())
        .filter_map(|(what, t)| Some((name(what), t?)))
        .collect()
}
