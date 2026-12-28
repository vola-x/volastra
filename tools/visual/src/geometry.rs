//! `cad-visual geometry`: the geometry tests through the app (`tests/geometry/README.md`). Plays the scripts on the app's engine, each
//! `check` writing the part's geometry as numbers instead of a picture, and
//! compares them with the accepted answers. `--record` keeps them as the
//! accepted answers and what the script asked of the engine as its trace, for
//! `make geometry` to replay with no app. A change to the window cannot fail
//! this unless it stops a script playing, which is said apart.

use crate::{Engine, RunLock, Test, checks_of, default_app, flag, load_tests, play, suite};
use anyhow::{Context as _, Result, bail};
use cad_protocol::geometry::{Outcome, THROUGH_THE_APP, compare_script, to_text};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const EXPECTED: &str = "tests/geometry/expected";
const TRACES: &str = "tests/geometry/traces";
const OUT: &str = "target/geometry/app";

/// What a play gives the harness and the engine besides the script.
pub struct Extra {
    /// Where its checks write their numbers.
    pub geometry_dir: PathBuf,
    /// Where its engines trace what they are asked.
    pub trace_dir: Option<PathBuf>,
}

/// The accepted answers of a script, none where it has none.
fn expected(name: &str) -> Option<Value> {
    let text = std::fs::read_to_string(Path::new(EXPECTED).join(format!("{name}.json"))).ok()?;
    serde_json::from_str(&text).ok()
}

/// A check's answers, as written, by its name.
fn answers(test: &Test, dir: &Path) -> Value {
    let mut all = Map::new();
    for check in checks_of(&test.steps) {
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{check}.json"))) else {
            continue;
        };
        // as the harness wrote it, rounded: once, as a replay rounds it
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            all.insert(check, v);
        }
    }
    Value::Object(all)
}

/// A request as a replay sends it: `have`, the mesh keys the app held, names
/// meshes by that engine's start and means nothing to another; and a file of
/// the checkout by where it is in it (`root`, ending in its `/`), as a replay
/// runs from the root of whichever checkout holds the trace.
fn clean(line: &str, root: &str) -> Result<String> {
    let mut v: Value = serde_json::from_str(&line.replace(root, ""))?;
    if let Some(have) = v.pointer_mut("/params/have")
        && have.is_array()
    {
        *have = json!([]);
    }
    Ok(v.to_string())
}

/// What one script's engines were asked, in one file, each after a line
/// saying where its documents start: every one that was asked anything, as
/// one may save the file another opens.
fn keep_trace(name: &str, dir: &Path) -> Result<()> {
    let mut engines = vec![];
    for entry in std::fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
        let text = std::fs::read_to_string(entry?.path())?;
        // its start and its hello: an engine kept ready and never used
        if text.lines().count() <= 2 {
            continue;
        }
        let base = text
            .lines()
            .next()
            .and_then(|l| serde_json::from_str::<Value>(l).ok())
            .and_then(|v| v["base"].as_u64())
            .with_context(|| format!("{name}: a trace with no line saying where it starts"))?;
        engines.push((base, text));
    }
    engines.sort_by_key(|(base, _)| *base);
    let root = format!("{}/", std::env::current_dir()?.display());
    let mut out = String::new();
    for (_, text) in engines {
        for line in text.lines() {
            out.push_str(&clean(line, &root)?);
            out.push('\n');
        }
    }
    // a trace goes into git, and a path under home names whoever recorded it
    // and replays nowhere else
    if let Some(home) = std::env::home_dir().map(|h| h.display().to_string())
        && !home.is_empty()
        && out.contains(&home)
    {
        bail!("{name}: its trace names a file under {home}: use one in the checkout or /tmp");
    }
    // an assembly's parts reach it from engines of their own, as attachments a
    // trace does not keep and in an order one engine after another cannot
    // play: through the app only, for now (tests/geometry/README.md)
    let trace = Path::new(TRACES).join(format!("{name}.jsonl"));
    if out.contains("\"method\":\"assembly.") {
        if trace.exists() {
            std::fs::remove_file(&trace)?;
        }
        return Ok(());
    }
    std::fs::create_dir_all(TRACES)?;
    std::fs::write(trace, out)?;
    Ok(())
}

struct Played {
    name: String,
    ok: bool,
    ms: u64,
    log_tail: String,
    outcome: Outcome,
    checks: usize,
}

