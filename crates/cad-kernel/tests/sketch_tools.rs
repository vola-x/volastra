//! The sketch tools' commits as the engines take them: each tool drawn as a user would, through `cad_sketch`'s
//! own tools, its batch sent with `sketch.apply`, and what the solver says
//! of it checked, on the mock and on
//! the app's engine (when it is built, `cargo build -p cad-engine`): the
//! relations a tool adds hold together
//! (no conflict, no redundancy) and leave the freedoms a user expects.

use cad_kernel::mock::MockKernel;
use cad_kernel::{EngineLocator, KernelClient, KernelLauncher};
use cad_protocol::methods::sketch;
use cad_protocol::sketch::{GeoId, Point2, SketchState, SolveStatus};
use cad_sketch::SketchModel;
use cad_sketch::snap::SnapSettings;
use cad_sketch::tools::{self, ToolContext, ToolEvent};

/// Draws with the tool for `command`: `steps` are clicks, or `Err(value)`
/// to type `value` into field `index`, then Enter.
#[derive(Clone, Copy)]
enum Step {
    Click(Point2),
    Move(Point2),
    Type(usize, f64),
    Enter,
}

async fn draw(
    client: &KernelClient,
    doc: cad_core::ids::DocId,
    sketch: &cad_core::ids::ObjectName,
    state: SketchState,
    command: &str,
    steps: &[Step],
) -> SketchState {
    let model = SketchModel::new(state.clone());
    let ctx = ToolContext {
        model: &model,
        snap: SnapSettings {
            tolerance: 0.5,
            ..SnapSettings::default()
        },
        infer: true,
        construction: false,
        taken: None,
        under: None,
        space: None,
    };
    let mut tool = tools::for_command(command).expect(command);
    let mut commit = vec![];
    for s in steps {
        let out = tool.handle(
            match *s {
                Step::Click(p) => ToolEvent::Click(p),
                Step::Move(p) => ToolEvent::Move(p),
                Step::Type(index, v) => ToolEvent::SetField {
                    index,
                    value: Some(v),
                },
                Step::Enter => ToolEvent::Confirm,
            },
            &ctx,
        );
        if !out.commit.is_empty() {
            commit = out.commit;
        }
    }
    assert!(!commit.is_empty(), "{command} committed nothing");
    client
        .sketch_apply(sketch::ApplyParams {
            doc,
            sketch: sketch.clone(),
            name: cad_words::StepName::plain(command),
            ops: commit,
            scope: Default::default(),
        })
        .await
        .unwrap_or_else(|e| panic!("{command}: {e}"))
        .state
}

/// A 40 by 20 rectangle offset 5 out: one Offset relation
/// holding it, its one dimension; that dimension made 8, every side moves
/// out with it; the rectangle made wider, the offset follows; the relation
/// deleted as one, its four ties gone, the offset's sides free.
async fn offset_holds(
    client: &KernelClient,
    engine: &str,
    (doc, sk, state): (cad_core::ids::DocId, cad_core::ids::ObjectName, SketchState),
) {
    use Step::*;
    use cad_protocol::sketch::{ConstraintKind, Geometry, SketchOp};
    use cad_sketch::items::SketchItem;
    let e = |i: i32| SketchItem::Edge { geo: GeoId(i) };
    let ok = |state: &SketchState, what: &str| {
        assert!(
            matches!(state.solve.status, SolveStatus::Ok)
                && state.solve.redundant.is_empty()
                && state.solve.conflicting.is_empty(),
            "{engine} {what}: {:?}",
            state.solve
        );
    };
    let apply = |state: &SketchState, name: &str, ops: Vec<SketchOp>| {
        let ops = cad_sketch::offset::together(state, ops);
        let (doc, sk) = (doc, sk.clone());
        let name = cad_words::StepName::plain(name);
        async move {
            client
                .sketch_apply(sketch::ApplyParams {
                    doc,
                    sketch: sk,
                    name,
                    ops,
                    scope: Default::default(),
                })
                .await
                .unwrap()
                .state
        }
    };
    // each offset side's distance from its rectangle side
    let apart = |state: &SketchState| -> Vec<f64> {
        state
            .constraints
            .iter()
            .filter(|c| c.kind == ConstraintKind::Offset)
            .map(|c| {
                let line = |geo: GeoId| match state.geometry[geo.0 as usize].geometry {
                    Geometry::Line { start, end } => (start, end),
                    ref g => panic!("{g:?}"),
                };
                let (a, b) = line(c.first.geo);
                let (p, _) = line(c.second.unwrap().geo);
                let d = [b[0] - a[0], b[1] - a[1]];
                ((d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0])) / d[0].hypot(d[1])).abs()
            })
            .collect()
    };
    let dof = state.solve.dof;
    let all = [e(0), e(1), e(2), e(3)];
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.offset",
        &all,
        &[Type(0, 5.0), Move([20.0, -8.0]), Click([20.0, -8.0])],
        engine,
    )
    .await;
    ok(&state, "offset");
    assert_eq!(
        state.solve.dof, dof,
        "{engine}: the offset follows the rectangle"
    );
    let dims: Vec<_> = state
        .constraints
        .iter()
        .filter(|c| c.is_dimension())
        .collect();
    let lead = dims
        .iter()
        .find(|c| c.kind == ConstraintKind::Offset)
        .unwrap_or_else(|| panic!("{engine}: the offset's dimension"))
        .id;
    assert_eq!(apart(&state).len(), 4, "{engine}: a tie a side");
    assert!(
        apart(&state).iter().all(|d| (d - 5.0).abs() < 1e-6),
        "{engine}"
    );
    let state = apply(
        &state,
        "Offset 8",
        vec![SketchOp::SetDatum {
            constraint: lead,
            value: 8.0,
        }],
    )
    .await;
    ok(&state, "offset made 8");
    assert!(
        apart(&state).iter().all(|d| (d - 8.0).abs() < 1e-6),
        "{engine}: {:?}",
        apart(&state)
    );
    // the rectangle's width, its dimension, made 50
    let width = state
        .constraints
        .iter()
        .find(|c| {
            c.kind == ConstraintKind::Distance
                && c.value.is_some_and(|v| (v.abs() - 40.0).abs() < 1e-6)
        })
        .map(|c| c.id);
    if let Some(width) = width {
        let state2 = apply(
            &state,
            "Width",
            vec![SketchOp::SetDatum {
                constraint: width,
                value: 50.0,
            }],
        )
        .await;
        ok(&state2, "rectangle made wider");
        assert!(
            apart(&state2).iter().all(|d| (d - 8.0).abs() < 1e-6),
            "{engine}: {:?}",
            apart(&state2)
        );
    }
    // deleted, the relation is one: its four ties go together
    let state = apply(
        &state,
        "Delete Offset",
        vec![SketchOp::DeleteConstraint { constraint: lead }],
    )
    .await;
    assert!(
        state
            .constraints
            .iter()
            .all(|c| c.kind != ConstraintKind::Offset),
        "{engine}: {:?}",
        state.constraints
    );
}

