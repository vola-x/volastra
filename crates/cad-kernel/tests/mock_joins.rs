//! The mock kernel's joins in bounded memory and time: Tangent (G1) and Equal Curvature (G2) where a
//! spline meets a spline, an arc or a line end to end, on splines of a
//! few control points and of many, and Tangent where a line or an arc
//! meets an arc; each batch, the relation's ops worked out and applied,
//! within [`BATCH_BYTES`] more held and [`BATCH_TIME`].
//!
//! The mock's rank analysis kept, for each basis vector, the constraints
//! it was made of as a list that repeated the lists of the vectors it
//! leant on, so where every row leans on the rows before (a spline joined
//! G2, its control points and legs tied to every pole) each list was twice
//! the last: two cubic Beziers joined G2 grew to 55 GB in 20 s. So that a
//! runaway cannot reach the machine again, this test's allocator counts
//! what the process holds and stops the first thread to take it past
//! [`CAP`] for good, and a watchdog fails the test then, or past
//! [`RUN_TIME`].

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use cad_core::ids::{DocId, ObjectName};
use cad_kernel::KernelClient;
use cad_kernel::mock::MockKernel;
use cad_protocol::methods::sketch;
use cad_protocol::sketch::{
    ConstraintKind, GeoRef, Geometry, Point2, PointPos, SketchOp, SketchState, SolveStatus,
    pending_geo,
};
use cad_sketch::SketchModel;
use cad_sketch::items::SketchItem;
use cad_sketch::relations::{self, Relation};

/// The most the process may hold, the mock kernel's thread with it.
const CAP: usize = 512 << 20;
/// The most one batch may add to what the process holds.
const BATCH_BYTES: usize = 32 << 20;
/// The longest one batch may take.
const BATCH_TIME: Duration = Duration::from_secs(2);
/// The longest the whole run may take.
const RUN_TIME: Duration = Duration::from_secs(60);

static HELD: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static STOPPED: AtomicBool = AtomicBool::new(false);
/// The case and the batch running, for the watchdog to name.
static RUNNING: Mutex<(&str, &str)> = Mutex::new(("", "starting"));

thread_local! {
    /// On the watchdog's thread, which is never stopped.
    static WATCHDOG: Cell<bool> = const { Cell::new(false) };
}

/// The system's allocator, counting: the first thread but the watchdog
/// to take the process past [`CAP`] sleeps for good, holding what it has.
struct Held;

impl Held {
    fn grow(more: usize) {
        let now = HELD.fetch_add(more, Relaxed) + more;
        PEAK.fetch_max(now, Relaxed);
        if now > CAP
            && !WATCHDOG.try_with(Cell::get).unwrap_or(false)
            && !STOPPED.swap(true, Relaxed)
        {
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
    }

    fn shrink(less: usize) {
        HELD.fetch_sub(less, Relaxed);
    }
}

// SAFETY: every call goes to the system allocator as it came; this only
// counts the sizes, and sleeps (allocating nothing) to stop a runaway.
unsafe impl GlobalAlloc for Held {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::grow(layout.size());
        // SAFETY: the caller's guarantees for `layout`, passed on
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::grow(layout.size());
        // SAFETY: as `alloc`
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `System` with `layout`, as the caller
        // guarantees of what this allocator gave
        unsafe { System.dealloc(ptr, layout) };
        Self::shrink(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if new_size > layout.size() {
            Self::grow(new_size - layout.size());
        }
        // SAFETY: as `dealloc`, and `new_size` is the caller's to vouch for
        let moved = unsafe { System.realloc(ptr, layout, new_size) };
        if new_size < layout.size() && !moved.is_null() {
            Self::shrink(layout.size() - new_size);
        }
        moved
    }
}

#[global_allocator]
static ALLOCATOR: Held = Held;

/// A cubic through `poles` as the Bezier tool draws one (a span for four
/// control points, more for more).
fn spline(poles: &[Point2]) -> Geometry {
    cad_sketch::spline::by_poles_of_degree(poles, 3).expect("a spline")
}

/// `t` turned counter-clockwise by `by` radians.
fn turn(t: Point2, by: f64) -> Point2 {
    let (s, c) = by.sin_cos();
    [t[0] * c - t[1] * s, t[0] * s + t[1] * c]
}

fn unit(a: Point2, b: Point2) -> Point2 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0].hypot(d[1]);
    [d[0] / l, d[1] / l]
}

