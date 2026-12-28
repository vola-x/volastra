//! What a sketch takes from the part it is on: each case of
//! `cases/sketch_support.json` run through the engine's own handlers, as the
//! app drives them: a sketch's placement on faces of every kind, an underlay's
//! items, a sketch's state (its externals, its geometry, its freedom and
//! status, its links and which are missing, its card), a refusal; and a big
//! part's underlay. Picks are by geometry.

use crate::{Baseline, Time, cases, english};
use cad_core::ids::DocId;
use cad_engine::Engine;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// One record: what a step gave.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dof: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<(String, bool)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_geometry: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_constraints: Option<usize>,
    #[serde(skip)]
    pub time: Option<Time>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CaseRec {
    pub name: String,
    #[serde(default)]
    pub error: Option<String>,
    pub records: BTreeMap<String, Rec>,
}

/// A big part's underlay.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BigRec {
    pub bodies: usize,
    #[serde(skip)]
    pub first_ns: u64,
    #[serde(default)]
    pub items: Vec<Value>,
    #[serde(skip)]
    pub time: Option<Time>,
    #[serde(skip)]
    pub top_time: Option<Time>,
    /// Many sketches shown: how many, the underlay's items with them all
    /// shown, and its time.
    #[serde(default)]
    pub shown: usize,
    #[serde(default)]
    pub shown_items: Vec<Value>,
    #[serde(skip)]
    pub shown_time: Option<Time>,
}

/// How many sketches the big part's underlay is asked with all shown.
pub const SHOWN_SKETCHES: usize = 60;

/// The sketches shown over the big part: each a line and a circle, on Top
/// spread out over the part.
pub fn shown_sketch_ops(k: usize) -> Value {
    let (col, row) = ((k % 10) as f64, (k / 10) as f64);
    let (x, y) = (14.0 * col + 3.0, 11.0 * row + 2.0);
    json!([
        {"op": "add_geometry", "geometry": {"type": "line", "start": [x, y], "end": [x + 9.0, y + 4.0]}},
        {"op": "add_geometry", "geometry": {"type": "circle", "center": [x + 5.0, y + 2.0], "radius": 1.5}}
    ])
}

/// How many bodies the big part has.
pub const BIG_BODIES: usize = 290;

/// Every case's records, and the big part's underlay.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SketchSupport {
    pub cases: Vec<CaseRec>,
    pub big: BigRec,
}

impl Baseline for SketchSupport {
    const NAME: &'static str = "sketch_support";