/// Each tool once, in a sketch of its own, from the origin./// Each tool once, in a sketch of its own, from the origin.
async fn tools_hold_together(client: &KernelClient, engine: &str) {
    use Step::*;
    let cases: Vec<(&str, Vec<Step>, i32)> = vec![
        // the centre on the origin: width and height left
        (
            "sketch.rectangle_center",
            vec![Click([0.1, 0.1]), Click([20.0, 12.0])],
            2,
        ),
        // the centre on the origin: radius and both ends' angles
        (
            "sketch.arc_center",
            vec![
                Click([0.1, 0.1]),
                Click([20.0, 3.0]),
                Move([14.0, 14.0]),
                Move([3.0, 19.0]),
                Click([-12.0, 15.0]),
            ],
            3,
        ),
        // the first centre on the origin, level: length and width left
        (
            "sketch.slot",
            vec![Click([0.1, 0.1]), Click([30.0, 0.2]), Click([15.0, 5.0])],
            2,
        ),
        // centre on the origin, a hexagon: size and turn left
        (
            "sketch.polygon",
            vec![Click([0.1, 0.1]), Click([20.0, 3.0])],
            2,
        ),
        // typed: an octagon of radius 12, all but its turn
        (
            "sketch.polygon",
            vec![
                Click([0.1, 0.1]),
                Move([15.0, 2.0]),
                Type(1, 8.0),
                Type(0, 12.0),
                Enter,
            ],
            1,
        ),
        // typed: a slot 40 long, 8 wide, level from the origin: fully defined
        (
            "sketch.slot",
            vec![
                Click([0.1, 0.1]),
                Move([30.0, 0.0]),
                Type(0, 40.0),
                Enter,
                Type(0, 8.0),
                Enter,
            ],
            0,
        ),
    ];
    // ellipses: the centre on the origin leaves the radii
    // and the turn; typed radii hold the radii; a partial one its ends too
    let mut cases = cases;
    cases.extend([
        (
            "sketch.ellipse",
            vec![Click([0.1, 0.1]), Click([20.0, 5.0]), Click([3.0, 8.0])],
            3,
        ),
        (
            "sketch.ellipse",
            vec![
                Click([0.1, 0.1]),
                Move([20.0, 0.0]),
                Type(0, 25.0),
                Enter,
                Type(0, 10.0),
                Enter,
            ],
            1,
        ),
        (
            "sketch.partial_ellipse",
            vec![
                Click([0.1, 0.1]),
                Click([20.0, 0.0]),
                Click([0.0, 10.0]),
                Click([-20.0, 1.0]),
            ],
            5,
        ),
    ]);
    for (command, steps, dof) in cases {
        let doc = client.doc_new("Tools", true).await.unwrap().id;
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
        let state = draw(client, doc, &made.sketch, made.state, command, &steps).await;
        assert_eq!(
            state.solve.status,
            SolveStatus::Ok,
            "{engine} {command}: {:?}",
            state.solve
        );
        assert_eq!(
            state.solve.dof, dof,
            "{engine} {command}: {:?}",
            state.solve
        );
        assert!(state.geometry.iter().all(|g| g.id >= GeoId(0)));
    }
    // A line leaving an arc's end along it: tangent end to end (an
    // inference), its length all it adds.
    let doc = client.doc_new("Tools", true).await.unwrap().id;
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
    let arc = draw(
        client,
        doc,
        &made.sketch,
        made.state,
        "sketch.arc_center",
        &[
            Click([0.1, 0.1]),
            Click([20.0, 0.0]),
            Move([14.0, 14.0]),
            Click([0.0, 20.0]),
        ],
    )
    .await;
    let line = draw(
        client,
        doc,
        &made.sketch,
        arc.clone(),
        "sketch.line",
        &[Click([0.0, 20.0]), Click([-15.0, 20.3])],
    )
    .await;
    assert_eq!(
        line.solve.status,
        SolveStatus::Ok,
        "{engine}: {:?}",
        line.solve
    );
    assert!(
        line.constraints
            .iter()
            .any(|c| c.kind == cad_protocol::sketch::ConstraintKind::Tangent),
        "{engine}: {:?}",
        line.constraints
    );
    assert_eq!(
        line.solve.dof,
        arc.solve.dof + 1,
        "{engine}: the length left"
    );
}

/// Tangent and Concentric as the relations add them: a
/// line and an arc joined by a coincident become tangent end to end (the
/// coincident goes, the tangent joins them), two circles concentric, read
/// back as such; a circle's centre snapped onto another's reads back
/// concentric too.
async fn relations_hold(client: &KernelClient, engine: &str) {
    use cad_protocol::sketch::{ConstraintKind, Geometry, SketchOp, pending_geo};
    use cad_sketch::items::SketchItem;
    use cad_sketch::relations::{self, Relation};
    let doc = client.doc_new("Relations", true).await.unwrap().id;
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
    let apply = |ops: Vec<SketchOp>| {
        let sketch = made.sketch.clone();
        async move {
            client
                .sketch_apply(sketch::ApplyParams {
                    doc,
                    sketch,
                    name: cad_words::StepName::plain("Relations"),
                    ops,
                    scope: Default::default(),
                })
                .await
                .unwrap_or_else(|e| panic!("{engine}: {e}"))
                .state
        }
    };
    let state = apply(vec![
        SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: [0.0, 0.0],
                end: [10.0, 0.0],
            },
            construction: false,
        },
        SketchOp::AddGeometry {
            geometry: Geometry::Arc {
                center: [10.0, 5.0],
                radius: 5.0,
                start_angle: -std::f64::consts::FRAC_PI_2,
                end_angle: 0.3,
            },
            construction: false,
        },
        SketchOp::AddGeometry {
            geometry: Geometry::Circle {
                center: [30.0, 30.0],
                radius: 4.0,
            },
            construction: false,
        },
        SketchOp::AddGeometry {
            geometry: Geometry::Circle {
                center: [31.0, 29.0],
                radius: 7.0,
            },
            construction: false,
        },
        cad_sketch::autoconstrain::constraint(
            ConstraintKind::Coincident,
            &[
                cad_sketch::autoconstrain::at(pending_geo(0), cad_protocol::sketch::PointPos::End),
                cad_sketch::autoconstrain::at(
                    pending_geo(1),
                    cad_protocol::sketch::PointPos::Start,
                ),
            ],
            None,
        ),
    ])
    .await;
    let model = SketchModel::new(state);
    let e = |i: i32| SketchItem::Edge { geo: GeoId(i) };
    let tangent = relations::ops(&model, Relation::Tangent, &[e(0), e(1)]).unwrap();
    let state = apply(tangent).await;
    let kinds: Vec<ConstraintKind> = state.constraints.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ConstraintKind::Tangent], "{engine}");
    assert_eq!(
        state.solve.status,
        SolveStatus::Ok,
        "{engine}: {:?}",
        state.solve
    );
    // a line (4) and an arc (5), joined and tangent (3): 6 left, and the
    // two circles' 3 each
    assert_eq!(state.solve.dof, 12, "{engine}: {:?}", state.solve);
    let model = SketchModel::new(state);
    let concentric = relations::ops(&model, Relation::Concentric, &[e(2), e(3)]).unwrap();
    let state = apply(concentric).await;
    let c = state.constraints.last().unwrap();
    assert_eq!(c.kind, ConstraintKind::Concentric, "{engine}: {c:?}");
    assert_eq!(
        (c.first.geo, c.second.map(|s| s.geo)),
        (GeoId(2), Some(GeoId(3)))
    );
    assert_eq!(state.solve.status, SolveStatus::Ok, "{engine}");
    assert_eq!(state.solve.dof, 10, "{engine}: {:?}", state.solve);
    let centres: Vec<[f64; 2]> = state.geometry[2..]
        .iter()
        .filter_map(|g| match g.geometry {
            Geometry::Circle { center, .. } => Some(center),
            _ => None,
        })
        .collect();
    assert!(
        (centres[0][0] - centres[1][0]).abs() < 1e-6
            && (centres[0][1] - centres[1][1]).abs() < 1e-6,
        "{engine}: {centres:?}"
    );
    // a third circle snapped centre to centre: concentric as well
    let state = apply(vec![
        SketchOp::AddGeometry {
            geometry: Geometry::Circle {
                center: centres[0],
                radius: 2.0,
            },
            construction: false,
        },
        cad_sketch::autoconstrain::constraint(
            ConstraintKind::Coincident,
            &[
                cad_sketch::autoconstrain::at(pending_geo(0), cad_protocol::sketch::PointPos::Mid),
                cad_sketch::autoconstrain::at(GeoId(2), cad_protocol::sketch::PointPos::Mid),
            ],
            None,
        ),
    ])
    .await;
    assert_eq!(
        state.constraints.last().unwrap().kind,
        ConstraintKind::Concentric,
        "{engine}"
    );
}