pub fn run(args: &[String]) -> Result<bool> {
    let _lock = RunLock::take()?;
    let record = args.iter().any(|a| a == "--record");
    let filter = flag(args, "--filter");
    if record && filter.is_none() {
        bail!("--record takes --filter: the scripts to record");
    }
    let app = flag(args, "--app")
        .map(PathBuf::from)
        .unwrap_or_else(default_app);
    let bin = Engine::from_args(&["--engine".to_owned(), "all".to_owned()])?;
    let jobs: usize = flag(args, "--jobs")
        .map(str::parse)
        .transpose()?
        .unwrap_or(suite().jobs)
        .max(1);
    let mut tests = load_tests(filter)?;
    if record {
        // what it names and nothing else: a filter's `feature-draft` would
        // record `feature-draft-handle` too, and `showcase` every showcase
        let named: Vec<&str> = filter.unwrap_or_default().split(',').collect();
        tests.retain(|t| named.contains(&t.name.as_str()));
    } else {
        // the scripts with accepted answers are the suite
        tests.retain(|t| expected(&t.name).is_some());
    }
    if tests.is_empty() {
        bail!("no scripts match");
    }
    let out = Path::new(OUT);
    eprintln!(
        "cad-visual geometry: {} scripts through the app, {jobs} at a time{}",
        tests.len(),
        if record { ", recording" } else { "" }
    );
    let started = Instant::now();
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Played>> = Mutex::new(vec![]);
    std::thread::scope(|scope| {
        for _ in 0..jobs.min(tests.len()) {
            scope.spawn(|| {
                while let Some(test) = tests.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let played = play_one(test, &app, &bin, out, record);
                    let played = played.unwrap_or_else(|e| Played {
                        name: test.name.clone(),
                        ok: false,
                        ms: 0,
                        log_tail: format!("{e:#}"),
                        outcome: Outcome::default(),
                        checks: 0,
                    });
                    done.lock().expect("no job panics").push(played);
                }
            });
        }
    });
    let total = started.elapsed();
    let mut done = done.into_inner().expect("no job panics");
    done.sort_by(|a, b| a.name.cmp(&b.name));
    let (mut passed, mut checks) = (0usize, 0usize);
    for p in &done {
        checks += p.checks;
        let word = if !p.ok {
            "NO PLAY"
        } else if record || p.outcome.passed() {
            "ok"
        } else {
            "CHANGED"
        };
        println!(
            "  {word:<8}{:<36} {:>3} checks {:>7} ms",
            p.name, p.checks, p.ms
        );
        if !p.ok {
            println!("      {}", p.log_tail);
            continue;
        }
        if record || p.outcome.passed() {
            passed += 1;
        } else {
            for line in p.outcome.lines() {
                println!("      {line}");
            }
        }
    }
    println!(
        "cad-visual geometry: {passed} of {} scripts {}, {checks} checks, {:.1} s at {jobs} at a time",
        done.len(),
        if record { "recorded" } else { "alike" },
        total.as_secs_f64()
    );
    Ok(passed == done.len())
}

fn play_one(test: &Test, app: &Path, engine: &Engine, out: &Path, record: bool) -> Result<Played> {
    let dir = out.join(&test.name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    let trace = record.then(|| out.join(format!("{}-trace", test.name)));
    if let Some(t) = &trace {
        if t.exists() {
            std::fs::remove_dir_all(t)?;
        }
        std::fs::create_dir_all(t)?;
    }
    let extra = Extra {
        geometry_dir: std::path::absolute(&dir)?,
        trace_dir: trace.as_deref().map(std::path::absolute).transpose()?,
    };
    let (ok, log, ms) = play(test, app, engine, Some(&extra))?;
    let log_tail = log
        .lines()
        .rfind(|l| l.contains("FAILED"))
        .unwrap_or_default()
        .to_owned();
    let got = answers(test, &dir);
    let checks = got.as_object().map_or(0, Map::len);
    let mut outcome = Outcome::default();
    if ok {
        if record {
            std::fs::create_dir_all(EXPECTED)?;
            std::fs::write(
                Path::new(EXPECTED).join(format!("{}.json", test.name)),
                to_text(&got),
            )?;
            if let Some(t) = &trace {
                keep_trace(&test.name, t)?;
            }
        } else {
            let accepted = expected(&test.name).unwrap_or_else(|| json!({}));
            outcome = compare_script(&accepted, &got, THROUGH_THE_APP);
        }
    }
    Ok(Played {
        name: test.name.clone(),
        ok,
        ms,
        log_tail,
        outcome,
        checks,
    })
}
