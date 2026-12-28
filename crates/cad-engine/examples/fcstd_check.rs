//! How much of FreeCAD's part files opens as steps that edit: every file of a
//! folder opened, each step counted as made with its tool or as a fixed shape,
//! and the part compared with the file's own.
//!
//! `cargo run --release -p cad-engine --example fcstd_check -- folder [-v]`
//!
//! Each file is opened by a process of its own, a few at a time, stopped after
//! a time limit: one that crashes or never ends is a line of the report.
//! `fcstd_check file.FCStd` opens one, and prints its steps and its tree.
//!
//! `fcstd_check list.json work [-v]` opens the assemblies a list names (each its
//! `side`, `dir` and `path`, from the folder `asm/<side>` beside the list), and
//! counts their components, the steps of their parts, and their joints:
//! which came as mates, by kind, and why the others did not.
//! `fcstd_check file.FCStd --assembly` opens one.
//!
//! With `--again` each part is then built once more from nothing, and once with
//! its first extrude a tenth longer: whether the first comes out the same, and
//! how many features do not build in the second.

use cad_engine::fcstd::{Doc, How, Report, open, open_assembly, opens_as_assembly};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const AT_ONCE: usize = 6;
const LIMIT: Duration = Duration::from_secs(60);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = PathBuf::from(args.first().expect("a folder or a file"));
    let has = |f: &str| args.iter().any(|a| a == f);
    if path.is_dir() {
        folder(&path, has("-v"), has("--again"));
    } else if path.extension().is_some_and(|x| x == "json") {
        assemblies(&path, &args[1], has("-v"));
    } else if has("--assembly") {
        let v = one_assembly(&path);
        if has("--json") {
            println!("{v}");
        } else {
            println!("{v:#}");
        }
    } else {
        let v = one(&path, has("--again"));
        if has("--json") {
            println!("{v}");
        } else {
            told(&v);
        }
    }
}

/// One file opened, as JSON: its steps, whether its results match, its tree.
fn one(path: &Path, again: bool) -> Value {
    let started = Instant::now();
    let bytes = std::fs::read(path).expect("the file is read");
    let label = path.file_stem().unwrap_or_default().to_string_lossy();
    let (mut d, report) = match open(cad_core::ids::DocId(1), bytes, &label, &Default::default()) {
        Ok(x) => x,
        Err(why) => return json!({ "refused": why.english() }),
    };
    let steps: Vec<Value> = report
        .steps
        .iter()
        .map(|s| {
            let (how, why) = match &s.how {
                How::Editable => ("editable", None),
                How::Tool(w) => ("tool", Some(w)),
                How::Fixed(w) => ("fixed", Some(w)),
                How::Shape => ("shape", None),
                How::Nothing(w) => ("nothing", Some(w)),
            };
            json!({
                "name": s.name, "what": s.what, "how": how, "live": s.live,
                "add_on": why.is_some_and(cad_engine::fcstd::Why::is_an_add_ons),
                "why": why.map(|w| w.text.english().to_string()),
                "detail": why.map(|w| w.detail.clone()),
            })
        })
        .collect();
    let results: Vec<Value> = report
        .results
        .iter()
        .map(|(n, r)| json!([n, r.as_ref().err()]))
        .collect();
    let failed: Vec<String> = d
        .model
        .doc
        .order()
        .iter()
        .filter_map(|id| match d.results.get(*id).map(|b| &b.result) {
            Some(Err(e)) => Some(format!("{}: {}", d.label_of(*id), e.message.english())),
            _ => None,
        })
        .collect();
    let tree: Vec<String> = d
        .model
        .doc
        .order()
        .iter()
        .map(|id| d.label_of(*id).to_string())
        .collect();
    let (same, edited) = if again {
        (Some(same_again(&mut d)), longer(&mut d))
    } else {
        (None, None)
    };
    json!({
        "same_again": same, "failed_longer": edited,
        "steps": steps, "results": results, "failed": failed, "tree": tree,
        "relations": report.relations, "left_out": report.left_out,
        "copies": report.copies, "copies_left_out": report.copies_left_out,
        "variables": d.model.doc.variables().list.len(),
        "bound": d.model.doc.objects().map(|o| o.bindings.exprs.len()).sum::<usize>(),
        "seconds": started.elapsed().as_secs_f64(),
    })
}