/// Runs an editing tool on a sketch (`selection` handed over as it
/// starts) and applies what it commits; the new state.
#[allow(clippy::too_many_arguments)]
async fn edit_with(
    client: &KernelClient,
    doc: cad_core::ids::DocId,
    sketch: &cad_core::ids::ObjectName,
    state: SketchState,
    command: &str,
    selection: &[cad_sketch::items::SketchItem],
    steps: &[Step],
    engine: &str,
) -> SketchState {
    let model = SketchModel::new(state);
    let ctx = ToolContext {
        model: &model,
        snap: SnapSettings {
            tolerance: 0.5,
            ..SnapSettings::default()
        },
        infer: true,
        construction: false,
        taken: None,
        under: None,
        space: None,
    };
    let mut tool = tools::for_command(command).expect(command);
    tool.begin_with(selection);
    let mut commit = vec![];
    for s in steps {
        let out = match *s {
            Step::Click(p) => tool.handle(ToolEvent::Click(p), &ctx),
            Step::Move(p) => tool.press_drag(p, &ctx),
            Step::Type(index, v) => tool.handle(
                ToolEvent::SetField {
                    index,
                    value: Some(v),
                },
                &ctx,
            ),
            Step::Enter => tool.handle(ToolEvent::Confirm, &ctx),
        };
        if !out.commit.is_empty() {
            commit = out.commit;
        }
    }
    assert!(!commit.is_empty(), "{engine} {command} committed nothing");
    client
        .sketch_apply(sketch::ApplyParams {
            doc,
            sketch: sketch.clone(),
            name: cad_words::StepName::plain(command),
            ops: commit,
            scope: Default::default(),
        })
        .await
        .unwrap_or_else(|e| panic!("{engine} {command}: {e}"))
        .state
}

/// The editing tools on a rectangle
/// drawn with the Rectangle tool from the origin, 40 by 20, and a line
/// across it: what each makes holds together on the engine.
async fn editing_holds(client: &KernelClient, engine: &str) {
    use Step::*;
    use cad_protocol::sketch::{Geometry, PointPos};
    use cad_sketch::items::SketchItem;
    let e = |i: i32| SketchItem::Edge { geo: GeoId(i) };
    let fresh = || async {
        let doc = client.doc_new("Editing", true).await.unwrap().id;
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
        let state = draw(
            client,
            doc,
            &made.sketch,
            made.state,
            "sketch.rectangle",
            &[Click([0.1, 0.1]), Click([40.0, 20.0])],
        )
        .await;
        (doc, made.sketch, state)
    };
    let ok = |state: &SketchState, what: &str| {
        assert!(
            matches!(state.solve.status, SolveStatus::Ok),
            "{engine} {what}: {:?}",
            state.solve
        );
    };
    // Trim: a line across the rectangle, its middle trimmed away
    let (doc, sk, state) = fresh().await;
    let state = draw(
        client,
        doc,
        &sk,
        state,
        "sketch.line",
        &[Click([-10.0, 10.0]), Click([50.0, 10.0])],
    )
    .await;
    let n = state.geometry.len();
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.trim",
        &[],
        &[Click([20.0, 10.0])],
        engine,
    )
    .await;
    ok(&state, "trim");
    assert_eq!(state.geometry.len(), n + 1, "{engine}: split in two");
    // power trims across each outer piece
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.trim",
        &[],
        &[
            Click([-5.0, 15.0]),
            Move([-5.0, 12.0]),
            Move([-5.0, 5.0]),
            Click([-5.0, 5.0]),
        ],
        engine,
    )
    .await;
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.trim",
        &[],
        &[Click([45.0, 15.0]), Move([45.0, 5.0]), Click([45.0, 5.0])],
        engine,
    )
    .await;
    ok(&state, "power trim");
    assert_eq!(
        state.geometry.len(),
        n - 1,
        "{engine}: the outer pieces gone"
    );
    // Extend: a short line reaching the rectangle's right side
    let (doc, sk, state) = fresh().await;
    let state = draw(
        client,
        doc,
        &sk,
        state,
        "sketch.line",
        &[Click([10.0, 8.0]), Click([20.0, 8.0])],
    )
    .await;
    let line = GeoId(state.geometry.len() as i32 - 1);
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.extend",
        &[],
        &[Click([19.0, 8.0])],
        engine,
    )
    .await;
    ok(&state, "extend");
    match state.geometry[line.0 as usize].geometry {
        Geometry::Line { end, .. } => assert!((end[0] - 40.0).abs() < 1e-6, "{engine}: {end:?}"),
        ref other => panic!("{other:?}"),
    }
    // Fillet and chamfer at two corners
    let (doc, sk, state) = fresh().await;
    let n = state.geometry.len();
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.fillet",
        &[],
        &[Type(0, 4.0), Click([40.0, 0.0])],
        engine,
    )
    .await;
    ok(&state, "fillet");
    assert_eq!(state.geometry.len(), n + 1);
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.chamfer",
        &[],
        &[Type(0, 3.0), Click([40.0, 20.0])],
        engine,
    )
    .await;
    ok(&state, "chamfer");
    // the fillet it is the chord of stays, as construction (Sketcher's way)
    assert_eq!(state.geometry.len(), n + 3, "{engine}: chamfer and its arc");
    assert!(state.geometry[n + 1].construction, "{engine}");
    // Offset the rectangle outward by 5: held fully to it by one Offset
    // relation
    offset_holds(client, engine, fresh().await).await;
    let all = [e(0), e(1), e(2), e(3)];
    // Mirror the rectangle about a vertical construction line
    let (doc, sk, state) = fresh().await;
    let state = draw(
        client,
        doc,
        &sk,
        state,
        "sketch.line",
        &[Click([-5.0, -10.0]), Click([-5.0, 30.0])],
    )
    .await;
    let axis = state.geometry.len() as i32 - 1;
    let state = client
        .sketch_apply(sketch::ApplyParams {
            doc,
            sketch: sk.clone(),
            name: cad_words::StepName::plain("Construction"),
            ops: vec![cad_protocol::sketch::SketchOp::SetConstruction {
                geo: GeoId(axis),
                construction: true,
            }],
            scope: Default::default(),
        })
        .await
        .unwrap()
        .state;
    let dof = state.solve.dof;
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.mirror",
        &[e(0), e(1), e(2), e(3), e(axis)],
        &[Move([0.0, 0.0])],
        engine,
    )
    .await;
    ok(&state, "mirror");
    assert_eq!(state.solve.dof, dof, "{engine}: the mirror follows");
    // Move it off the origin, turn it a quarter, scale it twice, copy it
    let (doc, sk, state) = fresh().await;
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.move",
        &all,
        &[Click([0.0, 0.0]), Click([10.0, 10.0])],
        engine,
    )
    .await;
    ok(&state, "move");
    assert_eq!(
        state.geometry[0].geometry,
        Geometry::Line {
            start: [10.0, 10.0],
            end: [50.0, 10.0]
        }
    );
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.rotate",
        &all,
        &[Click([10.0, 10.0]), Type(0, 90.0), Enter],
        engine,
    )
    .await;
    ok(&state, "rotate");
    match state.geometry[0].geometry {
        Geometry::Line { start, end } => {
            assert!(
                (start[0] - 10.0).abs() < 1e-6 && (end[1] - 50.0).abs() < 1e-6,
                "{engine}: {start:?} {end:?}"
            )
        }
        ref other => panic!("{other:?}"),
    }
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.scale",
        &all,
        &[Click([10.0, 10.0]), Type(0, 2.0), Enter],
        engine,
    )
    .await;
    ok(&state, "scale");
    let n = state.geometry.len();
    let state = edit_with(
        client,
        doc,
        &sk,
        state,
        "sketch.copy",
        &all,
        &[Click([10.0, 10.0]), Click([100.0, 10.0])],
        engine,
    )
    .await;
    ok(&state, "copy");
    assert_eq!(state.geometry.len(), n + 4);
    // A selection dragged together: a circle by its
    // centre, another circle along, as far
    let (doc, sk, state) = fresh().await;
    let state = draw(
        client,
        doc,
        &sk,
        state,
        "sketch.circle",
        &[Click([60.0, 40.0]), Click([64.0, 40.0])],
    )
    .await;
    let state = draw(
        client,
        doc,
        &sk,
        state,
        "sketch.circle",
        &[Click([90.0, 47.0]), Click([93.0, 47.0])],
    )
    .await;
    let (a, b) = (GeoId(4), GeoId(5));
    let centre = |s: &SketchState, g: GeoId| match s.geometry[g.0 as usize].geometry {
        Geometry::Circle { center, .. } => center,
        ref other => panic!("{other:?}"),
    };
    let from = centre(&state, b);
    let along = vec![cad_protocol::sketch::GeoRef {
        geo: b,
        pos: PointPos::None,
    }];
    let mut state = state;
    for (to, phase) in [
        ([62.0, 41.0], sketch::DragPhase::Begin),
        ([65.0, 43.0], sketch::DragPhase::End),
    ] {
        state = client
            .sketch_move_point(sketch::MovePointParams {
                doc,
                sketch: sk.clone(),
                geo: a,
                pos: PointPos::Mid,
                to,
                phase,
                along: along.clone(),
                to3: None,
            })
            .await
            .unwrap();
    }
    ok(&state, "group drag");
    let (ca, cb) = (centre(&state, a), centre(&state, b));
    assert!(
        (ca[0] - 65.0).abs() < 1e-6 && (ca[1] - 43.0).abs() < 1e-6,
        "{engine}: {ca:?}"
    );
    assert!(
        (cb[0] - from[0] - 5.0).abs() < 1e-6 && (cb[1] - from[1] - 3.0).abs() < 1e-6,
        "{engine}: the other circle went as far: {from:?} -> {cb:?}"
    );
}

