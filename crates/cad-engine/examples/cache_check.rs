//! A part opened twice with a results cache: the first open
//! builds what its file's results do not stand for and keeps it, the
//! second reads it back. Prints both opens' times and whether the second's
//! geometry is the first's, to the bit. Then the part saved, and the file it
//! wrote opened: as fast, whatever of it failed, and the
//! same as opened with nothing kept.
//!
//! `cargo run --release -p cad-engine --example cache_check -- part.vola cache-dir`
use cad_engine::{Engine, Options};
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};

fn open(path: &str, cache: &Path, save: Option<&Path>) -> (Duration, serde_json::Value) {
    let options = Options {
        results_cache: Some(cache.to_owned()),
        ..Options::default()
    };
    let mut e = Engine::with_options(0, options);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let t = Instant::now();
    let info = e
        .handle("doc.open", json!({ "path": path }))
        .map(|(v, _)| v)
        .unwrap_or_else(|err| panic!("{}", err.message));
    let took = t.elapsed();
    let geometry = e
        .handle("part.geometry", json!({ "doc": info["id"] }))
        .map(|(v, _)| v)
        .unwrap_or_else(|err| panic!("{}", err.message));
    if let Some(to) = save {
        e.handle("doc.save", json!({ "doc": info["id"], "path": to }))
            .unwrap_or_else(|err| panic!("{}", err.message));
    }
    (took, geometry)
}

/// Waits for the cache's writer: an entry there and nothing half written.
/// None is written for an open that took `took`, less than is worth keeping.
fn written(cache: &Path, took: Duration) {
    if took < Duration::from_millis(500) {
        return println!("too quick to be kept");
    }
    let start = Instant::now();
    loop {
        let names: Vec<String> = std::fs::read_dir(cache)
            .map(|l| {
                l.flatten()
                    .map(|i| i.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let done = names
            .iter()
            .any(|n| n.ends_with(".results") || n.ends_with(".failures"));
        let writing = names.iter().any(|n| n.ends_with(".tmp"));
        if done && !writing {
            println!("kept in {:.1} s", start.elapsed().as_secs_f64());
            return;
        }
        if start.elapsed() > Duration::from_secs(60) {
            println!("nothing kept");
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a part");
    let cache = std::path::PathBuf::from(args.next().expect("a folder for the cache"));
    let _ = std::fs::remove_dir_all(&cache);
    let (first, a) = open(&path, &cache, None);
    println!("first open {:.1} ms", first.as_secs_f64() * 1e3);
    written(&cache, first);
    let saved = cache.join("saved.volapart");
    let (second, b) = open(&path, &cache, Some(&saved));
    println!("second open {:.1} ms", second.as_secs_f64() * 1e3);
    let _ = std::fs::write(cache.join("first.json"), a.to_string());
    let _ = std::fs::write(cache.join("second.json"), b.to_string());
    println!(
        "{}",
        if a == b {
            "geometry the same"
        } else {
            "geometry DIFFERS"
        }
    );
    let (third, c) = open(&saved.to_string_lossy(), &cache, None);
    let (plain, d) = open(&saved.to_string_lossy(), &cache.join("none"), None);
    println!(
        "saved and opened {:.1} ms, with nothing kept {:.1} ms, geometry {}",
        third.as_secs_f64() * 1e3,
        plain.as_secs_f64() * 1e3,
        if c == d { "the same" } else { "DIFFERS" }
    );
}