/// How many steps `r` has, how many of them edit, and how many of those the part
/// follows; and how many results are not the file's.
fn counts(r: &Report) -> [usize; 4] {
    let steps = || r.steps.iter().filter(|s| !matches!(s.how, How::Shape));
    let edit = || steps().filter(|s| matches!(s.how, How::Editable));
    [
        steps().count(),
        edit().count(),
        edit().filter(|s| s.live).count(),
        r.results.iter().filter(|(_, r)| r.is_err()).count(),
    ]
}

/// One assembly opened, as JSON.
fn one_assembly(path: &Path) -> Value {
    let started = Instant::now();
    let bytes = std::fs::read(path).expect("the file is read");
    let label = path.file_stem().unwrap_or_default().to_string_lossy();
    let id = cad_core::ids::DocId(1);
    let opened = open_assembly(
        id,
        path,
        bytes,
        &label,
        &Default::default(),
        &Default::default(),
    );
    let (d, r) = match opened {
        Ok(x) => x,
        Err(why) => return json!({ "refused": why.english() }),
    };
    let steps = r.parts.iter().fold([0; 4], |n, (_, r)| {
        let c = counts(r);
        [0, 1, 2, 3].map(|k| n[k] + c[k])
    });
    let joints: Vec<Value> = r
        .joints
        .iter()
        .map(|j| {
            json!([
                j.label,
                j.kind,
                j.came.as_ref().ok(),
                j.came.as_ref().err().map(|e| format!("{e:?}")),
                j.detail,
            ])
        })
        .collect();
    let named = |l: &[cad_engine::fcstd::LeftOut]| -> Vec<Value> {
        l.iter()
            .map(|l| json!([l.label, l.why.english()]))
            .collect()
    };
    let failed: Vec<Value> = r
        .parts
        .iter()
        .flat_map(|(part, r)| r.steps.iter().map(move |s| (part, s)))
        .filter_map(|(part, s)| {
            let (how, why) = match &s.how {
                How::Tool(w) => ("tool", w),
                How::Fixed(w) => ("fixed", w),
                How::Nothing(w) => ("nothing", w),
                How::Editable | How::Shape => return None,
            };
            let why = format!("{} ({})", why.text.english(), why.detail);
            Some(json!([part, format!("{} {}: {how}", s.what, s.name), why]))
        })
        .collect();
    let unlike: Vec<Value> = r
        .parts
        .iter()
        .flat_map(|(part, r)| r.results.iter().map(move |x| (part, x)))
        .filter_map(|(part, (n, r))| Some(json!([part, n, r.as_ref().err()?])))
        .collect();
    let tree = cad_engine::fcstd::outline(&d);
    let redundant = tree.iter().filter(|l| l.ends_with(" Redundant")).count();
    json!({
        "failed": failed, "unlike_bodies": unlike,
        "parts": r.parts.len(), "steps": steps[0], "editable": steps[1], "live": steps[2],
        "unlike": steps[3],
        "kept": named(&r.kept), "bare": r.bare, "components": r.placed, "right": r.right,
        "sub_assemblies": r.sub_assemblies, "grounded": r.grounded, "lost": r.lost,
        "left_out": named(&r.left_out), "joints": joints, "moved": r.moved,
        "redundant": redundant, "tree": tree, "leaves": cad_engine::fcstd::leaves(&d),
        "seconds": started.elapsed().as_secs_f64(),
    })
}

