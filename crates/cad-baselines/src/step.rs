//! STEP: each file of `cases/step_files.json` read under each of the Import's
//! options, and its bodies kept in the file's order (names, kinds, places,
//! volumes, areas, counts), or its refusal; and Update from File
//! (`cases/step_update.json`): a file imported, features made on its bodies, the
//! file read anew from another version of it, and all of that undone.

use crate::{Baseline, Scratch, Time, cases, english, timed};
use cad_core::document::BodyKind;
use cad_features::ImportMake;
use cad_features::step::{Found, ReadError, read};
use cad_occt::step::ReadOptions;
use cad_occt::{Cancel, Kind};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A body measured.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BodyRec {
    pub name: String,
    pub kind: String,
    pub solids: usize,
    pub shells: usize,
    pub faces: usize,
    pub edges: usize,
    pub vertices: usize,
    pub volume: f64,
    pub area: f64,
    #[serde(default)]
    pub centre: Option<[f64; 3]>,
    #[serde(rename = "box", default)]
    pub box_: Option<[f64; 6]>,
    #[serde(default)]
    pub valid: bool,
}

/// What a file read into under one set of options: its bodies and what it
/// left out, or its refusal.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReadRec {
    #[serde(default)]
    pub bodies: Vec<BodyRec>,
    #[serde(default)]
    pub skipped: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
}

/// A file, and what the Import may be told of it (`solid`, `part`,
/// `solid,shown`, `solid,sew`).
#[derive(Clone, Debug, Deserialize)]
pub struct StepFile {
    pub name: String,
    /// From the repository's root.
    pub file: String,
    pub options: Vec<String>,
}

#[derive(Deserialize)]
struct StepFiles {
    cases: Vec<StepFile>,
}

pub fn step_files() -> Vec<StepFile> {
    cases::<StepFiles>("step_files").cases
}

/// One file's bodies, by the options it was read under.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepCase {
    pub name: String,
    pub reads: BTreeMap<String, ReadRec>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub cases: Vec<StepCase>,
}

impl Baseline for Step {
    const NAME: &'static str = "step";

    fn now() -> Step {
        let read = |f: &StepFile| StepCase {
            name: f.name.clone(),
            reads: (f.options.iter())
                .map(|key| (key.clone(), engine_read(&root().join(&f.file), key)))
                .collect(),
        };
        Step {
            cases: step_files().par_iter().map(read).collect(),
        }
    }
}

/// The repository's root.
pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The options a key names.
pub fn options_of(key: &str) -> (ImportMake, ReadOptions) {
    let make = if key.starts_with("part") {
        ImportMake::Part
    } else {
        ImportMake::Solid
    };
    let options = ReadOptions {
        hidden: !key.contains(",shown"),
        sew: key.contains(",sew"),
    };
    (make, options)
}

/// A file read under `key`'s options, measured.
pub fn engine_read(path: &Path, key: &str) -> ReadRec {
    let (make, options) = options_of(key);
    match found(path, make, options) {
        Ok(f) => measured(&f),
        Err(e) => ReadRec {
            error: Some(e.to_string()),
            ..Default::default()
        },
    }
}

/// The engine's bodies of a file.
pub fn found(path: &Path, make: ImportMake, options: ReadOptions) -> Result<Found, ReadError> {
    let bytes = std::fs::read(path).unwrap_or_default();
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    read(&bytes, &name, &stem, make, options, &Cancel::new(), None)
}

/// A read's bodies measured.
pub fn measured(f: &Found) -> ReadRec {
    ReadRec {
        bodies: f
            .bodies
            .iter()
            .map(|b| {
                let s = &b.shape;
                let m = s.mass_properties().unwrap_or_default();
                let solids = s.solids() as usize;
                let (volume, centre) = centre_of(s);
                BodyRec {
                    name: b.name.clone(),
                    kind: match b.kind {
                        BodyKind::Solid => "solid".into(),
                        BodyKind::Surface => "surface".into(),
                    },
                    solids,
                    shells: s.describe().map(|t| t.shells as usize).unwrap_or(0),
                    faces: s.count(Kind::Face) as usize,
                    edges: s.count(Kind::Edge) as usize,
                    vertices: s.count(Kind::Vertex) as usize,
                    volume,
                    area: m.area,
                    centre,
                    box_: Some([
                        m.low[0], m.low[1], m.low[2], m.high[0], m.high[1], m.high[2],
                    ]),
                    valid: s.is_valid().unwrap_or(false),
                }
            })
            .collect(),
        skipped: f.skipped.iter().map(|t| t.english()).collect(),
        error: None,
    }
}

