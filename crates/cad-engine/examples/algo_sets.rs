//! A demonstration, an example and not a test: two sets of
//! one algorithmic part's arguments asked of the engine's own program from
//! the part's file, with no tab open, each built once and asked again from
//! the cache with nothing built, with the times; each result the same,
//! element ids and versions, as a tab showing that set; the part asked for
//! as another set while its tab shows one, the tab unchanged; and a set
//! that fails refused with its line and sentence, nothing kept. Each check
//! prints what it found and PASS or FAIL.
//!
//!     cargo run -p cad-engine --example algo_sets -- <folder>
//!
//! The engine's program is `CAD_ENGINE_BIN`, else
//! target/debug/cad-engine.

use cad_engine::Engine;
use cad_protocol::envelope::Envelope;
use cad_protocol::framing::{read_frame, write_frame};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const PLATE: &str = r##"arg :length, 120.mm, range: 40.mm..300.mm
arg :holes, 6, range: 1..20
arg :hole_d, 8.mm
arg :round, 6.mm, range: 1.mm..50.mm
part_number "PL-#{length.to_i}-#{holes}x#{hole_d.to_i}-R#{round.to_i}"
description "Plate #{length.to_i} mm, #{holes} holes"
outline = sketch(:xy, name: "Outline") { |s| s.rectangle([0, 0], [length, 60.mm]) }
plate = extrude outline, 10.mm, name: "Plate"
fillet plate.edges(along: :z), round
holes.times do |i|
  x = 20.mm + i * (length - 40.mm) / [holes - 1, 1].max
  spot = sketch(:xy) { |s| s.circle([x, 30.mm], radius: hole_d / 2) }
  extrude spot, 10.mm, operation: :cut, end: :through_all
end
fillet plate.faces(normal: :z, z: 10.mm), 1.mm
body plate, material: "Aluminium"
"##;

fn verdict(ok: bool) -> &'static str {
    if ok { "PASS" } else { "FAIL" }
}

fn ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1000.0)
}

/// An answer: its result, and each attachment by name.
struct Got {
    result: Value,
    attachments: Vec<(String, Vec<u8>)>,
}

impl Got {
    /// Each body's version and the bytes of its element ids, in order.
    fn ids(&self) -> Vec<(String, Vec<u8>)> {
        self.result["bodies"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|b| {
                let version = b["version"].as_str().unwrap_or_default().to_owned();
                let ids = self
                    .attachments
                    .iter()
                    .find(|(n, _)| *n == format!("{version}.ids"))
                    .map(|(_, bytes)| bytes.clone())
                    .unwrap_or_default();
                (version, ids)
            })
            .collect()
    }
}