fn assemblies(list: &Path, side: &str, more: bool) {
    let here = list
        .parent()
        .unwrap_or(Path::new(""))
        .join("asm")
        .join(side);
    let text = std::fs::read_to_string(list).expect("the list is read");
    let all: Vec<Value> = serde_json::from_str(&text).expect("a list");
    let word = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let mine: Vec<&Value> = all.iter().filter(|v| word(v, "side") == side).collect();
    let files: Vec<PathBuf> = mine
        .iter()
        .map(|v| here.join(word(v, "dir")).join(word(v, "path")))
        .collect();
    let done = side_by_side(&files, "--assembly", LIMIT * 5);
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();
    let mut kinds: BTreeMap<String, [usize; 2]> = BTreeMap::new();
    let mut why: BTreeMap<(String, String), (usize, String)> = BTreeMap::new();
    for (i, v) in done {
        let name = word(mine[i], "dir");
        let mut add = |k: &str, n: f64| *totals.entry(k.to_owned()).or_default() += n;
        add("files", 1.0);
        if let Some(s) = v["stopped"].as_str().or(v["refused"].as_str()) {
            add(&format!("files: {s}"), 1.0);
            println!("{name}: {s} [{}]", word(mine[i], "path"));
            continue;
        }
        add("files opened", 1.0);
        let n = |k: &str| v[k].as_f64().unwrap_or(0.0);
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        let joints = list("joints");
        let came = joints.iter().filter(|j| !j[2].is_null()).count();
        println!(
            "{name}: {} components ({} right), {} parts, {} sub-assemblies, {} of {} steps edit, {} of {} joints, {} lost, {} left out, moved {:.1e}, {:.1} s [{}]",
            v["components"],
            v["right"],
            v["parts"],
            v["sub_assemblies"],
            v["editable"],
            v["steps"],
            came,
            joints.len(),
            list("lost").len(),
            list("left_out").len(),
            n("moved"),
            n("seconds"),
            word(mine[i], "path"),
        );
        for k in [
            "components",
            "right",
            "parts",
            "sub_assemblies",
            "steps",
            "editable",
            "live",
            "unlike",
            "grounded",
            "redundant",
        ] {
            add(k, n(k));
        }
        for k in ["lost", "left_out", "kept", "bare", "joints"] {
            add(k, list(k).len() as f64);
        }
        add("joints as mates", came as f64);
        add("mates", joints.iter().filter_map(|j| j[2].as_f64()).sum());
        if n("moved") > 0.0 {
            add("files where something settled", 1.0);
        }
        for j in &joints {
            let kind = kinds.entry(word_at(j, 1)).or_default();
            kind[usize::from(j[2].is_null())] += 1;
            if !j[3].is_null() {
                let e = why.entry((word_at(j, 1), word_at(j, 3))).or_default();
                e.0 += 1;
                if e.1.is_empty() {
                    e.1 = format!("{name}: {}", word_at(j, 0));
                }
                if more {
                    println!("    joint {}: {} {} {}", j[0], j[1], j[3], j[4]);
                }
            }
        }
        let kept = list("kept").into_iter().map(|l| ("geometry alone", l));
        let left = list("left_out").into_iter().map(|l| ("left out", l));
        for (what, l) in left.chain(kept) {
            let e = why.entry((what.to_owned(), word_at(&l, 1))).or_default();
            e.0 += 1;
            if e.1.is_empty() {
                e.1 = format!("{name}: {}", word_at(&l, 0));
            }
        }
        if more {
            for l in list("lost") {
                println!("    lost {l}");
            }
            for k in ["left_out", "unlike_bodies", "bare", "failed"] {
                for l in list(k) {
                    println!("    {k} {l}");
                }
            }
        }
    }
    println!();
    for (k, n) in &totals {
        println!("{n:6} {k}");
    }
    println!("\njoint: as mates, left out");
    for (k, [a, b]) in kinds {
        println!("{a:5} {b:5}  {k}");
    }
    println!("\nwhy not");
    let mut why: Vec<_> = why.into_iter().collect();
    why.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    for ((what, w), (n, first)) in why {
        println!("{n:5}  {what}: {w} [{first}]");
    }
}

fn word_at(v: &Value, at: usize) -> String {
    v[at].as_str().unwrap_or_default().to_owned()
}

/// The features that do not build.
fn failing(d: &Doc) -> usize {
    let order = d.model.doc.order();
    order
        .iter()
        .filter(|id| matches!(d.results.get(**id).map(|b| &b.result), Some(Err(_))))
        .count()
}

/// The volume and area of each body.
fn weights(d: &Doc) -> Vec<(f64, f64)> {
    let bodies = d.bodies(cad_engine::part::Upto::Bar);
    bodies
        .iter()
        .map(|b| {
            let m = b.shape.shape.mass_properties();
            m.map_or((0.0, 0.0), |m| (m.volume, m.area))
        })
        .collect()
}

