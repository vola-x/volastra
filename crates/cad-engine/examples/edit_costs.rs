//! What changing one feature of a part costs: each extrude's length, each
//! plane's offset and each thicken's thickness raised a little on its own,
//! the part rebuilt, then taken back. Of what was built again, how much came
//! to the very result it had before, body by body: work an edit need not do.
//!
//! With `into=<file>`, everything each edit left is written there, every shape
//! by a hash of its bytes, to hold one build of the engine to another. With
//! `every`, every feature that keeps a length, an angle or a radius is edited,
//! sketches too; with `suppress`, features are suppressed in turn instead of
//! edited; with `opened`, the first rebuild is left out, so the edits are of
//! the part as its file kept it; with `afresh`, each edit builds all that is out
//! of date, keeping nothing of what it was: what keeping is held to, line for
//! line. `near` writes numbers out instead of hashes, to see how far two are
//! apart.
//!
//! With `variables`, each variable that is a number is changed instead, and with
//! `configurations` another configuration is made, it and the default changed in
//! those and in features left out and shown in turn, then each the part has, all
//! as the app asks it.
//!
//! `cargo run --release -p cad-engine --example edit_costs -- part.vola [every-nth] [change in mm] [into=<file>] [every | suppress | variables | configurations] [opened] [afresh] [near]`
use cad_engine::Engine;
use cad_features::{Built, Feature};
use cad_model::ObjectId;
use cad_occt::Cancel;
use cad_topo::NamedShape;
use rayon::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::time::Instant;

/// What a shape says of itself, and its names, as one number.
fn hash(s: &NamedShape) -> u128 {
    let mut bytes = s.shape.itself().expect("the shape written");
    for list in [&s.faces, &s.edges, &s.vertices] {
        for e in list.iter() {
            bytes.extend_from_slice(format!("{e:?}").as_bytes());
        }
    }
    bytes.extend_from_slice(format!("{:?}", *s.topology).as_bytes());
    xxhash_rust::xxh3::xxh3_128(&bytes)
}

/// What each object of `ids` came to, as one number.
fn came_to(results: &cad_model::Results<Built>, ids: &[ObjectId]) -> HashMap<ObjectId, u128> {
    let results: BTreeMap<_, _> = results.built.iter().collect();
    ids.par_iter()
        .filter_map(|id| {
            let built = results.get(id)?;
            let text = match built.result.as_ref().map(|r| &**r) {
                Ok(Built::Solid { bodies, .. }) => bodies
                    .iter()
                    .filter(|b| b.changed_by == *id)
                    .map(|b| format!("{} {:x} ", b.id.0, hash(&b.shape)))
                    .collect::<String>(),
                Ok(Built::Sketch { wires, .. }) => {
                    format!("{:?}", wires.as_ref().map(hash))
                }
                Ok(Built::Datum(d)) => format!("{:?}", d.frame),
                Err(e) => format!("failed {}", e.message),
            };
            Some((*id, xxhash_rust::xxh3::xxh3_128(text.as_bytes())))
        })
        .collect()
}

/// Shapes told already, by the body they are of: a body is passed on by
/// every feature after the one that made it.
#[derive(Default)]
struct Told {
    shapes: std::sync::Mutex<HashMap<u64, Vec<(NamedShape, String)>>>,
    near: bool,
}

impl Told {
    fn of(&self, body: u64, s: &NamedShape) -> String {
        let known = |list: &Vec<(NamedShape, String)>| {
            list.iter()
                .find(|(x, _)| x.shares(s))
                .map(|(_, h)| h.clone())
        };
        if let Some(h) = self
            .shapes
            .lock()
            .expect("a shape")
            .get(&body)
            .and_then(known)
        {
            return h;
        }
        let h = self.say(s);
        let mut all = self.shapes.lock().expect("a shape");
        all.entry(body).or_default().push((s.clone(), h.clone()));
        h
    }

    fn say(&self, s: &NamedShape) -> String {
        match self.near {
            true => near(s),
            false => format!("{:x}", hash(s)),
        }
    }
}

