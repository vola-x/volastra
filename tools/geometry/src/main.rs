//! `cad-geometry`: the geometry tests with no app (`tests/geometry/README.md`). A test is what one of the app's scripts asked
//! of the engine, `tests/geometry/traces/<script>.jsonl`, recorded through the
//! app (`make geometry-record`). `run` sends those requests to the app's engine
//! in this process and compares each `part.geometry` answer among them with the
//! accepted one, `tests/geometry/expected/<script>.json`. No window, no GPU and
//! no pixels, so a change to the window cannot fail it.

use anyhow::{Context as _, Result, bail};
use cad_engine::Engine;
use cad_model::Options;
use cad_protocol::geometry::{
    GEOMETRY, MESH_DEFLECTION, Outcome, REPLAY, compare_script, rounded, to_text,
};
use cad_protocol::methods::{doc as pdoc, shape as psh};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const USAGE: &str = "\
usage: cad-geometry run [--all] [--filter <text>[,<text>...]] [--jobs <n>]
       cad-geometry accept (<script>... | --changed)

Run from the repository root (make geometry, make geometry-all, make geometry-accept).
--all: the scripts listed in tests/geometry/slow.txt too.";

const TRACES: &str = "tests/geometry/traces";
const EXPECTED: &str = "tests/geometry/expected";
/// Scripts `run` leaves out unless `--all` says: `make geometry` is what any
/// change can afford, a second or two, and these build a showcase each.
const SLOW: &str = "tests/geometry/slow.txt";
/// Where a run keeps its answers, for `accept`.
const OUT: &str = "target/geometry/replay";
/// Where scripts keep the files they write, each in a folder named as the
/// script (tests/visual/README.md); a trace's saves go there again.
const SCRATCH: &str = "/tmp/cad-visual";

/// OCCT's STEP translator writes its statistics to stdout, in the middle of
/// what a run says: stdout goes nowhere, and a run speaks on stderr.
fn quiet_stdout() {
    // SAFETY: plain descriptor calls on the process's own stdout, before any
    // thread is started.
    unsafe {
        let nowhere = if cfg!(windows) { c"NUL" } else { c"/dev/null" };
        let null = libc::open(nowhere.as_ptr(), libc::O_WRONLY);
        if null >= 0 {
            libc::dup2(null, 1);
            libc::close(null);
        }
    }
}

fn main() {
    quiet_stdout();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("run") => run(&args[1..]),
        Some("accept") => accept(&args[1..]).map(|()| true),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    match result {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("cad-geometry: {e:#}");
            std::process::exit(2);
        }
    }
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// The scripts with a trace, by name, those the filter names.
fn scripts(filter: Option<&str>) -> Result<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(TRACES)
        .with_context(|| format!("read {TRACES} (run from the repository root)"))?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|e| {
            e.path()
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
        })
        .filter(|n| filter.is_none_or(|f| f.split(',').any(|f| n.contains(f))))
        .collect();
    names.sort();
    Ok(names)
}

/// What a replay came to.
struct Replayed {
    /// Each check's answer.
    answers: Map<String, Value>,
    requests: usize,
    /// What the engine refused on the way, for when a check differs: the
    /// app's own runs have refusals too, so none of them fails by itself.
    refused: Vec<String>,
    /// Faces of the part at a check that a double-click opens nothing for: any of them fails the script.
    untraced: Vec<String>,
}

impl Replayed {
    fn passed(&self, o: &Outcome) -> bool {
        o.passed() && self.untraced.is_empty()
    }
}