/// A body's volume and centre kept: its solids'
/// volume and the centre of it; for a body of no solid, none and the
/// centre of its area.
fn centre_of(s: &cad_occt::Shape) -> (f64, Option<[f64; 3]>) {
    let weigh = |items: Vec<(f64, [f64; 3])>| {
        let total: f64 = items.iter().map(|(w, _)| w).sum();
        let mut c = [0.0; 3];
        for (w, p) in &items {
            for k in 0..3 {
                c[k] += p[k] * w;
            }
        }
        (total, (total > 0.0).then(|| c.map(|x| x / total)))
    };
    if s.solids() > 0 {
        let solids = cad_occt::step::solids_of(s).unwrap_or_default();
        let items: Vec<(f64, [f64; 3])> = solids
            .iter()
            .filter_map(|x| x.mass_properties().ok())
            .map(|m| (m.volume.abs(), m.centre))
            .collect();
        return weigh(items);
    }
    let faces = s.count(Kind::Face);
    let items: Vec<(f64, [f64; 3])> = (1..=faces).filter_map(|i| s.face_props(i).ok()).collect();
    (0.0, weigh(items).1)
}

// ------------------------------------------------- Update from File cases

/// What a part looks like after a step of an Update from File case.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateState {
    /// By the case's feature id: `{state, summary, message}`.
    pub statuses: BTreeMap<String, serde_json::Value>,
    /// The Import's bodies: `[name, ticked]`.
    pub found: Vec<(String, bool)>,
    #[serde(default)]
    pub skip: Vec<String>,
    pub file: String,
    pub bodies: Vec<serde_json::Value>,
    pub volumes: Vec<Option<f64>>,
    /// Each sketch's placement as `sketch.get` gives it (`{origin, x_axis,
    /// y_axis, normal}`), by the case's id: where a sketch on an imported
    /// body's face is after the file changed.
    #[serde(default)]
    pub sketches: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateStep {
    pub to: String,
    #[serde(default)]
    pub updated: Option<serde_json::Value>,
    #[serde(default)]
    pub after: Option<UpdateState>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateCase {
    pub name: String,
    pub before: UpdateState,
    pub steps: Vec<UpdateStep>,
    pub undone: UpdateState,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepUpdate {
    pub cases: Vec<UpdateCase>,
}

impl Baseline for StepUpdate {
    const NAME: &'static str = "step_update";
    const TOLERANCE: f64 = 1e-6;

    fn now() -> StepUpdate {
        let defs: serde_json::Value = cases(Self::NAME);
        let run = |case: &serde_json::Value| {
            let scratch = Scratch::new("step-update");
            run_update_case(&defs, case, scratch.path())
                .unwrap_or_else(|e| panic!("{}: {e}", case["name"]))
        };
        let cases = defs["cases"].as_array().expect("cases");
        StepUpdate {
            cases: cases.par_iter().map(run).collect(),
        }
    }
}

/// One case run on the engine, through its protocol.
pub struct UpdateRun {
    pub engine: cad_engine::Engine,
    pub doc: cad_core::ids::DocId,
    pub path: PathBuf,
    pub names: BTreeMap<String, String>,
}

fn fixtures() -> PathBuf {
    root().join("tests/fixtures")
}

impl UpdateRun {
    pub fn call(
        &mut self,
        method: &str,
        mut params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        params["doc"] = serde_json::json!(self.doc);
        self.engine
            .handle(method, params)
            .map(|(v, _)| v)
            .map_err(|e| e.message)
    }

    /// The part's edge whose middle is `at`, by its number on the part.
    pub fn edge(&self, at: [f64; 3]) -> Result<serde_json::Value, String> {
        let d = &self.engine.docs[&self.doc];
        let mut n = 0;
        for b in d.bodies_at_bar().unwrap_or_default().iter() {
            for (k, e) in b.shape.topology.edges.iter().enumerate() {
                if (0..3).all(|i| (e.middle[i] - at[i]).abs() < 1e-6) {
                    return Ok(
                        serde_json::json!({"object": "Part", "element": format!("Edge{}", n + k + 1)}),
                    );
                }
            }
            n += b.shape.edges.len();
        }
        Err(format!("no edge whose middle is {at:?}"))
    }

    /// The part's flat face through `at` facing along `normal`.
    pub fn face(&self, at: [f64; 3], normal: [f64; 3]) -> Result<serde_json::Value, String> {
        let d = &self.engine.docs[&self.doc];
        let mut n = 0;
        for b in d.bodies_at_bar().unwrap_or_default().iter() {
            for (k, f) in b.shape.topology.faces.iter().enumerate() {
                if f.surface != 0 || !(0..3).all(|i| (f.direction[i] - normal[i]).abs() <= 1e-6) {
                    continue;
                }
                let face = b
                    .shape
                    .shape
                    .sub_shape(Kind::Face, k as u32 + 1)
                    .map_err(|e| e.to_string())?;
                let gap = face
                    .distances_of(&[at])
                    .map_err(|e| e.to_string())?
                    .first()
                    .copied()
                    .unwrap_or(f64::MAX);
                if gap < 1e-6 {
                    return Ok(
                        serde_json::json!({"object": "Part", "element": format!("Face{}", n + k + 1)}),
                    );
                }
            }
            n += b.shape.faces.len();
        }
        Err(format!("no face at {at:?}"))
    }

    fn make(&mut self, f: &serde_json::Value) -> Result<(), String> {
        let v3 = |v: &serde_json::Value| -> [f64; 3] {
            let a = v.as_array().cloned().unwrap_or_default();
            [0, 1, 2].map(|i| a.get(i).and_then(serde_json::Value::as_f64).unwrap_or(0.0))
        };
        let id = f["id"].as_str().unwrap_or_default().to_owned();
        match f["kind"].as_str() {
            Some("fillet") => {
                let edges = f["edges"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| self.edge(v3(p)))
                    .collect::<Result<Vec<_>, _>>()?;
                let r = self.call(
                    "feature.create",
                    serde_json::json!({"call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": edges}, "params": {"radius": f["radius"]}, "options": {"type": "fillet"}}}),
                )?;
                self.names
                    .insert(id, r["feature"].as_str().unwrap_or_default().to_owned());
            }
            Some("sketch") => {
                let face = self.face(v3(&f["face"]), v3(&f["normal"]))?;
                let r = self.call(
                    "sketch.create",
                    serde_json::json!({"support": {"on": "face", "object": face["object"], "element": face["element"]}}),
                )?;
                let sketch = r["sketch"].as_str().unwrap_or_default().to_owned();
                if let Some(project) = f["project"].as_array() {
                    let ops = project
                        .iter()
                        .map(|p| {
                            self.edge(v3(p)).map(|e| {
                                serde_json::json!({"op": "project", "object": e["object"], "element": e["element"]})
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    self.call(
                        "sketch.apply",
                        serde_json::json!({"sketch": sketch, "name": "Project", "ops": ops}),
                    )?;
                }
                self.names.insert(id, sketch);
            }
            other => return Err(format!("no such feature {other:?}")),
        }
        Ok(())
    }

    fn update(&mut self, feature: &str, version: &str) -> Result<serde_json::Value, String> {
        std::fs::copy(fixtures().join(version), &self.path).map_err(|e| e.to_string())?;
        let got = self.call("feature.get", serde_json::json!({"feature": feature}))?;
        let mut call = got["call"].clone();
        call["options"]["update_from_file"] = serde_json::json!(true);
        self.call(
            "doc.transaction_begin",
            serde_json::json!({"name": "Update Import1 from File"}),
        )?;
        match self.call(
            "feature.update",
            serde_json::json!({"feature": feature, "call": call}),
        ) {
            Ok(r) => {
                self.call("doc.transaction_commit", serde_json::json!({}))?;
                Ok(r)
            }
            Err(e) => {
                let _ = self.call("doc.transaction_abort", serde_json::json!({}));
                Err(e)
            }
        }
    }

    fn state(&mut self, feature: &str) -> Result<UpdateState, String> {
        let tree = self.call("doc.tree", serde_json::json!({}))?;
        let mut statuses = BTreeMap::new();
        for (id, name) in &self.names {
            let s = &tree["objects"][name]["status"];
            statuses.insert(
                id.clone(),
                serde_json::json!({"state": s["state"], "summary": english(&s["summary"]),
                                   "message": english(&s["message"])}),
            );
        }
        let mut sketches = BTreeMap::new();
        for (id, name) in self.names.clone() {
            if id.starts_with('S') {
                let s = self.call("sketch.get", serde_json::json!({"sketch": name}))?;
                sketches.insert(id, s["placement"].clone());
            }
        }
        let got = self.call("feature.get", serde_json::json!({"feature": feature}))?;
        let d = &self.engine.docs[&self.doc];
        let volumes = d
            .bodies_at_bar()
            .unwrap_or_default()
            .iter()
            .map(|b| {
                b.shape
                    .shape
                    .mass_properties()
                    .ok()
                    .map(|m| (m.volume.abs() * 1e6).round() / 1e6)
            })
            .collect();
        Ok(UpdateState {
            statuses,
            found: got["found"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|b| {
                    (
                        b["name"].as_str().unwrap_or_default().to_owned(),
                        b["ticked"].as_bool().unwrap_or(false),
                    )
                })
                .collect(),
            // the file's names of the bodies unticked
            skip: got["found"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|b| b["ticked"] == false)
                .filter_map(|b| b["name"].as_str().map(str::to_owned))
                .collect(),
            file: got["file"]["name"].as_str().unwrap_or_default().to_owned(),
            bodies: tree["part"]["bodies"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|b| serde_json::json!({"label": b["label"], "kind": b["kind"]}))
                .collect(),
            volumes,
            sketches,
        })
    }
}

/// `ImportUpdate` as it is kept: each lost reference's label,
/// what it was, its body and why.
fn updated_of(r: &serde_json::Value) -> serde_json::Value {
    let mut u = r["updated"].clone();
    if let Some(lost) = u.get_mut("lost").and_then(serde_json::Value::as_array_mut) {
        for x in lost.iter_mut() {
            *x = serde_json::json!({"label": x["label"], "what": x["what"], "body": x["body"], "reason": english(&x["reason"])});
        }
    }
    u
}

/// Runs case `case` (one of the definitions' `cases`) on the engine.
pub fn run_update_case(
    defs: &serde_json::Value,
    case: &serde_json::Value,
    scratch: &Path,
) -> Result<UpdateCase, String> {
    let from = case["from"].as_str().unwrap_or_default();
    let path = scratch.join(Path::new(from).file_name().unwrap_or_default());
    std::fs::copy(fixtures().join(from), &path).map_err(|e| e.to_string())?;
    let mut engine = cad_engine::Engine::new(0);
    let info = engine
        .handle(
            "doc.new",
            serde_json::json!({"label": "Part", "part": true}),
        )
        .map_err(|e| e.message)?
        .0;
    let doc = serde_json::from_value(info["id"].clone()).map_err(|e| e.to_string())?;
    let mut run = UpdateRun {
        engine,
        doc,
        path: path.clone(),
        names: BTreeMap::new(),
    };
    let r = run.call(
        "feature.create",
        serde_json::json!({"call": {"tool": "feature.import", "version": 1, "options": {"file": path}}}),
    )?;
    let feature = r["feature"].as_str().unwrap_or_default().to_owned();
    let set = case["set"].as_str().unwrap_or_default();
    for f in defs[set]["features"].as_array().into_iter().flatten() {
        run.make(f)?;
    }
    if let Some(untick) = case.get("untick") {
        let got = run.call("feature.get", serde_json::json!({"feature": feature}))?;
        // unticked: taken out of its call's box of bodies, found by the
        // file's name for it
        let gone: Vec<&serde_json::Value> = got["found"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| {
                untick
                    .as_array()
                    .is_some_and(|u| u.iter().any(|n| *n == b["name"]))
            })
            .map(|b| &b["object"])
            .collect();
        let mut call = got["call"].clone();
        let kept: Vec<serde_json::Value> = call["inputs"]["bodies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| !gone.contains(&&p["object"]))
            .cloned()
            .collect();
        call["inputs"]["bodies"] = serde_json::Value::Array(kept);
        run.call(
            "feature.update",
            serde_json::json!({"feature": feature, "call": call}),
        )?;
    }
    let before = run.state(&feature)?;
    let mut steps = vec![];
    let versions: Vec<String> = [case.get("to"), case.get("then")]
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    for v in versions {
        match run.update(&feature, &v) {
            Ok(r) => steps.push(UpdateStep {
                to: v,
                updated: Some(updated_of(&r)),
                after: Some(run.state(&feature)?),
                error: None,
            }),
            Err(e) => steps.push(UpdateStep {
                to: v,
                updated: None,
                after: None,
                error: Some(e),
            }),
        }
    }
    run.call("doc.undo", serde_json::json!({}))?;
    let undone = run.state(&feature)?;
    Ok(UpdateCase {
        name: case["name"].as_str().unwrap_or_default().to_owned(),
        before,
        steps,
        undone,
    })
}

/// The largest file read, and its bodies written again.
pub fn speeds() -> Vec<(String, Time)> {
    let files = step_files();
    let size = |f: &&StepFile| std::fs::metadata(root().join(&f.file)).map_or(0, |m| m.len());
    let file = files.iter().max_by_key(size).expect("a file");
    let bytes = std::fs::read(root().join(&file.file)).expect("the file");
    let cancel = Cancel::new();
    let read = || {
        let (make, options) = options_of("solid");
        read(&bytes, "file.step", "file", make, options, &cancel, None).expect("it reads")
    };
    let found = read();
    let bodies: Vec<(&str, &cad_occt::Shape, Option<[u8; 3]>)> = (found.bodies.iter())
        .map(|b| (b.name.as_str(), &b.shape, None))
        .collect();
    let write = || {
        cad_features::step::write_bodies("Part", &bodies, &cancel, None).expect("it writes");
    };
    vec![
        (
            format!("step/read {}", file.name),
            timed(|| {}, || drop(read())),
        ),
        (format!("step/write {}", file.name), timed(|| {}, write)),
    ]
}
