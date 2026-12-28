//! The engine's test helpers through the protocol: documents built from
//! sketches, extrudes and fillets, the document's state as the app reads
//! it, every result element by element, and a save the way the program's
//! loop runs one (the snapshot now, the file on a worker later).

#![allow(dead_code)]

pub mod sketching;

use cad_core::ids::DocId;
use cad_engine::{Answer, Engine, Options, Reply};
use cad_protocol::sketch::Geometry;
#[allow(unused_imports)] // each test file uses its own
pub use cad_protocol::sketch::{pending_external, pending_geo};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A tool's call: its inputs, params and options
/// by id, its version its contract's (`cad_tools::ALL`).
pub fn tool_call(tool: &str, inputs: Value, params: Value, options: Value) -> Value {
    let t = cad_tools::ALL
        .iter()
        .find(|t| t.id == tool)
        .unwrap_or_else(|| panic!("no tool {tool}"));
    json!({"tool": tool, "version": t.version, "inputs": inputs, "params": params, "options": options})
}

/// `call`, its operation left out where it says "auto": the build decides.
pub fn decided(mut call: Value) -> Value {
    if call["options"]["operation"] == "auto" {
        call["options"].as_object_mut().unwrap().remove("operation");
    }
    call
}

/// The file of `bytes` with none of its entries in packs,
/// its manifest and its entries changed by `by` first.
pub fn unpacked(
    bytes: &[u8],
    by: &mut dyn FnMut(&mut Value, &mut std::collections::BTreeMap<String, Vec<u8>>),
) -> Vec<u8> {
    use std::io::{Read as _, Write as _};
    let mut entries = cad_files::every_entry(bytes).expect("a file");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
    let mut text = vec![];
    z.by_name(cad_files::MANIFEST)
        .expect("its manifest")
        .read_to_end(&mut text)
        .expect("read");
    let mut manifest: Value = serde_json::from_slice(&text).expect("json");
    manifest.as_object_mut().expect("an object").remove("packs");
    by(&mut manifest, &mut entries);
    entries.insert(
        cad_files::MANIFEST.into(),
        serde_json::to_vec(&manifest).expect("json"),
    );
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, bytes) in entries {
        out.start_file(name.as_str(), zip::write::SimpleFileOptions::default())
            .expect("an entry");
        out.write_all(&bytes).expect("written");
    }
    out.finish().expect("written").into_inner()
}

/// A file as format 2 wrote it, as those on disks from before packs are.
pub fn of_format_2(bytes: &[u8]) -> Vec<u8> {
    unpacked(bytes, &mut |manifest, _| manifest["format"] = json!(2))
}

/// Whole objects (bodies, sketches, planes) as a call's picks.
pub fn wholes<S: AsRef<str>>(names: &[S]) -> Value {
    Value::Array(
        names
            .iter()
            .map(|n| json!({"object": n.as_ref()}))
            .collect(),
    )
}

/// Names (bodies, features, sketches) as a call's whole picks: a list of
/// names, as any value holds it.
pub fn objects<T: serde::Serialize + ?Sized>(names: &T) -> Value {
    let v = serde_json::to_value(names).expect("names");
    Value::Array(
        v.as_array()
            .expect("a list of names")
            .iter()
            .map(|n| json!({ "object": n }))
            .collect(),
    )
}

/// A hole's places on `face`, one at each of `points` (the face, and where
/// on it).
pub fn places<F: serde::Serialize + ?Sized, P: serde::Serialize + ?Sized>(
    face: &F,
    points: &P,
) -> Value {
    let face = serde_json::to_value(face).expect("a face");
    let points = serde_json::to_value(points).expect("points");
    Value::Array(
        points
            .as_array()
            .expect("a list of points")
            .iter()
            .map(|p| {
                let mut f = face.clone();
                f["at"] = p.clone();
                f
            })
            .collect(),
    )
}

/// The copies a pattern leaves out as picks, by their place along each
/// direction ("i,j"); a circular pattern's by their place round it.
pub fn skips<T: serde::Serialize + ?Sized>(skip: &T, circular: bool) -> Value {
    let v = serde_json::to_value(skip).expect("copies");
    Value::Array(
        v.as_array()
            .expect("a list of copies")
            .iter()
            .map(|s| {
                let (i, j) = if circular {
                    (s.as_u64().unwrap_or(0), 0)
                } else {
                    (s[0].as_u64().unwrap_or(0), s[1].as_u64().unwrap_or(0))
                };
                json!({"object": "", "element": format!("{i},{j}")})
            })
            .collect(),
    )
}

