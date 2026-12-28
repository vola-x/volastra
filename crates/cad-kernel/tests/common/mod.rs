//! Scenarios run against both the mock and the app's engine, so the mock
//! keeps the engine's behaviour where the UI depends on it.

use cad_core::document::OriginPlane;
use cad_kernel::KernelClient;
use cad_protocol::methods::sketch;
use cad_protocol::sketch::{
    ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, PointPos, SketchOp,
    SketchState, SolveStatus, pending_geo,
};

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

/// `sketch.states`: every sketch with its key; asked
/// with the keys held, only a sketch that changed comes with its state, as
/// `sketch.get` gives it; an undo changes it again.
pub async fn sketch_states(client: &KernelClient) {
    let info = client.doc_new("Part1", true).await.unwrap();
    let doc = info.id;
    let mut names = vec![];
    for (plane, label) in [
        (sketch::BasePlane::Xy, "Sketch1"),
        (sketch::BasePlane::Xz, "Sketch2"),
    ] {
        let created = client
            .sketch_create(sketch::CreateParams {
                doc,
                support: sketch::SketchSupport::BasePlane { plane },
                label: Some(label.to_owned()),
            })
            .await
            .unwrap();
        client
            .sketch_apply(sketch::ApplyParams {
                doc,
                sketch: created.sketch.clone(),
                name: cad_words::StepName::plain("Line"),
                ops: vec![SketchOp::AddGeometry {
                    geometry: Geometry::Line {
                        start: [0.0, 0.0],
                        end: [5.0, 0.0],
                    },
                    construction: false,
                }],
                scope: Default::default(),
            })
            .await
            .unwrap();
        names.push(created.sketch);
    }
    let first = client.sketch_states(doc, vec![]).await.unwrap();
    let listed: Vec<_> = first.sketches.iter().map(|s| s.sketch.clone()).collect();
    assert_eq!(listed, names, "every sketch, in order");
    let keys: Vec<String> = first.sketches.iter().map(|s| s.key.clone()).collect();
    let again = client.sketch_states(doc, keys.clone()).await.unwrap();
    assert!(
        again.sketches.iter().all(|s| s.state.is_none()),
        "nothing changed: nothing sent"
    );
    assert_eq!(
        again.sketches.iter().map(|s| &s.key).collect::<Vec<_>>(),
        keys.iter().collect::<Vec<_>>()
    );
    // what was sent is what sketch.get gives (which solves: the engine's
    // keys may move with it, never stay on another state)
    for s in &first.sketches {
        let got = client.sketch_get(doc, &s.sketch).await.unwrap();
        assert_eq!(s.state.as_ref(), Some(&got.state), "as sketch.get gives it");
        assert_eq!(s.placement, Some(got.placement));
    }
    let keys: Vec<String> = client
        .sketch_states(doc, vec![])
        .await
        .unwrap()
        .sketches
        .iter()
        .map(|s| s.key.clone())
        .collect();
    // one changed: it alone comes, with a new key
    client
        .sketch_apply(sketch::ApplyParams {
            doc,
            sketch: names[1].clone(),
            name: cad_words::StepName::plain("Line"),
            ops: vec![SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: [0.0, 1.0],
                    end: [5.0, 1.0],
                },
                construction: false,
            }],
            scope: Default::default(),
        })
        .await
        .unwrap();
    let changed = client.sketch_states(doc, keys.clone()).await.unwrap();
    assert!(changed.sketches[0].state.is_none());
    let state = changed.sketches[1]
        .state
        .as_ref()
        .expect("the changed sketch");
    assert_eq!(state.geometry.len(), 2);
    assert_ne!(changed.sketches[1].key, keys[1]);
    let now: Vec<String> = changed.sketches.iter().map(|s| s.key.clone()).collect();
    // undone, it comes again
    client.doc_undo(doc).await.unwrap();
    let undone = client.sketch_states(doc, now).await.unwrap();
    let state = undone.sketches[1].state.as_ref().expect("undone: sent");
    assert_eq!(state.geometry.len(), 1);
    assert!(undone.sketches[0].state.is_none());
}