/// What is wrong with what a double-click opens on each face of the part, as
/// the view reads it: a face no feature made, or one that opens a feature the
/// part does not have (or says one copied it that it does not have).
fn untraced(e: &mut Engine, params: &Value, check: &str) -> Result<Vec<String>> {
    let asked = json!({
        "doc": params["doc"],
        "object": "Part",
        "linear_deflection": MESH_DEFLECTION,
    });
    let (answer, _) = match e.handle(psh::TESSELLATE, asked) {
        Ok(a) => a,
        // an assembly, or a part with nothing built yet
        Err(_) => return Ok(vec![]),
    };
    let mesh: psh::TessellateResult = serde_json::from_value(answer)?;
    let (tree, _) = e
        .handle(pdoc::TREE, json!({ "doc": params["doc"] }))
        .map_err(|err| anyhow::anyhow!("{check}: {}", err.message))?;
    let features: std::collections::HashSet<&str> = tree["part"]["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["name"].as_str())
        .collect();
    let wrong = |f: &psh::FaceRange| -> Option<String> {
        let Some(maker) = &f.made_by else {
            return Some("no feature made it".into());
        };
        let opens = f.opens.as_ref().map_or(maker, |o| &o.feature);
        let copiers = f.opens.iter().flat_map(|o| &o.copied_by);
        std::iter::once(opens)
            .chain(copiers)
            .find(|n| !features.contains(n.as_str()))
            .map(|n| format!("the part has no {n} to open"))
    };
    Ok(mesh
        .faces
        .iter()
        .filter_map(|f| {
            let body = f.body.as_ref().map_or("no body", |b| b.as_str());
            wrong(f).map(|why| format!("{check}: {} of {body}: {why}", f.element.as_str()))
        })
        .collect())
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic".into())
}

/// Sends a trace's requests to an engine of its own (each `base` line starts
/// one: a script may run its parts in several), as the app sent them.
fn replay(name: &str) -> Result<Replayed> {
    let path = Path::new(TRACES).join(format!("{name}.jsonl"));
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let own = Path::new(SCRATCH).join(name);
    if text.contains(&format!("{}/", own.display())) {
        if own.exists() {
            std::fs::remove_dir_all(&own).with_context(|| format!("empty {}", own.display()))?;
        }
        std::fs::create_dir_all(&own)?;
    }
    let mut engine: Option<Engine> = None;
    let mut out = Replayed {
        answers: Map::new(),
        requests: 0,
        refused: vec![],
        untraced: vec![],
    };
    for (i, line) in text.lines().enumerate() {
        let v: Value =
            serde_json::from_str(line).with_context(|| format!("{}:{}", path.display(), i + 1))?;
        if let Some(base) = v.get("base").and_then(Value::as_u64) {
            engine = Some(Engine::with_options(base as u32, Options::default()));
            continue;
        }
        if v.get("attachments").is_some() {
            bail!(
                "{}:{}: a request with attachments cannot be replayed yet",
                path.display(),
                i + 1
            );
        }
        let e = engine.as_mut().with_context(|| {
            format!(
                "{}: no line saying where its documents start",
                path.display()
            )
        })?;
        let method = v["method"].as_str().unwrap_or_default();
        if method == "kernel.shutdown" {
            continue;
        }
        let params = v["params"].clone();
        let check = (method == GEOMETRY)
            .then(|| params["check"].as_str().map(str::to_owned))
            .flatten();
        out.requests += 1;
        let answer =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e.handle(method, params)));
        if let Some(c) = &check {
            out.untraced.extend(untraced(e, &v["params"], c)?);
        }
        let answer = match answer {
            Ok(a) => a.map(|(value, _)| value).map_err(|err| err.message),
            Err(p) => bail!(
                "{}:{}: the engine panicked on {method}: {}",
                path.display(),
                i + 1,
                panic_text(&*p)
            ),
        };
        match (check, answer) {
            (Some(c), Ok(a)) => {
                out.answers.insert(c, rounded(&a));
            }
            (Some(c), Err(why)) => {
                out.answers.insert(c, json!({ "refused": why }));
            }
            (None, Ok(_)) => {}
            (None, Err(why)) => out.refused.push(format!("{method}: {why}")),
        }
    }
    Ok(out)
}

fn read_expected(name: &str) -> Value {
    std::fs::read_to_string(Path::new(EXPECTED).join(format!("{name}.json")))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}))
}

struct Case {
    name: String,
    ms: u128,
    outcome: Result<(Outcome, Replayed)>,
}

/// The scripts `tests/geometry/slow.txt` lists, a `#` starting a comment.
fn slow() -> Vec<String> {
    std::fs::read_to_string(SLOW)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split('#').next())
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