/// A profile (`{"from": "sketch", "sketch", "regions"?}` or `{"from":
/// "face", "object", "element"}`) as a call's picks: a sketch whole, its
/// regions each by a point inside, a face.
pub fn profile_picks(profile: &Value) -> Value {
    match profile["from"].as_str() {
        Some("sketch") => {
            let sketch = &profile["sketch"];
            match profile["regions"].as_array() {
                Some(regions) if !regions.is_empty() => Value::Array(
                    regions
                        .iter()
                        .enumerate()
                        .map(|(i, at)| {
                            json!({"object": sketch, "element": format!("Region{}", i + 1), "inside": at})
                        })
                        .collect(),
                ),
                _ => json!([{ "object": sketch }]),
            }
        }
        Some("face") => json!([{"object": profile["object"], "element": profile["element"]}]),
        _ => panic!("a profile: {profile}"),
    }
}

/// An extrude's call with its end (`{"end": "blind", "length"}`, `{"end":
/// "up_to_surface", "face"}`, …, `"reversed"`, as an extrude's spec had it)
/// as its options, params and picks.
pub fn with_end(mut c: Value, end: &Value) -> Value {
    end_into(&mut c, end, false);
    c
}

/// An extrude's end into its call (`with_end`); Direction 2's when `second`.
pub fn end_into(c: &mut Value, e: &Value, second: bool) {
    let ids = |first: &'static str, other: &'static str| if second { other } else { first };
    let word = e["end"].as_str().expect("an end").to_owned();
    let reversed = !second && e["reversed"].as_bool().unwrap_or(false);
    let way = if reversed { -1.0 } else { 1.0 };
    for key in ["inputs", "params", "options"] {
        if c.get(key).is_none() {
            c[key] = json!({});
        }
    }
    c["options"][ids("end", "end2")] = json!(word);
    match word.as_str() {
        "blind" | "mid_plane" => c["params"][ids("distance", "second")] = e["length"].clone(),
        "offset_from_surface" => {
            let offset = e["offset"].as_f64().expect("an offset");
            c["params"][ids("offset", "second_offset")] = json!(offset * way);
            c["inputs"][ids("end_face", "end2_face")] = json!([e["face"]]);
            if let Some(past) = e.get("past") {
                c["options"][ids("offset_past", "offset_past2")] = past.clone();
            }
        }
        _ => {
            if !second {
                c["params"]["distance"] = json!(10.0 * way);
            }
            match word.as_str() {
                "up_to_vertex" => {
                    c["inputs"][ids("end_point", "end2_point")] = json!([e["vertex"]])
                }
                "up_to_surface" => c["inputs"][ids("end_face", "end2_face")] = json!([e["face"]]),
                "up_to_body" => {
                    c["inputs"][ids("end_body", "end2_body")] = json!([{"object": e["body"]}])
                }
                _ => {}
            }
        }
    }
}

/// A curve row (`{"curve", "contact"?, "joined"?, "other_face"?}`, as a
/// boundary's or a loft's spec had it) as a call's pick saying how it meets.
pub fn row_pick(row: &Value) -> Value {
    let mut pick = json!({"object": row["curve"]["object"], "element": row["curve"]["element"]});
    if let Some(c) = row["contact"].as_str().filter(|c| *c != "contact") {
        pick["choice"] = json!(c);
    }
    if let Some(j) = row.get("joined").filter(|j| !j.is_null()) {
        pick["joined"] = j.clone();
    }
    if row["other_face"] == true {
        pick["other_face"] = json!(true);
    }
    pick
}

/// A fill's edges (`{"edge", "contact"?, "joined"?, "other_face"?}`, as a
/// fill's spec had them) as a Velar's picks.
pub fn edge_picks(edges: &Value) -> Value {
    Value::Array(
        edges
            .as_array()
            .expect("edges")
            .iter()
            .map(|e| {
                let mut row = e.clone();
                row["curve"] = e["edge"].clone();
                row_pick(&row)
            })
            .collect(),
    )
}