/// A curve by control points edited by them: one
/// inserted on the polygon (shape kept), one deleted, the degree raised and
/// lowered, each one step through the engine's Restore; the control points
/// stay on the curve's poles, a dimension on one that stays stays, and the
/// freedoms are two per control point.
async fn curves_hold(client: &KernelClient, engine: &str) {
    use Step::*;
    use cad_protocol::sketch::{ConstraintKind, GeoRef, Geometry, PointPos, SketchOp};
    use cad_sketch::control_points::{handles, legs, reshape, restore};
    use cad_sketch::spline::Nurbs;
    let doc = client.doc_new("Curves", true).await.unwrap().id;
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
    let sk = made.sketch.clone();
    let apply = |state: SketchState, ops: Vec<SketchOp>, name: &'static str| {
        let sk = sk.clone();
        async move {
            let _ = state;
            client
                .sketch_apply(sketch::ApplyParams {
                    doc,
                    sketch: sk,
                    name: cad_words::StepName::plain(name),
                    ops,
                    scope: Default::default(),
                })
                .await
                .unwrap_or_else(|e| panic!("{engine} {name}: {e}"))
                .state
        }
    };
    let pts = [
        [10.0, 10.0],
        [20.0, 30.0],
        [35.0, 35.0],
        [50.0, 5.0],
        [65.0, 20.0],
    ];
    let mut steps: Vec<Step> = pts.iter().map(|p| Click(*p)).collect();
    steps.push(Enter);
    let state = draw(client, doc, &sk, made.state, "sketch.bezier", &steps).await;
    let curve = GeoId(0);
    let nurbs = |s: &SketchState| Nurbs::of(&s.geometry[0].geometry).unwrap();
    let check = |s: &SketchState, what: &str| {
        assert_eq!(
            s.solve.status,
            SolveStatus::Ok,
            "{engine} {what}: {:?}",
            s.solve
        );
        let n = nurbs(s);
        let (poles, knots) = handles(s, curve);
        assert_eq!(
            poles.len(),
            n.poles.len(),
            "{engine} {what}: a circle per pole"
        );
        assert_eq!(
            knots.len(),
            n.knots().len(),
            "{engine} {what}: a point per knot"
        );
        for (g, p) in poles.iter().zip(&n.poles) {
            let Geometry::Circle { center, .. } = s.geometry[g.0 as usize].geometry else {
                panic!("{engine} {what}: not a circle")
            };
            assert!(
                (center[0] - p[0]).abs() < 1e-6 && (center[1] - p[1]).abs() < 1e-6,
                "{engine} {what}: {center:?} off its pole {p:?}"
            );
        }
        // the control polygon's legs, lines of the sketch along the
        // control points
        let legs = legs(s);
        assert_eq!(
            legs.values().filter(|(c, _)| *c == curve).count(),
            n.poles.len() - 1,
            "{engine} {what}: a leg between each two control points"
        );
        for (leg, (_, k)) in &legs {
            let Geometry::Line { start, end } = s.geometry[leg.0 as usize].geometry else {
                panic!("{engine} {what}: a leg not a line")
            };
            for (got, want) in [(start, n.poles[*k]), (end, n.poles[k + 1])] {
                assert!(
                    (got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6,
                    "{engine} {what}: leg {k} off its control points"
                );
            }
        }
        assert_eq!(
            s.solve.dof,
            2 * n.poles.len() as i32
                - s.constraints
                    .iter()
                    .filter(|c| c.kind == ConstraintKind::DistanceX)
                    .count() as i32,
            "{engine} {what}: two per control point"
        );
    };
    check(&state, "drawn");
    // a dimension on the first inner control point
    let (poles, _) = handles(&state, curve);
    let state = apply(
        state.clone(),
        vec![SketchOp::AddConstraint {
            kind: ConstraintKind::DistanceX,
            first: GeoRef {
                geo: GeoId::H_AXIS,
                pos: PointPos::Start,
            },
            second: Some(GeoRef {
                geo: poles[1],
                pos: PointPos::Mid,
            }),
            third: None,
            value: Some(22.0),
            driving: true,
            picked_first: None,
        }],
        "dimension",
    )
    .await;
    check(&state, "dimensioned");
    let before = nurbs(&state);
    // a control point on the last leg: the shape stays, the dimension too
    let model = SketchModel::new(state.clone());
    let leg = [
        (before.poles[3][0] + before.poles[4][0]) / 2.0,
        (before.poles[3][1] + before.poles[4][1]) / 2.0,
    ];
    let ctx = ToolContext {
        model: &model,
        snap: SnapSettings {
            tolerance: 0.5,
            ..SnapSettings::default()
        },
        infer: true,
        construction: false,
        taken: None,
        under: None,
        space: None,
    };
    let mut tool = tools::for_command("sketch.insert_control_point").unwrap();
    let out = tool.handle(ToolEvent::Click(leg), &ctx);
    assert!(!out.commit.is_empty(), "{engine}: nothing inserted");
    let state = apply(state.clone(), out.commit, "insert").await;
    check(&state, "inserted");
    let after = nurbs(&state);
    assert_eq!(after.poles.len(), 6);
    for i in 0..=20 {
        let u = i as f64 / 20.0;
        let (a, b) = (before.point(u), after.point(u));
        assert!(
            (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6,
            "{engine}: the shape moved at {u}: {a:?} {b:?}"
        );
    }
    assert!(
        state
            .constraints
            .iter()
            .any(|c| c.kind == ConstraintKind::DistanceX),
        "{engine}: the dimension on a control point that stayed"
    );
    // a control point deleted, the degree raised and lowered
    let less = after.without_pole(4).unwrap();
    let state = apply(
        state.clone(),
        vec![restore(reshape(&state, curve, &less).unwrap())],
        "delete",
    )
    .await;
    check(&state, "deleted");
    let up = nurbs(&state).elevated().unwrap();
    let state = apply(
        state.clone(),
        vec![restore(reshape(&state, curve, &up).unwrap())],
        "raise",
    )
    .await;
    check(&state, "raised");
    assert_eq!(nurbs(&state).degree, 4);
    let down = nurbs(&state).lowered().unwrap();
    let state = apply(
        state.clone(),
        vec![restore(reshape(&state, curve, &down).unwrap())],
        "lower",
    )
    .await;
    check(&state, "lowered");
    assert_eq!(nurbs(&state).degree, 3);
    // a control point drags its curve
    let (poles, _) = handles(&state, curve);
    let n = nurbs(&state).poles.len();
    let to = [40.0, 60.0];
    let state = client
        .sketch_move_point(sketch::MovePointParams {
            doc,
            sketch: sk.clone(),
            geo: poles[n - 2],
            pos: PointPos::Mid,
            to,
            phase: sketch::DragPhase::End,
            along: vec![],
            to3: None,
        })
        .await
        .unwrap();
    check(&state, "dragged");
    let p = nurbs(&state).poles[n - 2];
    assert!(
        (p[0] - to[0]).abs() < 1e-6 && (p[1] - to[1]).abs() < 1e-6,
        "{engine}: the pole went where its handle was dragged: {p:?}"
    );
}

/// Equal Curvature (G2) and Tangent (G1) where a spline
/// meets a spline, an arc or a line end to end, added as the relations
/// add them: joined, tangent, and (G2) the curvature of each the same
/// there, a freedom fewer than G1.
async fn joins_hold(client: &KernelClient, engine: &str) {
    use Step::*;
    use cad_protocol::sketch::{GeoRef, Geometry, PointPos};
    use cad_sketch::items::SketchItem;
    use cad_sketch::relations::{self, Relation};
    use cad_sketch::spline::Nurbs;
    let new_sketch = || async {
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
        (doc, made)
    };
    let curve = |pts: &[Point2]| {
        let mut steps: Vec<Step> = pts.iter().map(|p| Click(*p)).collect();
        steps.push(Enter);
        steps
    };
    // the shape at an end: point, unit direction as it runs, signed curvature
    let end = |s: &SketchState, r: GeoRef| -> (Point2, Point2, f64) {
        match &s.geometry[r.geo.0 as usize].geometry {
            Geometry::Line { start, end } => {
                let d = [end[0] - start[0], end[1] - start[1]];
                let l = d[0].hypot(d[1]);
                let p = if r.pos == PointPos::End { *end } else { *start };
                (p, [d[0] / l, d[1] / l], 0.0)
            }
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                let a = if r.pos == PointPos::End {
                    *end_angle
                } else {
                    *start_angle
                };
                (
                    [center[0] + radius * a.cos(), center[1] + radius * a.sin()],
                    [-a.sin(), a.cos()],
                    1.0 / radius,
                )
            }
            g => {
                let n = Nurbs::of(g).unwrap();
                let (a, b) = n.domain();
                let u = if r.pos == PointPos::End { b } else { a };
                let [p, d, _] = n.derivatives(u);
                let l = d[0].hypot(d[1]);
                (p, [d[0] / l, d[1] / l], n.curvature(u))
            }
        }
    };
    let g2 = |s: &SketchState, a: GeoRef, b: GeoRef, what: &str| {
        let (p, ta, ka) = end(s, a);
        let (q, tb, kb) = end(s, b);
        let same = ta[0] * tb[0] + ta[1] * tb[1];
        assert!(
            (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6,
            "{engine} {what}: joined"
        );
        assert!(
            (ta[0] * tb[1] - ta[1] * tb[0]).abs() < 1e-6,
            "{engine} {what}: tangent"
        );
        assert!(
            (ka - same.signum() * kb).abs() < 1e-6,
            "{engine} {what}: curvature {ka} and {kb}"
        );
    };
    let relate = |s: &SketchState, relation: Relation, items: &[SketchItem]| {
        relations::ops(&SketchModel::new(s.clone()), relation, items)
            .unwrap_or_else(|e| panic!("{engine}: {e}"))
    };
    let first = [[0.0, 0.0], [10.0, 20.0], [30.0, 25.0], [40.0, 10.0]];
    // two splines joined at a click on the first's end
    let cases: Vec<(&str, Vec<Point2>, Option<&str>)> = vec![
        (
            "spline to spline",
            vec![[40.0, 10.0], [50.0, 2.0], [65.0, -5.0], [80.0, 10.0]],
            None,
        ),
        (
            "spline to arc",
            vec![[40.0, 10.0], [55.0, -10.0], [70.0, 5.0]],
            Some("sketch.arc_three_point"),
        ),
        (
            "spline to line",
            vec![[40.0, 10.0], [55.0, 0.0]],
            Some("sketch.line"),
        ),
    ];
    for (what, pts, tool) in cases {
        let (doc, made) = new_sketch().await;
        let sk = made.sketch.clone();
        let s = draw(
            client,
            doc,
            &sk,
            made.state,
            "sketch.bezier",
            &curve(&first),
        )
        .await;
        // The second curve is the first thing its tool adds, the Bezier's
        // control points and the legs of its control polygon after it:
        // the last line drawn is a leg, and a leg picked
        // with a curve is the leg's own curve's end there made to meet the
        // curve, two ends not joined (three freedoms, not one).
        let second = GeoId(s.geometry.len() as i32);
        let s = match tool {
            None => draw(client, doc, &sk, s, "sketch.bezier", &curve(&pts)).await,
            Some("sketch.line") => {
                draw(
                    client,
                    doc,
                    &sk,
                    s,
                    "sketch.line",
                    &[Click(pts[0]), Click(pts[1]), Enter],
                )
                .await
            }
            Some(t) => {
                draw(
                    client,
                    doc,
                    &sk,
                    s,
                    t,
                    &[Click(pts[0]), Click(pts[2]), Click(pts[1])],
                )
                .await
            }
        };
        assert!(
            matches!(
                (tool, &s.geometry[second.0 as usize].geometry),
                (None, Geometry::BSpline { .. })
                    | (Some("sketch.arc_three_point"), Geometry::Arc { .. })
                    | (Some("sketch.line"), Geometry::Line { .. })
            ),
            "{engine} {what}: the second curve"
        );
        let pick = [
            SketchItem::Edge { geo: GeoId(0) },
            SketchItem::Edge { geo: second },
        ];
        let before = s.solve.dof;
        let apply = |s: SketchState, ops, name: &'static str| {
            let sk = sk.clone();
            async move {
                let _ = s;
                client
                    .sketch_apply(sketch::ApplyParams {
                        doc,
                        sketch: sk,
                        name: cad_words::StepName::plain(name),
                        ops,
                        scope: Default::default(),
                    })
                    .await
                    .unwrap_or_else(|e| panic!("{engine} {what} {name}: {e}"))
                    .state
            }
        };
        let tangent = apply(s.clone(), relate(&s, Relation::Tangent, &pick), "tangent").await;
        assert_eq!(
            tangent.solve.status,
            SolveStatus::Ok,
            "{engine} {what}: {:?}",
            tangent.solve
        );
        assert_eq!(
            tangent.solve.dof,
            before - 1,
            "{engine} {what}: G1 a freedom less"
        );
        let c = tangent
            .constraints
            .iter()
            .find(|c| c.kind == cad_protocol::sketch::ConstraintKind::Tangent)
            .unwrap();
        let (a, b) = (c.first, c.second.unwrap());
        let curved = apply(
            tangent.clone(),
            relate(&tangent, Relation::Curvature, &pick),
            "curvature",
        )
        .await;
        assert_eq!(
            curved.solve.status,
            SolveStatus::Ok,
            "{engine} {what}: {:?}",
            curved.solve
        );
        let n = curved
            .constraints
            .iter()
            .filter(|c| c.kind == cad_protocol::sketch::ConstraintKind::Curvature)
            .count();
        assert_eq!(
            n, 1,
            "{engine} {what}: one Equal Curvature, in the tangent's place"
        );
        assert_eq!(
            curved.solve.dof,
            before - 2,
            "{engine} {what}: G2 a freedom less again"
        );
        g2(&curved, a, b, what);
    }
}

