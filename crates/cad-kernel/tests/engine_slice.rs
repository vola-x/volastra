//! A first part through the protocol, on the app's engine. A rectangle
//! drawn roughly on Top Plane, its relations and two dimensions, solved;
//! extruded; one edge filleted by the number the app picked it by;
//! meshed; saved, closed and opened; then its width changed: the fillet
//! must stay on its edge.
//!
//! Skipped (the test passes trivially) when the engine is not built:
//! `cargo build -p cad-engine`.

use cad_core::ids::{ElementName, ObjectName};
use cad_kernel::{EngineLocator, KernelClient, KernelLauncher};
use cad_protocol::evaluate;
use cad_protocol::methods::{feature, shape, sketch};
use cad_protocol::sketch::{
    ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, PointPos, SketchOp, SolveStatus,
    pending_geo,
};
use std::path::{Path, PathBuf};

/// What the engine's run gave.
#[derive(Debug, PartialEq)]
struct Outcome {
    /// faces, edges, vertices, triangles: extruded, filleted, opened, edited
    counts: Vec<[usize; 4]>,
    volumes: Vec<f64>,
}

fn at(geo: i32, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: GeoId(geo),
        pos,
    }
}

fn add(
    kind: ConstraintKind,
    first: GeoRef,
    second: Option<GeoRef>,
    value: Option<f64>,
) -> SketchOp {
    SketchOp::AddConstraint {
        kind,
        first,
        second,
        third: None,
        value,
        driving: true,
        picked_first: None,
    }
}

/// The rectangle as a user draws it, its corners a little off, and its
/// relations: ends coincident, sides horizontal and vertical, a width and
/// a height, its first corner on the origin.
fn rectangle_ops() -> Vec<SketchOp> {
    let c = [[0.4, -0.3], [19.5, 0.2], [20.3, 9.6], [-0.2, 10.4]];
    let mut ops: Vec<SketchOp> = (0..4)
        .map(|i| SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: c[i],
                end: c[(i + 1) % 4],
            },
            construction: false,
        })
        .collect();
    let p = |i: usize, pos| GeoRef {
        geo: pending_geo(i),
        pos,
    };
    for i in 0..4 {
        ops.push(add(
            ConstraintKind::Coincident,
            p(i, PointPos::End),
            Some(p((i + 1) % 4, PointPos::Start)),
            None,
        ));
    }
    let e = |i| p(i, PointPos::None);
    ops.push(add(ConstraintKind::Horizontal, e(0), None, None));
    ops.push(add(ConstraintKind::Horizontal, e(2), None, None));
    ops.push(add(ConstraintKind::Vertical, e(1), None, None));
    ops.push(add(ConstraintKind::Vertical, e(3), None, None));
    ops.push(add(ConstraintKind::Distance, e(0), None, Some(20.0)));
    ops.push(add(ConstraintKind::Distance, e(1), None, Some(10.0)));
    ops.push(add(
        ConstraintKind::Coincident,
        p(0, PointPos::Start),
        Some(at(-1, PointPos::Start)),
        None,
    ));
    ops
}

async fn mesh(
    client: &KernelClient,
    d: cad_core::ids::DocId,
) -> cad_protocol::attachments::TessellatedShape {
    client
        .shape_tessellate(shape::TessellateParams {
            fineness: None,
            fast: None,
            doc: d,
            object: ObjectName("Part".into()),
            linear_deflection: 0.05,
            angular_deflection: 15.0,
            part: shape::ShapePart::Result,
            have: None,
        })
        .await
        .unwrap()
}

fn counts(m: &cad_protocol::attachments::TessellatedShape) -> [usize; 4] {
    [
        m.result.faces.len(),
        m.result.edges.len(),
        m.vertex_positions.len(),
        m.triangle_count(),
    ]
}