/// Curve rows (`row_pick`) as a call's picks.
pub fn row_picks(rows: &Value) -> Value {
    Value::Array(
        rows.as_array()
            .expect("rows")
            .iter()
            .map(row_pick)
            .collect(),
    )
}

/// A loft's sections (its profiles as a spec had them) as its call's
/// picks, a curve's saying how it meets.
pub fn section_picks(profiles: &Value) -> Value {
    let mut out = vec![];
    for p in profiles.as_array().expect("profiles") {
        if p["from"] == "curve" {
            out.push(row_pick(p));
        } else {
            out.extend(profile_picks(p).as_array().expect("picks").iter().cloned());
        }
    }
    Value::Array(out)
}

/// A Cut's pieces deleted, each by where it was clicked.
pub fn pieces<T: serde::Serialize + ?Sized>(points: &T) -> Value {
    let v = serde_json::to_value(points).expect("points");
    Value::Array(
        v.as_array()
            .expect("a list of points")
            .iter()
            .map(|p| json!({"object": "", "element": "Piece", "at": p}))
            .collect(),
    )
}

/// A hole's call: its places on `face` at `points`, its kind, size and
/// end (`{"end": "blind", "depth": d}` or `{"end": "through_all"}`).
pub fn hole_call(face: &Value, points: &Value, options: Value, end: &Value) -> Value {
    let mut c = tool_call(
        "feature.hole",
        json!({"positions": places(face, points)}),
        json!({}),
        options,
    );
    c["options"]["end"] = end["end"].clone();
    if let Some(d) = end.get("depth") {
        c["params"]["depth"] = d.clone();
    }
    c
}

/// A pattern's direction (`{"direction", "spacing", "count", "reversed"?}`)
/// into its call, under `ids` (its input, spacing and count).
pub fn pattern_way(c: &mut Value, way: &Value, ids: [&str; 3]) {
    let spacing = way["spacing"].as_f64().expect("a spacing");
    let reversed = way["reversed"].as_bool().unwrap_or(false);
    c["inputs"][ids[0]] = json!([way["direction"]]);
    c["params"][ids[1]] = json!(if reversed { -spacing } else { spacing });
    c["params"][ids[2]] = way["count"].clone();
}

/// A Move/Copy's call of `bodies` (whole picks), its way written as the
/// fields a move's spec had (`how`, `translate`, `along`, `distance`,
/// `from`, `to`, `axis`, `about`, `centre`, `angle`, `copy`, `count`).
pub fn move_call(bodies: Value, way: &Value) -> Value {
    let how = way["how"].as_str().unwrap_or("translate").to_owned();
    let mut c = tool_call(
        "feature.move_bodies",
        json!({ "bodies": bodies }),
        json!({}),
        json!({ "how": how }),
    );
    let field = |k: &str| way.get(k).filter(|v| !v.is_null()).cloned();
    let pick = |c: &mut Value, id: &str, k: &str| {
        if let Some(v) = field(k) {
            c["inputs"][id] = json!([v]);
        }
    };
    match how.as_str() {
        "along" => {
            pick(&mut c, "along", "along");
            if let Some(d) = field("distance") {
                c["params"]["distance"] = d;
            }
        }
        "point_to_point" => {
            pick(&mut c, "from", "from");
            pick(&mut c, "to", "to");
        }
        "rotate" => {
            if field("axis").is_some() {
                c["options"]["about"] = json!("axis");
                pick(&mut c, "axis", "axis");
            } else if let Some(a) = field("about") {
                c["options"]["about"] = a;
            }
            pick(&mut c, "centre", "centre");
            if let Some(a) = field("angle") {
                c["params"]["angle"] = a;
            }
        }
        _ => {
            if let Some(t) = field("translate") {
                for (n, k) in ["dx", "dy", "dz"].into_iter().enumerate() {
                    c["params"][k] = t[n].clone();
                }
            }
            if field("axis").is_some() {
                c["options"]["turn_after"] = json!(true);
                pick(&mut c, "turn_axis", "axis");
                if let Some(a) = field("angle") {
                    c["params"]["turn"] = a;
                }
            }
        }
    }
    if let Some(v) = field("copy") {
        c["options"]["copy"] = v;
    }
    if let Some(v) = field("count") {
        c["params"]["count"] = v;
    }
    // Pivot and Orientation
    if let Some(v) = field("pivot") {
        c["options"]["pivot"] = v;
    }
    if field("frame").is_some() {
        c["options"]["orientation"] = json!("plane");
        pick(&mut c, "frame", "frame");
    }
    c
}

