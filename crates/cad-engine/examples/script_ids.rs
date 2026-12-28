//! A demonstration, an example and not a test: one script
//! whose calls are the part's features, run to show that every element's id
//! stays the same. Each check prints what it found and PASS or FAIL.
//!
//!     cargo run --release -p cad-engine --example script_ids

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_engine::part::Upto;
use cad_engine::script::{self, Report};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// Arguments, a rectangle and circles sketched, an extrude, holes in a loop
/// whose count is an argument, a fillet of edges a query finds, two bodies.
const SCRIPT: &str = r#"arg :length, 80.mm
arg :width, 50.mm
arg :thickness, 8.mm
arg :holes, 4
arg :hole_d, 6.mm
part_number "PL-#{length.to_i}x#{width.to_i}x#{thickness.to_i}-#{holes}x#{hole_d.to_i}"
outline = sketch(:xy, name: "Outline") { |s| s.rectangle([0, 0], [length, width]) }
plate = extrude outline, thickness, name: "Plate"
fillet plate.edges(along: :z), 4.mm

holes.times do |i|
  spot = sketch(:xy) { |s| s.circle([12.mm + i * 11.mm, width / 2], radius: hole_d / 2) }
  extrude spot, thickness, operation: :cut, end: :through_all
end

boss = sketch(:xy) { |s| s.circle([length + 30.mm, width / 2], radius: 10.mm) }
extrude boss, 20.mm, merge: false, name: "Boss"
"#;

fn new_part(e: &mut Engine) -> DocId {
    let (v, _) = e
        .handle("doc.new", json!({"label": "Plate", "part": true}))
        .expect("a new part");
    serde_json::from_value(v["id"].clone()).expect("its id")
}

/// Every element of the part as it is built: kind, id, the object that made it.
fn elements(e: &Engine, doc: DocId) -> BTreeSet<(&'static str, String, u64)> {
    let d = &e.docs[&doc];
    let mut out = BTreeSet::new();
    for b in d.bodies(Upto::Bar).iter() {
        for (kind, list) in [
            ("face", &b.shape.faces),
            ("edge", &b.shape.edges),
            ("vertex", &b.shape.vertices),
        ] {
            for el in list.iter() {
                out.insert((kind, el.id.hex(), el.made_by));
            }
        }
    }
    out
}

fn ids(set: &BTreeSet<(&'static str, String, u64)>, kind: &str) -> BTreeSet<String> {
    set.iter()
        .filter(|x| x.0 == kind)
        .map(|x| x.1.clone())
        .collect()
}

fn run(e: &mut Engine, doc: DocId, source: &str, args: Value) -> Report {
    let r = script::run(e, doc, source, &args);
    if let Err(err) = &r.outcome {
        println!("    the run failed: {err}");
    }
    r
}

fn verdict(ok: bool) -> &'static str {
    if ok { "PASS" } else { "FAIL" }
}

fn keys(r: &Report, ids: &BTreeSet<cad_model::ObjectId>) -> Vec<String> {
    ids.iter()
        .map(|id| {
            r.made
                .get(id)
                .map_or_else(|| format!("#{}", id.0), |(k, _)| k.clone())
        })
        .collect()
}

fn ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1000.0)
}