/// The engine's own program, spoken to over its pipes.
struct Program {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Program {
    fn start(cache: &std::path::Path) -> Result<Program, String> {
        let bin =
            std::env::var("CAD_ENGINE_BIN").unwrap_or_else(|_| "target/debug/cad-engine".into());
        let mut child = Command::new(&bin)
            .env("CAD_ENGINE_CACHE", cache)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{bin} did not start ({e})"))?;
        let input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        // its name, then the line that says it is ready
        let mut line = String::new();
        while output.read_line(&mut line).is_ok_and(|n| n > 0)
            && !line.starts_with(cad_protocol::READY_SENTINEL)
        {
            line.clear();
        }
        Ok(Program {
            child,
            input,
            output,
            next: 1,
        })
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Got, (String, Value)> {
        let id = self.next;
        self.next += 1;
        let ask = Envelope::Request {
            id,
            method: method.into(),
            params,
            attachments: vec![],
        };
        write_frame(&mut self.input, &ask, &[]).map_err(|e| (e.to_string(), Value::Null))?;
        loop {
            let frame = read_frame(&mut self.output).map_err(|e| (e.to_string(), Value::Null))?;
            match frame.envelope {
                Envelope::Response {
                    id: got,
                    result,
                    attachments,
                } if got == id => {
                    return Ok(Got {
                        result,
                        attachments: attachments
                            .into_iter()
                            .map(|m| m.name)
                            .zip(frame.attachments)
                            .collect(),
                    });
                }
                Envelope::Error { id: got, error } if got == id => {
                    return Err((error.message, error.data.unwrap_or_default()));
                }
                _ => continue,
            }
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The part's result in an engine of this process.
fn result_here(e: &mut Engine, method: &str, p: Value) -> Got {
    let (result, attachments) = e.handle(method, p).expect("a result");
    Got {
        result,
        attachments: attachments.into_iter().map(|(m, b)| (m.name, b)).collect(),
    }
}

fn entries(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| d.flatten().count())
}

fn main() {
    let folder = std::env::args().nth(1).expect("a folder to work in");
    let folder = std::path::Path::new(&folder);
    let path = folder.join(format!("Plate.{}", cad_brand::ALGO_EXT));
    let cache = folder.join("cache");
    let _ = std::fs::remove_dir_all(&cache);

    // the part's file, saved as the default set
    let mut e = Engine::new(0);
    let (info, _) = e
        .handle(
            "doc.new",
            json!({"label": "Plate", "part": true, "algorithmic": true}),
        )
        .expect("a new part");
    let doc = info["id"].clone();
    e.handle("algo.set_script", json!({"doc": doc, "script": PLATE}))
        .expect("set");
    e.handle("doc.save", json!({"doc": doc, "path": path}))
        .expect("saved");
    e.handle("doc.close", json!({"doc": doc})).expect("closed");

    let a = json!({"length": 160.0, "holes": 8});
    let b = json!({"length": 240.0, "holes": 12, "hole_d": 10.0});

    println!("1. Two sets asked of the engine's own program, from the file, no tab open");
    let mut program = match Program::start(&cache) {
        Ok(p) => p,
        Err(why) => {
            println!("    {why} FAIL");
            return;
        }
    };
    let mut first = vec![];
    for (name, set) in [("A", &a), ("B", &b)] {
        let t = Instant::now();
        let got = program.ask("algo.result", json!({"path": path, "arguments": set}));
        let took = t.elapsed();
        match got {
            Ok(got) => {
                let s = &got.result["arguments"];
                println!(
                    "    {name} {set}: {}, {} bodies, built {} objects, cached {}, {} {}",
                    s["part_number"],
                    got.result["bodies"].as_array().map_or(0, Vec::len),
                    s["built"].as_u64().unwrap_or(0),
                    s["cached"].as_bool().unwrap_or(false),
                    ms(took),
                    verdict(
                        s["cached"] != json!(true)
                            && s["built"].as_u64().unwrap_or(0) > 0
                            && got.result["bodies"]
                                .as_array()
                                .is_some_and(|b| !b.is_empty())
                    )
                );
                first.push((name, set.clone(), got, took));
            }
            Err((why, _)) => println!("    {name}: {why} FAIL"),
        }
    }
    println!("    the cache holds {} entries", entries(&cache));

    println!("2. Each asked again: from the cache, nothing built");
    for (name, set, before, took_first) in &first {
        let t = Instant::now();
        let got = program.ask("algo.result", json!({"path": path, "arguments": set}));
        let took = t.elapsed();
        match got {
            Ok(got) => {
                let s = &got.result["arguments"];
                println!(
                    "    {name}: cached {}, built {}, {} (first {}), the same versions and ids: {} {}",
                    s["cached"].as_bool().unwrap_or(false),
                    s["built"].as_u64().unwrap_or(0),
                    ms(took),
                    ms(*took_first),
                    got.ids() == before.ids(),
                    verdict(
                        s["cached"] == json!(true)
                            && s["built"].as_u64().unwrap_or(0) == 0
                            && got.ids() == before.ids()
                            && got.result["arguments"]["part_number"]
                                == before.result["arguments"]["part_number"]
                    )
                );
            }
            Err((why, _)) => println!("    {name}: {why} FAIL"),
        }
    }
    let props = |g: &Got| g.result["properties"].clone();
    for (name, set, before, _) in &first {
        if let Ok(again) = program.ask("algo.result", json!({"path": path, "arguments": set})) {
            println!(
                "    {name}'s properties, built and cached: {} {}",
                props(before),
                verdict(
                    props(before) == props(&again)
                        && props(before)["part_number"]
                            == before.result["arguments"]["part_number"]
                        && props(before)["description"]
                            .as_str()
                            .is_some_and(|d| d.starts_with("Plate "))
                )
            );
        }
    }
    let looks: Vec<Option<String>> = std::fs::read_dir(&cache)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| cad_engine::published::of_file(&f.path(), None).ok())
        .flat_map(|p| p.bodies.into_iter().map(|b| b.material))
        .collect();
    println!(
        "    each cached body's material: {looks:?} {}",
        verdict(!looks.is_empty() && looks.iter().all(|m| m.as_deref() == Some("Aluminium")))
    );
    let held: Vec<String> = first
        .first()
        .map(|(_, _, g, _)| g.ids().into_iter().map(|(v, _)| v).collect())
        .unwrap_or_default();
    if let Ok(got) = program.ask(
        "algo.result",
        json!({"path": path, "arguments": a, "have": held}),
    ) {
        println!(
            "    A asked holding its bodies: {} attachments {}",
            got.attachments.len(),
            verdict(got.attachments.is_empty())
        );
    }

    println!("3. Each the same as a tab showing that set");
    let mut here = Engine::new(0);
    let (info, _) = here
        .handle("doc.open", json!({"path": path}))
        .expect("opened");
    let open = info["id"].clone();
    for (name, set, got, _) in &first {
        here.handle("algo.set_arguments", json!({"doc": open, "values": set}))
            .expect("shown");
        let tab = result_here(&mut here, "part.result", json!({"doc": open}));
        println!(
            "    {name}: {} bodies, versions and element ids alike: {}, properties alike: {} {}",
            tab.result["bodies"].as_array().map_or(0, Vec::len),
            tab.ids() == got.ids(),
            tab.result["properties"] == got.result["properties"],
            verdict(tab.ids() == got.ids() && tab.result["properties"] == got.result["properties"])
        );
    }

    println!("4. Asked as another set while the tab shows one: the tab unchanged");
    here.handle("algo.set_arguments", json!({"doc": open, "values": a}))
        .expect("shown");
    let tree_before = here
        .handle("doc.tree", json!({"doc": open}))
        .expect("tree")
        .0;
    let t = Instant::now();
    let other = result_here(
        &mut here,
        "part.result",
        json!({"doc": open, "arguments": b}),
    );
    let took = t.elapsed();
    let tree_after = here
        .handle("doc.tree", json!({"doc": open}))
        .expect("tree")
        .0;
    let b_ids = first
        .iter()
        .find(|(n, ..)| *n == "B")
        .map(|(_, _, g, _)| g.ids())
        .unwrap_or_default();
    println!(
        "    B asked of the tab showing A: {}, built {} objects, {}, the same as from the file: {}; the tab's values, undo and bodies as they were: {} {}",
        other.result["arguments"]["part_number"],
        other.result["arguments"]["built"].as_u64().unwrap_or(0),
        ms(took),
        other.ids() == b_ids,
        tree_before == tree_after,
        verdict(other.ids() == b_ids && tree_before == tree_after)
    );
    let never = json!({"length": 200.0, "holes": 5, "round": 4.0});
    let t = Instant::now();
    let fresh = result_here(
        &mut here,
        "part.result",
        json!({"doc": open, "arguments": never}),
    );
    let took = t.elapsed();
    let a_ids = first
        .iter()
        .find(|(n, ..)| *n == "A")
        .map(|(_, _, g, _)| g.ids())
        .unwrap_or_default();
    let tab = result_here(&mut here, "part.result", json!({"doc": open}));
    println!(
        "    a set the tab never showed {never}: {}, built {} objects, {}; the tab's own result still A's versions and ids: {} {}",
        fresh.result["arguments"]["part_number"],
        fresh.result["arguments"]["built"].as_u64().unwrap_or(0),
        ms(took),
        tab.ids() == a_ids,
        verdict(
            fresh.result["arguments"]["built"].as_u64().unwrap_or(0) > 0
                && tab.ids() == a_ids
                && fresh.result["properties"]["part_number"] == json!("PL-200-5x8-R4")
        )
    );
    let mine = result_here(
        &mut here,
        "part.result",
        json!({"doc": open, "arguments": a}),
    );
    println!(
        "    A asked of the tab showing A: its own result, built {} {}",
        mine.result["arguments"]["built"].as_u64().unwrap_or(0),
        verdict(mine.result["arguments"]["built"].as_u64().unwrap_or(0) == 0)
    );

    println!("5. A set that fails: refused with its line and sentence, nothing kept");
    let before = entries(&cache);
    let r = program.ask(
        "algo.result",
        json!({"path": path, "arguments": {"round": 40.0}}),
    );
    match r {
        Err((why, data)) => println!(
            "    {why} (data {data}), the cache {} entries, as before {} {}",
            entries(&cache),
            before,
            verdict(data["line"] == json!(9) && entries(&cache) == before)
        ),
        Ok(_) => println!("    built FAIL"),
    }
    let r = program.ask(
        "algo.result",
        json!({"path": path, "arguments": {"length": 400.0}}),
    );
    println!(
        "    a value its argument does not take: {} {}",
        r.as_ref().err().map_or("built", |(w, _)| w.as_str()),
        verdict(r.is_err())
    );
}