/// The blank part -> sketch flow: a new part is ready to sketch on, a sketch
/// session is one undo step, abort takes a new sketch away, undo/redo work.
pub async fn sketch_session(client: &KernelClient) {
    let info = client.doc_new("Part1", true).await.unwrap();
    let tree = client.doc_tree(info.id).await.unwrap();
    assert_eq!(tree.label, "Part1");
    let part = tree.part.clone().expect("a new part has its part");
    assert!(part.features.is_empty() && part.bodies.is_empty());
    assert!(tree.undo.is_empty(), "making the part is not an undo step");
    let origin = part.origin.clone().expect("the part's origin planes");
    assert_eq!(origin.which(&origin.xz_plane), Some(OriginPlane::Front));

    let create = |plane, label: &str| sketch::CreateParams {
        doc: info.id,
        support: sketch::SketchSupport::BasePlane { plane },
        label: Some(label.to_owned()),
    };
    let line = |sketch: &cad_core::ids::ObjectName| sketch::ApplyParams {
        doc: info.id,
        sketch: sketch.clone(),
        name: cad_words::StepName::plain("Line"),
        ops: vec![SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: [0.0, 0.0],
                end: [5.0, 0.0],
            },
            construction: false,
        }],
        scope: Default::default(),
    };

    // Discarded session: nothing remains, nothing to undo.
    client
        .transaction_begin(info.id, cad_words::StepName::plain("New Sketch"))
        .await
        .unwrap();
    let created = client
        .sketch_create(create(sketch::BasePlane::Xz, "Sketch1"))
        .await
        .unwrap();
    let [o, x, y, n] = OriginPlane::Front.frame();
    let p = created.placement;
    assert!(close(p.origin, o) && close(p.x_axis, x) && close(p.y_axis, y) && close(p.normal, n));
    client.sketch_apply(line(&created.sketch)).await.unwrap();
    assert!(
        client.doc_undo(info.id).await.is_err(),
        "no undo mid-session"
    );
    client.transaction_abort(info.id).await.unwrap();
    let tree = client.doc_tree(info.id).await.unwrap();
    assert!(tree.part.as_ref().unwrap().features.is_empty());
    assert!(!tree.objects.contains_key(&created.sketch));
    assert!(tree.undo.is_empty());

    // Accepted session: one step named after the session.
    client
        .transaction_begin(info.id, cad_words::StepName::plain("New Sketch"))
        .await
        .unwrap();
    let created = client
        .sketch_create(create(sketch::BasePlane::Yz, "Sketch1"))
        .await
        .unwrap();
    client.sketch_apply(line(&created.sketch)).await.unwrap();
    client.transaction_commit(info.id).await.unwrap();
    let tree = client.doc_tree(info.id).await.unwrap();
    assert_eq!(tree.undo, vec!["New Sketch".to_owned()]);
    let features = &tree.part.as_ref().unwrap().features;
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].label, "Sketch1");
    assert!(features[0].kind.is_sketch());
    let got = client.sketch_get(info.id, &created.sketch).await.unwrap();
    assert_eq!(got.state.geometry.len(), 1);
    let [_, x, _, n] = OriginPlane::Right.frame();
    assert!(close(got.placement.x_axis, x) && close(got.placement.normal, n));

    let undone = client.doc_undo(info.id).await.unwrap();
    assert!(undone.part.as_ref().unwrap().features.is_empty());
    assert_eq!(undone.redo, vec!["New Sketch".to_owned()]);
    let redone = client.doc_redo(info.id).await.unwrap();
    assert_eq!(redone.part.as_ref().unwrap().features.len(), 1);

    // Editing an existing sketch and discarding restores it.
    client
        .transaction_begin(info.id, cad_words::StepName::plain("Edit Sketch1"))
        .await
        .unwrap();
    client.sketch_apply(line(&created.sketch)).await.unwrap();
    client.transaction_abort(info.id).await.unwrap();
    let got = client.sketch_get(info.id, &created.sketch).await.unwrap();
    assert_eq!(got.state.geometry.len(), 1);
    let tree = client.doc_tree(info.id).await.unwrap();
    assert_eq!(tree.undo, vec!["New Sketch".to_owned()]);
}

