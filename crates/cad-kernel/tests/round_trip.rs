//! End-to-end test against the app's engine. Skipped (passes trivially)
//! when it is not built (`cargo build -p cad-engine`);
//! `CAD_ENGINE_BIN` names another.
//!
//! Covers the whole startup path the app uses: spawn, sentinel,
//! `kernel.hello`, then part -> sketch -> constraints -> extrude -> tessellate,
//! the sketch-session scenario shared with the mock (`common`), and a clean
//! shutdown.

mod common;

use cad_core::ids::ObjectName;
use cad_kernel::{EngineLocator, KernelLauncher};
use cad_protocol::methods::{feature, shape, sketch};
use cad_protocol::sketch::{
    ConstraintKind, GeoRef, Geometry, PointPos, SketchOp, SolveStatus, pending_geo,
};

#[test]
fn real_kernel_round_trip() {
    if EngineLocator::find().is_none() {
        eprintln!(
            "skipping real_kernel_round_trip: the engine is not built (cargo build -p cad-engine)"
        );
        return;
    }
    let launcher = KernelLauncher::discover().expect("discover the engine");
    let mut spawned = launcher.spawn().expect("spawn kernel");
    assert!(
        !spawned.hello.engine.is_empty() && !spawned.hello.engine_version.is_empty(),
        "{:?}",
        spawned.hello
    );
    let client = spawned.client.clone();

    futures::executor::block_on(async {
        let doc = client.doc_new("Part1", true).await.unwrap();
        let tree = client.doc_tree(doc.id).await.unwrap();
        let part = tree.part.as_ref().expect("a new part").name.clone();

        let created = client
            .sketch_create(sketch::CreateParams {
                doc: doc.id,
                support: sketch::SketchSupport::BasePlane {
                    plane: sketch::BasePlane::Xy,
                },
                label: None,
            })
            .await
            .unwrap();
        assert_eq!(created.placement.normal, [0.0, 0.0, 1.0]);

        let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let mut ops: Vec<SketchOp> = (0..4)
            .map(|i| SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: corners[i],
                    end: corners[(i + 1) % 4],
                },
                construction: false,
            })
            .collect();
        for i in 0..4 {
            ops.push(SketchOp::AddConstraint {
                kind: ConstraintKind::Coincident,
                first: GeoRef {
                    geo: pending_geo(i),
                    pos: PointPos::End,
                },
                second: Some(GeoRef {
                    geo: pending_geo((i + 1) % 4),
                    pos: PointPos::Start,
                }),
                third: None,
                value: None,
                driving: true,
                picked_first: None,
            });
        }
        let applied = client
            .sketch_apply(sketch::ApplyParams {
                doc: doc.id,
                sketch: created.sketch.clone(),
                name: cad_words::StepName::plain("Square"),
                ops,
                scope: Default::default(),
            })
            .await
            .unwrap();
        assert_eq!(applied.state.geometry.len(), 4);
        assert_eq!(applied.state.constraints.len(), 4);
        assert_eq!(applied.state.solve.status, SolveStatus::Ok);
        assert!(
            applied.state.solve.dof > 0,
            "a bare square is under-constrained"
        );

        let extruded = client
            .feature_create(feature::CreateParams {
                doc: doc.id,
                call: feature::ToolCall::of(&cad_tools::EXTRUDE)
                    .with_picks("profile", [feature::PickRef::whole(created.sketch.clone())])
                    .with_choice("end", "blind")
                    .with_param("distance", 5.0),
                label: None,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .unwrap();
        assert!(extruded.recompute.ok, "{:?}", extruded.recompute.failures);
        assert_eq!(extruded.operation, Some(feature::Operation::Add));
        let tree = &extruded.recompute.tree;
        let feature_entry = &tree.part.as_ref().unwrap().features[0];
        assert_eq!(feature_entry.kind, cad_core::document::FeatureKind::Extrude);
        assert_eq!(feature_entry.children, vec![created.sketch.clone()]);
        assert_eq!(
            tree.part.as_ref().unwrap().tip.as_ref(),
            Some(&extruded.feature)
        );

        let mesh = client
            .shape_tessellate(shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: doc.id,
                object: part.clone(),
                linear_deflection: 0.1,
                angular_deflection: 15.0,
                part: Default::default(),
                have: None,
            })
            .await
            .unwrap();
        assert_eq!(mesh.result.faces.len(), 6);
        assert_eq!(mesh.result.edges.len(), 12);
        assert_eq!(mesh.vertex_positions.len(), 8);
        assert_eq!(mesh.triangle_count(), 12);
        assert!(
            mesh.result
                .faces
                .iter()
                .all(|f| f.body.as_ref() == Some(&extruded.feature)),
            "every face says its body"
        );
        let bbox = mesh.result.bbox;
        assert!((bbox[1][2] - bbox[0][2] - 5.0).abs() < 1e-6, "{bbox:?}");

        let props = client
            .object_properties(doc.id, &ObjectName(extruded.feature.0.clone()))
            .await
            .unwrap();
        assert!(props.properties.iter().any(|p| p.name == "Length"));

        common::sketch_session(&client).await;
        common::sketch_states(&client).await;
        common::sketch_editing(&client).await;
        common::detached_solve(&client).await;
        common::sketch_curves(&client).await;

        client.shutdown().await.unwrap();
    });

    let status = spawned.child.wait().expect("wait for kernel");
    assert!(status.success(), "kernel exit status {status:?}");
}