fn main() {
    // a child: run the script in a fresh process and print every id
    if std::env::args().any(|a| a == "--ids") {
        let mut e = Engine::new(0);
        let doc = new_part(&mut e);
        run(&mut e, doc, SCRIPT, json!({}));
        for (kind, id, by) in elements(&e, doc) {
            println!("{kind} {id} {by}");
        }
        return;
    }

    println!("1. Two fresh processes give every element the same id");
    let me = std::env::current_exe().expect("this program");
    let child = || {
        let out = std::process::Command::new(&me)
            .arg("--ids")
            .output()
            .expect("a child");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let (a, b) = (child(), child());
    let n = a.lines().count();
    println!(
        "    {n} elements in each; the same: {}",
        verdict(n > 0 && a == b)
    );

    let mut e = Engine::new(0);
    let doc = new_part(&mut e);
    let first = run(&mut e, doc, SCRIPT, json!({}));
    let base = elements(&e, doc);
    println!(
        "    in this process too: {} (first run: script {}, builds {}, {} objects built)",
        verdict(a.lines().count() == base.len()),
        ms(first.script),
        ms(first.building),
        first.built.len()
    );

    println!("2. A length changed: every element keeps its id");
    let longer = run(&mut e, doc, SCRIPT, json!({"length": 90.0}));
    let now = elements(&e, doc);
    let same = |k: &str| ids(&base, k) == ids(&now, k);
    println!(
        "    faces {}, edges {}, vertices {}: {} ({} objects built again: {})",
        same("face"),
        same("edge"),
        same("vertex"),
        verdict(same("face") && same("edge") && same("vertex")),
        longer.built.len(),
        keys(&longer, &longer.built).join(", ")
    );

    println!(
        "3. Holes from 4 to 6: the first four holes' faces and every face no hole touches keep their ids"
    );
    let mut e3 = Engine::new(0);
    let d3 = new_part(&mut e3);
    run(&mut e3, d3, SCRIPT, json!({}));
    let four = elements(&e3, d3);
    let six_run = run(&mut e3, d3, SCRIPT, json!({"holes": 6}));
    let six = elements(&e3, d3);
    let (f4, f6) = (ids(&four, "face"), ids(&six, "face"));
    let kept = f4.is_subset(&f6);
    println!(
        "    {} faces with 4, {} with 6, every face of 4 still there: {} ({} new faces; built: {})",
        f4.len(),
        f6.len(),
        verdict(kept),
        f6.difference(&f4).count(),
        keys(&six_run, &six_run.built).join(", ")
    );
    let back = run(&mut e3, d3, SCRIPT, json!({}));
    println!(
        "    and back to 4: the same faces as before {} (taken away and rebuilt: {} objects)",
        verdict(ids(&elements(&e3, d3), "face") == f4),
        back.built.len()
    );

    println!("4. A line added above the others: every element keeps its id");
    let mut e4 = Engine::new(0);
    let d4 = new_part(&mut e4);
    let above = format!("# a line above the others\nspare = 1\n{SCRIPT}");
    run(&mut e4, d4, &above, json!({}));
    let shifted = elements(&e4, d4);
    println!("    {}", verdict(shifted == base));
    let lines_moved = run(&mut e, doc, &above, json!({}));
    println!(
        "    and run over the first: {} objects built again",
        lines_moved.built.len()
    );

    println!("5. One argument changed: only what its change reaches builds again");
    let same_again = run(&mut e, doc, SCRIPT, json!({}));
    println!(
        "    nothing changed: {} built, script {}, builds {}",
        same_again.built.len(),
        ms(same_again.script),
        ms(same_again.building)
    );
    let bigger = run(&mut e, doc, SCRIPT, json!({"hole_d": 7.0}));
    println!(
        "    hole_d 6 to 7: built {} ({}), script {}, builds {}",
        bigger.built.len(),
        keys(&bigger, &bigger.built).join(", "),
        ms(bigger.script),
        ms(bigger.building)
    );
    let boss_untouched = !keys(&bigger, &bigger.built)
        .iter()
        .any(|k| k.contains("Boss"))
        && !keys(&bigger, &bigger.built)
            .iter()
            .any(|k| k == "Plate" || k == "fillet#1" || k == "Outline");
    println!(
        "    the plate, its fillet and the boss not built again: {}",
        verdict(boss_untouched)
    );

    println!("6. Cancel stops a run inside the script and inside a build");
    {
        let mut e6 = Engine::new(0);
        let d6 = new_part(&mut e6);
        let c = e6.cancel.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            c.cancel();
        });
        let r = run(&mut e6, d6, "n = 0\nloop do\n  n += 1\nend\n", json!({}));
        stopper.join().ok();
        let ok = matches!(r.outcome, Err(cad_algo::ScriptError::Stopped { .. }));
        println!(
            "    in the script: {:?} {}",
            r.outcome.as_ref().err(),
            verdict(ok)
        );
    }
    {
        let mut e6 = Engine::new(0);
        let d6 = new_part(&mut e6);
        let c = e6.cancel.clone();
        let heavy = "part_number \"HEAVY\"\noutline = sketch(:xy) { |s| s.rectangle([0, 0], [400.mm, 400.mm]) }\nplate = extrude outline, 5.mm\nholes = sketch(:xy) do |s|\n  i = 0\n  while i < 1600\n    s.circle([5.mm + (i % 40) * 10.mm, 5.mm + (i / 40) * 10.mm], radius: 3.mm)\n    i += 1\n  end\nend\nextrude holes, 5.mm, operation: :cut, end: :through_all\n";
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            c.cancel();
        });
        let r = run(&mut e6, d6, heavy, json!({}));
        stopper.join().ok();
        let ok = matches!(r.outcome, Err(cad_algo::ScriptError::Stopped { .. }));
        println!(
            "    in a build: {:?}, inside a build: {}, builds ran {} {}",
            r.outcome.as_ref().err(),
            r.stopped_in_build,
            ms(r.building),
            verdict(ok && r.stopped_in_build)
        );
    }

    println!(
        "7. A Ruby error names its line; a refused call names its line and the engine's sentence"
    );
    {
        let mut e7 = Engine::new(0);
        let d7 = new_part(&mut e7);
        let r = run(
            &mut e7,
            d7,
            "arg :size, 10.mm\nwidth = size * 2\nheight = sise * 3\n",
            json!({}),
        );
        let ok = matches!(
            &r.outcome,
            Err(cad_algo::ScriptError::Raised { line: Some(3), .. })
        );
        println!(
            "    {} {}",
            r.outcome
                .as_ref()
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default(),
            verdict(ok)
        );
        let refused = SCRIPT.replace(
            "fillet plate.edges(along: :z), 4.mm",
            "fillet plate.edges(along: :z), 40.mm",
        );
        let r = run(&mut e7, d7, &refused, json!({}));
        let ok = matches!(&r.outcome, Err(cad_algo::ScriptError::Raised { line: Some(9), class, .. }) if class == "RefusedError");
        println!(
            "    {} {}",
            r.outcome
                .as_ref()
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default(),
            verdict(ok)
        );
    }

    println!("8. A face says which line made it");
    let last = run(&mut e, doc, SCRIPT, json!({}));
    let mut by_line: BTreeMap<u32, (String, usize)> = BTreeMap::new();
    let mut unknown = 0;
    for (kind, _, by) in elements(&e, doc) {
        if kind != "face" {
            continue;
        }
        match last.made.get(&cad_model::ObjectId(by)) {
            Some((key, line)) => by_line.entry(*line).or_insert_with(|| (key.clone(), 0)).1 += 1,
            None => unknown += 1,
        }
    }
    for (line, (key, n)) in &by_line {
        println!("    line {line}: {n} faces (the last of them by {key})");
    }
    println!(
        "    faces no line made: {unknown} {}",
        verdict(unknown == 0 && !by_line.is_empty())
    );
}