/// What a shape is but for its last digits, which reading it from a file may
/// change: its elements' names, and its numbers written out.
fn near(s: &NamedShape) -> String {
    let mut names = vec![];
    for list in [&s.faces, &s.edges, &s.vertices] {
        for e in list.iter() {
            names.extend_from_slice(format!("{e:?}").as_bytes());
        }
    }
    let m = s.shape.mass_properties().expect("weighed");
    let sum = |k: usize| s.topology.vertices.iter().map(|v| v[k]).sum::<f64>();
    format!(
        "names {:x} of {} {} {} solids {} volume {:.12e} area {:.12e} vertices {:.12e} {:.12e} {:.12e}",
        xxhash_rust::xxh3::xxh3_128(&names),
        s.faces.len(),
        s.edges.len(),
        s.vertices.len(),
        s.topology.solids,
        m.volume,
        m.area,
        sum(0),
        sum(1),
        sum(2),
    )
}

/// All `id` came to, as text: its bodies, those it passed on too, its own
/// shape, what its references found.
fn whole(results: &cad_model::Results<Built>, id: ObjectId, told: &Told) -> String {
    let Some(built) = results.built.get(&id) else {
        return "nothing".into();
    };
    match built.result.as_ref().map(|r| &**r) {
        Ok(Built::Solid {
            bodies,
            tool,
            verdicts,
            refs,
            gaps,
            met,
            ..
        }) => {
            let mut t = String::new();
            for b in bodies.iter() {
                t += &format!(
                    "body {} by {} from {:?} sheet {:?} {}\n",
                    b.id.0,
                    b.changed_by.0,
                    b.from,
                    b.sheet,
                    told.of(b.id.0, &b.shape)
                );
            }
            t += &format!("tool {:?}\n", tool.as_ref().map(|t| told.say(t)));
            match told.near {
                true => t,
                false => {
                    t + &format!("verdicts {verdicts:?}\nrefs {refs:?}\ngaps {gaps:?}\nmet {met:?}")
                }
            }
        }
        Ok(Built::Sketch { wires, placed }) => {
            if told.near {
                return format!("sketch {:?}", wires.as_ref().map(|w| told.say(w)));
            }
            format!("sketch {:?}\n", wires.as_ref().map(hash))
                + &placed.as_ref().map_or(String::new(), |p| {
                    format!(
                        "plane {:?}\nstate {:?}\nmissing {:?}\ngiven {:?}",
                        p.plane, p.state, p.missing, p.given
                    )
                })
        }
        Ok(Built::Datum(d)) => format!("datum {d:?}"),
        Err(e) => format!("failed {}: {}: {}", e.summary, e.message, e.detail),
    }
}

/// What every object came to, side by side.
fn wholes(results: &cad_model::Results<Built>, ids: &[ObjectId], near: bool) -> Vec<String> {
    let told = Told {
        near,
        ..Told::default()
    };
    ids.par_iter()
        .map(|id| whole(results, *id, &told))
        .collect()
}

/// Writes what every object came to, after `edit`.
fn write(
    into: &mut Option<impl Write>,
    edit: &str,
    order: &[ObjectId],
    results: &cad_model::Results<Built>,
    near: bool,
) {
    let Some(into) = into else {
        return;
    };
    for (id, came) in order.iter().zip(wholes(results, order, near)) {
        for line in came.lines() {
            writeln!(into, "{edit} | {} | {line}", id.0).expect("written");
        }
    }
}

/// Leaves the next rebuild nothing to keep: no result, no part of one, nor
/// where two faces were found to meet.
fn keep_nothing(results: &mut cad_model::Results<Built>) {
    results.keep_nothing();
    cad_occt::surfaces::forget_kept();
}