#[test]
fn mock_joins_hold() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(joins_hold(&mock.client, "mock"));
}

/// An ellipse with its axes: its major axis takes a
/// dimension that sets the major radius, it comes back whole from a
/// restore (undo), and deleting it takes its axes and foci.
async fn ellipses_hold(client: &KernelClient, engine: &str) {
    use Step::*;
    use cad_protocol::sketch::{ConstraintKind, GeoRef, Geometry, PointPos, SketchOp};
    let doc = client.doc_new("Ellipses", true).await.unwrap().id;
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
    let sk = made.sketch.clone();
    let apply = |ops: Vec<SketchOp>, name: &'static str| {
        let sk = sk.clone();
        async move {
            client
                .sketch_apply(sketch::ApplyParams {
                    doc,
                    sketch: sk,
                    name: cad_words::StepName::plain(name),
                    ops,
                    scope: Default::default(),
                })
                .await
                .unwrap_or_else(|e| panic!("{engine} {name}: {e}"))
                .state
        }
    };
    let s = draw(
        client,
        doc,
        &sk,
        made.state,
        "sketch.ellipse",
        &[
            Click([30.0, 30.0]),
            Click([50.0, 40.0]),
            Click([25.0, 38.0]),
        ],
    )
    .await;
    assert_eq!(s.solve.status, SolveStatus::Ok, "{engine}: {:?}", s.solve);
    assert_eq!(
        s.geometry.len(),
        5,
        "{engine}: the ellipse, its axes and foci"
    );
    assert_eq!(s.solve.dof, 5, "{engine}: an ellipse's five");
    // dragged by its centre it moves whole, its axes and foci with it, as a
    // circle does: never turned, its radii as they were
    let moved = {
        let mut out = s.clone();
        for (phase, to) in [
            (sketch::DragPhase::Begin, [31.0, 31.0]),
            (sketch::DragPhase::Update, [33.5, 32.0]),
            (sketch::DragPhase::End, [36.0, 36.0]),
        ] {
            out = client
                .sketch_move_point(sketch::MovePointParams {
                    doc,
                    sketch: sk.clone(),
                    geo: GeoId(0),
                    pos: PointPos::Mid,
                    to,
                    phase,
                    along: vec![],
                    to3: None,
                })
                .await
                .unwrap_or_else(|e| panic!("{engine} drag: {e}"));
        }
        out
    };
    let ellipse = |st: &SketchState| match st.geometry[0].geometry {
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => (center, major_radius, minor_radius, angle),
        ref g => panic!("{engine}: {g:?}"),
    };
    let (c0, a0, b0, t0) = ellipse(&s);
    let (c1, a1, b1, t1) = ellipse(&moved);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    assert!(
        near(c1[0], 36.0) && near(c1[1], 36.0),
        "{engine}: the centre where it was dragged: {c1:?}"
    );
    assert!(
        near(a1, a0) && near(b1, b0) && near(t1, t0),
        "{engine}: moved whole, not turned: radii {a0} {b0} -> {a1} {b1}, angle {t0} -> {t1}"
    );
    let by = [c1[0] - c0[0], c1[1] - c0[1]];
    let shifted = |p: Point2| [p[0] + by[0], p[1] + by[1]];
    for (g0, g1) in s.geometry.iter().zip(&moved.geometry).skip(1) {
        match (&g0.geometry, &g1.geometry) {
            (Geometry::Line { start, end }, Geometry::Line { start: s1, end: e1 }) => {
                let (s0, e0) = (shifted(*start), shifted(*end));
                assert!(
                    near(s0[0], s1[0])
                        && near(s0[1], s1[1])
                        && near(e0[0], e1[0])
                        && near(e0[1], e1[1]),
                    "{engine}: an axis moved as far: {g0:?} -> {g1:?}"
                );
            }
            (Geometry::Point { at }, Geometry::Point { at: a1 }) => {
                let p = shifted(*at);
                assert!(
                    near(p[0], a1[0]) && near(p[1], a1[1]),
                    "{engine}: a focus moved as far: {g0:?} -> {g1:?}"
                );
            }
            other => panic!("{engine}: {other:?}"),
        }
    }
    let s = moved;
    let major = s
        .constraints
        .iter()
        .find(|c| {
            c.kind == ConstraintKind::InternalAlignment
                && matches!(
                    s.geometry[c.first.geo.0 as usize].geometry,
                    Geometry::Line { .. }
                )
        })
        .map(|c| c.first.geo)
        .unwrap();
    let s = apply(
        vec![SketchOp::AddConstraint {
            kind: ConstraintKind::Distance,
            first: GeoRef {
                geo: major,
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: Some(60.0),
            driving: true,
            picked_first: None,
        }],
        "dimension",
    )
    .await;
    assert_eq!(s.solve.status, SolveStatus::Ok, "{engine}: {:?}", s.solve);
    let Geometry::Ellipse { major_radius, .. } = s.geometry[0].geometry else {
        panic!("{engine}: {:?}", s.geometry[0])
    };
    assert!(
        (major_radius - 30.0).abs() < 1e-6,
        "{engine}: {major_radius}"
    );
    assert_eq!(s.solve.dof, 4, "{engine}");
    // as undo puts it back
    let back = apply(
        vec![SketchOp::Restore {
            geometry: s.geometry.clone(),
            constraints: s.constraints.clone(),
            external: None,
            space: None,
            entities: Default::default(),
            templates: Default::default(),
        }],
        "restore",
    )
    .await;
    assert_eq!(
        back.solve.status,
        SolveStatus::Ok,
        "{engine}: {:?}",
        back.solve
    );
    assert_eq!(back.solve.dof, 4, "{engine}: restored whole");
    assert_eq!(back.geometry.len(), 5);
    let gone = apply(vec![SketchOp::DeleteGeometry { geo: GeoId(0) }], "delete").await;
    assert!(gone.geometry.is_empty(), "{engine}: {:?}", gone.geometry);
    assert!(gone.constraints.is_empty(), "{engine}");
}