    fn now() -> SketchSupport {
        let cases: Cases = cases("sketch_support");
        let (cases, big) = rayon::join(
            || {
                (cases.cases.par_iter())
                    .map(|c| run_case(c, false))
                    .collect()
            },
            || run_big(BIG_BODIES, false).expect("the big part builds").0,
        );
        SketchSupport { cases, big }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Case {
    pub name: String,
    pub steps: Vec<Value>,
}

#[derive(Deserialize)]
pub struct Cases {
    pub cases: Vec<Case>,
}

/// A case's part on the engine, and the names its steps gave.
pub struct Run {
    pub engine: Engine,
    pub doc: DocId,
    pub names: BTreeMap<String, String>,
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn v3(v: &Value) -> [f64; 3] {
    [f(&v[0]), f(&v[1]), f(&v[2])]
}

impl Run {
    pub fn new() -> Run {
        Run::with(Engine::new(0))
    }

    /// A run to time: no result built before taken back from the engine's
    /// cache, so a
    /// request timed again builds what it builds the first time.
    pub fn timed() -> Run {
        Run::with(Engine::with_options(
            0,
            cad_engine::Options {
                results_kept: 0,
                ..cad_engine::Options::from_env()
            },
        ))
    }

    fn with(mut engine: Engine) -> Run {
        let info = engine
            .handle("doc.new", json!({"label": "Part", "part": true}))
            .expect("a new part")
            .0;
        let doc = serde_json::from_value(info["id"].clone()).expect("its id");
        Run {
            engine,
            doc,
            names: BTreeMap::new(),
        }
    }

    pub fn call(&mut self, method: &str, mut params: Value) -> Result<Value, String> {
        params["doc"] = json!(self.doc);
        self.engine
            .handle(method, params)
            .map(|(v, _)| v)
            .map_err(|e| e.message)
    }

    /// `{object, element}` for a pick by geometry, on the part at the bar.
    pub fn pick(&mut self, p: &Value) -> Result<Value, String> {
        let d = &self.engine.docs[&self.doc];
        let bodies = d.bodies_at_bar().unwrap_or_default();
        let mut n = [0usize; 3];
        if let Some(at) = p.get("face") {
            let (at, normal) = (v3(at), v3(&p["normal"]));
            for b in bodies.iter() {
                for (k, face) in b.shape.topology.faces.iter().enumerate() {
                    // the normal as the face reads it or the other way: a
                    // mirrored or chamfered body's flat faces read inward, and a point of a face on the
                    // part's skin picks one face either way
                    let same = (0..3).all(|i| (face.direction[i] - normal[i]).abs() <= 1e-6);
                    let opposite = (0..3).all(|i| (face.direction[i] + normal[i]).abs() <= 1e-6);
                    if face.surface != 0 || !(same || opposite) {
                        continue;
                    }
                    let shape = b
                        .shape
                        .shape
                        .sub_shape(cad_occt::Kind::Face, k as u32 + 1)
                        .map_err(|e| e.to_string())?;
                    let gap = shape
                        .distances_of(&[at])
                        .map_err(|e| e.to_string())?
                        .first()
                        .copied()
                        .unwrap_or(f64::MAX);
                    if gap < 1e-6 {
                        return Ok(
                            json!({"object": "Part", "element": format!("Face{}", n[2] + k + 1)}),
                        );
                    }
                }
                n[2] += b.shape.faces.len();
            }
            return Err(format!("no face at {p}"));
        }
        if let Some(at) = p.get("edge") {
            let at = v3(at);
            for b in bodies.iter() {
                for k in 0..b.shape.edges.len() {
                    let shape = b
                        .shape
                        .shape
                        .sub_shape(cad_occt::Kind::Edge, k as u32 + 1)
                        .map_err(|e| e.to_string())?;
                    let gap = shape
                        .distances_of(&[at])
                        .map_err(|e| e.to_string())?
                        .first()
                        .copied()
                        .unwrap_or(f64::MAX);
                    if gap < 1e-6 {
                        return Ok(
                            json!({"object": "Part", "element": format!("Edge{}", n[1] + k + 1)}),
                        );
                    }
                }
                n[1] += b.shape.edges.len();
            }
            return Err(format!("no edge at {p}"));
        }
        if let Some(at) = p.get("vertex") {
            let at = v3(at);
            for b in bodies.iter() {
                for (k, q) in b.shape.topology.vertices.iter().enumerate() {
                    if (0..3).all(|i| (q[i] - at[i]).abs() < 1e-6) {
                        return Ok(
                            json!({"object": "Part", "element": format!("Vertex{}", n[0] + k + 1)}),
                        );
                    }
                }
                n[0] += b.shape.vertices.len();
            }
            return Err(format!("no vertex at {p}"));
        }
        if let Some(c) = p.get("curve").and_then(Value::as_str) {
            return Ok(json!({"object": self.names[c], "element": format!("Geo{}", p["geo"])}));
        }
        if let Some(b) = p.get("body").and_then(Value::as_str) {
            let feature = self.names[b].clone();
            let tree = self.call("doc.tree", json!({}))?;
            for body in tree["part"]["bodies"].as_array().into_iter().flatten() {
                if body["name"] == feature.as_str() || body["id"] == feature.as_str() {
                    return Ok(json!({"object": body["name"], "element": ""}));
                }
            }
            return Err(format!("no body made by {feature}"));
        }
        if p.get("part").is_some() {
            return Ok(json!({"object": "Part", "element": ""}));
        }
        Err(format!("no such pick {p}"))
    }

    fn support(&mut self, step: &Value) -> Result<Value, String> {
        if let Some(on) = step.get("on") {
            let r = self.pick(on)?;
            return Ok(json!({"on": "face", "object": r["object"], "element": r["element"]}));
        }
        Ok(json!({"on": "base_plane", "plane": step["plane"]}))
    }
}

impl Default for Run {
    fn default() -> Self {
        Run::new()
    }
}

/// The add_geometry ops a sketch step draws.
pub fn geometry_ops(step: &Value) -> Vec<Value> {
    let mut ops = vec![];
    let mut add = |g: Value, construction: bool| {
        ops.push(json!({"op": "add_geometry", "geometry": g, "construction": construction}))
    };
    let pts: Vec<Value> = step["lines"].as_array().cloned().unwrap_or_default();
    for i in 0..pts.len() {
        add(
            json!({"type": "line", "start": pts[i], "end": pts[(i + 1) % pts.len()]}),
            false,
        );
    }
    for s in step["segments"].as_array().into_iter().flatten() {
        add(json!({"type": "line", "start": s[0], "end": s[1]}), false);
    }
    for c in step["circles"].as_array().into_iter().flatten() {
        add(
            json!({"type": "circle", "center": c[0], "radius": c[1]}),
            false,
        );
    }
    for c in step["construction_circles"]
        .as_array()
        .into_iter()
        .flatten()
    {
        add(
            json!({"type": "circle", "center": c[0], "radius": c[1]}),
            true,
        );
    }
    for a in step["arcs"].as_array().into_iter().flatten() {
        add(
            json!({"type": "arc", "center": a[0], "radius": a[1], "start_angle": a[2], "end_angle": a[3]}),
            false,
        );
    }
    for poles in step["splines"].as_array().into_iter().flatten() {
        let n = poles.as_array().map_or(0, Vec::len);
        add(
            json!({"type": "b_spline", "poles": poles, "weights": vec![1.0; n], "knots": [0.0, 1.0],
                   "multiplicities": [n, n], "degree": n - 1, "periodic": false}),
            false,
        );
    }
    for at in step["points"].as_array().into_iter().flatten() {
        add(json!({"type": "point", "at": at}), false);
    }
    for e in step["ellipses"].as_array().into_iter().flatten() {
        add(
            json!({"type": "ellipse", "center": e[0], "major_radius": e[1], "minor_radius": e[2], "angle": e[3]}),
            false,
        );
    }
    ops
}

fn placement_of(p: &Value) -> Value {
    json!({"origin": p["origin"], "x_axis": p["x_axis"], "y_axis": p["y_axis"], "normal": p["normal"]})
}

fn state_record(run: &mut Run, sketch: &str) -> Result<Rec, String> {
    let got = run.call("sketch.get", json!({"sketch": sketch}))?;
    let s = &got["state"];
    let tree = run.call("doc.tree", json!({}))?;
    let card = &tree["objects"][sketch]["status"];
    Ok(Rec {
        external: Some(
            s["external"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| e["geometry"].clone())
                .collect(),
        ),
        geometry: Some(
            s["geometry"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| json!({"geometry": g["geometry"], "construction": g["construction"]}))
                .collect(),
        ),
        dof: s["solve"]["dof"].as_i64(),
        status: s["solve"]["status"].as_str().map(str::to_owned),
        links: Some(
            s["external_links"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| {
                    (
                        l["mode"].as_str().unwrap_or("projection").to_owned(),
                        l["missing"].as_bool().unwrap_or(false),
                    )
                })
                .collect(),
        ),
        card: Some(
            json!({"state": card["state"], "summary": english(&card["summary"]), "message": english(&card["message"])}),
        ),
        placement: Some(placement_of(&got["placement"])),
        ..Rec::default()
    })
}

fn resolve_ops(run: &mut Run, ops: &[Value]) -> Result<Vec<Value>, String> {
    ops.iter()
        .map(|op| {
            let mut op = op.clone();
            if let Some(p) = op.as_object_mut().and_then(|o| o.remove("pick")) {
                let r = run.pick(&p)?;
                op["object"] = r["object"].clone();
                op["element"] = r["element"].clone();
            }
            Ok(op)
        })
        .collect()
}

/// A step's request timed: inside a transaction the
/// app's way, taken back after each run.
fn timed_in_transaction(run: &mut Run, method: &str, params: Value) -> Time {
    let doc = run.doc;
    let engine = std::cell::RefCell::new(&mut run.engine);
    crate::timed_with(
        || {
            let _ = engine.borrow_mut().handle(
                "doc.transaction_begin",
                json!({"doc": doc, "name": "Timed"}),
            );
        },
        || {
            let _ = engine.borrow_mut().handle(method, params.clone());
        },
        || {
            let _ = engine
                .borrow_mut()
                .handle("doc.transaction_abort", json!({"doc": doc}));
        },
    )
}

/// Runs one step on the engine; what it records into `rec`. With `time`,
/// times what the case says is timed.
pub fn run_step(
    run: &mut Run,
    step: &Value,
    rec: &mut BTreeMap<String, Rec>,
    time: bool,
) -> Result<(), String> {
    let label = step["record"].as_str().map(str::to_owned);
    let name = |k: &str| step[k].as_str().map(str::to_owned);
    if let Some(sketch) = name("sketch") {
        let support = run.support(step)?;
        let made = run.call("sketch.create", json!({"support": support}))?;
        let made = made["sketch"].as_str().unwrap_or_default().to_owned();
        run.names.insert(sketch, made.clone());
        let ops = geometry_ops(step);
        if !ops.is_empty() {
            run.call(
                "sketch.apply",
                json!({"sketch": made, "name": "Draw", "ops": ops}),
            )?;
        }
        return Ok(());
    }
    if let Some(feature) = name("extrude").or_else(|| name("update_extrude")) {
        // Extrude's call: a blind or mid-plane end
        // its distance, any other the way only (10 along the normal)
        let end = step["end"].as_str().unwrap_or("blind");
        let distance = if matches!(end, "blind" | "mid_plane") {
            step["length"].clone()
        } else {
            json!(10.0)
        };
        let profile = run.names[step["profile"].as_str().unwrap_or_default()].clone();
        let mut call = json!({"tool": "feature.extrude", "version": 1,
            "inputs": {"profile": [{"object": profile}]}, "params": {"distance": distance},
            "options": {"end": end, "merge": step["merge"].as_bool().unwrap_or(false)}});
        // Auto is no choice: the operation said only when it is one
        if let Some(op @ ("add" | "cut")) = step["op"].as_str().or(Some("add")) {
            call["options"]["operation"] = json!(op);
        }
        let r = if step.get("extrude").is_some() {
            let r = run.call("feature.create", json!({"call": call}))?;
            run.names.insert(
                feature,
                r["feature"].as_str().unwrap_or_default().to_owned(),
            );
            r
        } else {
            let f = run.names[&feature].clone();
            if let (true, Some(t)) = (time, step["time"].as_str()) {
                let took = timed_in_transaction(
                    run,
                    "feature.update",
                    json!({"doc": run.doc, "feature": f, "call": call}),
                );
                rec.entry(t.to_owned()).or_default().time = Some(took);
            }
            run.call("feature.update", json!({"feature": f, "call": call}))?
        };
        if r["recompute"]["ok"] != true {
            return Err(format!("{step}: {}", r["recompute"]["failures"]));
        }
        return Ok(());
    }
    if let Some(feature) = name("revolve") {
        let profile = run.names[step["profile"].as_str().unwrap_or_default()].clone();
        let call = json!({"tool": "feature.revolve", "version": 1,
            "inputs": {"profile": [{"object": profile}],
                       "axis": [{"object": step["axis"], "element": ""}]},
            "params": {"angle": step["angle"]},
            "options": {"operation": "add", "merge": false}});
        let r = run.call("feature.create", json!({"call": call}))?;
        run.names.insert(
            feature,
            r["feature"].as_str().unwrap_or_default().to_owned(),
        );
        return Ok(());
    }
    if let Some(feature) = name("fillet") {
        let edges = step["edges"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| run.pick(&json!({"edge": p})))
            .collect::<Result<Vec<_>, _>>()?;
        let r = run.call(
            "feature.create",
            json!({"call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": step["radius"]}, "options": {"type": "fillet"}}}),
        )?;
        run.names.insert(
            feature,
            r["feature"].as_str().unwrap_or_default().to_owned(),
        );
        return Ok(());
    }
    if let Some(feature) = name("chamfer") {
        let edges = step["edges"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| run.pick(&json!({"edge": p})))
            .collect::<Result<Vec<_>, _>>()?;
        let r = run.call(
            "feature.create",
            json!({"call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"size": step["size"]}, "options": {"type": "chamfer"}}}),
        )?;
        if r["recompute"]["ok"] != true {
            return Err(format!("{step}: {}", r["recompute"]["failures"]));
        }
        run.names.insert(
            feature,
            r["feature"].as_str().unwrap_or_default().to_owned(),
        );
        return Ok(());
    }
    if let Some(feature) = name("mirror") {
        let bodies: Vec<String> = step["of"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|n| run.names[n].clone())
            .collect();
        let r = run.call(
            "feature.create",
            json!({"call": {"tool": "feature.mirror", "version": 1,
                   "inputs": {"bodies": bodies.iter().map(|b| json!({"object": b})).collect::<Vec<_>>(),
                              "plane": [{"object": step["plane"], "element": ""}]},
                   "options": {"of": "bodies", "merge": step["merge"].as_bool().unwrap_or(false)}}}),
        )?;
        if r["recompute"]["ok"] != true {
            return Err(format!("{step}: {}", r["recompute"]["failures"]));
        }
        run.names.insert(
            feature,
            r["feature"].as_str().unwrap_or_default().to_owned(),
        );
        return Ok(());
    }
    if step.get("undo").is_some() || step.get("redo").is_some() {
        let (method, n) = if step.get("undo").is_some() {
            ("doc.undo", step["undo"].as_u64().unwrap_or(1))
        } else {
            ("doc.redo", step["redo"].as_u64().unwrap_or(1))
        };
        for _ in 0..n {
            run.call(method, json!({}))?;
        }
        return Ok(());
    }
    if let Some(sketch) = name("set_geometry") {
        // in a sketch session, as the app edits a sketch
        let s = run.names[&sketch].clone();
        run.call("doc.transaction_begin", json!({"name": "Edit Sketch"}))?;
        run.call(
            "sketch.apply",
            json!({"sketch": s, "name": "Move", "ops": [{"op": "set_geometry", "geo": step["geo"], "geometry": step["geometry"]}]}),
        )?;
        run.call("doc.transaction_commit", json!({}))?;
        return Ok(());
    }
    if let Some(object) = name("delete") {
        let o = run.names[&object].clone();
        run.call("object.delete", json!({"object": o}))?;
        return Ok(());
    }
    if let Some(feature) = name("move") {
        let f = run.names[&feature].clone();
        let after = step["after"].as_str().map(|a| run.names[a].clone());
        match (
            run.call("feature.move", json!({"feature": f, "after": after})),
            label,
        ) {
            (Ok(_), Some(label)) => {
                rec.insert(label, Rec::default());
            }
            (Err(why), Some(label)) => {
                rec.insert(
                    label,
                    Rec {
                        refused: Some(why),
                        ..Rec::default()
                    },
                );
            }
            (r, None) => {
                r?;
            }
        }
        return Ok(());
    }
    if let Some(sketch) = name("open") {
        // a face that cannot be had is a record, where the step says so
        let support = match run.support(step) {
            Ok(s) => s,
            Err(why) if step["refusable"] == true => {
                rec.insert(
                    label.unwrap_or_default(),
                    Rec {
                        refused: Some(why),
                        ..Rec::default()
                    },
                );
                return Ok(());
            }
            Err(why) => return Err(why),
        };
        let made = match run.call("sketch.create", json!({"support": support})) {
            Ok(m) => m,
            Err(why) if step["refusable"] == true => {
                rec.insert(
                    label.unwrap_or_default(),
                    Rec {
                        refused: Some(why),
                        ..Rec::default()
                    },
                );
                return Ok(());
            }
            Err(why) => return Err(why),
        };
        run.names.insert(
            sketch,
            made["sketch"].as_str().unwrap_or_default().to_owned(),
        );
        if let Some(label) = label {
            let mut r = Rec {
                placement: Some(placement_of(&made["placement"])),
                ..Rec::default()
            };
            if time && step["time"] == true {
                r.time = Some(timed_in_transaction(
                    run,
                    "sketch.create",
                    json!({"doc": run.doc, "support": support}),
                ));
            }
            rec.insert(label, r);
        }
        return Ok(());
    }
    if let Some(sketch) = name("set_support") {
        let s = run.names[&sketch].clone();
        let support = run.support(step)?;
        let took = (time && step["time"] == true).then(|| {
            timed_in_transaction(
                run,
                "sketch.set_support",
                json!({"doc": run.doc, "sketch": s, "support": support}),
            )
        });
        let r = match run.call(
            "sketch.set_support",
            json!({"sketch": s, "support": support}),
        ) {
            Ok(r) => Rec {
                placement: Some(placement_of(&r["placement"])),
                time: took,
                ..Rec::default()
            },
            Err(why) => Rec {
                refused: Some(why),
                ..Rec::default()
            },
        };
        rec.insert(label.unwrap_or_default(), r);
        return Ok(());
    }
    if let Some(sketch) = name("placement_of") {
        let s = run.names[&sketch].clone();
        let got = run.call("sketch.get", json!({"sketch": s}))?;
        rec.insert(
            label.unwrap_or_default(),
            Rec {
                placement: Some(placement_of(&got["placement"])),
                ..Rec::default()
            },
        );
        return Ok(());
    }
    if let Some(sketch) = name("state_of") {
        let s = run.names[&sketch].clone();
        let r = state_record(run, &s)?;
        rec.insert(label.unwrap_or_default(), r);
        return Ok(());
    }
    if let Some(sketch) = name("underlay_of") {
        let s = run.names[&sketch].clone();
        let mut params = json!({"sketch": s});
        if let Some(shown) = step["sketches"].as_array() {
            params["sketches"] = json!(
                shown
                    .iter()
                    .map(|n| run.names[n.as_str().unwrap_or_default()].clone())
                    .collect::<Vec<_>>()
            );
        }
        let items = run.call("sketch.underlay", params.clone())?;
        let mut r = Rec {
            items: Some(
                items["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|i| json!({"geometry": i["geometry"], "in_plane": i["in_plane"]}))
                    .collect(),
            ),
            ..Rec::default()
        };
        if time && step["time"] != false {
            let doc = run.doc;
            let engine = std::cell::RefCell::new(&mut run.engine);
            params["doc"] = json!(doc);
            r.time = Some(crate::timed(
                || {},
                || {
                    let _ = engine
                        .borrow_mut()
                        .handle("sketch.underlay", params.clone());
                },
            ));
        }
        rec.insert(label.unwrap_or_default(), r);
        return Ok(());
    }
    if let Some(sketch) = name("apply") {
        let s = run.names[&sketch].clone();
        let ops = resolve_ops(run, step["ops"].as_array().map_or(&[][..], Vec::as_slice))?;
        let took = (time && step["time"] == true && label.is_some()).then(|| {
            timed_in_transaction(
                run,
                "sketch.apply",
                json!({"doc": run.doc, "sketch": s, "name": "Apply", "ops": ops}),
            )
        });
        // in a sketch session, as the app edits a sketch
        run.call("doc.transaction_begin", json!({"name": "Edit Sketch"}))?;
        let r = match run.call(
            "sketch.apply",
            json!({"sketch": s, "name": "Apply", "ops": ops}),
        ) {
            Ok(r) => {
                run.call("doc.transaction_commit", json!({}))?;
                r
            }
            Err(why) => {
                run.call("doc.transaction_abort", json!({}))?;
                if let Some(label) = label {
                    rec.insert(
                        label,
                        Rec {
                            refused: Some(why),
                            ..Rec::default()
                        },
                    );
                    return Ok(());
                }
                return Err(why);
            }
        };
        if let Some(label) = label {
            let mut out = state_record(run, &s)?;
            out.new_geometry = r["new_geometry"].as_array().map(Vec::len);
            out.new_constraints = r["new_constraints"].as_array().map(Vec::len);
            out.time = took;
            rec.insert(label, out);
        }
        return Ok(());
    }
    Err(format!("no such step {step}"))
}

/// A case on the engine: its records, or where it failed.
pub fn run_case(case: &Case, time: bool) -> CaseRec {
    let mut run = if time { Run::timed() } else { Run::new() };
    let mut records = BTreeMap::new();
    let mut error = None;
    for step in &case.steps {
        if let Err(e) = run_step(&mut run, step, &mut records, time) {
            error = Some(e);
            break;
        }
    }
    CaseRec {
        name: case.name.clone(),
        error,
        records,
    }
}

/// The big part built: its underlay from a sketch on Top after
/// it, and from one on the first box's top; their items and, with `time`,
/// their times (the first asked, and the median of the rest).
pub fn run_big(bodies: usize, time: bool) -> Result<(BigRec, Vec<Value>), String> {
    let mut run = if time { Run::timed() } else { Run::new() };
    let mut rec = BTreeMap::new();
    let big_box = |k: usize| {
        let (col, row) = ((k % 20) as f64, (k / 20) as f64);
        (
            15.0 * col,
            12.0 * row,
            10.0 + (k % 3) as f64,
            8.0,
            3.0 + (k % 5) as f64,
        )
    };
    for k in 0..bodies {
        let (x, y, w, h, length) = big_box(k);
        run_step(
            &mut run,
            &json!({"sketch": format!("s{k}"), "plane": "XY", "lines": [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]}),
            &mut rec,
            false,
        )?;
        run_step(
            &mut run,
            &json!({"extrude": format!("e{k}"), "profile": format!("s{k}"), "length": length}),
            &mut rec,
            false,
        )?;
        if k % 10 == 0 {
            run_step(
                &mut run,
                &json!({"fillet": format!("f{k}"), "edges": [[x + w, y, length / 2.0]], "radius": 1.0}),
                &mut rec,
                false,
            )?;
        }
    }
    let made = run.call(
        "sketch.create",
        json!({"support": {"on": "base_plane", "plane": "XY"}}),
    )?;
    let sketch = made["sketch"].as_str().unwrap_or_default().to_owned();
    let params = json!({"doc": run.doc, "sketch": sketch, "sketches": []});
    let t0 = std::time::Instant::now();
    let items = run.call("sketch.underlay", params.clone())?;
    let first_ns = t0.elapsed().as_nanos() as u64;
    let top = run.pick(&json!({"face": [5.0, 4.0, 3.0], "normal": [0.0, 0.0, 1.0]}))?;
    let on_top = run.call(
        "sketch.create",
        json!({"support": {"on": "face", "object": top["object"], "element": top["element"]}}),
    )?;
    let top_params = json!({"doc": run.doc, "sketch": on_top["sketch"], "sketches": []});
    let top_items = run.call("sketch.underlay", top_params.clone())?;
    // many sketches shown: sixty of a line and a circle each, then the
    // underlay of another sketch with them all shown
    let mut names = vec![];
    for k in 0..SHOWN_SKETCHES {
        let made = run.call(
            "sketch.create",
            json!({"support": {"on": "base_plane", "plane": "XY"}}),
        )?;
        let name = made["sketch"].as_str().unwrap_or_default().to_owned();
        run.call(
            "sketch.apply",
            json!({"sketch": name, "name": "Draw", "ops": shown_sketch_ops(k)}),
        )?;
        names.push(name);
    }
    let target = run.call(
        "sketch.create",
        json!({"support": {"on": "base_plane", "plane": "XY"}}),
    )?;
    let shown_params = json!({"doc": run.doc, "sketch": target["sketch"], "sketches": names});
    let shown_items = run.call("sketch.underlay", shown_params.clone())?;
    let mut out = BigRec {
        bodies,
        first_ns,
        shown: SHOWN_SKETCHES,
        shown_items: shown_items["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| json!({"geometry": i["geometry"], "in_plane": i["in_plane"]}))
            .collect(),
        items: items["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| json!({"geometry": i["geometry"], "in_plane": i["in_plane"]}))
            .collect(),
        ..BigRec::default()
    };
    if time {
        let engine = std::cell::RefCell::new(&mut run.engine);
        out.time = Some(crate::timed(
            || {},
            || {
                let _ = engine
                    .borrow_mut()
                    .handle("sketch.underlay", params.clone());
            },
        ));
        out.top_time = Some(crate::timed(
            || {},
            || {
                let _ = engine
                    .borrow_mut()
                    .handle("sketch.underlay", top_params.clone());
            },
        ));
        out.shown_time = Some(crate::timed(
            || {},
            || {
                let _ = engine
                    .borrow_mut()
                    .handle("sketch.underlay", shown_params.clone());
            },
        ));
    }
    Ok((
        out,
        top_items["items"].as_array().cloned().unwrap_or_default(),
    ))
}

/// Every request a case says is timed, and the big part's underlays.
pub fn speeds() -> Vec<(String, Time)> {
    let cases: Cases = cases("sketch_support");
    let mut out: Vec<(String, Time)> = (cases.cases.iter())
        .filter(|c| c.steps.iter().any(|s| s.get("time").is_some()))
        .flat_map(|c| {
            let records = run_case(c, true).records;
            (records.into_iter())
                .filter_map(|(label, r)| {
                    Some((format!("sketch_support/{}/{label}", c.name), r.time?))
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let (big, _) = run_big(BIG_BODIES, true).expect("the big part builds");
    let of = |what: &str, t: Option<Time>| Some((format!("sketch_support/big/{what}"), t?));
    out.extend(of("underlay, first", Some(Time::of(vec![big.first_ns]))));
    out.extend(of("underlay", big.time));
    out.extend(of("underlay on a face", big.top_time));
    out.extend(of("underlay with sketches shown", big.shown_time));
    out
}