fn line_ends(state: &SketchState, i: usize) -> ([f64; 2], [f64; 2]) {
    match state.geometry[i].geometry {
        Geometry::Line { start, end } => (start, end),
        ref other => panic!("geometry {i} is not a line: {other:?}"),
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn constraint(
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

fn edge(geo: i32) -> GeoRef {
    GeoRef {
        geo: GeoId(geo),
        pos: PointPos::None,
    }
}

fn at(geo: i32, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: GeoId(geo),
        pos,
    }
}

/// The corner rectangle the way the tool commits it.
fn rectangle_ops(w: f64, h: f64) -> Vec<SketchOp> {
    let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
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
            None,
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
            None,
        ));
    }
    ops
}

/// What the sketch tools rely on, against both kernels: DOF
/// and free geometry, redundant and conflicting reports, dimensions moving
/// geometry, reference dimensions, Restore as in-sketch undo, drags, and
/// the delete renumbering. All inside one session, which stays one
/// undo step.
pub async fn sketch_editing(client: &KernelClient) {
    let info = client.doc_new("Part2", true).await.unwrap();
    client
        .transaction_begin(info.id, cad_words::StepName::plain("New Sketch"))
        .await
        .unwrap();
    let sketch = client
        .sketch_create(sketch::CreateParams {
            doc: info.id,
            support: sketch::SketchSupport::BasePlane {
                plane: sketch::BasePlane::Xy,
            },
            label: Some("Sketch1".into()),
        })
        .await
        .unwrap()
        .sketch;
    let apply = |name: &str, ops: Vec<SketchOp>| sketch::ApplyParams {
        doc: info.id,
        sketch: sketch.clone(),
        name: cad_words::StepName::plain(name),
        ops,
        scope: Default::default(),
    };
    let free_geos = |s: &SketchState| {
        let mut g: Vec<i32> = s.solve.free.iter().map(|r| r.geo.0).collect();
        g.dedup();
        g
    };

    // Rectangle: 16 parameters - 4 coincident x2 - 4 H/V = 4.
    let s = client
        .sketch_apply(apply("Rectangle", rectangle_ops(10.0, 5.0)))
        .await
        .unwrap()
        .state;
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert_eq!(s.solve.dof, 4);
    assert_eq!(free_geos(&s), [0, 1, 2, 3]);

    // Width and height: 2 left; then the corner on the origin: none.
    let s = client
        .sketch_apply(apply(
            "Dimensions",
            vec![
                constraint(ConstraintKind::Distance, edge(0), None, Some(40.0)),
                constraint(ConstraintKind::Distance, edge(1), None, Some(25.0)),
            ],
        ))
        .await
        .unwrap()
        .state;
    assert_eq!(s.solve.dof, 2);
    let (a, b) = line_ends(&s, 0);
    assert!(near(b[0] - a[0], 40.0), "{a:?} {b:?}");
    let s = client
        .sketch_apply(apply(
            "Coincident",
            vec![constraint(
                ConstraintKind::Coincident,
                at(0, PointPos::Start),
                Some(at(GeoId::H_AXIS.0, PointPos::Start)),
                None,
            )],
        ))
        .await
        .unwrap()
        .state;
    assert_eq!(s.solve.dof, 0);
    assert!(s.solve.free.is_empty(), "{:?}", s.solve.free);
    assert!(s.fully_constrained());
    let defined = s.clone();

    // A second Horizontal on the bottom is redundant; removing it heals.
    let s = client
        .sketch_apply(apply(
            "Horizontal",
            vec![constraint(ConstraintKind::Horizontal, edge(0), None, None)],
        ))
        .await
        .unwrap()
        .state;
    assert_eq!(s.solve.status, SolveStatus::Redundant);
    assert_eq!(s.solve.redundant, [ConstraintId(11)]);
    let s = client
        .sketch_apply(apply(
            "Delete",
            vec![SketchOp::DeleteConstraint {
                constraint: ConstraintId(11),
            }],
        ))
        .await
        .unwrap()
        .state;
    assert_eq!(s.solve.status, SolveStatus::Ok);

    // A top length that contradicts the width conflicts; nothing moves.
    let s = client
        .sketch_apply(apply(
            "Distance",
            vec![constraint(
                ConstraintKind::Distance,
                edge(2),
                None,
                Some(30.0),
            )],
        ))
        .await
        .unwrap()
        .state;
    assert_eq!(s.solve.status, SolveStatus::Conflicting);
    assert!(
        s.solve.conflicting.contains(&ConstraintId(11)),
        "{:?}",
        s.solve
    );
    assert!(
        s.solve.conflicting.contains(&ConstraintId(8)),
        "the width: {:?}",
        s.solve
    );
    assert_eq!(line_ends(&s, 0), line_ends(&defined, 0));

    // Restore (in-sketch undo) takes it back exactly.
    let s = client
        .sketch_apply(apply(
            "Undo Distance",
            vec![SketchOp::Restore {
                geometry: defined.geometry.clone(),
                constraints: defined.constraints.clone(),
                external: Some(defined.external_links.clone()),
                space: None,
                entities: Default::default(),
                templates: Default::default(),
            }],
        ))
        .await
        .unwrap()
        .state;
    assert_eq!(s.constraints, defined.constraints);
    assert_eq!(s.solve, defined.solve);
    for i in 0..4 {
        let (a, b) = line_ends(&s, i);
        let (c, d) = line_ends(&defined, i);
        assert!(near(a[0], c[0]) && near(a[1], c[1]) && near(b[0], d[0]) && near(b[1], d[1]));
    }

    // Changing the width moves the far side; a reference dimension follows.
    let s = client
        .sketch_apply(apply(
            "Reference",
            vec![
                SketchOp::SetDatum {
                    constraint: ConstraintId(8),
                    value: 55.0,
                },
                SketchOp::AddConstraint {
                    kind: ConstraintKind::Distance,
                    first: edge(2),
                    second: None,
                    third: None,
                    value: Some(1.0),
                    driving: false,
                    picked_first: None,
                },
            ],
        ))
        .await
        .unwrap()
        .state;
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    let (_, b) = line_ends(&s, 0);
    assert!(near(b[0], 55.0) && near(b[1], 0.0), "{b:?}");
    let reference = &s.constraints[11];
    assert!(!reference.driving);
    assert!(near(reference.value.unwrap(), 55.0), "{reference:?}");
    assert_eq!(s.solve.dof, 0, "a reference dimension takes no freedom");

    // Drags: a free line's end lands on the cursor, pos none moves its
    // midpoint there; the defined rectangle does not move.
    let s = client
        .sketch_apply(apply(
            "Line",
            vec![SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: [70.0, 0.0],
                    end: [80.0, 2.0],
                },
                construction: true,
            }],
        ))
        .await
        .unwrap()
        .state;
    assert!(s.geometry[4].construction);
    let drag = |geo: i32, pos, to, phase| sketch::MovePointParams {
        doc: info.id,
        sketch: sketch.clone(),
        geo: GeoId(geo),
        pos,
        to,
        phase,
        along: vec![],
        to3: None,
    };
    let s = client
        .sketch_move_point(drag(
            4,
            PointPos::End,
            [90.0, 9.0],
            sketch::DragPhase::Begin,
        ))
        .await
        .unwrap();
    let (a, b) = line_ends(&s, 4);
    assert!(near(b[0], 90.0) && near(b[1], 9.0) && near(a[0], 70.0));
    let s = client
        .sketch_move_point(drag(
            4,
            PointPos::None,
            [100.0, 20.0],
            sketch::DragPhase::End,
        ))
        .await
        .unwrap();
    let (a, b) = line_ends(&s, 4);
    assert!(near((a[0] + b[0]) / 2.0, 100.0) && near((a[1] + b[1]) / 2.0, 20.0));
    assert!(
        near(b[0] - a[0], 20.0) && near(b[1] - a[1], 9.0),
        "translated, not turned"
    );
    let s = client
        .sketch_move_point(drag(
            1,
            PointPos::End,
            [3.0, 3.0],
            sketch::DragPhase::Update,
        ))
        .await
        .unwrap();
    assert!(
        near(line_ends(&s, 1).1[1], 25.0),
        "fully defined geometry stays put"
    );

    // Delete as the app sends it: constraints descending, then geometry
    // descending. Deleting a line takes its constraints; ids renumber.
    let s = client
        .sketch_apply(apply(
            "Delete",
            vec![
                SketchOp::DeleteConstraint {
                    constraint: ConstraintId(11),
                },
                SketchOp::DeleteGeometry { geo: GeoId(4) },
                SketchOp::DeleteGeometry { geo: GeoId(1) },
            ],
        ))
        .await
        .unwrap()
        .state;
    assert_eq!(s.geometry.len(), 3);
    assert_eq!(
        s.geometry.iter().map(|g| g.id.0).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    // left: coincident 2-3 and 3-0 (now 1-2, 2-0), H, H, V (old 3), the
    // width and the origin coincident
    let mut kinds: Vec<_> = s.constraints.iter().map(|c| c.kind).collect();
    kinds.sort_by_key(|k| format!("{k:?}"));
    assert_eq!(
        kinds,
        [
            ConstraintKind::Coincident,
            ConstraintKind::Coincident,
            ConstraintKind::Coincident,
            ConstraintKind::Distance,
            ConstraintKind::Horizontal,
            ConstraintKind::Horizontal,
            ConstraintKind::Vertical,
        ]
    );
    assert!(s.constraints.iter().all(|c| c.first.geo.0 < 3));
    assert!(
        s.constraints
            .iter()
            .enumerate()
            .all(|(i, c)| c.id == ConstraintId(i as u32))
    );

    client.transaction_commit(info.id).await.unwrap();
    let tree = client.doc_tree(info.id).await.unwrap();
    assert_eq!(tree.undo, ["New Sketch"], "the whole session is one step");
}

