//! Reference geometry: each case of `cases/refgeom.json` run through the
//! engine's own handlers. Of a plane, an axis or a point: its frame, what the
//! tree lists for it, its card, what `feature.create` and `feature.get` answer,
//! a refusal's words, a sketch's placement on it, the part's shape after a
//! feature placed by one. The steps that build the part are
//! [`crate::sketch_support::run_step`]'s; picks are by geometry.

use crate::sketch_support::{self as ss, Run};
use crate::{Baseline, Time, cases, english};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A card as the tree shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

/// One record: what a step gave.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rec {
    /// A plane's, axis's or point's placement: origin, x, y, z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<[[f64; 3]; 4]>,
    /// What the tree lists for it (`frame`, `origin` and `direction`, or
    /// `at`); none when it is not listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Card>,
    /// Whether the request's rebuild failed nothing (anything, not only
    /// what the step made: never compared).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    /// The rebuild's failures of what the step made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failures: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// `feature.get`'s kind, method, value, how many references and lost
    /// ones, anchor and axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub get: Option<Value>,
    /// A sketch's placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<Value>,
    /// The part's solids at the bar: how many, their volume, centre and
    /// box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Value>,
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

/// Every case's records.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RefGeom {
    pub cases: Vec<CaseRec>,
}

impl Baseline for RefGeom {
    const NAME: &'static str = "refgeom";
    const TOLERANCE: f64 = 1e-9;

    fn now() -> RefGeom {
        let cases: ss::Cases = cases("refgeom");
        RefGeom {
            cases: (cases.cases.par_iter())
                .map(|c| run_case(c, false))
                .collect(),
        }
    }
}

fn v3(v: &Value) -> [f64; 3] {
    let f = |x: &Value| x.as_f64().unwrap_or(f64::NAN);
    [f(&v[0]), f(&v[1]), f(&v[2])]
}

/// `{object, element}` for a reference: the sketch-support harness's picks
/// by geometry, and the part's own objects, a made plane, axis or point, a
/// sketch's point, any face through a point (a curved one too).
pub fn pick(run: &mut Run, p: &Value) -> Result<Value, String> {
    if let Some(o) = p.get("object").and_then(Value::as_str) {
        return Ok(json!({"object": o, "element": ""}));
    }
    if let Some(d) = p.get("datum").and_then(Value::as_str) {
        return Ok(json!({"object": run.names[d], "element": ""}));
    }
    for (key, prefix) in [("start", "Start"), ("end", "End")] {
        if let Some(s) = p.get(key).and_then(Value::as_str) {
            return Ok(json!({"object": run.names[s], "element": format!("{prefix}{}", p["geo"])}));
        }
    }
    if let Some(at) = p.get("surface") {
        let at = v3(at);
        let d = &run.engine.docs[&run.doc];
        let bodies = d.bodies_at_bar().unwrap_or_default();
        let mut n = 0;
        for b in bodies.iter() {
            for k in 0..b.shape.faces.len() {
                let face = b
                    .shape
                    .shape
                    .sub_shape(cad_occt::Kind::Face, k as u32 + 1)
                    .map_err(|e| e.to_string())?;
                let gap = face
                    .distances_of(&[at])
                    .map_err(|e| e.to_string())?
                    .first()
                    .copied()
                    .unwrap_or(f64::MAX);
                if gap < 1e-6 {
                    return Ok(json!({"object": "Part", "element": format!("Face{}", n + k + 1)}));
                }
            }
            n += b.shape.faces.len();
        }
        return Err(format!("no face at {p}"));
    }
    run.pick(p)
}

/// A call with its picks made names: `{"pick": ...}` a reference,
/// `{"name_of": ...}` its object's name alone, `{"name": ...}` a step's
/// object.
fn resolve(run: &mut Run, v: &Value) -> Result<Value, String> {
    Ok(match v {
        Value::Object(m) if m.len() == 1 && m.contains_key("pick") => pick(run, &m["pick"])?,
        Value::Object(m) if m.len() == 1 && m.contains_key("name_of") => {
            pick(run, &m["name_of"])?["object"].clone()
        }
        Value::Object(m) if m.len() == 1 && m.contains_key("name") => {
            json!(run.names[m["name"].as_str().unwrap_or_default()])
        }
        Value::Object(m) => {
            let mut out = serde_json::Map::new();
            for (k, x) in m {
                out.insert(k.clone(), resolve(run, x)?);
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|x| resolve(run, x))
                .collect::<Result<_, _>>()?,
        ),
        other => other.clone(),
    })
}