fn run(args: &[String]) -> Result<bool> {
    let mut names = scripts(flag(args, "--filter"))?;
    if !args.iter().any(|a| a == "--all") {
        let slow = slow();
        names.retain(|n| !slow.contains(n));
    }
    if names.is_empty() {
        bail!("no traces match");
    }
    let jobs: usize = flag(args, "--jobs")
        .map(str::parse)
        .transpose()?
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, std::num::NonZero::get))
        .max(1);
    std::fs::create_dir_all(OUT)?;
    let started = Instant::now();
    let next = AtomicUsize::new(0);
    let cases: Mutex<Vec<Case>> = Mutex::new(vec![]);
    std::thread::scope(|scope| {
        for _ in 0..jobs.min(names.len()) {
            scope.spawn(|| {
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let began = Instant::now();
                    let outcome = replay(name).and_then(|r| {
                        let answers = Value::Object(r.answers.clone());
                        std::fs::write(
                            Path::new(OUT).join(format!("{name}.json")),
                            to_text(&answers),
                        )?;
                        Ok((compare_script(&read_expected(name), &answers, REPLAY), r))
                    });
                    cases.lock().expect("no job panics").push(Case {
                        name: name.clone(),
                        ms: began.elapsed().as_millis(),
                        outcome,
                    });
                }
            });
        }
    });
    let total = started.elapsed();
    let mut cases = cases.into_inner().expect("no job panics");
    cases.sort_by(|a, b| a.name.cmp(&b.name));

    let (mut passed, mut checks, mut requests) = (0usize, 0usize, 0usize);
    for c in &cases {
        match &c.outcome {
            Ok((o, r)) => {
                checks += r.answers.len();
                requests += r.requests;
                let word = if r.passed(o) { "ok" } else { "CHANGED" };
                eprintln!(
                    "  {word:<8}{:<36} {:>3} checks {:>5} requests {:>7} ms",
                    c.name,
                    r.answers.len(),
                    r.requests,
                    c.ms
                );
                if r.passed(o) {
                    passed += 1;
                    continue;
                }
                for line in o.lines() {
                    eprintln!("      {line}");
                }
                for line in r.untraced.iter().take(5) {
                    eprintln!("      {line}");
                }
                if r.untraced.len() > 5 {
                    eprintln!("      and {} more", r.untraced.len() - 5);
                }
                // what may have caused it
                for why in r.refused.iter().take(3) {
                    eprintln!("      (refused on the way: {why})");
                }
            }
            Err(e) => eprintln!("  FAILED  {:<36} {e:#}", c.name),
        }
    }
    eprintln!(
        "cad-geometry: {passed} of {} scripts alike, {checks} checks, {requests} requests, {:.2} s at {jobs} at a time",
        cases.len(),
        total.as_secs_f64()
    );
    if passed != cases.len() {
        eprintln!("  make geometry-accept takes what changed, once it is right");
    }
    Ok(passed == cases.len())
}

/// A run's answers become the accepted ones.
fn accept(args: &[String]) -> Result<()> {
    let names: Vec<String> = if args.iter().any(|a| a == "--changed") {
        let mut changed = vec![];
        for name in scripts(None)? {
            let answers = answers_of(&name)?;
            if !compare_script(&read_expected(&name), &answers, REPLAY).passed() {
                changed.push(name);
            }
        }
        changed
    } else if args.is_empty() {
        bail!("{USAGE}");
    } else {
        args.to_vec()
    };
    std::fs::create_dir_all(EXPECTED)?;
    for name in &names {
        let answers = answers_of(name)?;
        let to = PathBuf::from(EXPECTED).join(format!("{name}.json"));
        std::fs::write(&to, to_text(&answers))?;
        eprintln!("accepted {name}");
    }
    if names.is_empty() {
        eprintln!("nothing changed in the last run");
    }
    Ok(())
}

fn answers_of(name: &str) -> Result<Value> {
    let path = Path::new(OUT).join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("no answers at {} (make geometry first)", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}