/// An arc from `p`, setting off along the unit direction `t` and turning
/// left through `sweep` radians.
fn arc_from(p: Point2, t: Point2, radius: f64, sweep: f64) -> Geometry {
    let center = [p[0] - radius * t[1], p[1] + radius * t[0]];
    let start_angle = (p[1] - center[1]).atan2(p[0] - center[0]);
    Geometry::Arc {
        center,
        radius,
        start_angle,
        end_angle: start_angle + sweep,
    }
}

/// A line from `p` along the unit direction `t`.
fn line_from(p: Point2, t: Point2, length: f64) -> Geometry {
    Geometry::Line {
        start: p,
        end: [p[0] + length * t[0], p[1] + length * t[1]],
    }
}

/// Two curves, the second's start on the first's end, its direction
/// there a little off the first's, so that the join moves them.
struct Case {
    what: &'static str,
    first: Geometry,
    second: Geometry,
}

fn cases() -> Vec<Case> {
    let off = 0.3;
    let four = [[0.0, 0.0], [10.0, 20.0], [30.0, 25.0], [40.0, 10.0]];
    let end = four[3];
    let along = turn(unit(four[2], four[3]), off);
    let eight: Vec<Point2> = (0..8)
        .map(|k| {
            let x = k as f64 * 10.0;
            [x, 12.0 * (x / 17.0).sin()]
        })
        .collect();
    let on: Vec<Point2> = (0..8)
        .map(|k| {
            let x = 70.0 + k as f64 * 9.0;
            [x, eight[7][1] - 8.0 * (k as f64 / 3.0).sin() + k as f64]
        })
        .collect();
    let first_arc = arc_from([0.0, 0.0], [1.0, 0.0], 10.0, 1.0);
    let Geometry::Arc {
        center,
        radius,
        end_angle,
        ..
    } = first_arc
    else {
        unreachable!()
    };
    let arc_end = [
        center[0] + radius * end_angle.cos(),
        center[1] + radius * end_angle.sin(),
    ];
    let arc_along = [-end_angle.sin(), end_angle.cos()];
    vec![
        Case {
            what: "a spline and a spline",
            first: spline(&four),
            second: spline(&[end, [50.0, 2.0], [65.0, -5.0], [80.0, 10.0]]),
        },
        Case {
            what: "a spline and an arc",
            first: spline(&four),
            second: arc_from(end, along, 15.0, 1.2),
        },
        Case {
            what: "a spline and a line",
            first: spline(&four),
            second: line_from(end, along, 15.0),
        },
        Case {
            what: "two splines of eight control points",
            first: spline(&eight),
            second: spline(&on),
        },
        Case {
            what: "a line and an arc",
            first: line_from([0.0, 0.0], [1.0, 0.0], 20.0),
            second: arc_from([20.0, 0.0], turn([1.0, 0.0], off), 10.0, 1.5),
        },
        Case {
            what: "an arc and an arc",
            first: first_arc,
            second: arc_from(arc_end, turn(arc_along, off), 15.0, 1.0),
        },
    ]
}