/// The editing as its tools send it: Split Entities
/// (a line keeps its relations and stays in line, an arc stays round one
/// centre), Corner, a fillet of two lines that did not meet, and Trim Away
/// Inside, each holding together on the engine.
async fn edits_hold(client: &KernelClient, engine: &str) {
    use cad_protocol::sketch::{
        ConstraintKind, GeoRef, Geometry, GeometryItem, PointPos, SketchOp,
    };
    use cad_sketch::edit;
    let fresh = || async {
        let doc = client.doc_new("Edits", true).await.unwrap().id;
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
        (doc, made.sketch)
    };
    let apply = |doc, sk: cad_core::ids::ObjectName, ops: Vec<SketchOp>, name: &'static str| async move {
        client
            .sketch_apply(sketch::ApplyParams {
                doc,
                sketch: sk,
                name: cad_words::StepName::plain(name),
                ops,
                scope: Default::default(),
            })
            .await
            .unwrap_or_else(|e| panic!("{engine} {name}: {e}"))
            .state
    };
    let add = |g: Geometry| SketchOp::AddGeometry {
        geometry: g,
        construction: false,
    };
    let line = |a: Point2, b: Point2| Geometry::Line { start: a, end: b };
    let ok = |s: &SketchState, what: &str| {
        assert!(
            matches!(s.solve.status, SolveStatus::Ok),
            "{engine} {what}: {:?}",
            s.solve
        );
    };
    let edge = |geo: i32| GeoRef {
        geo: GeoId(geo),
        pos: PointPos::None,
    };
    // Split: a horizontal line 20 long cut at 8
    let (doc, sk) = fresh().await;
    let s = apply(
        doc,
        sk.clone(),
        vec![
            add(line([0.0, 0.0], [20.0, 0.0])),
            SketchOp::AddConstraint {
                kind: ConstraintKind::Horizontal,
                first: edge(0),
                second: None,
                third: None,
                value: None,
                driving: true,
                picked_first: None,
            },
            SketchOp::AddConstraint {
                kind: ConstraintKind::Distance,
                first: edge(0),
                second: None,
                third: None,
                value: Some(20.0),
                driving: true,
                picked_first: None,
            },
        ],
        "line",
    )
    .await;
    assert_eq!(s.solve.dof, 2, "{engine}");
    let s = apply(
        doc,
        sk.clone(),
        vec![SketchOp::Split {
            geo: GeoId(0),
            at: [8.0, 0.0],
        }],
        "split",
    )
    .await;
    ok(&s, "split line");
    assert_eq!(s.geometry.len(), 2, "{engine}");
    assert_eq!(
        s.geometry[0].geometry,
        line([0.0, 0.0], [8.0, 0.0]),
        "{engine}"
    );
    assert_eq!(
        s.geometry[1].geometry,
        line([8.0, 0.0], [20.0, 0.0]),
        "{engine}"
    );
    assert_eq!(
        s.solve.dof, 3,
        "{engine}: joined in line, the length across both"
    );
    // Split: an arc into two, round one centre
    let s = apply(
        doc,
        sk.clone(),
        vec![add(Geometry::Arc {
            center: [0.0, 30.0],
            radius: 10.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::PI,
        })],
        "arc",
    )
    .await;
    let before = s.solve.dof;
    let s = apply(
        doc,
        sk.clone(),
        vec![SketchOp::Split {
            geo: GeoId(2),
            at: [0.0, 40.0],
        }],
        "split arc",
    )
    .await;
    ok(&s, "split arc");
    assert_eq!(s.geometry.len(), 4, "{engine}");
    assert_eq!(
        s.solve.dof,
        before + 1,
        "{engine}: joined, one centre: where it splits is free"
    );
    // Corner, then a fillet of two lines that do not meet
    let (doc, sk) = fresh().await;
    let s = apply(
        doc,
        sk.clone(),
        vec![
            add(line([0.0, 0.0], [20.0, 0.0])),
            add(line([30.0, 5.0], [30.0, 30.0])),
            add(line([0.0, 50.0], [20.0, 50.0])),
            add(line([30.0, 55.0], [30.0, 80.0])),
        ],
        "lines",
    )
    .await;
    let model = SketchModel::new(s.clone());
    let c = edit::corner(&model, GeoId(0), [5.0, 0.0], GeoId(1), [30.0, 20.0]).unwrap();
    let s = apply(doc, sk.clone(), edit::corner_ops(&model, &c), "corner").await;
    ok(&s, "corner");
    assert_eq!(
        s.geometry[0].geometry,
        line([0.0, 0.0], [30.0, 0.0]),
        "{engine}"
    );
    assert_eq!(
        s.geometry[1].geometry,
        line([30.0, 0.0], [30.0, 30.0]),
        "{engine}"
    );
    let model = SketchModel::new(s.clone());
    let c = edit::corner(&model, GeoId(2), [5.0, 50.0], GeoId(3), [30.0, 70.0]).unwrap();
    let mut ops = edit::corner_ops(&model, &c);
    ops.push(SketchOp::Fillet {
        first: c.a,
        second: c.b,
        radius: 5.0,
        chamfer: false,
    });
    let s = apply(doc, sk.clone(), ops, "fillet").await;
    ok(&s, "fillet of lines apart");
    let arcs: Vec<&GeometryItem> = s
        .geometry
        .iter()
        .filter(
            |g| matches!(g.geometry, Geometry::Arc { radius, .. } if (radius - 5.0).abs() < 1e-6),
        )
        .collect();
    assert_eq!(arcs.len(), 1, "{engine}: {:?}", s.geometry);
    // Trim Away Inside: a line between two uprights loses its middle
    let (doc, sk) = fresh().await;
    let s = apply(
        doc,
        sk.clone(),
        vec![
            add(line([0.0, 0.0], [40.0, 0.0])),
            add(line([10.0, -5.0], [10.0, 5.0])),
            add(line([20.0, -5.0], [20.0, 5.0])),
            add(line([30.0, -5.0], [30.0, 5.0])),
        ],
        "ladder",
    )
    .await;
    let model = SketchModel::new(s.clone());
    let (points, _) =
        edit::trim_bounded(&model, GeoId(0), [15.0, 0.0], [GeoId(1), GeoId(3)], true).unwrap();
    let ops = points
        .into_iter()
        .map(|at| SketchOp::Trim { geo: GeoId(0), at })
        .collect();
    let s = apply(doc, sk.clone(), ops, "trim inside").await;
    ok(&s, "trim inside");
    let pieces: Vec<&Geometry> = s
        .geometry
        .iter()
        .map(|g| &g.geometry)
        .filter(|g| matches!(g, Geometry::Line { start, end } if (start[1]).abs() < 1e-9 && (end[1]).abs() < 1e-9))
        .collect();
    assert_eq!(
        pieces,
        vec![
            &line([0.0, 0.0], [10.0, 0.0]),
            &line([30.0, 0.0], [40.0, 0.0])
        ],
        "{engine}"
    );
}

