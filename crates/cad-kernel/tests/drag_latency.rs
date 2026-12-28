//! How long a sketch drag step takes, round trip, on the mock and on
//! the app's engine (built with `cargo build --release -p cad-engine`), for a
//! small and a larger sketch.
//! A measurement, not a check:
//! `cargo test --release -p cad-kernel --test drag_latency -- --ignored --nocapture`.

use cad_kernel::mock::MockKernel;
use cad_kernel::{EngineLocator, KernelClient, KernelLauncher};
use cad_protocol::methods::sketch;
use cad_protocol::sketch::{
    ConstraintKind, GeoId, GeoRef, Geometry, PointPos, SketchOp, pending_geo,
};
use std::time::{Duration, Instant};

fn constraint(kind: ConstraintKind, first: GeoRef, second: Option<GeoRef>) -> SketchOp {
    SketchOp::AddConstraint {
        kind,
        first,
        second,
        third: None,
        value: None,
        driving: true,
        picked_first: None,
    }
}

/// A corner rectangle at `(x, y)`, as the tool commits it (4 DOF left).
fn rectangle(x: f64, y: f64) -> Vec<SketchOp> {
    let c = [[x, y], [x + 10.0, y], [x + 10.0, y + 6.0], [x, y + 6.0]];
    let mut ops: Vec<SketchOp> = (0..4)
        .map(|i| SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: c[i],
                end: c[(i + 1) % 4],
            },
            construction: false,
        })
        .collect();
    for i in 0..4 {
        ops.push(constraint(
            ConstraintKind::Coincident,
            GeoRef {
                geo: pending_geo(i),
                pos: PointPos::End,
            },
            Some(GeoRef {
                geo: pending_geo((i + 1) % 4),
                pos: PointPos::Start,
            }),
        ));
    }
    for (i, kind) in [
        ConstraintKind::Horizontal,
        ConstraintKind::Vertical,
        ConstraintKind::Horizontal,
        ConstraintKind::Vertical,
    ]
    .into_iter()
    .enumerate()
    {
        ops.push(constraint(
            kind,
            GeoRef {
                geo: pending_geo(i),
                pos: PointPos::None,
            },
            None,
        ));
    }
    ops
}

/// A closed outline of `n` lines round a circle, each end coincident with
/// the next one's start: one connected system, the solver's worst case
/// for a sketch of that size (2n DOF left).
fn outline(n: usize) -> Vec<SketchOp> {
    let at = |i: usize| {
        let a = i as f64 / n as f64 * std::f64::consts::TAU;
        [40.0 * a.cos(), 40.0 * a.sin()]
    };
    let mut ops: Vec<SketchOp> = (0..n)
        .map(|i| SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: at(i),
                end: at((i + 1) % n),
            },
            construction: false,
        })
        .collect();
    for i in 0..n {
        ops.push(constraint(
            ConstraintKind::Coincident,
            GeoRef {
                geo: pending_geo(i),
                pos: PointPos::End,
            },
            Some(GeoRef {
                geo: pending_geo((i + 1) % n),
                pos: PointPos::Start,
            }),
        ));
    }
    ops
}

fn stats(label: &str, mut t: Vec<Duration>) {
    t.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let mean = t.iter().map(|d| ms(*d)).sum::<f64>() / t.len() as f64;
    println!(
        "{label:<34} n={:<3} mean {:>7.2} ms  median {:>7.2}  p90 {:>7.2}  max {:>7.2}",
        t.len(),
        mean,
        ms(t[t.len() / 2]),
        ms(t[t.len() * 9 / 10]),
        ms(t[t.len() - 1]),
    );
}