/// Whether the part built from nothing is the part as it was opened.
fn same_again(d: &mut Doc) -> bool {
    let (was, failed) = (weights(d), failing(d));
    d.results = Default::default();
    d.rebuild(&Default::default());
    let now = weights(d);
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.abs().max(1.0);
    failing(d) == failed
        && was.len() == now.len()
        && was
            .iter()
            .zip(&now)
            .all(|(a, b)| near(a.0, b.0) && near(a.1, b.1))
}

/// How many features do not build with the part's first extrude of a length a
/// tenth longer; none where it has none.
fn longer(d: &mut Doc) -> Option<usize> {
    let first = d.model.doc.order().iter().copied().find_map(|id| {
        let x = d.model.doc.get(id)?;
        let v = cad_model::Data::number(&x.data, "end.length")?;
        x.bindings.is_empty().then_some((id, v))
    })?;
    d.model.begin("Edit").ok()?;
    let set = d.model.set(first.0, |x| {
        let _ = cad_model::Data::set_number(&mut x.data, "end.length", first.1 * 1.1);
    });
    set.ok()?;
    d.model.commit().ok()?;
    d.rebuild(&Default::default());
    Some(failing(d))
}

fn told(v: &Value) {
    for s in v["steps"].as_array().into_iter().flatten() {
        println!(
            "{:9} {} {:24} {:30} {} [{}]",
            s["how"].as_str().unwrap_or_default(),
            if s["live"] == true { " " } else { "x" },
            s["name"].as_str().unwrap_or_default(),
            s["what"].as_str().unwrap_or_default(),
            s["why"].as_str().unwrap_or_default(),
            s["detail"].as_str().unwrap_or_default(),
        );
    }
    println!("results {}", v["results"]);
    println!("failed {}", v["failed"]);
    println!("tree {}", v["tree"]);
    println!(
        "{} relations, {} left out, {:.1} s {}",
        v["relations"],
        v["left_out"],
        v["seconds"].as_f64().unwrap_or(0.0),
        v["refused"]
    );
}

/// `path` opened by a process of its own; what stopped it, where it did not
/// answer.
fn apart(path: &Path, how: &str, limit: Duration) -> Value {
    let me = std::env::current_exe().expect("this program");
    let mut child = Command::new(me)
        .arg(path)
        .args(["--json", how])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("started");
    let mut out = child.stdout.take().expect("its output");
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = out.read_to_string(&mut text);
        text
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) if started.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return json!({ "stopped": "time" });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    let text = reader.join().unwrap_or_default();
    text.lines()
        .last()
        .and_then(|l| serde_json::from_str(l).ok())
        .unwrap_or_else(|| json!({ "stopped": "crash" }))
}

/// Each of `files` opened, a few at a time.
fn side_by_side(files: &[PathBuf], how: &str, limit: Duration) -> BTreeMap<usize, Value> {
    let next = Mutex::new(0usize);
    let done = Mutex::new(BTreeMap::new());
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE {
            s.spawn(|| {
                loop {
                    let i = {
                        let mut n = next.lock().expect("a count");
                        *n += 1;
                        *n - 1
                    };
                    let Some(path) = files.get(i) else {
                        break;
                    };
                    let v = apart(path, how, limit);
                    done.lock().expect("the answers").insert(i, v);
                }
            });
        }
    });
    done.into_inner().expect("the answers")
}

