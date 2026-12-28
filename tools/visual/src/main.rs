//! `cad-visual`: plays the harness scripts of `tests/visual` in the app.
//!
//! A script builds something with the app and has `{"check": "<name>"}` steps
//! along the way (`<name>.<step>`, the last named after its file). Nothing here
//! holds a capture to an accepted picture: nearly every difference was the
//! window's and none was looked at any more. What a part is is
//! held to numbers (`geometry`, `tests/geometry/README.md`), and what the renderer
//! draws to pictures of its own (`make render`).
//!
//! `run` plays every script in a fresh app (off-screen, 1920x1080) and keeps
//! its captures, its log and how long it took, reporting the ones that got
//! slower, now or over time (`timing`). An extension's scripts are a suite of
//! their own, beside it (`--suite <id>`, `Suite`), and so is a visual test per
//! tool written from its contract (`--suite tools`, `tool_shots`). See
//! `tests/visual/README.md`.

mod geometry;
mod timing;
mod tool_shots;

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const USAGE: &str = "\
usage: cad-visual [--suite <app|extension id>] [--out <dir>] <command>
       cad-visual run [--filter <text>[,<text>...]] [--app <path>] [--jobs <n>]
                           [--engine <own|all>] [--engine-bin <path>]
                           [--names <dir>] (each script's window pixels named, to <dir>/<name>.json:
                           scripts/name-targets.py rewrites them)
       cad-visual geometry [--record] [--filter <text>[,<text>...]] [--app <path>] [--jobs <n>]
                           (the scripts with accepted geometry through the app on its own engine, numbers
                           compared and no pictures; --record keeps them and the trace; tests/geometry/README.md)

Run from the repository root. `run` needs the app built with the harness:
cargo build -p cad-app --features harness.
--out: where a run writes its captures, logs and results (target/visual for the app's suite).
--engine own (the default) plays each script on its own kernel: the mock, or the app's
engine for `kernel: engine`; --engine all plays every script on the engine, the mock
dropped. The app is started with CAD_ENGINE_BIN (--engine-bin, else
target/release/cad-engine).";

/// Which scripts a run plays and where their pictures go: the app's own
/// in `tests/visual`, or an extension's in `extensions/<id>/visual`
/// (`--suite <id>`). Each has its own output folder and
/// timing history.
pub struct Suite {
    pub name: String,
    pub tests: PathBuf,
    pub out: PathBuf,
    /// The output folder was given (`--out`), not the suite's own.
    pub out_given: bool,
    /// How many scripts play at once unless `--jobs` says.
    pub jobs: usize,
}

impl Suite {
    fn app() -> Suite {
        Suite {
            name: "app".to_owned(),
            tests: "tests/visual".into(),
            out: "target/visual".into(),
            out_given: false,
            jobs: default_jobs(),
        }
    }

    fn named(name: &str) -> Result<Suite> {
        if name == "app" {
            return Ok(Suite::app());
        }
        // a visual test per tool, written from its contract (`tool_shots`)
        if name == "tools" {
            let out = PathBuf::from("target/visual-tools");
            let tests = out.join("scripts");
            tool_shots::write(&tests)?;
            return Ok(Suite {
                name: name.to_owned(),
                tests,
                out,
                out_given: false,
                jobs: default_jobs(),
            });
        }
        let tests = Path::new("extensions").join(name).join("visual");
        if !tests.is_dir() {
            bail!("no suite `{name}`: no folder {}", tests.display());
        }
        Ok(Suite {
            name: name.to_owned(),
            tests,
            out: PathBuf::from(format!("target/visual-{name}")),
            out_given: false,
            // an extension's scripts still sleep for work it does on its
            // own threads, long enough at 3 at a time and not at 8
            // (Flow's)
            jobs: 3,
        })
    }
}

static SUITE: OnceLock<Suite> = OnceLock::new();

/// `run --names <dir>`: each script's window-pixel points written there as
/// what they land on (the app's `--names`).
static NAMES: OnceLock<PathBuf> = OnceLock::new();

/// The suite this invocation works on: chosen in `main` before any
/// command runs, else the app's.
pub fn suite() -> &'static Suite {
    SUITE.get_or_init(Suite::app)
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut global = |flag: &str| match args.iter().position(|a| a == flag) {
        Some(i) if i + 1 < args.len() => args.drain(i..i + 2).nth(1),
        _ => None,
    };
    let name = global("--suite");
    // another output folder: two runs kept apart (the engines', 5.6)
    let out = global("--out");
    match Suite::named(name.as_deref().unwrap_or("app")) {
        Ok(mut chosen) => {
            if let Some(out) = out {
                chosen.out = out.into();
                chosen.out_given = true;
            }
            let _ = SUITE.set(chosen);
        }
        Err(e) => {
            eprintln!("cad-visual: {e:#}");
            std::process::exit(2);
        }
    }
    let result = match args.first().map(String::as_str) {
        Some("run") => run(&args[1..]).map(|ok| if ok { 0 } else { 1 }),
        Some("geometry") => geometry::run(&args[1..]).map(|ok| if ok { 0 } else { 1 }),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    match result {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("cad-visual: {e:#}");
            std::process::exit(2);
        }
    }
}