/// A relation the user adds between free geometry, as the relation
/// command sends it (`relations::fresh_ops`, the picks in the order made,
/// `picked_first`): what was picked first stays put, and the second turns
/// or slides to meet it keeping its length or radius, or where it is an end, moves alone; Equal sizes the second. And a
/// spline through points counts no weights. The mock and
/// the engine solve with cad-gcs.
async fn relating_holds(client: &KernelClient, engine: &str) {
    use cad_protocol::sketch::{Geometry, PointPos, SketchOp};
    use cad_sketch::items::SketchItem;
    use cad_sketch::relations::{self, Relation};
    let doc = client.doc_new("Relating", true).await.unwrap().id;
    // a sketch of its own with `geometry`, solved
    let fresh = |geometry: Vec<Geometry>| async move {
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
        let ops = geometry
            .into_iter()
            .map(|geometry| SketchOp::AddGeometry {
                geometry,
                construction: false,
            })
            .collect();
        let state = client
            .sketch_apply(sketch::ApplyParams {
                doc,
                sketch: made.sketch.clone(),
                name: cad_words::StepName::plain("Draw"),
                ops,
                scope: Default::default(),
            })
            .await
            .unwrap_or_else(|e| panic!("{engine}: {e}"))
            .state;
        (made.sketch, state)
    };
    // `relation` on `picks`, in that order, as the command applies it
    let relate = |sk: cad_core::ids::ObjectName,
                  state: SketchState,
                  relation: Relation,
                  picks: Vec<SketchItem>| async move {
        let ops = relations::fresh_ops(&SketchModel::new(state), relation, &picks)
            .unwrap_or_else(|e| panic!("{engine} {relation:?}: {e:?}"));
        let out = client
            .sketch_apply(sketch::ApplyParams {
                doc,
                sketch: sk,
                name: cad_words::StepName::plain(relation.title()),
                ops,
                scope: Default::default(),
            })
            .await
            .unwrap_or_else(|e| panic!("{engine} {relation:?}: {e}"))
            .state;
        assert_eq!(
            out.solve.status,
            SolveStatus::Ok,
            "{engine} {relation:?}: {:?}",
            out.solve
        );
        out
    };
    let line = |a: Point2, b: Point2| Geometry::Line { start: a, end: b };
    let ends = |g: &Geometry| match *g {
        Geometry::Line { start, end } => (start, end),
        _ => panic!("{engine}: a line"),
    };
    let length = |g: &Geometry| {
        let (a, b) = ends(g);
        (b[0] - a[0]).hypot(b[1] - a[1])
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let e = |i: i32| SketchItem::Edge { geo: GeoId(i) };
    // two free lines 13.5 degrees apart, made
    // perpendicular: picked either way, the first stays and the second
    // turns keeping its length
    let lines = vec![
        line([-40.0, 10.0], [-10.0, 25.0]),
        line([5.0, 5.0], [35.0, 12.0]),
    ];
    for (first, second) in [(0, 1), (1, 0)] {
        let (sk, state) = fresh(lines.clone()).await;
        let out = relate(
            sk,
            state,
            Relation::Perpendicular,
            vec![e(first), e(second)],
        )
        .await;
        let (f, s) = (first as usize, second as usize);
        assert_eq!(
            out.geometry[f].geometry, lines[f],
            "{engine}: the first stays"
        );
        assert!(
            near(length(&out.geometry[s].geometry), length(&lines[s])),
            "{engine}: {:?}",
            out.geometry[s]
        );
        let (a, b) = ends(&out.geometry[0].geometry);
        let (c, d) = ends(&out.geometry[1].geometry);
        let dot = (b[0] - a[0]) * (d[0] - c[0]) + (b[1] - a[1]) * (d[1] - c[1]);
        assert!(dot.abs() < 1e-6, "{engine}: perpendicular");
    }
    // Equal: the second takes the first's length, where it lies
    let (sk, state) = fresh(lines.clone()).await;
    let out = relate(sk, state, Relation::Equal, vec![e(1), e(0)]).await;
    assert_eq!(out.geometry[1].geometry, lines[1], "{engine}");
    assert!(near(length(&out.geometry[0].geometry), length(&lines[1])));
    // Midpoint, the point (the second line's end) or the line first: the
    // point first, the line slides under it keeping its length; the line
    // first, the end picked second moves alone, its line turning and
    // stretching about its start
    let end = SketchItem::Point {
        geo: GeoId(1),
        pos: PointPos::End,
    };
    for (picks, still) in [(vec![end, e(0)], 1), (vec![e(0), end], 0)] {
        let (sk, state) = fresh(lines.clone()).await;
        let out = relate(sk, state, Relation::Midpoint, picks).await;
        assert_eq!(out.geometry[still].geometry, lines[still], "{engine}");
        let moved = 1 - still;
        if moved == 0 {
            assert!(near(
                length(&out.geometry[moved].geometry),
                length(&lines[moved])
            ));
        } else {
            let ((a, _), (b, _)) = (ends(&out.geometry[1].geometry), ends(&lines[1]));
            assert!(
                near(a[0], b[0]) && near(a[1], b[1]),
                "{engine}: its start stays"
            );
        }
        let (a, b) = ends(&out.geometry[0].geometry);
        let (_, p) = ends(&out.geometry[1].geometry);
        assert!(near((a[0] + b[0]) / 2.0, p[0]) && near((a[1] + b[1]) / 2.0, p[1]));
    }
    // a line and an arc, either first: the second slides to touch
    let arc = Geometry::Arc {
        center: [14.0, 15.0],
        radius: 7.0,
        start_angle: 3.6,
        end_angle: 5.8,
    };
    let pair = vec![line([0.0, 0.0], [30.0, 6.0]), arc.clone()];
    for (first, second) in [(0, 1), (1, 0)] {
        let (sk, state) = fresh(pair.clone()).await;
        let out = relate(sk, state, Relation::Tangent, vec![e(first), e(second)]).await;
        assert_eq!(
            out.geometry[first as usize].geometry, pair[first as usize],
            "{engine}: the first stays"
        );
        match &out.geometry[1].geometry {
            Geometry::Arc {
                radius,
                start_angle,
                end_angle,
                ..
            } => assert!(near(*radius, 7.0) && near(end_angle - start_angle, 2.2)),
            g => panic!("{engine}: {g:?}"),
        }
        assert!(near(length(&out.geometry[0].geometry), length(&pair[0])));
    }
    // a spline through points (its control points not shown) counts its
    // control points alone
    let (sk, state) = fresh(vec![]).await;
    let mut steps: Vec<Step> = [[2.0, 3.0], [10.0, 12.0], [25.0, 4.0], [40.0, 15.0]]
        .into_iter()
        .map(Step::Click)
        .collect();
    steps.push(Step::Enter);
    let out = draw(client, doc, &sk, state, "sketch.spline", &steps).await;
    let Geometry::BSpline { poles, .. } = &out.geometry[0].geometry else {
        panic!("{engine}: a spline")
    };
    assert_eq!(out.solve.status, SolveStatus::Ok, "{engine}");
    assert_eq!(
        out.solve.dof,
        2 * poles.len() as i32,
        "{engine}: its control points', no weight"
    );
}

#[test]
fn mock_relating_holds() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(relating_holds(&mock.client, "mock"));
}

