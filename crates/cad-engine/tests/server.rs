//! The engine program as the app starts it (`KernelLauncher::new`): a
//! stop reaching the fillet in flight, a panic failing its request and
//! not the engine, the stream kept clean.

use cad_core::ids::ObjectName;
use cad_kernel::KernelLauncher;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::methods::{feature, shape, sketch};
use cad_protocol::sketch::{Geometry, SketchOp};
use std::time::{Duration, Instant};

fn start() -> cad_kernel::SpawnedKernel {
    KernelLauncher::new(env!("CARGO_BIN_EXE_cad-engine"))
        .spawn()
        .expect("the engine starts")
}

/// A comb of `teeth` teeth: every corner square, `4 teeth + 4` vertical
/// edges once extruded.
fn comb(teeth: usize) -> Vec<SketchOp> {
    let mut p = vec![
        [0.0, 0.0],
        [4.0 * teeth as f64, 0.0],
        [4.0 * teeth as f64, 4.0],
    ];
    for i in (0..teeth).rev() {
        let x = 4.0 * i as f64;
        p.extend([
            [x + 3.0, 4.0],
            [x + 3.0, 7.0],
            [x + 1.0, 7.0],
            [x + 1.0, 4.0],
        ]);
    }
    p.push([0.0, 4.0]);
    (0..p.len())
        .map(|i| SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: p[i],
                end: p[(i + 1) % p.len()],
            },
            construction: false,
        })
        .collect()
}

#[test]
fn a_stop_reaches_the_fillet_in_flight_and_the_engine_goes_on() {
    let mut spawned = start();
    let client = spawned.client.clone();
    futures::executor::block_on(async {
        let doc = client.doc_new("Comb", true).await.unwrap().id;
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
        client
            .sketch_apply(sketch::ApplyParams {
                doc,
                sketch: made.sketch.clone(),
                name: cad_words::StepName::plain("Comb"),
                ops: comb(60),
                scope: Default::default(),
            })
            .await
            .unwrap();
        let extruded = client
            .feature_create(feature::CreateParams {
                doc,
                call: feature::ToolCall::of(&cad_tools::EXTRUDE)
                    .with_picks("profile", [feature::PickRef::whole(made.sketch.clone())])
                    .with_choice("end", "blind")
                    .with_param("distance", 10.0),
                label: None,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .unwrap();
        assert!(extruded.recompute.ok);
        let mesh = client
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc,
                object: ObjectName("Part".into()),
                linear_deflection: 0.1,
                angular_deflection: 15.0,
                part: shape::ShapePart::Result,
                have: None,
            })
            .await
            .unwrap();
        let vertical: Vec<feature::PickRef> = mesh
            .result
            .edges
            .iter()
            .filter(|e| {
                let p = &mesh.edge_positions[e.start as usize..(e.start + e.count) as usize];
                (p[0][2] - p[p.len() - 1][2]).abs() > 1.0
            })
            .map(|e| feature::PickRef {
                object: ObjectName("Part".into()),
                element: e.element.clone(),
                ..feature::PickRef::default()
            })
            .collect();
        assert_eq!(vertical.len(), 244);
        let fillet = |radius: f64| feature::CreateParams {
            doc,
            call: feature::ToolCall::of(&cad_tools::FILLET)
                .with_picks("edges", vertical.clone())
                .with_choice("type", "fillet")
                .with_param("radius", radius),
            label: None,
            scope: feature::Scope::All,
            expressions: Default::default(),
            progress: None,
        };
        // the whole fillet, for how long it takes
        client
            .transaction_begin(doc, cad_words::StepName::plain("Fillet"))
            .await
            .unwrap();
        let t0 = Instant::now();
        let done = client.feature_create(fillet(0.3)).await.unwrap();
        let whole = t0.elapsed();
        assert!(done.recompute.ok, "{:?}", done.recompute.failures);
        client.transaction_abort(doc).await.unwrap();

        // stopped a quarter of the way
        client
            .transaction_begin(doc, cad_words::StepName::plain("Fillet"))
            .await
            .unwrap();
        let pending = client.feature_create(fillet(0.3));
        let stopper = {
            let client = client.clone();
            std::thread::spawn(move || {
                std::thread::sleep(whole / 4);
                client.kernel_stop();
                Instant::now()
            })
        };
        let err = pending.await.unwrap_err();
        let answered = Instant::now();
        let stopped_at = stopper.join().unwrap();
        assert_eq!(
            err.rpc().map(|r| r.code),
            Some(ErrorCode::Stopped),
            "{err:?}"
        );
        let late = answered.duration_since(stopped_at);
        assert!(
            late < Duration::from_millis(100),
            "answered {late:?} after the stop; the fillet takes {whole:?}"
        );
        client.transaction_abort(doc).await.unwrap();
        // the engine goes on: the part as it was, the next request answered
        let tree = client.doc_tree(doc).await.unwrap();
        let rows: Vec<_> = tree
            .part
            .unwrap()
            .features
            .iter()
            .map(|f| f.label.clone())
            .collect();
        assert_eq!(rows, vec!["Boss-Extrude1".to_string()]);
        client.shutdown().await.unwrap();
    });
    assert!(spawned.child.wait().unwrap().success());
}

/// In a debug build alone, as the request that fails on purpose is.
#[cfg(debug_assertions)]
#[test]
fn a_failure_in_the_engine_fails_its_request_not_the_engine() {
    let mut spawned = start();
    let client = spawned.client.clone();
    futures::executor::block_on(async {
        let err = client
            .call("debug.panic", serde_json::json!({}))
            .await
            .unwrap_err();
        assert_eq!(
            err.rpc().map(|r| r.code),
            Some(ErrorCode::Internal),
            "{err:?}"
        );
        // still there, still answering
        let doc = client.doc_new("After", true).await.unwrap();
        assert_eq!(client.doc_list().await.unwrap().len(), 1, "{doc:?}");
        // what it is not built for is said, not a crash (a method it
        // does not know; part.sections was, until that changed)
        let err = client
            .call("part.not_a_method", serde_json::json!({"doc": doc.id}))
            .await
            .unwrap_err();
        assert_eq!(err.rpc().map(|r| r.code), Some(ErrorCode::NotImplemented));
        client.shutdown().await.unwrap();
    });
    assert!(spawned.child.wait().unwrap().success());
}