/// A sentence as the engine sends it, in English: by its id
/// (`{"id", "args", "en"}`) or as it is.
pub fn english(v: &Value) -> String {
    v.get("en")
        .and_then(Value::as_str)
        .or(v.as_str())
        .unwrap_or_default()
        .to_owned()
}

/// A sentence as the engine sends it, in English, borrowed: as
/// [`english`], none where there is no sentence.
pub fn text_of(v: &Value) -> Option<&str> {
    v.get("en").and_then(Value::as_str).or(v.as_str())
}

pub fn call(e: &mut Engine, method: &str, params: Value) -> Value {
    match e.handle(method, params.clone()) {
        Ok((v, _)) => v,
        Err(err) => panic!("{method} {params}: {err:?}"),
    }
}

/// A mate request as the wire takes it (protocol 4: its tool's call), from
/// how a test says it: `{"doc", "mate"?, "spec": {"kind", "first", "second",
/// "align"?, "value"?, "flip"?, "expression"?, "limits"?}}`, an end of the
/// limits (`least`, `most`) a number or `[number, expression]`, each side
/// `{"component", "element", "datum"?}`.
pub fn mate_params(params: Value) -> Value {
    let mut out = params.clone();
    let spec = out
        .as_object_mut()
        .and_then(|o| o.remove("spec"))
        .expect("a mate's spec");
    let side = |s: &Value| {
        let element = match s["datum"].as_str() {
            Some(d) => format!("@{d}"),
            None => s["element"].as_str().unwrap_or_default().to_owned(),
        };
        serde_json::json!({"object": s["component"], "element": element})
    };
    let kind = spec["kind"].as_str().unwrap_or("coincident");
    let mut options = serde_json::json!({ "kind": kind });
    if let Some(a) = spec["align"].as_str() {
        options["align"] = a.into();
    }
    if let Some(f) = spec["flip"].as_bool() {
        options["flip"] = f.into();
    }
    let param = match kind {
        "distance" => Some("distance"),
        "angle" => Some("angle"),
        _ => None,
    };
    let mut call = serde_json::json!({
        "tool": "assembly.mate",
        "version": cad_tools::MATE.version,
        "inputs": {"entities": [side(&spec["first"]), side(&spec["second"])]},
        "options": options,
    });
    let mut params = serde_json::Map::new();
    let mut bound = serde_json::Map::new();
    if let (Some(id), Some(v)) = (param, spec["value"].as_f64()) {
        params.insert(id.into(), v.into());
    }
    if let (Some(id), Some(text)) = (param, spec["expression"].as_str()) {
        bound.insert(id.into(), text.into());
    }
    if let (Some(id), Some(limits)) = (param, spec["limits"].as_object()) {
        call["options"]["limits"] = true.into();
        for (end, v) in limits {
            let id = format!("{id}_{end}");
            match (v.as_f64(), v[0].as_f64(), v[1].as_str()) {
                (Some(v), _, _) => {
                    params.insert(id, v.into());
                }
                (_, Some(v), Some(text)) => {
                    params.insert(id.clone(), v.into());
                    bound.insert(id, text.into());
                }
                _ => panic!("a limit is a number, or one and its expression: {v}"),
            }
        }
    }
    if !params.is_empty() {
        call["params"] = params.into();
    }
    out["call"] = call;
    if !bound.is_empty() {
        out["expressions"] = bound.into();
    }
    out
}

/// The message a request is refused with; panics when it is not refused.
pub fn refused(e: &mut Engine, method: &str, params: Value) -> String {
    match e.handle(method, params.clone()) {
        Ok((v, _)) => panic!("{method} {params} was not refused: {v}"),
        Err(err) => err.message,
    }
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "cad-engine-tests-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Options that journal into `dir/journals`.
pub fn journaled(dir: &Path) -> Options {
    Options {
        journal_dir: Some(dir.join("journals")),
        ..Options::default()
    }
}

pub fn part(e: &mut Engine, label: &str) -> DocId {
    let info = call(e, "doc.new", json!({"label": label, "part": true}));
    serde_json::from_value(info["id"].clone()).unwrap()
}

/// A rectangle's sketch on the top plane, its lines alone (nothing to solve).
pub fn rectangle(e: &mut Engine, doc: DocId, x: f64, y: f64, w: f64, h: f64) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    let ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "add_geometry", "geometry": Geometry::Line {start: c[i], end: c[(i + 1) % 4]}}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Rectangle", "ops": ops}),
    );
    sketch
}

