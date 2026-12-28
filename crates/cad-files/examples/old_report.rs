//! Makes a part's Flight Analysis reports as Flow saved them before it kept
//! the aircraft a run flew: each flight summary's
//! `aircraft` taken out of the file's `extensions` section
//! (the replayed Flight Analysis plays every mode, so
//! nothing else shows Play refused). The fixture of
//! `extensions/flow/visual/flow-cant-play.json`:
//!
//! ```sh
//! cargo run -p cad-app --features harness -- --offscreen --size 1920x1080 \
//!   --script extensions/flow/visual/files/flow-old-report/make.json
//! cargo run -p cad-files --example old_report -- \
//!   /tmp/cad-visual/flow-old-report-saved.vola \
//!   "extensions/flow/visual/files/flow-old-report/Surface Showcase.vola"
//! ```
//!
//! (with `CAD_ENGINE_BIN` naming the engine).

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [src, dst] = args.as_slice() else {
        eprintln!("usage: old_report <saved.vola> <out.vola>");
        std::process::exit(2);
    };
    let mut file = cad_files::read(Path::new(src)).unwrap_or_else(|e| panic!("{src}: {e}"));
    let data = file
        .app
        .get_mut("extensions")
        .unwrap_or_else(|| panic!("{src}: no extensions section"));
    let mut n = 0;
    for tab in data
        .get_mut("flow")
        .and_then(|f| f.as_array_mut())
        .into_iter()
        .flatten()
    {
        let sims = tab
            .pointer_mut("/state/simulations")
            .and_then(|s| s.as_array_mut());
        for sim in sims.into_iter().flatten() {
            let analyses = sim.get_mut("analyses").and_then(|a| a.as_array_mut());
            for a in analyses.into_iter().flatten() {
                let reports = a.get_mut("reports").and_then(|r| r.as_array_mut());
                for r in reports.into_iter().flatten() {
                    let Some(s) = r.get_mut("summary").and_then(|s| s.as_object_mut()) else {
                        continue;
                    };
                    if s.get("kind").and_then(|k| k.as_str()) == Some("flight")
                        && s.remove("aircraft").is_some()
                    {
                        n += 1;
                    }
                }
            }
        }
    }
    println!("reports made old: {n}");
    if n == 0 {
        eprintln!("{src}: no flight report with its aircraft");
        std::process::exit(1);
    }
    cad_files::write(Path::new(dst), &file).unwrap_or_else(|e| panic!("{dst}: {e}"));
}