#[test]
fn engine_relating_holds() {
    rust_engine("engine_relating_holds", relating_holds);
}

#[test]
fn mock_edits_hold() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(edits_hold(&mock.client, "mock"));
}

#[test]
fn mock_ellipses_hold() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(ellipses_hold(&mock.client, "mock"));
}

#[test]
fn mock_curves_hold() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(curves_hold(&mock.client, "mock"));
}

#[test]
fn mock_editing_holds() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(editing_holds(&mock.client, "mock"));
}

#[test]
fn mock_relations_hold() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(relations_hold(&mock.client, "mock"));
}

#[test]
fn mock_tools_hold_together() {
    let mock = MockKernel::spawn().unwrap();
    futures::executor::block_on(tools_hold_together(&mock.client, "mock"));
}

/// The same batches on the app's engine: its solver
/// (`cad-gcs`) and its ops (`cad_sketch::ops`) through the
/// protocol, as the app drives them.
fn rust_engine(name: &str, run: impl AsyncFnOnce(&KernelClient, &str)) {
    let Some(exe) = EngineLocator::find() else {
        eprintln!("skipping {name}: the engine is not built (cargo build -p cad-engine)");
        return;
    };
    let spawned = KernelLauncher::new(exe).spawn().expect("the engine starts");
    let client = spawned.client.clone();
    futures::executor::block_on(async {
        run(&client, "engine").await;
        client.shutdown().await.unwrap();
    });
}

#[test]
fn engine_tools_hold_together() {
    rust_engine("engine_tools_hold_together", tools_hold_together);
}

#[test]
fn engine_curves_hold() {
    rust_engine("engine_curves_hold", curves_hold);
}

#[test]
fn engine_joins_hold() {
    rust_engine("engine_joins_hold", joins_hold);
}

#[test]
fn engine_ellipses_hold() {
    rust_engine("engine_ellipses_hold", ellipses_hold);
}

#[test]
fn engine_edits_hold() {
    rust_engine("engine_edits_hold", edits_hold);
}

#[test]
fn engine_relations_hold() {
    rust_engine("engine_relations_hold", relations_hold);
}

#[test]
fn engine_editing_holds() {
    rust_engine("engine_editing_holds", editing_holds);
}