/// Applies a batch, its ops worked out by `ops` from the state before,
/// held to [`BATCH_BYTES`] and [`BATCH_TIME`] all told and solved.
async fn batch(
    client: &KernelClient,
    (doc, sk): (DocId, &ObjectName),
    (what, name): (&'static str, &'static str),
    ops: impl FnOnce() -> Vec<SketchOp>,
) -> sketch::ApplyResult {
    *RUNNING.lock().unwrap() = (what, name);
    let base = HELD.load(Relaxed);
    PEAK.store(base, Relaxed);
    let clock = Instant::now();
    let made = client
        .sketch_apply(sketch::ApplyParams {
            doc,
            sketch: sk.clone(),
            name: cad_words::StepName::plain(name),
            ops: ops(),
            scope: Default::default(),
        })
        .await
        .unwrap_or_else(|e| panic!("{what}, {name}: {e}"));
    let took = clock.elapsed();
    let grew = PEAK.load(Relaxed).saturating_sub(base);
    assert!(took < BATCH_TIME, "{what}, {name}: took {took:?}");
    assert!(
        grew < BATCH_BYTES,
        "{what}, {name}: held {} MB more",
        grew >> 20
    );
    assert_eq!(
        made.state.solve.status,
        SolveStatus::Ok,
        "{what}, {name}: {:?}",
        made.state.solve
    );
    made
}

async fn every_join(client: &KernelClient) {
    for Case {
        what,
        first,
        second,
    } in cases()
    {
        let doc = client.doc_new("Joins", true).await.unwrap().id;
        let made = client
            .sketch_create(sketch::CreateParams {
                doc,
                support: sketch::SketchSupport::BasePlane {
                    plane: sketch::BasePlane::Xy,
                },
                label: None,
            })
            .await
            .unwrap();
        let sk = &made.sketch;
        let splines = [&first, &second].map(|g| matches!(g, Geometry::BSpline { .. }));
        let mut ops = vec![];
        for (k, (geometry, spline)) in [first, second].into_iter().zip(splines).enumerate() {
            ops.push(SketchOp::AddGeometry {
                geometry,
                construction: false,
            });
            if spline {
                ops.push(SketchOp::ShowControlPoints {
                    geo: pending_geo(k),
                });
            }
        }
        ops.push(SketchOp::AddConstraint {
            kind: ConstraintKind::Coincident,
            first: GeoRef {
                geo: pending_geo(0),
                pos: PointPos::End,
            },
            second: Some(GeoRef {
                geo: pending_geo(1),
                pos: PointPos::Start,
            }),
            third: None,
            value: None,
            driving: true,
            picked_first: None,
        });
        let built = batch(client, (doc, sk), (what, "drawn"), || ops).await;
        let pick = built.new_geometry[..2]
            .iter()
            .map(|&geo| SketchItem::Edge { geo })
            .collect::<Vec<_>>();
        let pick = pick.as_slice();
        let relate = |s: &SketchState, relation| {
            let model = SketchModel::new(s.clone());
            move || relations::ops(&model, relation, pick).unwrap_or_else(|e| panic!("{what}: {e}"))
        };
        let before = built.state.solve.dof;
        let tangent = batch(
            client,
            (doc, sk),
            (what, "Tangent"),
            relate(&built.state, Relation::Tangent),
        )
        .await;
        assert_eq!(tangent.state.solve.dof, before - 1, "{what}: G1");
        if !splines.contains(&true) {
            continue;
        }
        let curved = batch(
            client,
            (doc, sk),
            (what, "Equal Curvature"),
            relate(&tangent.state, Relation::Curvature),
        )
        .await;
        assert_eq!(curved.state.solve.dof, before - 2, "{what}: G2");
    }
}

#[test]
fn mock_joins_stay_small_and_quick() {
    WATCHDOG.set(true);
    let mock = MockKernel::spawn().unwrap();
    let client = mock.client.clone();
    let (done, finished) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        futures::executor::block_on(every_join(&client));
        let _ = done.send(());
    });
    let clock = Instant::now();
    loop {
        match finished.recv_timeout(Duration::from_millis(50)) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let (what, name) = *RUNNING.lock().unwrap();
        assert!(
            !STOPPED.load(Relaxed),
            "{what}, {name}: held more than {} MB",
            CAP >> 20
        );
        assert!(
            clock.elapsed() < RUN_TIME,
            "{what}, {name}: still running after {RUN_TIME:?}"
        );
    }
    if let Err(panic) = worker.join() {
        std::panic::resume_unwind(panic);
    }
}