/// A datum step as its tool's call: the method its
/// option, the references picked into the input the method reads, a
/// plane's value its offset or angle.
fn call_of(run: &mut Run, step: &Value) -> Result<Value, String> {
    let refs = step["refs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| pick(run, r))
        .collect::<Result<Vec<_>, _>>()?;
    let kind = step["kind"].as_str().unwrap_or_default();
    let method = step["method"].as_str().unwrap_or_default();
    let input = match (kind, method) {
        ("plane", _) => "refs",
        ("axis", "line") => "line",
        ("axis", "two_planes") => "planes",
        ("axis", "cylinder") => "round",
        ("axis", _) => "points",
        (_, "vertex") => "vertex",
        (_, "arc_centre") => "arc",
        _ => "face",
    };
    let mut call = json!({"tool": format!("feature.{kind}"), "version": 1,
        "inputs": {input: refs}, "params": {},
        "options": {format!("{kind}_method"): method}});
    let value = step["value"].as_f64().unwrap_or(0.0);
    match (kind, method) {
        ("plane", "offset") => call["params"]["offset"] = json!(value),
        ("plane", "angle") => call["params"]["angle"] = json!(value),
        _ => {}
    }
    Ok(call)
}

fn card_of(tree: &Value, name: &str) -> Card {
    let s = &tree["objects"][name]["status"];
    Card {
        state: english(&s["state"]),
        summary: english(&s["summary"]),
        message: english(&s["message"]),
    }
}

/// What the tree lists for a made plane, axis or point, and its card.
fn listed(run: &mut Run, name: &str) -> Result<(Option<Value>, Card), String> {
    let tree = run.call("doc.tree", json!({}))?;
    let part = &tree["part"];
    let mut entry = None;
    for key in ["planes", "axes", "points"] {
        for x in part[key].as_array().into_iter().flatten() {
            if x["name"] == name {
                let mut e = serde_json::Map::new();
                for k in ["frame", "origin", "direction", "at"] {
                    if let Some(v) = x.get(k) {
                        e.insert(k.into(), v.clone());
                    }
                }
                entry = Some(Value::Object(e));
            }
        }
    }
    Ok((entry, card_of(&tree, name)))
}

/// Where the engine has datum `name`: its build's frame, or its last good
/// one .
fn frame_of(run: &Run, name: &str) -> Option<[[f64; 3]; 4]> {
    let d = &run.engine.docs[&run.doc];
    let id = d.model.doc.by_name(name)?.id;
    let p = d.results.last_good(id)?.datum()?.frame;
    Some([p.origin, p.x, p.y, p.z])
}

fn datum_record(run: &mut Run, name: &str) -> Result<Rec, String> {
    let (listed, card) = listed(run, name)?;
    Ok(Rec {
        frame: frame_of(run, name),
        listed,
        card: Some(card),
        ..Rec::default()
    })
}

fn failures_of(r: &Value, name: &str) -> Vec<String> {
    r["recompute"]["failures"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["object"] == name)
        .map(|f| f["message"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The part's solids at the bar: how many, their volume, centre and box.
fn shape_record(run: &Run) -> Value {
    let d = &run.engine.docs[&run.doc];
    let Some(bodies) = d.bodies_at_bar() else {
        return json!({"solids": 0});
    };
    let (mut volume, mut moment) = (0.0, [0.0; 3]);
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut solids = 0;
    for b in bodies.iter() {
        solids += b.shape.topology.solids as usize;
        let Ok(m) = b.shape.shape.mass_properties() else {
            continue;
        };
        volume += m.volume;
        for k in 0..3 {
            moment[k] += m.volume * m.centre[k];
            low[k] = low[k].min(m.low[k]);
            high[k] = high[k].max(m.high[k]);
        }
    }
    if solids == 0 {
        return json!({"solids": 0});
    }
    json!({"solids": solids, "volume": volume, "centre": moment.map(|x| x / volume),
           "low": low, "high": high})
}

/// A plane Parallel Through a Point as one saved before its axes changed: one made
/// now has the axes of the plane it is parallel to
/// (`cad_features::attach::ParallelAxes`), and what was made before must stay as it
/// is, which these cases hold.
fn axes_as_made_before(run: &mut Run, name: &str) {
    let Some(d) = run.engine.docs.get_mut(&run.doc) else {
        return;
    };
    let Some(id) = d.model.doc.by_name(name).map(|o| o.id) else {
        return;
    };
    let _ = d.model.outside(|m| {
        m.set(id, |o| {
            if let cad_features::Feature::Datum(x) = &mut o.data {
                x.axes = None;
            }
        })
    });
    d.rebuild(&cad_occt::Cancel::new());
}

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
    let refusable = step["refusable"] == true;
    if step.get("datum").is_some() || step.get("update_datum").is_some() {
        let call = call_of(run, step)?;
        let timing = time && step["time"] == true;
        let (method, params) = match name("datum") {
            Some(_) => ("feature.create", json!({"doc": run.doc, "call": call})),
            None => {
                let f = run.names[&name("update_datum").unwrap_or_default()].clone();
                (
                    "feature.update",
                    json!({"doc": run.doc, "feature": f, "call": call}),
                )
            }
        };
        let took = timing.then(|| timed_in_transaction(run, method, params.clone()));
        let r = match run.call(method, params) {
            Ok(r) => r,
            Err(why) if refusable && label.is_some() => {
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
        let made = r["feature"].as_str().unwrap_or_default().to_owned();
        if let Some(n) = name("datum") {
            run.names.insert(n, made.clone());
        }
        if step["method"] == "parallel_through" {
            axes_as_made_before(run, &made);
        }
        if let Some(label) = label {
            let mut out = datum_record(run, &made)?;
            out.ok = r["recompute"]["ok"].as_bool();
            out.failures = Some(failures_of(&r, &made));
            if !r["anchor"].is_null() {
                out.anchor = Some(v3(&r["anchor"]));
            }
            if !r["axis"].is_null() {
                out.axis = Some(v3(&r["axis"]));
            }
            out.time = took;
            rec.insert(label, out);
        }
        return Ok(());
    }
    if let Some(n) = name("edit_extrude") {
        let profile = run.names[step["profile"].as_str().unwrap_or_default()].clone();
        let call = json!({"tool": "feature.extrude", "version": 1,
            "inputs": {"profile": [{"object": profile}]}, "params": {"distance": step["length"]},
            "options": {"end": "blind", "operation": "add", "merge": false}});
        let f = run.names[&n].clone();
        let r = run.call("feature.update", json!({"feature": f, "call": call}))?;
        if let Some(label) = label {
            let mut failures: Vec<String> = r["recompute"]["failures"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| f["message"].as_str().unwrap_or_default().to_owned())
                .collect();
            failures.sort();
            rec.insert(
                label,
                Rec {
                    ok: r["recompute"]["ok"].as_bool(),
                    failures: Some(failures),
                    ..Rec::default()
                },
            );
        }
        return Ok(());
    }
    if let Some(s) = name("edit_sketch") {
        let sketch = run.names[&s].clone();
        let ops = step["ops"].clone();
        run.call("doc.transaction_begin", json!({"name": "Edit Sketch"}))?;
        run.call(
            "sketch.apply",
            json!({"sketch": sketch, "name": "Apply", "ops": ops}),
        )?;
        run.call("doc.transaction_commit", json!({}))?;
        return Ok(());
    }
    if let Some(n) = name("datum_of") {
        let made = run.names[&n].clone();
        rec.insert(label.unwrap_or_default(), datum_record(run, &made)?);
        return Ok(());
    }
    if let Some(n) = name("get") {
        let made = run.names[&n].clone();
        let g = run.call("feature.get", json!({"feature": made}))?;
        // of the call: its kind, method,
        // value and how many references it holds
        let c = &g["call"];
        let kind = c["tool"]
            .as_str()
            .and_then(|t| t.strip_prefix("feature."))
            .unwrap_or_default();
        let value = c["params"]["offset"]
            .as_f64()
            .or_else(|| c["params"]["angle"].as_f64())
            .unwrap_or(0.0);
        let refs: usize = c["inputs"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.values())
            .map(|v| v.as_array().map_or(0, Vec::len))
            .sum();
        rec.insert(
            label.unwrap_or_default(),
            Rec {
                get: Some(json!({
                    "kind": kind, "method": c["options"][format!("{kind}_method")],
                    "value": value,
                    "refs": refs,
                    "lost": g["lost"].as_array().map_or(0, Vec::len),
                    "anchor": g["anchor"], "axis": g["axis"]})),
                ..Rec::default()
            },
        );
        return Ok(());
    }
    if let Some(on) = name("on_datum") {
        let support = json!({"on": "face", "object": run.names[&on], "element": ""});
        let made = if let Some(s) = name("open") {
            let took = (time && step["time"] == true).then(|| {
                timed_in_transaction(
                    run,
                    "sketch.create",
                    json!({"doc": run.doc, "support": support}),
                )
            });
            match run.call("sketch.create", json!({"support": support})) {
                Ok(m) => {
                    run.names
                        .insert(s, m["sketch"].as_str().unwrap_or_default().to_owned());
                    Ok((m["placement"].clone(), took))
                }
                Err(e) => Err(e),
            }
        } else {
            let s = run.names[&name("set_support").unwrap_or_default()].clone();
            run.call(
                "sketch.set_support",
                json!({"sketch": s, "support": support}),
            )
            .map(|r| (r["placement"].clone(), None))
        };
        match made {
            Ok((placement, took)) => {
                if let Some(label) = label {
                    rec.insert(
                        label,
                        Rec {
                            placement: Some(placement_of(&placement)),
                            time: took,
                            ..Rec::default()
                        },
                    );
                }
            }
            Err(why) if refusable && label.is_some() => {
                rec.insert(
                    label.unwrap_or_default(),
                    Rec {
                        refused: Some(why),
                        ..Rec::default()
                    },
                );
            }
            Err(why) => return Err(why),
        }
        return Ok(());
    }
    if let Some(s) = name("sketch_card") {
        let sketch = run.names[&s].clone();
        let placement = run.call("sketch.get", json!({"sketch": sketch}))?["placement"].clone();
        let tree = run.call("doc.tree", json!({}))?;
        rec.insert(
            label.unwrap_or_default(),
            Rec {
                placement: Some(placement_of(&placement)),
                card: Some(card_of(&tree, &sketch)),
                ..Rec::default()
            },
        );
        return Ok(());
    }
    if step.get("feature").is_some() || step.get("update_feature").is_some() {
        let call = resolve(run, &step["call"])?;
        let r = match name("feature") {
            Some(n) => run
                .call("feature.create", json!({"call": call}))
                .inspect(|r| {
                    run.names
                        .insert(n, r["feature"].as_str().unwrap_or_default().to_owned());
                }),
            None => {
                let f = run.names[&name("update_feature").unwrap_or_default()].clone();
                run.call("feature.update", json!({"feature": f, "call": call}))
            }
        };
        let r = match r {
            Ok(r) => r,
            Err(why) if refusable && label.is_some() => {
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
        if let Some(label) = label {
            let made = r["feature"].as_str().unwrap_or_default().to_owned();
            rec.insert(
                label,
                Rec {
                    ok: r["recompute"]["ok"].as_bool(),
                    failures: Some(failures_of(&r, &made)),
                    shape: Some(shape_record(run)),
                    ..Rec::default()
                },
            );
        }
        return Ok(());
    }
    if step.get("shape_of").is_some() {
        rec.insert(
            label.unwrap_or_default(),
            Rec {
                shape: Some(shape_record(run)),
                ..Rec::default()
            },
        );
        return Ok(());
    }
    if let Some(n) = name("card_of") {
        let made = run.names[&n].clone();
        let tree = run.call("doc.tree", json!({}))?;
        rec.insert(
            label.unwrap_or_default(),
            Rec {
                card: Some(card_of(&tree, &made)),
                ..Rec::default()
            },
        );
        return Ok(());
    }
    if step.get("rollback").is_some() {
        let feature = step["rollback"].as_str().map(|t| run.names[t].clone());
        run.call(
            "feature.set_tip",
            json!({"feature": feature, "before": step["before"] == true}),
        )?;
        if let Some(label) = label {
            let made = run.names[step["listed"].as_str().unwrap_or_default()].clone();
            let (entry, _) = listed(run, &made)?;
            rec.insert(
                label,
                Rec {
                    listed: entry,
                    ..Rec::default()
                },
            );
        }
        return Ok(());
    }
    // the part's own steps: sketches, extrudes, fillets, edits, undo
    let mut theirs = BTreeMap::new();
    ss::run_step(run, step, &mut theirs, time)?;
    for (k, r) in theirs {
        rec.insert(
            k,
            Rec {
                placement: r.placement,
                refused: r.refused,
                card: r.card.map(|c| Card {
                    state: english(&c["state"]),
                    summary: english(&c["summary"]),
                    message: english(&c["message"]),
                }),
                time: r.time,
                ..Rec::default()
            },
        );
    }
    Ok(())
}

fn placement_of(p: &Value) -> Value {
    json!({"origin": p["origin"], "x_axis": p["x_axis"], "y_axis": p["y_axis"], "normal": p["normal"]})
}

/// A case on the engine: its records, or where it failed.
pub fn run_case(case: &ss::Case, time: bool) -> CaseRec {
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

/// Every request a case says is timed.
pub fn speeds() -> Vec<(String, Time)> {
    let cases: ss::Cases = cases("refgeom");
    (cases.cases.iter())
        .filter(|c| c.steps.iter().any(|s| s["time"] == true))
        .flat_map(|c| {
            let records = run_case(c, true).records;
            (records.into_iter())
                .filter_map(|(label, r)| Some((format!("refgeom/{}/{label}", c.name), r.time?)))
                .collect::<Vec<_>>()
        })
        .collect()
}
