//! How a drag feels, printed (`cad_gcs::feel` says what each number is).
//! A measurement, not a check:
//!
//!     cargo run --release -p cad-gcs --example drag_feel [part of a name] [v|vv]
//!
//! `v` prints every step, `vv` what moved in it too.

use cad_gcs::feel::{Scene, Step, dist, paths, play, point, scenes};
use cad_gcs::{Solver, solve_with};
use cad_protocol::sketch::{GeometryItem, SolveStatus};

fn print(step: &Step, moves: bool) {
    if moves {
        println!("{}", moving(step.before, step.after));
    }
    println!(
        "   {:>3} to ({:>8.3},{:>8.3}) at ({:>8.3},{:>8.3}) off {:>8.4} lag {:>8.4} jump {:>7.2}{}{} {:.3} ms",
        step.k,
        step.to[0],
        step.to[1],
        step.now[0],
        step.now[1],
        dist(step.now, step.to),
        step.lag,
        step.jump,
        if step.back { " BACK" } else { "" },
        if step.failed { " FAIL" } else { "" },
        step.ms,
    );
}

/// Each curve that moved, and to where.
fn moving(from: &[GeometryItem], to: &[GeometryItem]) -> String {
    let mut out = String::new();
    for (k, (a, b)) in from.iter().zip(to).enumerate() {
        if a.geometry != b.geometry {
            out += &format!("        {k}: {:.3?}\n", b.geometry);
        }
    }
    out
}

fn main() {
    let filter = std::env::args().nth(1).unwrap_or_default();
    let verbose = std::env::args().nth(2).is_some();
    let scenes = scenes();
    println!(
        "{:<48} {:<6} {:>8} {:>8} {:>5} {:>8} {:>5} {:>8} {:>8}",
        "sketch: what is dragged", "path", "lag", "jump", "back", "home", "fail", "ms", "longest"
    );
    let (mut bad, mut all) = (0usize, 0usize);
    let mut sums = [0.0f64; 3];
    // a scene a thread, a few at once: the whole in seconds (times are then
    // a guide; one scene alone, or `v`, is timed on a quiet machine)
    let picked: Vec<&Scene> = scenes.iter().filter(|s| s.name.contains(&filter)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    // a scene's lines, each with its three times and whether it is printed
    type Lines = Vec<(String, [f64; 3], bool)>;
    let done: Vec<std::sync::OnceLock<Lines>> = picked.iter().map(|_| Default::default()).collect();
    let workers = if verbose { 1 } else { 6 };
    std::thread::scope(|t| {
        for _ in 0..workers {
            t.spawn(|| {
                loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(scene) = picked.get(k) else { break };
                    let _ = done[k].set(scored(scene, verbose));
                }
            });
        }
    });
    for (line, s, wrong) in done.iter().filter_map(|d| d.get()).flatten() {
        println!("{line}");
        all += 1;
        bad += usize::from(*wrong);
        for (a, b) in sums.iter_mut().zip(s) {
            *a += b;
        }
    }
    println!(
        "{bad} of {all} wrong; lag {:.2} in all, home {:.2}, failed steps {}",
        sums[0], sums[1], sums[2]
    );
}

/// Each path of a scene, as a line to print, what adds up, and whether
/// anything in it is wrong.
fn scored(scene: &Scene, verbose: bool) -> Vec<(String, [f64; 3], bool)> {
    let moves = std::env::args().nth(2).is_some_and(|v| v == "vv");
    let mut solved = scene.s.clone();
    solve_with(&mut Solver::new(), &mut solved, None);
    if !matches!(
        solved.solve.status,
        SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
    ) {
        let line = format!(
            "{:<48} does not solve: {:?}",
            scene.name, solved.solve.status
        );
        return vec![(line, [0.0; 3], true)];
    }
    let p = point(&solved.geometry[scene.geo as usize].geometry, scene.pos);
    paths(p)
        .into_iter()
        .map(|(name, path)| {
            let mut r = play(scene, &path, 1, &mut |step| {
                if verbose {
                    print(step, moves);
                }
            });
            r.times.sort_by(f64::total_cmp);
            let (mid, worst) = (r.times[r.times.len() / 2], r.times[r.times.len() - 1]);
            let wrong = r.wrong();
            let line = format!(
                "{:<48} {:<6} {:>8.3} {:>8.2} {:>5} {:>8.3} {:>5} {:>8.3} {:>8.3}{}",
                scene.name,
                name,
                r.lag,
                r.jump,
                r.back,
                r.home,
                r.fail,
                mid,
                worst,
                if wrong { "  <--" } else { "" }
            );
            (line, [r.lag, r.home, r.fail as f64], wrong)
        })
        .collect()
}
