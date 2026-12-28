//! The checklist of what a double-click on a face opens ("COMPREHENSIVELY,
//! objectively checking off each item as we go"): a row for each kind of feature
//! and for each situation. Every row builds parts through the protocol and
//! compares **every face** of each with the feature it must open, the features
//! that copied it, and the sketches the opened feature uses (whose dimensions
//! show while it is edited).
//!
//! The rows of the kinds come from a match over [`Feature`] (`rows.rs`'s
//! `kinds!`), so a new kind of feature does not compile without one. The table
//! is written to `target/opens.md`.
//! `OPENS=Extrude,Mirror` runs some rows and writes no table.

#[path = "../common/mod.rs"]
mod common;

mod copies;
mod makers;
mod rows;
mod sheets;
mod situations;
mod surfaces;
mod table;
mod taken;

use rows::{KINDS, SITUATIONS};
use std::sync::Mutex;
use table::{Done, Table};

/// One row run: what it checked, and what failed.
fn run(name: &'static str, kind: bool, row: fn(&mut Table)) -> Done {
    let mut t = Table::new(name, kind);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| row(&mut t)));
    if let Err(p) = outcome {
        let why = p
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "a panic".into());
        t.failed(why);
    }
    t.done()
}

#[test]
fn every_face_opens_what_the_rule_says() {
    let only = std::env::var("OPENS").unwrap_or_default();
    let wanted = |n: &str| only.is_empty() || only.split(',').any(|o| o.eq_ignore_ascii_case(n));
    let all: Vec<(&'static str, bool, fn(&mut Table))> = KINDS
        .iter()
        .map(|(n, f)| (*n, true, *f))
        .chain(SITUATIONS.iter().map(|(n, f)| (*n, false, *f)))
        .filter(|(n, _, _)| wanted(n))
        .collect();
    assert!(!all.is_empty(), "no row is named {only}");
    let done: Mutex<Vec<(usize, Done)>> = Mutex::new(vec![]);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((n, kind, row)) = all.get(i) else {
                        break;
                    };
                    let d = run(n, *kind, *row);
                    done.lock().expect("no row holds it").push((i, d));
                }
            });
        }
    });
    let mut done = done.into_inner().expect("no row holds it");
    done.sort_by_key(|(i, _)| *i);
    let done: Vec<Done> = done.into_iter().map(|(_, d)| d).collect();
    let failed: Vec<&Done> = done.iter().filter(|d| !d.passed()).collect();
    for d in done.iter().filter(|d| !only.is_empty() || !d.passed()) {
        eprintln!("\n{}", d.told());
    }
    if only.is_empty() {
        let to = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/opens.md");
        std::fs::create_dir_all(to.parent().expect("a folder")).expect("target made");
        std::fs::write(&to, table::document(&done)).expect("the table written");
    }
    let names: Vec<&str> = failed.iter().map(|d| d.name).collect();
    assert!(
        failed.is_empty(),
        "{} of {} rows fail: {}",
        failed.len(),
        done.len(),
        names.join(", ")
    );
}