/// A rectangle's sketch made another size: its four lines moved together.
pub fn resize(e: &mut Engine, doc: DocId, sketch: &str, x: f64, y: f64, w: f64, h: f64) -> Value {
    let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    let ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "set_geometry", "geo": i, "geometry": Geometry::Line {start: c[i], end: c[(i + 1) % 4]}}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Resize", "ops": ops}),
    )
}

/// A box of its own: a rectangle extruded, Merge result off (a new body).
pub fn boss(e: &mut Engine, doc: DocId, x: f64, y: f64, w: f64, h: f64, depth: f64) -> String {
    let sketch = rectangle(e, doc, x, y, w, h);
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": depth}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    r["feature"].as_str().unwrap().to_owned()
}

/// The part's vertical edge at (x, y), by its number on the part at the bar.
pub fn edge_at(e: &Engine, doc: DocId, x: f64, y: f64) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut n = 0;
    for b in bodies.iter() {
        for (k, info) in b.shape.topology.edges.iter().enumerate() {
            let v = |p: [f64; 3]| (p[0] - x).abs() < 1e-7 && (p[1] - y).abs() < 1e-7;
            if info.curve == 0 && v(info.start) && v(info.end) {
                return format!("Edge{}", n + k + 1);
            }
        }
        n += b.shape.edges.len();
    }
    panic!("no vertical edge at ({x}, {y})")
}

pub fn fillet(e: &mut Engine, doc: DocId, x: f64, y: f64, r: f64) -> Value {
    let edge = edge_at(e, doc, x, y);
    call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": r}, "options": {"type": "fillet"}}}),
    )
}

pub fn tree(e: &mut Engine, doc: DocId) -> Value {
    call(e, "doc.tree", json!({"doc": doc}))
}