/// The part changed as the app asks for it, each request timed, and what every
/// object came to written after each: its variables changed one at a time and
/// undone, or two configurations shown in turn.
fn asked(e: &mut Engine, nth: usize, afresh: bool, near: bool, into: &mut Option<impl Write>) {
    let doc = e.docs.keys().next().copied().expect("the part");
    let mut costs: Vec<f64> = vec![];
    let mut ask = |e: &mut Engine, what: &str, method: &str, mut params: Value| -> Option<Value> {
        params["doc"] = json!(doc);
        let d = e.docs.get_mut(&doc).expect("the part");
        if afresh {
            keep_nothing(&mut d.results);
        }
        let t = Instant::now();
        let answer = e.handle(method, params);
        let secs = t.elapsed().as_secs_f64();
        costs.push(secs);
        println!(
            "{secs:7.2} s  {what}{}",
            match &answer {
                Ok(_) => String::new(),
                Err(why) => format!(": refused, {}", why.message),
            }
        );
        let d = &e.docs[&doc];
        write(into, what, d.model.doc.order(), &d.results, near);
        answer.ok().map(|a| a.0)
    };
    let (tree, _) = e
        .handle("doc.tree", json!({ "doc": doc }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    let numbers: Vec<(String, f64)> = tree["part"]["variables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let x: f64 = v["expression"].as_str()?.trim().parse().ok()?;
            (x != 0.0).then(|| (v["name"].as_str().unwrap_or_default().to_owned(), x))
        })
        .step_by(nth.max(1))
        .collect();
    // a little more; a small whole number may be a count
    let more = |x: f64| match x.fract() == 0.0 && x.abs() < 12.0 {
        true => x + x.signum(),
        false => (x * 1.01 * 1e6).round() / 1e6,
    };
    if !std::env::args().any(|a| a == "configurations") {
        for (name, x) in &numbers {
            let to = json!({"name": name, "expression": more(*x).to_string()});
            ask(e, name, "variable.set", to);
            ask(e, &format!("{name} undone"), "doc.undo", json!({}));
        }
        return;
    }
    let made = ask(e, "made", "configuration.add", json!({"name": "Second"})).expect("made");
    let all = made["part"]["configurations"].as_array().expect("two");
    let id = |c: &Value| c["id"].clone();
    let first = all.iter().find(|c| c["default"] == true).map(id);
    let second = all.iter().find(|c| c["showing"] == true).map(id);
    let (first, second) = (first.expect("a default"), second.expect("one shown"));
    let features: Vec<Value> = made["part"]["features"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| f["name"].clone())
        .collect();
    for (k, (name, x)) in numbers.iter().enumerate() {
        // the one showing followed, the other the table's alone
        let which = [&second, &first][k % 2];
        let value = json!({"id": which, "variable": name, "expression": more(*x).to_string()});
        ask(
            e,
            &format!("{name} in {which}"),
            "configuration.set_value",
            value,
        );
        if let Some(f) = features.get(features.len() * (k + 1) / (numbers.len() + 1)) {
            let out = json!({"id": which, "features": [f], "left_out": true});
            ask(
                e,
                &format!("{f} left out of {which}"),
                "configuration.leave_out",
                out,
            );
        }
        ask(
            e,
            "the first shown",
            "configuration.show",
            json!({"id": first}),
        );
        ask(
            e,
            "the second shown",
            "configuration.show",
            json!({"id": second}),
        );
    }
    // the part's own
    for c in all {
        let shown = format!("{} shown", c["name"]);
        ask(e, &shown, "configuration.show", json!({"id": c["id"]}));
    }
    ask(e, "undone", "doc.undo", json!({}));
}

fn main() {
    let path = std::env::args().nth(1).expect("a file");
    let number = |n| std::env::args().nth(n).and_then(|t| t.parse::<f64>().ok());
    let nth = number(2).unwrap_or(1.0) as usize;
    let by = number(3).unwrap_or(0.05);
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    e.handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    let d = e.docs.values_mut().next().expect("the part");
    let cancel = Cancel::new();
    let told = |w: &str| std::env::args().skip(2).any(|a| a == w);
    let suppress = told("suppress");
    let changed = match told("every") {
        true => nudged,
        false => changed,
    };
    let mut into = std::env::args()
        .find_map(|a| a.strip_prefix("into=").map(String::from))
        .map(|p| std::io::BufWriter::new(std::fs::File::create(p).expect("a file")));
    // everything from this build of the engine: what the file kept may be
    // another's, and an undo would find it again
    if !told("opened") {
        let keep = d.results.keep;
        d.results = cad_model::Results::default();
        d.results.keep = keep;
    }
    d.rebuild_with(&cancel, !told("opened"));
    let order: Vec<ObjectId> = d.model.doc.order().to_vec();
    if told("variables") || told("configurations") {
        write(&mut into, "as it was", &order, &d.results, told("near"));
        return asked(&mut e, nth, told("afresh"), told("near"), &mut into);
    }
    let before = came_to(&d.results, &order);
    write(&mut into, "as it was", &order, &d.results, told("near"));
    let mut costs: Vec<(f64, String)> = vec![];
    let mut same_of = (0, 0);
    let editable: Vec<ObjectId> = order
        .iter()
        .copied()
        .filter(|id| {
            let data = &d.model.doc.get(*id).expect("listed").data;
            match suppress {
                true => !matches!(data, Feature::Sketch(_)),
                false => changed(data, by).is_some(),
            }
        })
        .collect();
    for id in editable.into_iter().step_by(nth.max(1)) {
        let o = d.model.doc.get(id).expect("listed").clone();
        d.model.begin("edit").expect("nothing open");
        d.model
            .set(id, |o| match suppress {
                true => o.suppressed = !o.suppressed,
                false => o.data = changed(&o.data, by).expect("checked"),
            })
            .expect("it is there");
        d.model.commit().expect("open");
        if told("afresh") {
            keep_nothing(&mut d.results);
        }
        let t = Instant::now();
        let report = d.rebuild_with(&cancel, false);
        let secs = t.elapsed().as_secs_f64();
        let after = came_to(&d.results, &report.built);
        let same = report
            .built
            .iter()
            .filter(|x| **x != id && before.get(x) == after.get(x))
            .count();
        same_of.0 += same;
        same_of.1 += report.built.len();
        write(&mut into, &o.label, &order, &d.results, told("near"));
        d.model.undo().expect("a step");
        let t = Instant::now();
        d.rebuild_with(&cancel, false);
        let back = t.elapsed().as_secs_f64();
        costs.push((
            secs,
            format!(
                "{secs:7.2} s  undone {back:6.2} s  {:3} built again, {same:3} of them to what they were  {}",
                report.built.len(),
                o.label
            ),
        ));
    }
    costs.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, line) in &costs {
        println!("{line}");
    }
    let times: Vec<f64> = costs.iter().map(|c| c.0).collect();
    if !times.is_empty() {
        println!(
            "{} edits: half of them under {:.2} s, the mean {:.2} s, the longest {:.2} s; {} of {} features built again came to what they were",
            times.len(),
            times[times.len() / 2],
            times.iter().sum::<f64>() / times.len() as f64,
            times[0],
            same_of.0,
            same_of.1
        );
    }
    eprintln!(
        "{} kB kept of where faces and edges meet",
        cad_occt::surfaces::kept_meetings() / 1024
    );
}