/// The vertical edge at a corner, by the number the mesh gives it.
fn vertical_at(m: &cad_protocol::attachments::TessellatedShape, x: f32, y: f32) -> ElementName {
    let hits: Vec<&shape::EdgeRange> = m
        .result
        .edges
        .iter()
        .filter(|e| {
            let pts = &m.edge_positions[e.start as usize..(e.start + e.count) as usize];
            pts.len() >= 2
                && pts
                    .iter()
                    .all(|p| (p[0] - x).abs() < 1e-4 && (p[1] - y).abs() < 1e-4)
                && (pts[0][2] - pts[pts.len() - 1][2]).abs() > 1.0
        })
        .collect();
    assert_eq!(hits.len(), 1, "one vertical edge at ({x}, {y})");
    hits[0].element.clone()
}

async fn volume(client: &KernelClient, d: cad_core::ids::DocId) -> f64 {
    let r: evaluate::MassPropertiesResult = client
        .call_typed(
            evaluate::MASS_PROPERTIES,
            evaluate::MassPropertiesParams::of(d),
        )
        .await
        .unwrap();
    assert_eq!(r.bodies.len(), 1, "{r:?}");
    r.bodies[0].volume.unwrap()
}

/// The slice on one engine; `file` the path it saves to.
async fn slice(client: &KernelClient, file: &Path) -> Outcome {
    let mut out = Outcome {
        counts: vec![],
        volumes: vec![],
    };
    let info = client.doc_new("Slice", true).await.unwrap();
    let d = info.id;
    let made = client
        .sketch_create(sketch::CreateParams {
            doc: d,
            support: sketch::SketchSupport::BasePlane {
                plane: sketch::BasePlane::Xy,
            },
            label: Some("Sketch1".into()),
        })
        .await
        .unwrap();
    assert_eq!(made.placement.normal, [0.0, 0.0, 1.0]);
    let applied = client
        .sketch_apply(sketch::ApplyParams {
            doc: d,
            sketch: made.sketch.clone(),
            name: cad_words::StepName::plain("Rectangle"),
            ops: rectangle_ops(),
            scope: Default::default(),
        })
        .await
        .unwrap();
    let solve = &applied.state.solve;
    assert_eq!(solve.status, SolveStatus::Ok, "{solve:?}");
    assert_eq!(solve.dof, 0, "fully defined: {solve:?}");
    let corners = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    for (i, item) in applied.state.geometry.iter().enumerate() {
        let Geometry::Line { start, .. } = item.geometry else {
            panic!("a line")
        };
        assert!(
            (start[0] - corners[i][0]).abs() < 1e-7 && (start[1] - corners[i][1]).abs() < 1e-7,
            "corner {i}: {start:?}"
        );
    }
    let width = applied.new_constraints[8];
    assert_eq!(width, ConstraintId(8));

    let extruded = client
        .feature_create(feature::CreateParams {
            doc: d,
            call: feature::ToolCall::of(&cad_tools::EXTRUDE)
                .with_picks("profile", [feature::PickRef::whole(made.sketch.clone())])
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
    let m = mesh(client, d).await;
    out.counts.push(counts(&m));
    out.volumes.push(volume(client, d).await);

    let edge = vertical_at(&m, 20.0, 0.0);
    let rounded = client
        .feature_create(feature::CreateParams {
            doc: d,
            call: feature::ToolCall::of(&cad_tools::FILLET)
                .with_picks(
                    "edges",
                    [feature::PickRef {
                        object: ObjectName("Part".into()),
                        element: edge,
                        ..feature::PickRef::default()
                    }],
                )
                .with_choice("type", "fillet")
                .with_param("radius", 2.0),
            label: None,
            scope: feature::Scope::All,
            expressions: Default::default(),
            progress: None,
        })
        .await
        .unwrap();
    assert!(rounded.recompute.ok, "{:?}", rounded.recompute.failures);
    let fillet = rounded.feature.clone();
    let tree = &rounded.recompute.tree;
    let part = tree.part.as_ref().unwrap();
    let kinds: Vec<_> = part.features.iter().map(|f| f.kind.clone()).collect();
    assert_eq!(
        kinds,
        vec![
            cad_core::document::FeatureKind::Extrude,
            cad_core::document::FeatureKind::Fillet
        ],
        "the sketch under its extrude: {:?}",
        part.features
    );
    assert_eq!(part.bodies.len(), 1);
    let m = mesh(client, d).await;
    out.counts.push(counts(&m));
    out.volumes.push(volume(client, d).await);

    // saved, closed, opened
    let saved = client.doc_save(d, Some(file)).await.unwrap();
    assert_eq!(saved.path.as_deref(), Some(file));
    client.doc_close(d).await.unwrap();
    let opened = client.doc_open(file).await.unwrap();
    let d = opened.id;
    let tree = client.doc_tree(d).await.unwrap();
    let part = tree.part.as_ref().unwrap();
    assert_eq!(part.features.len(), 2, "{:?}", part.features);
    assert!(tree.undo.is_empty(), "an opened file has nothing to undo");
    let m = mesh(client, d).await;
    out.counts.push(counts(&m));
    out.volumes.push(volume(client, d).await);

    // the width changed: the fillet stays on the edge it rounds, which
    // moved with its corner
    client
        .transaction_begin(d, cad_words::StepName::plain("Edit Sketch1"))
        .await
        .unwrap();
    let edited = client
        .sketch_apply(sketch::ApplyParams {
            doc: d,
            sketch: made.sketch.clone(),
            name: cad_words::StepName::plain("Width"),
            ops: vec![SketchOp::SetDatum {
                constraint: width,
                value: 30.0,
            }],
            scope: Default::default(),
        })
        .await
        .unwrap();
    assert_eq!(edited.state.solve.status, SolveStatus::Ok);
    client.transaction_commit(d).await.unwrap();
    let got = client
        .feature_get(feature::GetParams {
            doc: d,
            feature: fillet.clone(),
        })
        .await
        .unwrap();
    assert_eq!(got.refs.len(), 1, "{got:?}");
    let pts = &got.refs[0].points;
    assert!(
        pts.iter()
            .all(|p| (p[0] - 30.0).abs() < 1e-6 && p[1].abs() < 1e-6),
        "the fillet's edge is the corner's that moved: {pts:?}"
    );
    let tree = client.doc_tree(d).await.unwrap();
    assert!(
        tree.part
            .as_ref()
            .unwrap()
            .features
            .iter()
            .all(|f| !matches!(f.status, cad_core::document::ObjectStatus::Error { .. })),
        "{:?}",
        tree.part
    );
    let m = mesh(client, d).await;
    out.counts.push(counts(&m));
    out.volumes.push(volume(client, d).await);
    client.doc_close(d).await.unwrap();
    out
}

fn scratch(engine: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("cad-engine-slice-{engine}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(launcher: KernelLauncher, file: &Path) -> Outcome {
    let mut spawned = launcher.spawn().expect("the engine starts");
    let client = spawned.client.clone();
    let out = futures::executor::block_on(async {
        let out = slice(&client, file).await;
        client.shutdown().await.unwrap();
        out
    });
    let status = spawned.child.wait().expect("the engine ends");
    assert!(status.success(), "{status:?}: {}", spawned.output.text());
    out
}

fn check(o: &Outcome) {
    let removed = (4.0 - std::f64::consts::PI) * 5.0;
    let want = [1000.0, 1000.0 - removed, 1000.0 - removed, 1500.0 - removed];
    for (got, want) in o.volumes.iter().zip(want) {
        assert!((got - want).abs() < 1e-6, "{:?}", o.volumes);
    }
    assert_eq!(o.counts[0][..3], [6, 12, 8]);
    assert_eq!(o.counts[1][..3], [7, 15, 10]);
    assert_eq!(o.counts[2], o.counts[1], "opened as it was saved");
    assert_eq!(o.counts[3][..3], [7, 15, 10]);
}

#[test]
fn the_slice_runs_on_the_engine() {
    let Some(exe) = EngineLocator::find() else {
        eprintln!("skipping: the engine is not built (cargo build -p cad-engine)");
        return;
    };
    let dir = scratch("engine");
    let o = run(KernelLauncher::new(exe), &dir.join("Slice.vola"));
    let _ = std::fs::remove_dir_all(dir);
    eprintln!("engine: {o:?}");
    check(&o);
}