pub fn status_of(tree: &Value, name: &str) -> Value {
    tree["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("{name} is no row: {}", tree["part"]["features"]))["status"]
        .clone()
}

/// Each body at the bar: (id, volume to 1e-9).
pub fn volumes(e: &Engine, doc: DocId) -> Vec<(u64, String)> {
    e.docs[&doc]
        .bodies_at_bar()
        .map(|b| {
            b.iter()
                .map(|b| {
                    let m = b.shape.shape.mass_properties().unwrap();
                    (b.id.0, format!("{:.9}", m.volume))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every object's result as built, element by element, with its ids.
pub fn results(e: &Engine, doc: DocId) -> Vec<(u64, Vec<String>)> {
    let d = &e.docs[&doc];
    d.results
        .built
        .iter()
        .map(|(id, b)| {
            let shapes: Vec<String> = match b.result.as_ref().map(|r| &**r) {
                Ok(cad_features::Built::Sketch { wires: Some(w), .. }) => vec![w],
                Ok(cad_features::Built::Sketch { wires: None, .. }) => vec![],
                Ok(cad_features::Built::Solid { bodies, tool, .. }) => {
                    bodies.iter().map(|b| &b.shape).chain(tool.iter()).collect()
                }
                // a reference plane, axis or point: where it is
                Ok(cad_features::Built::Datum(p)) => {
                    return (id.0, vec![format!("{:?} {:?}", p.kind, p.frame)]);
                }
                Err(err) => return (id.0, vec![format!("failed: {}", err.summary)]),
            }
            .into_iter()
            .map(|n| {
                format!(
                    "{:?} {:?}",
                    n.shape.describe().unwrap(),
                    n.ids()
                        .iter()
                        .map(|(k, i)| format!("{k:?}{}", i.hex()))
                        .collect::<Vec<_>>()
                )
            })
            .collect();
            (id.0, shapes)
        })
        .collect()
}

/// What a document is, its id aside: the part, its objects, its undo and
/// redo, its name.
pub fn state(e: &mut Engine, doc: DocId) -> Value {
    let t = tree(e, doc);
    json!({"part": t["part"], "objects": t["objects"], "undo": t["undo"], "redo": t["redo"], "label": t["label"]})
}

/// The journal of `doc`, where the engine writes it (in `dir/journals`,
/// named by the engine: the uid, the engine and the document).
pub fn journal_of(e: &Engine, doc: DocId, _dir: &Path) -> PathBuf {
    e.docs[&doc]
        .journal_file()
        .expect("the document has a journal")
        .to_owned()
}

/// A save as the program's loop runs one: the snapshot now (the journals
/// flushed as after any request), the file written and the answer made
/// later, by the returned closure, which also flushes the journals.
pub fn save_later(e: &mut Engine, params: Value) -> Box<dyn FnOnce(&mut Engine) -> Answer> {
    match e.dispatch("doc.save", params) {
        Reply::Later(work) => {
            e.flush_journals();
            Box::new(move |e: &mut Engine| {
                let answer = work()(e);
                e.flush_journals();
                answer
            })
        }
        Reply::Now(answer) => {
            e.flush_journals();
            Box::new(move |_: &mut Engine| answer)
        }
    }
}

/// Recovers the journal at `path` in a fresh engine with these options.
pub fn recovered(journal: &Path, options: Options) -> Result<(Engine, DocId), String> {
    let mut e = Engine::with_options(0, options);
    let id = e.recover(journal).map_err(|why| why.english())?;
    Ok((e, id))
}

/// What a feature session needs: the shapes the app asks for after every
/// build, and the requests it makes.
pub mod flows {
    use super::*;
    use cad_occt::Kind;
    use serde_json::{Value, json};

    pub fn shape(e: &mut Engine, doc: DocId, object: &str, part: &str) -> Value {
        call(
            e,
            "shape.tessellate",
            json!({"doc": doc, "object": object, "part": part,
                   "linear_deflection": 0.05, "angular_deflection": 15.0}),
        )
    }

    /// `[min, max]` of a mesh's bounds.
    pub fn bounds(v: &Value) -> [[f64; 3]; 2] {
        serde_json::from_value(v["bbox"].clone()).unwrap()
    }

    pub fn faces(v: &Value) -> usize {
        v["faces"].as_array().map_or(0, Vec::len)
    }

    pub fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    pub fn begin(e: &mut Engine, doc: DocId, name: &str) {
        call(
            e,
            "doc.transaction_begin",
            json!({"doc": doc, "name": name}),
        );
    }

    pub fn commit(e: &mut Engine, doc: DocId) {
        call(e, "doc.transaction_commit", json!({"doc": doc}));
    }

    pub fn abort(e: &mut Engine, doc: DocId) {
        call(e, "doc.transaction_abort", json!({"doc": doc}));
    }

    /// The feature made, built.
    pub fn create(e: &mut Engine, doc: DocId, spec: Value) -> String {
        let r = call(e, "feature.create", json!({"doc": doc, "call": spec}));
        assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
        r["feature"].as_str().unwrap().to_owned()
    }

    /// The feature updated, built.
    pub fn update(e: &mut Engine, doc: DocId, f: &str, spec: Value) -> Value {
        let r = call(
            e,
            "feature.update",
            json!({"doc": doc, "feature": f, "call": spec}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
        r
    }

    /// An update that builds nothing: why, in the failure's words.
    pub fn failure(e: &mut Engine, doc: DocId, f: &str, spec: Value) -> String {
        let r = call(
            e,
            "feature.update",
            json!({"doc": doc, "feature": f, "call": spec}),
        );
        assert_eq!(r["recompute"]["ok"], false, "it built");
        let said = english(&r["recompute"]["failures"][0]["message"]);
        assert!(!said.is_empty(), "{r}");
        said
    }

    /// The bodies at the bar, as the tree lists them: (name, id).
    pub fn bodies(e: &mut Engine, doc: DocId) -> Vec<(String, String)> {
        tree(e, doc)["part"]["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| {
                (
                    b["name"].as_str().unwrap().to_owned(),
                    b["id"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    /// The part's face holding `p`, by its number on the part at the bar.
    pub fn face_at(e: &Engine, doc: DocId, p: [f64; 3]) -> String {
        let all = e.docs[&doc].bodies_at_bar().expect("bodies");
        let mut n = 0;
        for b in all.iter() {
            for i in 1..=b.shape.faces.len() as u32 {
                let f = b.shape.topology.faces[i as usize - 1];
                if (0..3).any(|k| p[k] < f.low[k] - 1e-6 || p[k] > f.high[k] + 1e-6) {
                    continue;
                }
                let face = b.shape.shape.sub_shape(Kind::Face, i).unwrap();
                if face.distances_of(&[p]).unwrap()[0] < 1e-6 {
                    return format!("Face{}", n + i);
                }
            }
            n += b.shape.faces.len() as u32;
        }
        panic!("no face at {p:?}")
    }

    /// The part's straight or round edge holding `p`, by its number.
    pub fn edge_holding(e: &Engine, doc: DocId, p: [f64; 3]) -> String {
        let all = e.docs[&doc].bodies_at_bar().expect("bodies");
        let mut n = 0;
        for b in all.iter() {
            for i in 1..=b.shape.edges.len() as u32 {
                let info = b.shape.topology.edges[i as usize - 1];
                if (0..3).any(|k| p[k] < info.low[k] - 1e-6 || p[k] > info.high[k] + 1e-6) {
                    continue;
                }
                let edge = b.shape.shape.sub_shape(Kind::Edge, i).unwrap();
                if edge.distances_of(&[p]).unwrap()[0] < 1e-6 {
                    return format!("Edge{}", n as u32 + i);
                }
            }
            n += b.shape.edges.len();
        }
        panic!("no edge at {p:?}")
    }

    /// The part's vertex at `p`, by its number.
    pub fn vertex_at(e: &Engine, doc: DocId, p: [f64; 3]) -> String {
        let all = e.docs[&doc].bodies_at_bar().expect("bodies");
        let mut n = 0;
        for b in all.iter() {
            for (i, v) in b.shape.topology.vertices.iter().enumerate() {
                if (0..3).all(|k| (v[k] - p[k]).abs() < 1e-6) {
                    return format!("Vertex{}", n + i + 1);
                }
            }
            n += b.shape.vertices.len();
        }
        panic!("no vertex at {p:?}")
    }

    /// A sketch on a base plane with `geometry` drawn in it, nothing to solve.
    pub fn sketch_of(e: &mut Engine, doc: DocId, plane: &str, geometry: Vec<Geometry>) -> String {
        let made = call(
            e,
            "sketch.create",
            json!({"doc": doc, "support": {"on": "base_plane", "plane": plane}}),
        );
        let sketch = made["sketch"].as_str().unwrap().to_owned();
        let ops: Vec<Value> = geometry
            .into_iter()
            .map(|g| json!({"op": "add_geometry", "geometry": g}))
            .collect();
        call(
            e,
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": ops}),
        );
        sketch
    }

    pub fn line(a: [f64; 2], b: [f64; 2]) -> Geometry {
        Geometry::Line { start: a, end: b }
    }

    pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<Geometry> {
        let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect()
    }

    pub fn point(x: f64, y: f64) -> Geometry {
        Geometry::Point { at: [x, y] }
    }

    /// Undo, the bodies as they were; redo, the bodies as they are.
    pub fn undo_redo(
        e: &mut Engine,
        doc: DocId,
        before: &[(String, String)],
        after: &[(String, String)],
    ) {
        call(e, "doc.undo", json!({"doc": doc}));
        assert_eq!(bodies(e, doc), before, "undone");
        call(e, "doc.redo", json!({"doc": doc}));
        assert_eq!(bodies(e, doc), after, "done again");
    }

    /// The volume of the part's body `i` (the part's mass properties).
    pub fn volume_of(e: &mut Engine, doc: DocId, i: usize) -> f64 {
        let m = call(e, "part.mass_properties", json!({"doc": doc}));
        m["bodies"][i]["volume"].as_f64().unwrap()
    }

    /// The whole part's volume.
    pub fn volume(e: &mut Engine, doc: DocId) -> f64 {
        let m = call(e, "part.mass_properties", json!({"doc": doc}));
        m["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["volume"].as_f64().unwrap())
            .sum()
    }

    /// A save and an open in a fresh engine: the document it opens.
    pub fn saved_and_opened(e: &mut Engine, doc: DocId, name: &str) -> (Engine, DocId) {
        let dir = scratch(name);
        let file = dir.join(format!("{name}.vola"));
        call(e, "doc.save", json!({"doc": doc, "path": file}));
        let mut again = Engine::new(0);
        let info = call(&mut again, "doc.open", json!({"path": file}));
        let opened: DocId = serde_json::from_value(info["id"].clone()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        (again, opened)
    }
}