/// A test file: a plain array of steps, or an object with `description`,
/// optional `theme`, optional `kernel` (`"engine"` for tests that build
/// solids, which the mock kernel cannot: the app's engine), optional
/// `needs` (`"postgres"`: the PDM's, whose server runs on a throwaway
/// Postgres), and `steps`.
struct Test {
    name: String,
    description: String,
    theme: Option<String>,
    /// `"kernel": "engine"`: played on the app's engine, never the mock.
    engine: bool,
    /// Needs a Postgres for its PDM server (`debug.pdm_server`).
    postgres: bool,
    steps: Value,
    /// What it plays, fingerprinted: its time's history starts again when
    /// this changes (timing.rs).
    script: String,
}

fn load_tests(filter: Option<&str>) -> Result<Vec<Test>> {
    let tests = &suite().tests;
    let mut paths: Vec<PathBuf> = std::fs::read_dir(tests)
        .with_context(|| format!("read {} (run from the repository root)", tests.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    let mut tests = vec![];
    for path in paths {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("test file name")?
            .to_owned();
        // several names, comma-separated: the scripts a change touched
        if filter.is_some_and(|f| !f.split(',').any(|f| name.contains(f))) {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        let value: Value = serde_json::from_str(&text)
            .with_context(|| format!("{} is not JSON", path.display()))?;
        let needs = |what: &str| {
            matches!(&value, Value::Object(map)
                if map.get("needs").and_then(Value::as_str) == Some(what))
        };
        let postgres = needs("postgres");
        let (description, theme, engine, steps) = match value {
            Value::Array(_) => (String::new(), None, false, value),
            Value::Object(ref map) => (
                map.get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                map.get("theme").and_then(Value::as_str).map(str::to_owned),
                match map.get("kernel").and_then(Value::as_str) {
                    None | Some("mock") => false,
                    Some("engine") => true,
                    Some(other) => bail!("{}: unknown kernel `{other}`", path.display()),
                },
                map.get("steps")
                    .cloned()
                    .context("a test object needs `steps`")?,
            ),
            _ => bail!("{} must be an array of steps or an object", path.display()),
        };
        let checks = checks_of(&steps);
        if checks.is_empty() {
            bail!("{} has no `check` step", path.display());
        }
        for c in &checks {
            if c != &name && !c.starts_with(&format!("{name}.")) {
                bail!(
                    "{}: check `{c}` must be `{name}` or `{name}.<step>`",
                    path.display()
                );
            }
        }
        let script = timing::fingerprint(&format!("{steps}|{theme:?}|{engine}"));
        tests.push(Test {
            name,
            description,
            theme,
            engine,
            postgres,
            steps,
            script,
        });
    }
    Ok(tests)
}

fn checks_of(steps: &Value) -> Vec<String> {
    steps
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.get("check").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// How many of the app's scripts play at once: two thirds of the
/// machine's cores (8 of 12). Each script is the app and its kernel; at 8
/// a script took 3% longer than at 3 and the run under half as long, and
/// the rest of the machine stays free for work.
fn default_jobs() -> usize {
    std::thread::available_parallelism().map_or(3, |n| (n.get() * 2 / 3).max(1))
}

fn default_app() -> PathBuf {
    let exe = if cfg!(windows) { "cad.exe" } else { "cad" };
    PathBuf::from("target/debug").join(exe)
}

/// The engine a run's app plays its scripts on: each script's own (the
/// mock, the app's engine for `"kernel": "engine"`), or the engine for
/// every script, the mock dropped (`--engine all`: `make geometry-flows`,
/// `make tool-shots`). The engine's program, when it is built.
#[derive(Clone, Debug, PartialEq)]
pub enum Engine {
    Own(Option<PathBuf>),
    All(PathBuf),
}

impl Engine {
    fn from_args(args: &[String]) -> Result<Engine> {
        let bin = flag(args, "--engine-bin")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("target/release/cad-engine"));
        let bin = std::path::absolute(&bin)?;
        let built = bin.is_file().then_some(bin.clone());
        Ok(match flag(args, "--engine") {
            Some("all") => Engine::All(built.with_context(|| {
                format!(
                    "no engine at {} (build it: cargo build --release -p cad-engine)",
                    bin.display()
                )
            })?),
            Some("own") | None => Engine::Own(built),
            Some(other) => bail!("unknown engine `{other}`: own or all"),
        })
    }

    /// The engine's program a test plays on; none for the mock.
    fn bin_for(&self, test_engine: bool) -> Option<&Path> {
        match self {
            Engine::Own(bin) if test_engine => bin.as_deref(),
            Engine::Own(_) => None,
            Engine::All(bin) => Some(bin),
        }
    }

    /// What a test plays on: "mock" or "CAD".
    pub fn of(&self, test_engine: bool) -> &'static str {
        match self {
            Engine::Own(_) if !test_engine => "mock",
            _ => "CAD",
        }
    }

    fn summary(&self) -> &'static str {
        match self {
            Engine::Own(_) => "each script's own kernel (the mock, the app's engine)",
            Engine::All(_) => "The app's engine",
        }
    }
}

/// Plays a test in a fresh app: whether it played to the end, its log,
/// and how long it took (the app started, the script played, the app gone).
fn play(
    test: &Test,
    app: &Path,
    engine: &Engine,
    extra: Option<&geometry::Extra>,
) -> Result<(bool, String, u64)> {
    // a script's own files (saves, a recovery folder) start empty, so a
    // session one run left is not offered to the next
    let own = Path::new(SCRATCH).join(&test.name);
    if own.exists() {
        std::fs::remove_dir_all(&own).with_context(|| format!("empty {}", own.display()))?;
    }
    let scripts = suite().out.join("scripts");
    std::fs::create_dir_all(&scripts)?;
    let script = scripts.join(format!("{}.json", test.name));
    let steps = match engine {
        Engine::All(_) if !test.engine => {
            serde_json::Value::Array(real_parts(test.steps.as_array().map_or(&[], Vec::as_slice)))
        }
        _ => test.steps.clone(),
    };
    std::fs::write(&script, serde_json::to_string_pretty(&steps)?)?;
    let mut cmd = Command::new(app);
    // the engine is the run's choice, never one the shell happened to set
    cmd.env_remove("CAD_ENGINE_BIN");
    match engine.bin_for(test.engine) {
        None => {
            cmd.arg("--mock-kernel");
        }
        Some(bin) => {
            cmd.env("CAD_ENGINE_BIN", bin);
        }
    }
    // no fixed wait: the harness starts once the app is idle and drawn
    cmd.args(["--offscreen", "--size", "1920x1080", "--delay-ms", "0"])
        .arg("--script")
        .arg(&script);
    match extra {
        // numbers, no pictures
        Some(extra) => {
            cmd.arg("--geometry-dir").arg(&extra.geometry_dir);
            if let Some(trace) = &extra.trace_dir {
                cmd.env("CAD_ENGINE_TRACE", trace);
            }
        }
        None => {
            cmd.arg("--check-dir").arg(suite().out.join("actual"));
        }
    }
    if let Some(theme) = &test.theme {
        cmd.args(["--theme", theme]);
    }
    if let Some(dir) = NAMES.get() {
        std::fs::create_dir_all(dir)?;
        cmd.arg("--names")
            .arg(dir.join(format!("{}.json", test.name)));
    }
    let started = Instant::now();
    let output = cmd
        .stdin(Stdio::null())
        .env("RUST_LOG", "warn")
        .output()
        .with_context(|| {
            format!(
                "start {} (build it: cargo build -p cad-app --features harness)",
                app.display()
            )
        })?;
    let ms = started.elapsed().as_millis() as u64;
    let log = String::from_utf8_lossy(&output.stderr).into_owned()
        + &String::from_utf8_lossy(&output.stdout);
    let logs = suite().out.join("logs");
    std::fs::create_dir_all(&logs)?;
    std::fs::write(logs.join(format!("{}.log", test.name)), &log)?;
    Ok((output.status.success(), log, ms))
}

/// A script's parts as real ones, for an engine: the mock builds
/// no solids and makes each part up from its name (`mock_assembly::
/// part_shape`), so an assembly's script saves empty parts there; here each is
/// built before it is saved, the shape the mock makes of its name, with the
/// keys a user presses (as `assembly-part-edit`). What the mock stands in for
/// goes when the mock does.
fn real_parts(steps: &[serde_json::Value]) -> Vec<serde_json::Value> {
    use serde_json::{Value, json};
    let command = |s: &Value| match s {
        Value::String(c) => Some(c.clone()),
        Value::Object(m) => m.get("command").and_then(Value::as_str).map(str::to_owned),
        _ => None,
    };
    let assembles = steps
        .iter()
        .any(|s| command(s).is_some_and(|c| c == "file.new_assembly" || c == "assembly.insert"));
    if !assembles {
        return steps.to_vec();
    }
    let build = |label: &str| -> Vec<Value> {
        let l = label.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
        let round = has(&["pin", "shaft", "bolt", "rod", "axle", "dowel"]);
        let (w, h, depth) = if has(&["plate", "base", "floor"]) {
            (100, 60, 10)
        } else if has(&["block", "bracket", "cube"]) {
            (40, 30, 20)
        } else {
            (30, 30, 30)
        };
        let mut out = vec![
            json!({"command": "selection.set", "args": {"object": "XY_Plane"}}),
            json!({"key": "s"}),
        ];
        let depth = if round {
            out.extend([
                // Circle's key: C is the Spline's in the one keymap
                json!({"key": "shift-o"}),
                json!({"click": {"sketch": [0.3, 0.2]}}),
                json!({"click": {"sketch": [5, 0]}}),
            ]);
            40
        } else {
            out.extend([
                json!({"key": "r"}),
                json!({"click": {"sketch": [0.3, 0.2]}}),
                json!({"click": {"sketch": [w, h]}}),
            ]);
            depth
        };
        out.extend([
            json!({"key": "escape"}),
            json!({"command": "sketch.exit"}),
            json!({"command": "selection.set", "args": {"object": "Sketch1"}}),
            json!({"key": "e"}),
        ]);
        out.extend(
            depth
                .to_string()
                .chars()
                .map(|d| json!({"key": d.to_string()})),
        );
        out.extend([
            json!({"key": "enter"}),
            json!({"command": "selection.clear"}),
        ]);
        out
    };
    let mut in_assembly = false;
    let mut out = Vec::with_capacity(steps.len());
    for s in steps {
        match command(s).as_deref() {
            Some("file.new_assembly") => in_assembly = true,
            Some("file.new") => in_assembly = false,
            Some("file.save") if !in_assembly => {
                let stem = s
                    .get("args")
                    .and_then(|a| a.get("path"))
                    .and_then(Value::as_str)
                    .and_then(|p| Path::new(p).file_stem())
                    .map(|n| n.to_string_lossy().into_owned());
                if let Some(label) = stem {
                    out.extend(build(&label));
                }
            }
            _ => {}
        }
        out.push(s.clone());
    }
    out
}

/// The log of a test not played because the engine is not built.
const SKIPPED_ENGINE: &str = "skipped: needs the app's engine";
const SKIPPED_PG: &str = "skipped: needs Postgres";

/// Whether a Postgres is here for the PDM's tests, where `pdm-testing`
/// looks for one (`PDM_TEST_DATABASE_URL`, `PDM_PG_BIN`, the
/// `PATH`, Postgres.app, Homebrew, a Linux package).
fn postgres_found() -> bool {
    if std::env::var_os("PDM_TEST_DATABASE_URL").is_some() {
        return true;
    }
    let mut dirs: Vec<PathBuf> = vec![];
    if let Some(d) = std::env::var_os("PDM_PG_BIN") {
        dirs.push(PathBuf::from(d));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    for root in [
        "/Applications/Postgres.app/Contents/Versions",
        "/opt/homebrew/opt",
        "/usr/local/opt",
        "/usr/lib/postgresql",
        r"C:\Program Files\PostgreSQL",
    ] {
        if let Ok(entries) = std::fs::read_dir(root) {
            for e in entries.flatten() {
                dirs.push(e.path().join("bin"));
            }
        }
    }
    let exe = |name: &str| format!("{name}{}", std::env::consts::EXE_SUFFIX);
    dirs.iter()
        .any(|d| d.join(exe("initdb")).is_file() && d.join(exe("postgres")).is_file())
}

/// Where scripts keep the files they write, each in a folder named as
/// the script (tests/visual/README.md).
const SCRATCH: &str = "/tmp/cad-visual";

/// One run at a time on this machine, whatever the checkout: every
/// checkout's scripts write in `SCRATCH`, so two runs at once (two
/// worktrees) empty each other's folders, the PDM's Postgres among them
/// ("The server's database failed", the fix round). The lock
/// is a folder beside `SCRATCH` holding the runner's pid; one a process
/// that is gone left (killed by a memory cap) is taken over.
struct RunLock(PathBuf);

impl RunLock {
    fn take() -> Result<RunLock> {
        let dir = PathBuf::from(format!("{SCRATCH}.lock"));
        let pid_file = dir.join("pid");
        let mut said = false;
        loop {
            match std::fs::create_dir(&dir) {
                Ok(()) => {
                    std::fs::write(&pid_file, std::process::id().to_string())?;
                    return Ok(RunLock(dir));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let holder = std::fs::read_to_string(&pid_file).ok();
                    let alive = match holder.as_deref().map(str::trim) {
                        Some(pid) => runs(pid),
                        // its pid not written yet, or never: a moment's grace
                        None => std::fs::metadata(&dir)
                            .and_then(|m| m.modified())
                            .ok()
                            .and_then(|t| t.elapsed().ok())
                            .is_none_or(|age| age < Duration::from_secs(30)),
                    };
                    if !alive {
                        let _ = std::fs::remove_dir_all(&dir);
                        continue;
                    }
                    if !said {
                        eprintln!(
                            "waiting for another visual run (pid {}) to finish: scripts share {SCRATCH}",
                            holder.as_deref().unwrap_or("?").trim()
                        );
                        said = true;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Err(e) => return Err(e).with_context(|| format!("lock {}", dir.display())),
            }
        }
    }
}

/// Whether process `pid` runs: `kill -0` on macOS and Linux, `tasklist` on
/// Windows, which has no `kill`.
fn runs(pid: &str) -> bool {
    if cfg!(windows) {
        Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .stderr(Stdio::null())
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
    } else {
        Command::new("kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(args: &[String]) -> Result<bool> {
    let _lock = RunLock::take()?;
    if let Some(dir) = flag(args, "--names") {
        let _ = NAMES.set(dir.into());
    }
    let filter = flag(args, "--filter");
    let app = flag(args, "--app")
        .map(PathBuf::from)
        .unwrap_or_else(default_app);
    let jobs: usize = flag(args, "--jobs")
        .map(str::parse)
        .transpose()?
        .unwrap_or(suite().jobs)
        .max(1);
    let engine = Engine::from_args(args)?;
    let have_postgres = postgres_found();
    let no_engine = |t: &Test| matches!(engine, Engine::Own(None)) && t.engine;
    let tests = load_tests(filter)?;
    if tests.is_empty() {
        bail!("no tests match");
    }
    let actual_dir = suite().out.join("actual");
    std::fs::create_dir_all(&actual_dir)?;
    // Drop old captures of the tests about to run.
    for entry in std::fs::read_dir(&actual_dir)?.flatten() {
        let n = entry.file_name().to_string_lossy().into_owned();
        if tests
            .iter()
            .any(|t| n == format!("{}.png", t.name) || n.starts_with(&format!("{}.", t.name)))
        {
            std::fs::remove_file(entry.path())?;
        }
    }

    eprintln!("cad-visual: {} tests, {jobs} at a time", tests.len());
    let tests = Arc::new(tests);
    let next = Arc::new(Mutex::new(0usize));
    let played: Arc<Mutex<Vec<Played>>> = Arc::new(Mutex::new(vec![]));
    let started = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..jobs.min(tests.len()) {
            let (tests, next, played, app) =
                (tests.clone(), next.clone(), played.clone(), app.clone());
            let (engine, no_engine) = (&engine, &no_engine);
            scope.spawn(move || {
                loop {
                    let i = {
                        let mut n = next.lock().unwrap();
                        let i = *n;
                        *n += 1;
                        i
                    };
                    let Some(test) = tests.get(i) else { break };
                    if no_engine(test) {
                        eprintln!("  skipped {:<31} needs the app's engine", test.name);
                        played
                            .lock()
                            .unwrap()
                            .push((i, false, SKIPPED_ENGINE.into(), 0));
                        continue;
                    }
                    if test.postgres && !have_postgres {
                        eprintln!("  skipped {:<31} needs Postgres", test.name);
                        played
                            .lock()
                            .unwrap()
                            .push((i, false, SKIPPED_PG.into(), 0));
                        continue;
                    }
                    let (ok, log, ms) = match play(test, &app, engine, None) {
                        Ok(r) => r,
                        Err(e) => (false, format!("{e:#}"), 0),
                    };
                    eprintln!(
                        "  played {:<32} {:<6} {}",
                        test.name,
                        if ok { "ok" } else { "FAILED" },
                        timing::secs(ms)
                    );
                    played.lock().unwrap().push((i, ok, log, ms));
                }
            });
        }
    });

    let total = started.elapsed();
    let played = played.lock().unwrap().clone();
    let timing = timing(&tests, &played, jobs, total);
    let mut results = vec![];
    for (i, test) in tests.iter().enumerate() {
        let (ok, log) = played
            .iter()
            .find(|(j, ..)| *j == i)
            .map(|(_, ok, log, _)| (*ok, log.clone()))
            .unwrap_or((false, "not run".into()));
        for check in checks_of(&test.steps) {
            if log == SKIPPED_PG || log == SKIPPED_ENGINE {
                results.push(json!({
                    "name": check, "test": test.name, "description": test.description,
                    "status": "skipped", "log": if log == SKIPPED_ENGINE {
                        "needs the app's engine (cargo build --release -p cad-engine)"
                    } else {
                        "needs Postgres for its PDM server (pdm-testing found none)"
                    }
                }));
                continue;
            }
            let actual = actual_dir.join(format!("{check}.png"));
            let mut entry = json!({
                "name": check,
                "test": test.name,
                "description": test.description,
                "kernel": engine.of(test.engine),
            });
            if !ok || !actual.exists() {
                // what the script did, not how long each step took
                let tail: Vec<&str> = log
                    .lines()
                    .rev()
                    .filter(|l| !(l.starts_with("harness: step ") && l.contains(" took ")))
                    .take(12)
                    .collect();
                entry["status"] = "error".into();
                entry["log"] = tail.into_iter().rev().collect::<Vec<_>>().join("\n").into();
                results.push(entry);
                continue;
            }
            // played and captured
            entry["status"] = "played".into();
            results.push(entry);
        }
    }

    let summary = json!({
        "kernel": engine.summary(),
        "suite": suite().name,
        "results": results,
        "timing": timing,
    });
    std::fs::create_dir_all(&suite().out)?;
    std::fs::write(
        suite().out.join("results.json"),
        serde_json::to_string_pretty(&summary)?,
    )?;

    let count = |s: &str| results.iter().filter(|r| r["status"] == s).count();
    eprintln!();
    for r in &results {
        let status = r["status"].as_str().unwrap_or("?");
        let detail = match status {
            "error" => format!(
                "the script failed (see {}/logs/{}.log)",
                suite().out.display(),
                r["test"].as_str().unwrap_or("")
            ),
            "skipped" => r["log"]
                .as_str()
                .and_then(|l| l.split(" (").next())
                .unwrap_or("skipped")
                .into(),
            "played" => continue,
            _ => String::new(),
        };
        eprintln!(
            "  {:<8} {:<40} {detail}",
            status.to_uppercase(),
            r["name"].as_str().unwrap_or("")
        );
    }
    eprintln!(
        "\ntiming: {} scripts in {}, {jobs} at a time; {} kept ({})",
        timing["tests"].as_object().map(|t| t.len()).unwrap_or(0),
        timing::secs(timing["total_ms"].as_u64().unwrap_or(0)),
        match timing["runs"].as_u64().unwrap_or(0) {
            1 => "1 run".to_owned(),
            n => format!("{n} runs"),
        },
        timing["history"].as_str().unwrap_or("")
    );
    let findings = timing["findings"].as_array().cloned().unwrap_or_default();
    if findings.is_empty() {
        eprintln!("  no script slower than before");
    }
    for f in &findings {
        eprintln!(
            "  {:<8} {:<40} {}",
            if f["kind"] == "jump" {
                "SLOWER"
            } else {
                "CREEP"
            },
            f["test"].as_str().unwrap_or(""),
            f["say"].as_str().unwrap_or("")
        );
        let test = f["test"].as_str().unwrap_or("");
        let rows = timing["tests"][test]["slowest"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let rows: Vec<String> = rows
            .iter()
            .map(|r| {
                format!(
                    "{} {}",
                    r["what"].as_str().unwrap_or(""),
                    timing::secs(r["ms"].as_u64().unwrap_or(0))
                )
            })
            .collect();
        if !rows.is_empty() {
            eprintln!("  {:<8} {}", "", rows.join("; "));
        }
    }
    eprintln!(
        "\ncad-visual: {} checks captured on {}, {} errors, {} skipped",
        count("played"),
        engine.summary(),
        count("error"),
        count("skipped")
    );
    Ok(count("error") == 0)
}

/// A played test: its index, whether it played to the end, its log, its
/// time in ms.
type Played = (usize, bool, String, u64);

/// Each script that played to the end, its time judged against the
/// history of its earlier runs and kept there (timing.rs):
/// what the summary says of time.
fn timing(tests: &[Test], played: &[Played], jobs: usize, total: Duration) -> Value {
    let path = timing::history_path();
    let history = timing::load(&path);
    let now = timing::Run {
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        commit: timing::commit(),
        jobs,
        times: played
            .iter()
            .filter(|(_, ok, ..)| *ok)
            .map(|(i, _, _, ms)| {
                let t = &tests[*i];
                let sample = timing::Sample {
                    ms: *ms,
                    script: t.script.clone(),
                };
                (t.name.clone(), sample)
            })
            .collect(),
    };
    let findings = timing::judge(&history, &now);
    // where each script spent its time: its slowest steps, and what came
    // before the first (the app and its kernel starting) and after the last
    let slowest: BTreeMap<String, Vec<Value>> = played
        .iter()
        .filter(|(_, ok, ..)| *ok)
        .map(|(i, _, log, ms)| {
            let t = &tests[*i];
            let steps = t.steps.as_array().map(Vec::as_slice).unwrap_or(&[]);
            let rows = timing::slowest(log, *ms, |n| {
                steps.get(n - 1).map(step_label).unwrap_or_default()
            });
            let rows = rows
                .into_iter()
                .map(|(what, ms)| json!({ "what": what, "ms": ms }))
                .collect();
            (t.name.clone(), rows)
        })
        .collect();
    let shown: serde_json::Map<String, Value> = now
        .times
        .iter()
        .map(|(name, s)| {
            (
                name.clone(),
                json!({
                    "ms": s.ms,
                    "slowest": slowest.get(name).cloned().unwrap_or_default(),
                }),
            )
        })
        .collect();
    if let Err(e) = timing::append(&path, &now) {
        eprintln!("cad-visual: {e:#}");
    }
    json!({
        "total_ms": total.as_millis() as u64,
        "jobs": jobs,
        "runs": history.len() + 1,
        "history": path.display().to_string(),
        "findings": findings
            .iter()
            .map(|f| json!({
                "test": f.test,
                "kind": if f.kind == timing::Kind::Jump { "jump" } else { "creep" },
                "say": f.say(),
            }))
            .collect::<Vec<_>>(),
        "tests": shown,
    })
}

/// A step as the summary names it: its command, key, check or kind.
fn step_label(step: &Value) -> String {
    let Some(map) = step.as_object() else {
        return String::new();
    };
    const KINDS: [&str; 10] = [
        "command",
        "key",
        "type",
        "check",
        "click",
        "move",
        "drag",
        "wait_ms",
        "screenshot",
        "resize",
    ];
    let kind = KINDS
        .iter()
        .find(|k| map.contains_key(**k))
        .map(|k| k.to_string())
        .or_else(|| map.keys().next().cloned())
        .unwrap_or_default();
    match &map[&kind] {
        Value::String(s) if kind == "command" => s.clone(),
        Value::String(s) => format!("{kind} {s}"),
        Value::Number(n) => format!("{kind} {n}"),
        _ => kind,
    }
}