/// `sketch.solve_state`, against both
/// kernels: a sketch the app holds, with externals relations can use,
/// solved as a part sketch; drags by phase; links to the model refused;
/// no document left behind.
pub async fn detached_solve(client: &KernelClient) {
    let hello = client.hello().await.unwrap();
    assert!(
        hello
            .capabilities
            .iter()
            .any(|c| c == sketch::SOLVE_STATE_CAPABILITY),
        "{:?}",
        hello.capabilities
    );
    let docs = client.doc_list().await.unwrap().len();
    let externals = vec![
        GeometryItem {
            id: GeoId(-3),
            geometry: Geometry::Line {
                start: [0.0, 0.0],
                end: [10.0, 0.0],
            },
            construction: true,
        },
        GeometryItem {
            id: GeoId(-4),
            geometry: Geometry::Point { at: [5.0, 5.0] },
            construction: true,
        },
    ];
    let held = SketchState {
        external: externals.clone(),
        ..Default::default()
    };
    let solve = |state: &SketchState, ops: Vec<SketchOp>, drag: Option<sketch::SolveDrag>| {
        client.sketch_solve_state(sketch::SolveStateParams {
            state: state.clone(),
            ops,
            drag,
        })
    };
    let free_geos = |s: &SketchState| {
        let mut g: Vec<i32> = s.solve.free.iter().map(|r| r.geo.0).collect();
        g.dedup();
        g
    };
    let new_line = |start, end| SketchOp::AddGeometry {
        geometry: Geometry::Line { start, end },
        construction: false,
    };
    let pending = |pos| at(pending_geo(0).0, pos);

    // A line from the external line's end, 7 long: only its angle is free.
    let r = solve(
        &held,
        vec![
            new_line([10.5, 0.5], [15.0, 8.0]),
            constraint(
                ConstraintKind::Coincident,
                pending(PointPos::Start),
                Some(at(-3, PointPos::End)),
                None,
            ),
            constraint(
                ConstraintKind::Distance,
                pending(PointPos::None),
                None,
                Some(7.0),
            ),
        ],
        None,
    )
    .await
    .unwrap();
    assert_eq!(r.new_geometry, [GeoId(0)]);
    assert_eq!(r.new_constraints, [ConstraintId(0), ConstraintId(1)]);
    let s = r.state;
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 1);
    assert_eq!(free_geos(&s), [0]);
    assert_eq!(s.external, externals, "externals come back as given");
    let (a, b) = line_ends(&s, 0);
    assert!(near(a[0], 10.0) && near(a[1], 0.0), "{a:?}");
    assert!(near((b[0] - a[0]).hypot(b[1] - a[1]), 7.0));
    assert_eq!(s.constraints[0].second, Some(at(-3, PointPos::End)));

    // Parallel to the external, and a point 2 above the external point.
    let s = solve(
        &s,
        vec![
            constraint(ConstraintKind::Parallel, edge(0), Some(edge(-3)), None),
            SketchOp::AddGeometry {
                geometry: Geometry::Point { at: [6.0, 8.0] },
                construction: false,
            },
            constraint(
                ConstraintKind::Distance,
                pending(PointPos::Start),
                Some(at(-4, PointPos::Start)),
                Some(2.0),
            ),
            constraint(
                ConstraintKind::Vertical,
                pending(PointPos::Start),
                Some(at(-4, PointPos::Start)),
                None,
            ),
        ],
        None,
    )
    .await
    .unwrap()
    .state;
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 0);
    assert!(s.solve.free.is_empty(), "{:?}", s.solve.free);
    let (_, b) = line_ends(&s, 0);
    assert!(near(b[0], 17.0) && near(b[1], 0.0), "{b:?}");
    let Geometry::Point { at: p } = s.geometry[1].geometry else {
        panic!("{:?}", s.geometry[1])
    };
    assert!(near(p[0], 5.0) && near(p[1], 7.0), "{p:?}");

    // A second length conflicts; nothing moves.
    let c = solve(
        &s,
        vec![constraint(
            ConstraintKind::Distance,
            edge(0),
            None,
            Some(8.0),
        )],
        None,
    )
    .await
    .unwrap()
    .state;
    assert_eq!(c.solve.status, SolveStatus::Conflicting);
    assert!(
        c.solve.conflicting.contains(&ConstraintId(5)),
        "{:?}",
        c.solve
    );
    assert_eq!(c.geometry, s.geometry);

    // Drags: begin, update and end move; cancel returns the state as sent.
    let line = solve(
        &held,
        vec![
            new_line([10.0, 0.0], [15.0, 8.0]),
            constraint(
                ConstraintKind::Coincident,
                pending(PointPos::Start),
                Some(at(-3, PointPos::End)),
                None,
            ),
        ],
        None,
    )
    .await
    .unwrap()
    .state;
    for phase in [
        sketch::DragPhase::Begin,
        sketch::DragPhase::Update,
        sketch::DragPhase::End,
        sketch::DragPhase::Cancel,
    ] {
        let drag = sketch::SolveDrag {
            geo: GeoId(0),
            pos: PointPos::End,
            to: [20.0, 5.0],
            phase,
            along: vec![],
        };
        let r = solve(&line, vec![], Some(drag)).await.unwrap();
        assert!(r.new_geometry.is_empty() && r.new_constraints.is_empty());
        let (a, b) = line_ends(&r.state, 0);
        assert!(near(a[0], 10.0) && near(a[1], 0.0), "{phase:?} {a:?}");
        if phase == sketch::DragPhase::Cancel {
            assert_eq!(r.state.geometry, line.geometry);
        } else {
            assert!(near(b[0], 20.0) && near(b[1], 5.0), "{phase:?} {b:?}");
        }
    }

    // The app owns the externals: links to the model are refused.
    let refused = solve(
        &held,
        vec![SketchOp::AddExternal {
            object: "Pad".into(),
            element: cad_core::ids::ElementName::new(cad_core::ids::ElementKind::Edge, 1),
        }],
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(
        refused.rpc().map(|e| e.code),
        Some(cad_protocol::envelope::ErrorCode::InvalidParams),
        "{refused}"
    );
    assert_eq!(
        client.doc_list().await.unwrap().len(),
        docs,
        "no document left behind"
    );
}

