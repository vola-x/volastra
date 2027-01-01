//! `cad [--theme <id>] [--mock-kernel] [--size WxH] [--offscreen]
//!           [--script <file.json>] [--screenshot <out.png>] [--check-dir <dir>]
//!           [--perf <out.json>] [--names <out.json>] [--live <dir>] [--delay-ms <n>] [--outputs]
//!           [<file.FCStd>]`
//!
//! Thin: argument parsing and logging only. Everything else is in
//! `cad-ui` (views) and the framework-independent crates. The harness
//! flags need `--features harness`.
//!
//! The log: `cad_ui::logging`
//! writes the file and keeps the panic hook; stderr gets `env_logger`'s
//! lines (`RUST_LOG`, Info by default) where anyone reads it. A wrong
//! argument is said on stderr as a command line answers, not logged.
//!
//! Windows: a windowed program, never a console one, so no console window
//! opens beside the app. Started from a shell that hands it its output (Git
//! Bash, make), it still writes there; from Explorer what it writes goes
//! nowhere, the log file keeping it. The console programs it starts (the
//! engine, Imbrex Link, the extensions) start with no console of their own
//! (`CREATE_NO_WINDOW` where each is spawned), or each would open one.

#![cfg_attr(windows, windows_subsystem = "windows")]

use cad_ui::LaunchOptions;
use cad_ui::harness::HarnessOptions;
use cad_ui::logging::Mode;
use std::io::IsTerminal as _;

const USAGE: &str = concat!(
    "usage: cad [--theme <id>] [--mock-kernel] [--size WxH] [--offscreen] \
[--script <file.json>] [--screenshot <out.png>] [--check-dir <dir>] [--perf <out.json>] [--names <out.json>] [--live <dir>] \
[--delay-ms <n>] [--outputs] [<file.",
    cad_brand::part_ext!(),
    "|.",
    cad_brand::assembly_ext!(),
    "|.",
    cad_brand::drawing_ext!(),
    ">]"
);

fn main() {
    // the command line, before anything of the app's starts
    let mut typed = std::env::args().skip(1);
    if typed.next().as_deref() == Some(cad_script::cli::FLAG) {
        std::process::exit(cad_script::cli::main(typed));
    }
    // an update installed by a program of the app's own, before the one-app
    // rule: the app that asked is still open
    let mut typed = std::env::args_os().skip(1);
    if typed.next().is_some_and(|a| a == cad_ui::app_update::FLAG) {
        cad_ui::logging::init(Mode::Helper, None);
        let plan = typed.next().unwrap_or_default();
        std::process::exit(cad_ui::app_update::install(plan.as_ref()));
    }
    let mut options = LaunchOptions::default();
    let mut harness = HarnessOptions {
        delay_ms: 500,
        ..Default::default()
    };
    let mut use_harness = false;
    // a link of the app's own it was started with (`<app id>://join?…`):
    // Windows and a Linux desktop open one by starting the app with it, where
    // macOS hands it to the open app (cad_ui::single_instance)
    let mut link: Option<String> = None;
    let mut args = std::env::args().skip(1);
    let value = |args: &mut std::iter::Skip<std::env::Args>, flag: &str| {
        args.next().unwrap_or_else(|| {
            eprintln!("cad: {flag} needs a value\n{USAGE}");
            std::process::exit(2);
        })
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--theme" => options.theme = Some(value(&mut args, "--theme")),
            "--mock-kernel" => options.mock_kernel = true,
            "--offscreen" => options.offscreen = true,
            // the release outputs helper: no window (pdm_queue)
            "--outputs" => options.outputs = true,
            "--size" => {
                let v = value(&mut args, "--size");
                let parsed = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)));
                match parsed {
                    Some(size) if size.0 > 0.0 && size.1 > 0.0 => options.window_size = Some(size),
                    _ => {
                        eprintln!("cad: --size wants WxH in points, e.g. 1400x900");
                        std::process::exit(2);
                    }
                }
            }
            "--script" => {
                harness.script = Some(value(&mut args, "--script").into());
                use_harness = true;
            }
            "--screenshot" => {
                harness.screenshot = Some(value(&mut args, "--screenshot").into());
                use_harness = true;
            }
            "--check-dir" => {
                harness.check_dir = Some(value(&mut args, "--check-dir").into());
                use_harness = true;
            }
            "--geometry-dir" => {
                harness.geometry_dir = Some(value(&mut args, "--geometry-dir").into());
                use_harness = true;
            }
            "--perf" => {
                harness.perf = Some(value(&mut args, "--perf").into());
                use_harness = true;
            }
            "--names" => {
                harness.names = Some(value(&mut args, "--names").into());
                use_harness = true;
            }
            "--live" => {
                harness.live = Some(value(&mut args, "--live").into());
                use_harness = true;
            }
            "--delay-ms" => {
                harness.delay_ms = value(&mut args, "--delay-ms").parse().unwrap_or_else(|_| {
                    eprintln!("cad: --delay-ms wants an integer");
                    std::process::exit(2);
                });
            }
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                return;
            }
            flag if flag.starts_with("--") => {
                eprintln!("cad: unknown option {flag}\n{USAGE}");
                std::process::exit(2);
            }
            // the last argument read: Windows puts a link in the command line
            // as it comes, and one with a quote in it could add arguments
            url if url.starts_with(concat!(cad_brand::app_id!(), "://")) => {
                link = Some(url.to_owned());
                break;
            }
            // a Linux desktop hands a file opened with the app as a URL (the
            // desktop file's `%u`, which takes the app's links too)
            url if url.starts_with("file://") => {
                match cad_ui::single_instance::file_url_path(url) {
                    Some(path) => options.open = Some(path),
                    None => {
                        eprintln!("cad: {url} is not a file on this computer");
                        std::process::exit(2);
                    }
                }
            }
            path => options.open = Some(path.into()),
        }
    }
    let mode = if options.outputs {
        Mode::Helper
    } else if use_harness {
        Mode::Harness
    } else {
        Mode::App
    };
    // its whole path: Recent and an app already open look for it from
    // another folder
    options.open = options.open.map(|p| std::path::absolute(&p).unwrap_or(p));
    // Windows and Linux: one app at a time. Started again, the open one takes
    // the link or the file and comes forward, and this one ends here, before
    // it logs
    let said = link.clone().or_else(|| {
        options
            .open
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
    });
    if mode == Mode::App
        && !options.offscreen
        && cad_ui::single_instance::handed_over(said.as_deref())
    {
        return;
    }
    let rust_log = std::env::var_os("RUST_LOG").is_some();
    let echo = mode
        .echoes(rust_log, std::io::stderr().is_terminal())
        .then(|| {
            let echo =
                env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
                    .build();
            let filter = echo.filter();
            (Box::new(echo) as Box<dyn log::Log>, filter)
        });
    cad_ui::logging::init(mode, echo);
    if use_harness {
        options.harness = Some(harness);
    }
    // never logged: an invitation's code is as good as a password
    if let Some(link) = link {
        cad_ui::pdm_join::opened(vec![link]);
    }
    if options.outputs {
        log::info!("cad --outputs: making this computer's release outputs");
        std::process::exit(cad_ui::run_outputs(options));
    }
    log::info!("starting cad: {options:?}");
    if mode == Mode::App {
        cad_ui::app_update::started();
    }
    cad_ui::run(options);
}
