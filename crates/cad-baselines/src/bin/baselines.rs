//! The answers kept, compared or kept anew; the times too.
//!
//!     baselines [record] [suite…]     (make baselines, make baselines-record)
//!     baselines speed [record]        (make baselines-speed)
//!
//! It reports on the standard error: OCCT writes a log of its own to the standard
//! output, which make throws away.

use cad_baselines::speed::{Speeds, slower};
use cad_baselines::{Baseline, keep, kept};
use std::process::exit;

/// One suite run; how many answers differ, or are new, from those kept.
fn suite<B: Baseline>(wanted: &[String], record: bool) -> usize {
    if !wanted.is_empty() && !wanted.iter().any(|w| w == B::NAME) {
        return 0;
    }
    let t0 = std::time::Instant::now();
    let now = B::now();
    let differences = match kept::<B>() {
        Ok(was) => was.differences(&now),
        Err(_) if record => vec![],
        Err(e) => {
            eprintln!("{e}: make baselines-record");
            return 1;
        }
    };
    for d in &differences {
        eprintln!("{d}");
    }
    let took = t0.elapsed().as_secs_f64();
    eprintln!(
        "{}: {} differences, {took:.1} s",
        B::NAME,
        differences.len()
    );
    // where nothing differs the file stays as it is: a last bit is no change
    if record && (!differences.is_empty() || kept::<B>().is_err()) {
        keep(&now).unwrap_or_else(|e| {
            eprintln!("baselines: {}: {e}", B::NAME);
            exit(2)
        });
    }
    differences.len()
}

fn speed(record: bool) {
    if cfg!(debug_assertions) {
        eprintln!("baselines: a debug build times nothing fairly: run it with --release");
        exit(2);
    }
    let was = Speeds::kept().unwrap_or_default();
    let mut now = Speeds::default();
    let mut late = 0;
    eprintln!("{:<64} {:>10} {:>10}", "operation, ms", "was", "now");
    cad_baselines::speed::all(|name, t| {
        let before = was.median_ns.get(name).copied();
        let slow = before.is_some_and(|b| slower(b, t.median_ns));
        late += usize::from(slow);
        let ms = |ns: u64| format!("{:.3}", ns as f64 / 1e6);
        eprintln!(
            "{name:<64} {:>10} {:>10}{}",
            before.map_or("-".into(), ms),
            ms(t.median_ns),
            if slow { "  SLOWER" } else { "" }
        );
        now.median_ns.insert(name.to_owned(), t.median_ns);
    });
    if record {
        now.keep().expect("the times kept");
    } else if late > 0 {
        eprintln!("baselines: {late} slower than when the times were kept");
        exit(1);
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut take = |word: &str| {
        let had = args.iter().position(|a| a == word);
        had.map(|i| args.remove(i)).is_some()
    };
    let (record, timed) = (take("record"), take("speed"));
    if timed {
        return speed(record);
    }
    use cad_baselines::{
        features, geometry, joints, mesh, model, naming, refgeom, sketch_support, sketches, slice,
        step,
    };
    let differ = suite::<slice::Slice>(&args, record)
        + suite::<geometry::Evaluated>(&args, record)
        + suite::<sketches::Sketches>(&args, record)
        + suite::<features::Features>(&args, record)
        + suite::<features::SurfaceOps>(&args, record)
        + suite::<naming::Naming>(&args, record)
        + suite::<refgeom::RefGeom>(&args, record)
        + suite::<sketch_support::SketchSupport>(&args, record)
        + suite::<mesh::Meshes>(&args, record)
        + suite::<step::Step>(&args, record)
        + suite::<step::StepUpdate>(&args, record)
        + suite::<joints::Joints>(&args, record)
        + suite::<model::Models>(&args, record);
    if differ > 0 && !record {
        eprintln!(
            "baselines: {differ} answers are not the ones kept (make baselines-record keeps them)"
        );
        exit(1);
    }
}