/// Plays `events` into the tool for `command` over `state`, applies what
/// it commits, and returns the solved sketch (which must solve).
async fn play_tool(
    client: &KernelClient,
    target: &sketch::ApplyParams,
    state: &SketchState,
    command: &str,
    events: &[cad_sketch::tools::ToolEvent],
) -> SketchState {
    use cad_sketch::SketchModel;
    use cad_sketch::snap::SnapSettings;
    use cad_sketch::tools::{self, ToolContext};

    let model = SketchModel::new(state.clone());
    let ctx = ToolContext {
        model: &model,
        snap: SnapSettings::default(),
        infer: true,
        construction: false,
        taken: None,
        under: None,
        space: None,
    };
    let mut tool = tools::for_command(command).unwrap();
    let mut commit = None;
    for ev in events {
        let out = tool.handle(*ev, &ctx);
        if !out.commit.is_empty() {
            commit = Some((out.commit_name, out.commit));
        }
    }
    let (name, ops) = commit.unwrap_or_else(|| panic!("{command} committed nothing"));
    let applied = client
        .sketch_apply(sketch::ApplyParams {
            name: name.into(),
            ops,
            ..target.clone()
        })
        .await
        .unwrap();
    assert_eq!(
        applied.state.solve.status,
        SolveStatus::Ok,
        "{command}: {:?}",
        applied.state.solve
    );
    applied.state
}

