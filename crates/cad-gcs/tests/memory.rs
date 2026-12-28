//! What the solver holds and for how long (the day a sketch test grew to 55
//! GB): live bytes counted by a global
//! allocator, one test at a time.
//!
//! - solving again and again holds no more (FreeCAD allocated a
//!   B-spline's knots at every solve and never freed them,
//!   `TestSketchSolverFaults.KnotsFreed`);
//! - a drag's steps hold no more;
//! - the largest solves stay inside bounds that would catch a quadratic
//!   or worse use of memory: a thousand lines, a hundred circles each
//!   tangent to the last, a spline of two hundred poles.

mod common;

use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let now = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, layout, new) };
        if !q.is_null() {
            if new >= layout.size() {
                let now =
                    LIVE.fetch_add(new - layout.size(), Ordering::Relaxed) + new - layout.size();
                PEAK.fetch_max(now, Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(layout.size() - new, Ordering::Relaxed);
            }
        }
        q
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn live() -> usize {
    LIVE.load(Ordering::Relaxed)
}

/// The peak above what was live when called, over `f`.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = live();
    PEAK.store(base, Ordering::Relaxed);
    let out = f();
    (out, PEAK.load(Ordering::Relaxed).saturating_sub(base))
}

#[test]
fn solving_a_spline_again_and_again_holds_no_more_memory() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let poles: Vec<P> = (0..60)
        .map(|i| [10.0 * i as f64, 10.0 * (i % 2) as f64])
        .collect();
    let mut b = Builder::default();
    b.geo(corpus::spline(&poles, 3), false);
    b.r2(K::Coincident, at(0, Pos::Start), origin());
    let mut s = b.s.clone();
    let mut solver = cad_gcs::Solver::new();
    for _ in 0..100 {
        cad_gcs::solve_with(&mut solver, &mut s, None);
    }
    let before = live();
    for _ in 0..2000 {
        cad_gcs::solve_with(&mut solver, &mut s, None);
    }
    let grown = live().saturating_sub(before);
    // FreeCAD's leak was 61 knots a solve, some 1.5 MB in 2000
    assert!(
        grown < 64 * 1024,
        "2000 solves grew the heap by {grown} bytes"
    );
    // a solver of its own every time, dropped: nothing stays
    let before = live();
    for _ in 0..500 {
        let mut t = b.s.clone();
        cad_gcs::solve(&mut t);
    }
    let grown = live().saturating_sub(before);
    assert!(grown < 64 * 1024, "500 fresh solves left {grown} bytes");
}

#[test]
fn a_long_drag_holds_no_more_memory_than_its_first_steps() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut b = Builder::default();
    let mut last: Option<i32> = None;
    for i in 0..100 {
        let x = i as f64 * 3.0;
        let l = b.line([x, 0.0], [x + 3.0, 0.0]);
        if let Some(p) = last {
            b.r2(K::Coincident, at(p, Pos::End), at(l, Pos::Start));
        }
        b.dim(K::Distance, edge(l), None, 3.0);
        last = Some(l);
    }
    b.r2(K::Coincident, at(0, Pos::Start), origin());
    let mut s = solved(&b);
    let mut solver = cad_gcs::Solver::new();
    cad_gcs::solve_with(&mut solver, &mut s, None);
    let step = |solver: &mut cad_gcs::Solver, s: &mut SketchState, k: usize| {
        cad_gcs::drag_with(
            solver,
            s,
            GeoId(99),
            Pos::End,
            [300.0 - 0.1 * k as f64, 0.2 * k as f64],
            &[],
            None,
        );
    };
    for k in 0..30 {
        step(&mut solver, &mut s, k);
    }
    let before = live();
    for k in 30..330 {
        step(&mut solver, &mut s, k);
    }
    let grown = live().saturating_sub(before);
    assert!(
        grown < 16 * 1024,
        "300 drag steps grew the heap by {grown} bytes"
    );
}

#[test]
fn the_largest_solves_stay_inside_their_memory() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // a thousand lines in one outline, every length held
    let mut b = Builder::default();
    let n = 1000;
    let pts: Vec<P> = (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            [100.0 * a.cos(), 100.0 * a.sin()]
        })
        .collect();
    let l: Vec<i32> = (0..n).map(|i| b.line(pts[i], pts[(i + 1) % n])).collect();
    for i in 0..n {
        b.r2(
            K::Coincident,
            at(l[i], Pos::End),
            at(l[(i + 1) % n], Pos::Start),
        );
        b.dim(
            K::Distance,
            edge(l[i]),
            None,
            dist(pts[i], pts[(i + 1) % n]),
        );
    }
    let mut rng = Rng::new(3);
    let mut state = b.s.clone();
    for item in &mut state.geometry {
        item.geometry = corpus::jitter(&item.geometry, 0.05, &mut rng);
    }
    let (s, peak) = peak_of(|| solve_state(&state));
    eprintln!("1000-line outline: peak {} MB", peak >> 20);
    assert!(
        matches!(s.solve.status, SolveStatus::Ok | SolveStatus::Redundant),
        "{:?}",
        s.solve.status
    );
    assert!(
        peak < 200 << 20,
        "a thousand-line outline took {} MB",
        peak >> 20
    );

    // a hundred circles, each tangent to the one before, radii held
    let mut b = Builder::default();
    let mut prev: Option<i32> = None;
    for i in 0..100 {
        let c = b.circle(
            [i as f64 * 9.0, 0.3 * (i % 5) as f64],
            4.0 + 0.01 * i as f64,
        );
        b.dim(K::Radius, edge(c), None, 4.0 + 0.01 * i as f64);
        if let Some(p) = prev {
            b.r2(K::Tangent, edge(p), edge(c));
        }
        prev = Some(c);
    }
    let (s, peak) = peak_of(|| solved(&b));
    eprintln!("100 tangent circles: peak {} MB", peak >> 20);
    assert!(
        matches!(s.solve.status, SolveStatus::Ok | SolveStatus::Redundant),
        "{:?}",
        s.solve
    );
    assert!(peak < 64 << 20, "a hundred circles took {} MB", peak >> 20);

    // a spline of two hundred poles
    let poles: Vec<P> = (0..200)
        .map(|i| [i as f64 * 5.0, 8.0 * ((i as f64) * 0.7).sin()])
        .collect();
    let mut b = Builder::default();
    b.geo(corpus::spline(&poles, 3), false);
    b.r2(K::Coincident, at(0, Pos::Start), origin());
    let (s, peak) = peak_of(|| solved(&b));
    eprintln!("200-pole spline: peak {} MB", peak >> 20);
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert!(
        peak < 64 << 20,
        "a spline of 200 poles took {} MB",
        peak >> 20
    );
}
