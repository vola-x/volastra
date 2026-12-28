//! The script runtime held to its limits:
//! a run stops when asked, whatever the script does to hold on; it is
//! refused at its memory allowance and when it calls itself too deep, the
//! process running on; its errors name their line; nothing outside the
//! script is in reach; and a script comes to the same in another process.
//!
//! Each case runs on a thread with an engine thread's stack, in this
//! process. A case that grows without end is held by a small allowance, and
//! a stop after a while, so a broken limit fails an assertion instead of
//! taking the machine's memory.

mod cases;

use cad_algo::{Limits, ScriptError};
use cases::{CASES, Want, judge, run_on_thread, script_of};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// What a script may hold here: small, so a limit that fails is found fast.
const ALLOWANCE: usize = 16 << 20;

/// How long a case that must stop runs before its flag is set.
const STOP_AFTER: Duration = Duration::from_millis(50);

/// How long a run may take to come back after its flag: the runtime asks
/// every 1024 instructions and stops within microseconds; this is room for
/// a busy machine.
const STOPPED_WITHIN: Duration = Duration::from_millis(500);

/// How long any other case runs before it is stopped: it must have ended
/// by then, one way or another.
const SAFETY: Duration = Duration::from_secs(20);

fn fresh_runtime_runs() -> bool {
    let (run, _, _) = run_on_thread("puts 1 + 1".into(), Limits::default(), SAFETY);
    run.printed == "2\n" && run.outcome.is_ok()
}

/// Every case comes to what it must, and a fresh runtime runs after it.
#[test]
fn every_case_comes_to_what_it_must() {
    let mut failed = vec![];
    for c in CASES {
        let stop_after = match c.want {
            Want::Stop => STOP_AFTER,
            _ => SAFETY,
        };
        let (run, elapsed, _) =
            run_on_thread(script_of(c), Limits { memory: ALLOWANCE }, stop_after);
        let (pass, what) = judge(c.want, &run.outcome, elapsed);
        let in_time = !matches!(c.want, Want::Stop) || elapsed.is_some_and(|d| d < STOPPED_WITHIN);
        if !(pass && in_time) {
            failed.push(format!("{}: {what}", c.name));
        }
        if !fresh_runtime_runs() {
            failed.push(format!("{}: the next runtime did not run", c.name));
        }
    }
    assert!(
        failed.is_empty(),
        "cases that failed:\n{}",
        failed.join("\n")
    );
}

/// Each kind of error says its line, as a person reads it.
#[test]
fn errors_name_their_line() {
    let run = |s: &str| {
        cad_algo::run(s, Limits::default(), Arc::new(AtomicBool::new(false)))
            .unwrap()
            .outcome
    };
    let syntax = run("x = 1\ny = (2 +\n").unwrap_err();
    assert!(matches!(syntax, ScriptError::Syntax { .. }));
    assert!(syntax.line().is_some());
    let raised = run("x = 1\n\nraise \"Make the plate longer\"\n").unwrap_err();
    assert_eq!(raised.line(), Some(3));
    // a script's own raise is a sentence for a person, without its class
    assert_eq!(raised.said(), "Make the plate longer");
    let other = run("x = nil\nx.width\n").unwrap_err();
    assert_eq!(other.line(), Some(2));
    assert!(
        other.said().ends_with("(NoMethodError)"),
        "{}",
        other.said()
    );
    // a name nothing has: which was meant, where one is nearly it
    let misspelt = run("height = 3\nputs hieght\n").unwrap_err();
    assert_eq!(misspelt.line(), Some(2));
    assert_eq!(
        misspelt.said(),
        "hieght does not exist. Did you mean height?"
    );
    let unknown = run("puts quite_other\n").unwrap_err();
    assert_eq!(unknown.said(), "quite_other does not exist");
    let long = run(&cases::long(cad_algo::SCRIPT_MAX + 1)).unwrap_err();
    assert_eq!(long, ScriptError::TooLong);
    assert_eq!(long.said(), "The script is longer than 256 KB");
}

/// Units and named arguments come out as written; a float goes into a
/// script and back to the bit.
#[test]
fn units_and_floats_come_out_as_written() {
    let none = || Arc::new(AtomicBool::new(false));
    let units = cad_algo::run(cases::UNITS, Limits::default(), none()).unwrap();
    assert_eq!(units.outcome.as_deref(), Ok(cases::UNITS_COME_TO));
    let every_bit = f64::from_bits(0x3fff_ffff_ffff_ffff);
    let heap = f64::from_bits(0x7e37_e43c_8800_759c);
    let tiny = f64::from_bits(1);
    let script = format!(
        "x = {every_bit:?}\nh = {heap:?}\nt = {tiny:e}\nv = Vec3.new(x, h, t)\nputs x, h, t, v.x, v.y, v.z\n"
    );
    let run = cad_algo::run(&script, Limits::default(), none()).unwrap();
    let back: Vec<u64> = run
        .printed
        .lines()
        .map(|l| l.parse::<f64>().unwrap().to_bits())
        .collect();
    let want = [every_bit, heap, tiny, every_bit, heap, tiny].map(f64::to_bits);
    assert_eq!(back, want, "{}", run.printed);
}

/// What `a_script_comes_to_the_same_in_another_process` runs in a process of
/// its own: the determinism script's output, to the file
/// `CAD_ALGO_DETERMINISM` names. Does nothing when it is not set.
#[test]
fn write_what_the_script_printed() {
    let Ok(out) = std::env::var("CAD_ALGO_DETERMINISM") else {
        return;
    };
    std::fs::write(out, printed()).unwrap();
}

fn printed() -> String {
    let run = cad_algo::run(
        cases::DETERMINISM,
        Limits::default(),
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    assert!(run.outcome.is_ok(), "{:?}", run.outcome);
    run.printed
}

/// The same script prints the same in another process: no address, and no
/// hash made from one, reaches a script (`mruby-patches/0004`,
/// `kernel_hash`).
#[test]
fn a_script_comes_to_the_same_in_another_process() {
    let dir = std::env::temp_dir().join(format!("cad-algo-runtime-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let theirs = dir.join("printed.txt");
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "write_what_the_script_printed",
            "--exact",
            "--test-threads=1",
            "-q",
        ])
        .env("CAD_ALGO_DETERMINISM", &theirs)
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "the other process failed");
    let theirs = std::fs::read_to_string(&theirs).unwrap();
    let mine = printed();
    assert!(mine.lines().count() > 30, "{mine}");
    assert!(
        !mine.contains("0x"),
        "an address reached the script:\n{mine}"
    );
    let differ: Vec<String> = mine
        .lines()
        .zip(theirs.lines())
        .filter(|(a, b)| a != b)
        .map(|(a, b)| format!("{a} | {b}"))
        .collect();
    assert!(
        differ.is_empty(),
        "lines that differ:\n{}",
        differ.join("\n")
    );
    assert_eq!(mine.lines().count(), theirs.lines().count());
    let _ = std::fs::remove_dir_all(dir);
}