/// `f` with its main length a little more; none where it has none.
fn changed(f: &Feature, by: f64) -> Option<Feature> {
    let mut f = f.clone();
    match &mut f {
        Feature::Extrude(x) => match &mut x.end {
            cad_features::End::Blind { length } => *length += by * length.signum(),
            _ => return None,
        },
        Feature::Datum(x) if x.value != 0.0 => x.value += by,
        Feature::Thicken(x) => x.thickness += by,
        _ => return None,
    }
    Some(f)
}

/// `f` with the first length, angle or radius it keeps a little more, whatever
/// its kind; a sketch's first circle's or arc's radius.
fn nudged(f: &Feature, by: f64) -> Option<Feature> {
    const NAMES: [&str; 9] = [
        "length",
        "thickness",
        "radius",
        "distance",
        "spacing",
        "angle",
        "offset",
        "value",
        "relax",
    ];
    fn walk(v: &mut Value, by: f64) -> bool {
        match v {
            Value::Object(o) => o.iter_mut().any(|(k, v)| match (v.as_f64(), k.as_str()) {
                // where a pick was found, and a sketch's relations, which its
                // build does not solve
                (_, "target" | "refs" | "constraints" | "plane" | "links") => false,
                (Some(x), k) if v.is_f64() && x != 0.0 && NAMES.contains(&k) => {
                    *v = (x + by * x.signum()).into();
                    true
                }
                _ => walk(v, by),
            }),
            Value::Array(a) => a.iter_mut().any(|v| walk(v, by)),
            _ => false,
        }
    }
    let mut v = serde_json::to_value(f).ok()?;
    walk(&mut v, by).then(|| serde_json::from_value(v).ok())?
}