async fn measure(kernel: &str, client: &KernelClient) {
    for rects in [1usize, 25] {
        let doc = client.doc_new("Timing", true).await.unwrap();
        client
            .transaction_begin(doc.id, cad_words::StepName::plain("New Sketch"))
            .await
            .unwrap();
        let sk = client
            .sketch_create(sketch::CreateParams {
                doc: doc.id,
                support: sketch::SketchSupport::BasePlane {
                    plane: sketch::BasePlane::Xy,
                },
                label: None,
            })
            .await
            .unwrap()
            .sketch;
        let mut applies = vec![];
        for r in 0..rects {
            let (x, y) = ((r % 5) as f64 * 20.0, (r / 5) as f64 * 15.0);
            let t = Instant::now();
            client
                .sketch_apply(sketch::ApplyParams {
                    doc: doc.id,
                    sketch: sk.clone(),
                    name: cad_words::StepName::plain("Rectangle"),
                    ops: rectangle(x, y),
                    scope: Default::default(),
                })
                .await
                .unwrap();
            applies.push(t.elapsed());
        }
        let lines = rects * 4;
        stats(&format!("{kernel}: add rectangle ({lines} lines)"), applies);

        // Drag the first rectangle's top-right corner around, the way the
        // editor does: one request in flight, each waits for the last.
        let mut drags = vec![];
        for i in 0..60 {
            let a = i as f64 * 0.1;
            let phase = match i {
                0 => sketch::DragPhase::Begin,
                59 => sketch::DragPhase::End,
                _ => sketch::DragPhase::Update,
            };
            let t = Instant::now();
            client
                .sketch_move_point(sketch::MovePointParams {
                    doc: doc.id,
                    sketch: sk.clone(),
                    geo: GeoId(1),
                    pos: PointPos::End,
                    to: [12.0 + 3.0 * a.cos(), 8.0 + 3.0 * a.sin()],
                    phase,
                    along: vec![],
                    to3: None,
                })
                .await
                .unwrap();
            drags.push(t.elapsed());
        }
        stats(&format!("{kernel}: drag step ({lines} lines)"), drags);
    }

    // One outline of 100 lines: every point in the one system
    let doc = client.doc_new("Timing", true).await.unwrap();
    client
        .transaction_begin(doc.id, cad_words::StepName::plain("New Sketch"))
        .await
        .unwrap();
    let sk = client
        .sketch_create(sketch::CreateParams {
            doc: doc.id,
            support: sketch::SketchSupport::BasePlane {
                plane: sketch::BasePlane::Xy,
            },
            label: None,
        })
        .await
        .unwrap()
        .sketch;
    client
        .sketch_apply(sketch::ApplyParams {
            doc: doc.id,
            sketch: sk.clone(),
            name: cad_words::StepName::plain("Outline"),
            ops: outline(100),
            scope: Default::default(),
        })
        .await
        .unwrap();
    let mut drags = vec![];
    for i in 0..60 {
        let a = i as f64 * 0.1;
        let phase = match i {
            0 => sketch::DragPhase::Begin,
            59 => sketch::DragPhase::End,
            _ => sketch::DragPhase::Update,
        };
        let t = Instant::now();
        client
            .sketch_move_point(sketch::MovePointParams {
                doc: doc.id,
                sketch: sk.clone(),
                geo: GeoId(0),
                pos: PointPos::Start,
                to: [40.0 + 3.0 * a.cos(), 3.0 * a.sin()],
                phase,
                along: vec![],
                to3: None,
            })
            .await
            .unwrap();
        drags.push(t.elapsed());
    }
    stats(
        &format!("{kernel}: drag step (100 lines, one outline)"),
        drags,
    );
}

#[test]
#[ignore = "a measurement; run with --ignored --nocapture"]
fn drag_latency() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(measure("mock", &mock.client));
    match EngineLocator::find() {
        Some(exe) => {
            let spawned = KernelLauncher::new(exe).spawn().unwrap();
            futures::executor::block_on(measure("engine", &spawned.client));
        }
        None => {
            println!("the engine is not built (cargo build --release -p cad-engine): skipped")
        }
    }
}