/// The end of arc `i` furthest along +x (an arc drawn clockwise is sent
/// the other way round, so its ends swap).
fn arc_right_end(state: &SketchState, i: usize) -> [f64; 2] {
    match state.geometry[i].geometry {
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => [start_angle, end_angle]
            .into_iter()
            .map(|a| [center[0] + radius * a.cos(), center[1] + radius * a.sin()])
            .max_by(|p, q| p[0].total_cmp(&q[0]))
            .unwrap(),
        ref other => panic!("geometry {i} is not an arc: {other:?}"),
    }
}

/// What the drawing tools commit (Circle, 3 Point Arc, Point, Spline),
/// played through the tools themselves, solves and comes back as drawn:
/// a circle on the origin with a typed radius, an arc from its quadrant,
/// a point on its top, and a spline through points from the arc's end.
pub async fn sketch_curves(client: &KernelClient) {
    use cad_sketch::tools::ToolEvent;

    let info = client.doc_new("Part3", true).await.unwrap();
    let sketch = client
        .sketch_create(sketch::CreateParams {
            doc: info.id,
            support: sketch::SketchSupport::BasePlane {
                plane: sketch::BasePlane::Xy,
            },
            label: Some("Curves".into()),
        })
        .await
        .unwrap()
        .sketch;
    let target = sketch::ApplyParams {
        doc: info.id,
        sketch,
        name: cad_words::StepName::plain(""),
        ops: vec![],
        scope: Default::default(),
    };

    // Centre on the origin, radius typed: fully defined.
    let s = play_tool(
        client,
        &target,
        &SketchState::default(),
        "sketch.circle",
        &[
            ToolEvent::Click([0.1, -0.1]),
            ToolEvent::Move([7.0, 3.0]),
            ToolEvent::SetField {
                index: 0,
                value: Some(10.0),
            },
            ToolEvent::Confirm,
        ],
    )
    .await;
    match s.geometry[0].geometry {
        Geometry::Circle { center, radius } => {
            assert!(near(center[0], 0.0) && near(center[1], 0.0) && near(radius, 10.0));
        }
        ref other => panic!("{other:?}"),
    }
    assert_eq!(s.solve.dof, 0, "{:?}", s.solve);

    // From the circle's right quadrant to (30, 0), through (20, 8).
    let s = play_tool(
        client,
        &target,
        &s,
        "sketch.arc_three_point",
        &[
            ToolEvent::Click([10.2, 0.1]),
            ToolEvent::Click([30.0, 0.0]),
            ToolEvent::Click([20.0, 8.0]),
        ],
    )
    .await;
    let Geometry::Arc { center, radius, .. } = s.geometry[1].geometry else {
        panic!("{:?}", s.geometry[1]);
    };
    assert!(
        near(center[0], 20.0) && near(center[1], -2.25) && near(radius, 10.25),
        "{center:?} {radius}"
    );
    let end = arc_right_end(&s, 1);
    assert!(near(end[0], 30.0) && near(end[1], 0.0), "{end:?}");

    // A point on the circle's top: on it and plumb over its centre.
    let s = play_tool(
        client,
        &target,
        &s,
        "sketch.point",
        &[ToolEvent::Click([0.2, 10.1])],
    )
    .await;
    match s.geometry[2].geometry {
        Geometry::Point { at } => assert!(near(at[0], 0.0) && near(at[1], 10.0), "{at:?}"),
        ref other => panic!("{other:?}"),
    }

    // A spline from the arc's end through three more points.
    let s = play_tool(
        client,
        &target,
        &s,
        "sketch.spline",
        &[
            ToolEvent::Click([29.9, 0.2]),
            ToolEvent::Click([40.0, 10.0]),
            ToolEvent::Click([50.0, -5.0]),
            ToolEvent::Click([60.0, 5.0]),
            ToolEvent::Confirm,
        ],
    )
    .await;
    match &s.geometry[3].geometry {
        Geometry::BSpline {
            poles,
            degree,
            periodic,
            ..
        } => {
            assert_eq!((poles.len(), *degree, *periodic), (4, 3, false));
            assert!(
                near(poles[0][0], 30.0) && near(poles[0][1], 0.0),
                "{poles:?}"
            );
            assert!(
                near(poles[3][0], 60.0) && near(poles[3][1], 5.0),
                "{poles:?}"
            );
        }
        other => panic!("{other:?}"),
    }
    let end = arc_right_end(&s, 1);
    assert!(near(end[0], 30.0) && near(end[1], 0.0), "held: {end:?}");
    let kinds: Vec<_> = s.constraints.iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds,
        [
            // circle: centre on the origin, radius
            ConstraintKind::Coincident,
            ConstraintKind::Radius,
            // arc: start on the circle, level with its centre
            ConstraintKind::PointOnCurve,
            ConstraintKind::Horizontal,
            // point: on the circle, plumb over its centre
            ConstraintKind::PointOnCurve,
            ConstraintKind::Vertical,
            // spline: start on the arc's end
            ConstraintKind::Coincident,
        ]
    );
}