fn folder(dir: &Path, more: bool, again: bool) {
    let how = if again { "--again" } else { "" };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("the folder is read")
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("fcstd"))
        })
        .collect();
    files.sort();
    let done = side_by_side(&files, how, LIMIT);
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut why: BTreeMap<(String, String), (usize, String)> = BTreeMap::new();
    let mut kinds: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    let mut add = |k: &str, n: usize| *totals.entry(k.to_owned()).or_default() += n;
    for (i, v) in done {
        let name = files[i].file_name().unwrap_or_default().to_string_lossy();
        add("files", 1);
        let bytes = std::fs::read(&files[i]).unwrap_or_default();
        if opens_as_assembly(bytes) {
            add("files that open as assemblies in the app", 1);
            println!("{name}: opens as an assembly in the app");
        }
        if let Some(s) = v["stopped"].as_str().or(v["refused"].as_str()) {
            add(&format!("files: {s}"), 1);
            println!("{name}: {s}");
            continue;
        }
        let steps = v["steps"].as_array().cloned().unwrap_or_default();
        let count = |how: &str| steps.iter().filter(|s| s["how"] == how).count();
        let (yes, tool, fixed) = (count("editable"), count("tool"), count("fixed"));
        let results = v["results"].as_array().cloned().unwrap_or_default();
        let wrong = results.iter().filter(|r| !r[1].is_null()).count();
        let failed = v["failed"].as_array().map_or(0, Vec::len);
        let live = steps
            .iter()
            .filter(|s| s["how"] == "editable" && s["live"] == true)
            .count();
        println!(
            "{name}: {} steps, {yes} editable ({live} the part follows), {tool} fixed tools, {fixed} fixed, {} shapes; {}{} {:.1} s",
            yes + tool + fixed + count("nothing"),
            count("shape"),
            match (results.len(), wrong) {
                (0, _) => "nothing to compare".to_owned(),
                (_, 0) => "matches".to_owned(),
                (n, w) => format!("DIFFERS in {w} of {n}"),
            },
            if failed > 0 {
                format!(", {failed} FAILED")
            } else {
                String::new()
            },
            v["seconds"].as_f64().unwrap_or(0.0),
        );
        let addons = steps.iter().filter(|s| s["add_on"] == true).count();
        add("steps: fixed, an add-on's", addons);
        let number = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
        add("copies", number("copies"));
        add("copies left out", number("copies_left_out"));
        add("variables", number("variables"));
        add("numbers that follow them", number("bound"));
        add("steps: editable", yes);
        add("steps: editable, and the part follows them", live);
        add("steps: tool fixed", tool);
        add("steps: fixed, any other", fixed.saturating_sub(addons));
        add("steps: nothing", count("nothing"));
        add("shapes with no steps", count("shape"));
        add("relations", v["relations"].as_u64().unwrap_or(0) as usize);
        add(
            "relations left out",
            v["left_out"].as_u64().unwrap_or(0) as usize,
        );
        add("features failed", failed);
        if yes + tool + fixed + count("nothing") > 0 {
            add("files with steps", 1);
            if tool + fixed + count("nothing") == 0 {
                add("files with steps: all editable", 1);
            }
        } else if count("shape") > 0 {
            add("files of shapes alone", 1);
        } else {
            add("files with neither", 1);
        }
        match v["same_again"].as_bool() {
            Some(true) => add("again: files the same built from nothing", 1),
            Some(false) => {
                add("again: files NOT the same built from nothing", 1);
                println!("    not the same built from nothing");
            }
            None => {}
        }
        match v["failed_longer"].as_u64() {
            Some(0) => add("again: files that build with the first extrude longer", 1),
            Some(n) => {
                add("again: files with failures, the first extrude longer", 1);
                println!("    {n} fail with the first extrude longer");
            }
            None => {}
        }
        if results.is_empty() {
            add("files with nothing to compare", 1);
        } else if wrong == 0 {
            add("files that match", 1);
        } else {
            add("files that DIFFER", 1);
        }
        for s in &steps {
            let what = s["what"].as_str().unwrap_or_default();
            let k = kinds.entry(what.to_owned()).or_default();
            match s["how"].as_str() {
                Some("editable") => k[0] += 1,
                Some("tool") => k[1] += 1,
                Some("shape") => {}
                _ => k[2] += 1,
            }
            if let Some(w) = s["why"].as_str() {
                let e = why.entry((what.to_owned(), w.to_owned())).or_default();
                e.0 += 1;
                let detail = s["detail"].as_str().unwrap_or_default();
                if more {
                    println!("    {} {what}: {w} [{detail}]", s["name"]);
                }
                if e.1.is_empty() {
                    e.1 = format!("{name}: {detail}");
                }
            }
        }
    }
    println!();
    for (k, n) in &totals {
        println!("{n:6} {k}");
    }
    println!("\nkind: editable, fixed tool, fixed or nothing");
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, k)| std::cmp::Reverse(k.iter().sum::<usize>()));
    for (k, [a, b, c]) in kinds {
        println!("{a:5} {b:5} {c:5}  {k}");
    }
    println!("\nwhy not");
    let mut why: Vec<_> = why.into_iter().collect();
    why.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    for ((what, w), (n, first)) in why {
        println!("{n:5}  {what}: {w} [{first}]");
    }
}
