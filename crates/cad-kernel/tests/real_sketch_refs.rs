//! Dimensions and relations to the model behind a sketch,
//! made as the editor makes them: the model's edges and vertices picked
//! from the sketch's underlay (`items::hit_with`), the dimension or
//! relation planned by `cad_sketch`, the model projected first
//! (`underlay::resolve`), on the app's engine. Each must solve cleanly and
//! mean what the app measured: an angle to a model edge measured the
//! other way round would turn the sketch's line when its value changes.
//! Skipped (passes trivially) when the engine is not built.

use cad_core::ids::ObjectName;
use cad_kernel::{EngineLocator, KernelClient, KernelLauncher};
use cad_protocol::methods::{feature, sketch};
use cad_protocol::sketch::{
    ConstraintKind, GeoId, GeoRef, Geometry, Point2, PointPos, SketchOp, SolveStatus, pending_geo,
};
use cad_sketch::SketchModel;
use cad_sketch::dimension::{self, DimSpec};
use cad_sketch::items::{self, SketchItem};
use cad_sketch::relations::{self, Relation};
use std::f64::consts::PI;

/// The sketch being worked on, as the editor holds it.
struct Open<'a> {
    client: &'a KernelClient,
    doc: cad_core::ids::DocId,
    sketch: ObjectName,
    model: SketchModel,
}

impl Open<'_> {
    /// Applies `ops` as the editor does (the model they name projected
    /// first); the solver must be content.
    async fn apply(&mut self, name: &str, ops: Vec<SketchOp>) -> sketch::ApplyResult {
        let applied = self.apply_as_is(name, ops).await;
        let solve = &applied.state.solve;
        assert_eq!(solve.status, SolveStatus::Ok, "{name}: {solve:?}");
        applied
    }

    /// [`Self::apply`], however the solver takes it.
    async fn apply_as_is(&mut self, name: &str, ops: Vec<SketchOp>) -> sketch::ApplyResult {
        let ops = cad_sketch::underlay::resolve(&self.model, ops);
        let applied = self
            .client
            .sketch_apply(sketch::ApplyParams {
                doc: self.doc,
                sketch: self.sketch.clone(),
                name: cad_words::StepName::plain(name),
                ops,
                scope: Default::default(),
            })
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        self.model.set_state(applied.state.clone());
        applied
    }

    /// What a click at `p` picks while Automode Dimension or a relation runs.
    fn pick(&self, p: Point2) -> SketchItem {
        items::hit_with(&self.model, p, 0.5, |_| true)
            .unwrap_or_else(|| panic!("nothing under {p:?}"))
    }

    fn dimension(&self, id: cad_protocol::sketch::ConstraintId) -> DimSpec {
        let c = self.model.state.constraints.iter().find(|c| c.id == id);
        DimSpec::from_constraint(c.expect("the dimension")).expect("a dimension")
    }

    fn measured(&self, id: cad_protocol::sketch::ConstraintId) -> f64 {
        dimension::measure(&self.model, &self.dimension(id)).expect("measurable")
    }

    async fn set(&mut self, id: cad_protocol::sketch::ConstraintId, value: f64) {
        let c = self
            .model
            .state
            .constraints
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .clone();
        let op = SketchOp::SetDatum {
            constraint: id,
            value: dimension::datum_for(&c, value),
        };
        self.apply("Value", vec![op]).await;
    }
}

fn line(start: Point2, end: Point2) -> SketchOp {
    SketchOp::AddGeometry {
        geometry: Geometry::Line { start, end },
        construction: false,
    }
}

fn close(a: Point2, b: Point2) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

#[test]
fn dimensions_and_relations_to_the_model_behind_a_sketch() {
    if EngineLocator::find().is_none() {
        eprintln!("skipping dimensions_and_relations_to_the_model_behind_a_sketch: no engine");
        return;
    }
    let launcher = KernelLauncher::discover().expect("discover the engine");
    let spawned = launcher.spawn().expect("spawn kernel");
    let client = spawned.client.clone();
    futures::executor::block_on(async {
        let doc = client.doc_new("Part1", true).await.unwrap().id;
        let tree = client.doc_tree(doc).await.unwrap();
        let top = tree.part.unwrap().origin.unwrap().xy_plane;

        // A plate with a round end, 10 thick, on the Top Plane.
        let base = client
            .sketch_create(sketch::CreateParams {
                doc,
                support: sketch::SketchSupport::BasePlane {
                    plane: sketch::BasePlane::Xy,
                },
                label: None,
            })
            .await
            .unwrap()
            .sketch;
        let joined = |a: usize, b: usize| SketchOp::AddConstraint {
            kind: ConstraintKind::Coincident,
            first: GeoRef {
                geo: pending_geo(a),
                pos: PointPos::End,
            },
            second: Some(GeoRef {
                geo: pending_geo(b),
                pos: PointPos::Start,
            }),
            third: None,
            value: None,
            driving: true,
            picked_first: None,
        };
        client
            .sketch_apply(sketch::ApplyParams {
                doc,
                sketch: base.clone(),
                name: cad_words::StepName::plain("Plate"),
                ops: vec![
                    line([-20.0, -10.0], [20.0, -10.0]),
                    line([20.0, -10.0], [20.0, 10.0]),
                    line([20.0, 10.0], [-20.0, 10.0]),
                    SketchOp::AddGeometry {
                        geometry: Geometry::Arc {
                            center: [-20.0, 0.0],
                            radius: 10.0,
                            start_angle: PI / 2.0,
                            end_angle: 3.0 * PI / 2.0,
                        },
                        construction: false,
                    },
                    joined(0, 1),
                    joined(1, 2),
                    joined(2, 3),
                    joined(3, 0),
                ],
                scope: Default::default(),
            })
            .await
            .unwrap();
        let made = client
            .feature_create(feature::CreateParams {
                doc,
                call: feature::ToolCall::of(&cad_tools::EXTRUDE)
                    .with_picks("profile", [feature::PickRef::whole(base)])
                    .with_choice("end", "blind")
                    .with_param("distance", 10.0)
                    .with_choice("operation", "add"),
                label: None,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .unwrap();
        assert!(made.recompute.failures.is_empty());

        // A sketch on a plane 25 above the Top Plane: the plate is behind it.
        let plane = client
            .feature_create(feature::CreateParams {
                doc,
                call: feature::ToolCall::of(&cad_tools::REF_PLANE)
                    .with_choice("plane_method", "offset")
                    .with_picks("refs", [feature::PickRef::whole(top)])
                    .with_param("offset", 25.0),
                label: None,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .unwrap()
            .feature;
        let created = client
            .sketch_create(sketch::CreateParams {
                doc,
                support: sketch::SketchSupport::Face {
                    object: plane,
                    element: Default::default(),
                },
                label: None,
            })
            .await
            .unwrap();
        let p = &created.placement;
        assert!(
            close([p.x_axis[0], p.y_axis[1]], [1.0, 1.0]) && (p.normal[2] - 1.0).abs() < 1e-9,
            "the plane's sketch axes are the Top Plane's: {p:?}"
        );
        let mut model = SketchModel::new(created.state.clone());
        let under = client
            .sketch_underlay(sketch::UnderlayParams {
                doc,
                sketch: created.sketch.clone(),
                sketches: None,
                hidden: vec![],
                offered: vec![],
            })
            .await
            .unwrap()
            .items;
        assert!(
            under.iter().all(|u| !u.in_plane),
            "behind, not in the plane"
        );
        model.set_underlay(under);
        let mut s = Open {
            client: &client,
            doc,
            sketch: created.sketch.clone(),
            model,
        };

        // A free line of the sketch's own, at a slant.
        s.apply("Line", vec![line([-5.0, -4.0], [10.0, -1.0])])
            .await;
        let own = SketchItem::Edge { geo: GeoId(0) };
        assert_eq!(s.pick([2.5, -2.5]), own);
        let near_bottom = s.pick([0.0, -10.0]);
        let SketchItem::Edge { geo: bottom } = near_bottom else {
            panic!("the model's bottom edge, not {near_bottom:?}");
        };
        assert!(cad_sketch::model::underlay_index(bottom).is_some());

        // The angle between them: the sketch's line stays where it is, so
        // the engine measures it as the app did; a new value turns the
        // line to it, as the app measures it.
        let cursor = [14.0, -6.0];
        let spec = dimension::plan(&s.model, &[near_bottom, own], cursor).unwrap();
        assert_eq!(spec.kind, ConstraintKind::Angle);
        assert!(spec.driving);
        let ends = |s: &Open| {
            [PointPos::Start, PointPos::End].map(|pos| s.model.point(GeoId(0), pos).unwrap())
        };
        let was = ends(&s);
        let angle = s
            .apply("Angle", vec![spec.op(spec.value)])
            .await
            .new_constraints[0];
        let now = ends(&s);
        assert!(
            close(now[0], was[0]) && close(now[1], was[1]),
            "measured alike: {was:?} became {now:?}"
        );
        assert_eq!(s.model.state.external.len(), 1, "the edge linked");
        s.set(angle, 30.0).await;
        assert!((s.measured(angle) - 30.0).abs() < 1e-6);

        // A distance from its start to the model's top edge, which goes
        // where it is typed; then from its end to the same edge, linked
        // already: picked as the external, linked once.
        let top_edge = s.pick([0.0, 10.0]);
        let start = SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::Start,
        };
        let a = s.model.point(GeoId(0), PointPos::Start).unwrap();
        let spec = dimension::plan(&s.model, &[start, top_edge], a).unwrap();
        let distance = s
            .apply("Distance", vec![spec.op(spec.value)])
            .await
            .new_constraints[0];
        s.set(distance, 6.0).await;
        let a = s.model.point(GeoId(0), PointPos::Start).unwrap();
        assert!((a[1] - 4.0).abs() < 1e-6, "6 below the top edge: {a:?}");
        let linked = s.pick([0.0, 10.0]);
        assert!(
            matches!(linked, SketchItem::Edge { geo } if geo.is_external() && cad_sketch::model::underlay_index(geo).is_none()),
            "{linked:?}"
        );
        let externals = s.model.state.external.len();
        let end = SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::End,
        };
        let b = s.model.point(GeoId(0), PointPos::End).unwrap();
        let spec = dimension::plan(&s.model, &[end, linked], b).unwrap();
        s.apply("Distance", vec![spec.op(spec.value)]).await;
        assert_eq!(s.model.state.external.len(), externals, "linked once");

        // The model's right edge alone: a reference, no conflict.
        let right = s.pick([20.0, 0.0]);
        let spec = dimension::plan(&s.model, &[right], [26.0, 0.0]).unwrap();
        assert!(!spec.driving);
        let reference = s
            .apply("Reference", vec![spec.op(spec.value)])
            .await
            .new_constraints[0];
        let c = s.dimension(reference);
        assert!(!c.driving && (s.measured(reference) - 20.0).abs() < 1e-6);

        // Relations: a circle concentric with the round end, a point on
        // the model's corner, a line collinear with its right edge and one
        // tangent to its round end.
        let added = s
            .apply(
                "Sketch",
                vec![
                    SketchOp::AddGeometry {
                        geometry: Geometry::Circle {
                            center: [-14.0, 3.0],
                            radius: 3.0,
                        },
                        construction: false,
                    },
                    SketchOp::AddGeometry {
                        geometry: Geometry::Point { at: [18.5, 8.5] },
                        construction: false,
                    },
                    line([23.0, -6.0], [23.5, 6.0]),
                    line([-36.0, -15.0], [-24.0, 15.0]),
                ],
            )
            .await
            .new_geometry;
        let [circle, point, upright, slant] = added[..] else {
            panic!("{added:?}");
        };
        // on the round end, clear of the slanted line (which crosses it at
        // (-30, 0), and the sketch's own wins)
        let round_end = s.pick([-20.0 - 10.0 * 0.5f64.sqrt(), -10.0 * 0.5f64.sqrt()]);
        let corner = s.pick([20.0, 10.0]);
        assert!(
            matches!(corner, SketchItem::Point { geo, .. } if matches!(s.model.geometry(geo).map(|g| &g.geometry), Some(Geometry::Point { .. }))),
            "the model's vertex, not an edge's end: {corner:?}"
        );
        let right = s.pick([20.0, 0.0]);
        // the upright held vertical, as drawing it would hold it
        s.apply(
            "Vertical",
            vec![SketchOp::AddConstraint {
                kind: ConstraintKind::Vertical,
                first: GeoRef {
                    geo: upright,
                    pos: PointPos::None,
                },
                second: None,
                third: None,
                value: None,
                driving: true,
                picked_first: None,
            }],
        )
        .await;
        let relate = |r: Relation, picks: &[SketchItem], m: &SketchModel| {
            relations::fresh_ops(m, r, picks).unwrap_or_else(|why| panic!("{r:?}: {why:?}"))
        };
        let ops = relate(
            Relation::Concentric,
            &[SketchItem::Edge { geo: circle }, round_end],
            &s.model,
        );
        s.apply("Concentric", ops).await;
        let c = s.model.point(circle, PointPos::Mid).unwrap();
        assert!(close(c, [-20.0, 0.0]), "{c:?}");
        let ops = relate(
            Relation::Coincident,
            &[
                SketchItem::Point {
                    geo: point,
                    pos: PointPos::Start,
                },
                corner,
            ],
            &s.model,
        );
        s.apply("Coincident", ops).await;
        let q = s.model.point(point, PointPos::Start).unwrap();
        assert!(close(q, [20.0, 10.0]), "{q:?}");
        // collinear with the model's right edge: its vertical gives way
        // (redundant, the engine would move nothing)
        let ops = relate(
            Relation::Collinear,
            &[right, SketchItem::Edge { geo: upright }],
            &s.model,
        );
        assert!(
            matches!(ops[0], SketchOp::DeleteConstraint { .. }),
            "{ops:?}"
        );
        s.apply("Collinear", ops).await;
        let (u0, u1) = (
            s.model.point(upright, PointPos::Start).unwrap(),
            s.model.point(upright, PointPos::End).unwrap(),
        );
        assert!((u0[0] - 20.0).abs() < 1e-6 && (u1[0] - 20.0).abs() < 1e-6);
        let ops = relate(
            Relation::Tangent,
            &[SketchItem::Edge { geo: slant }, round_end],
            &s.model,
        );
        s.apply("Tangent", ops).await;
        let (t0, t1) = (
            s.model.point(slant, PointPos::Start).unwrap(),
            s.model.point(slant, PointPos::End).unwrap(),
        );
        // from the centre to the line through it (the solver may leave the
        // touching point beyond the line's ends)
        let (dx, dy) = (t1[0] - t0[0], t1[1] - t0[1]);
        let d = ((-20.0 - t0[0]) * dy - (0.0 - t0[1]) * dx).abs() / dx.hypot(dy);
        assert!((d - 10.0).abs() < 1e-6, "tangent to the round end: {d}");
        // Offset the model's bottom edge 3 inward, as the tool makes it:
        // the copy parallel to the edge at its distance, held to it.
        let ctx = cad_sketch::tools::ToolContext {
            model: &s.model,
            snap: cad_sketch::snap::SnapSettings {
                tolerance: 0.5,
                ..Default::default()
            },
            infer: true,
            construction: false,
            taken: None,
            under: None,
            space: None,
        };
        let mut offset = cad_sketch::tools::for_command("sketch.offset").unwrap();
        use cad_sketch::tools::ToolEvent;
        offset.handle(ToolEvent::Click([-15.0, -10.0]), &ctx);
        offset.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(3.0),
            },
            &ctx,
        );
        let out = offset.handle(ToolEvent::Click([-15.0, -5.0]), &ctx);
        assert!(out.done, "{:?}", out.hint);
        let made = s.apply("Offset", out.commit).await.new_geometry;
        let copy = s.model.geometry(made[0]).unwrap().geometry.clone();
        let Geometry::Line { start, end } = copy else {
            panic!("{copy:?}");
        };
        assert!(
            (start[1] + 7.0).abs() < 1e-6 && (end[1] + 7.0).abs() < 1e-6,
            "{copy:?}"
        );
        // A line started on the model's top edge (drawing it from there
        // holds its start there), then made collinear with that edge:
        // the engine names the start's relation redundant, of fewest
        // equations, and solves without it (a redundant constraint is ignored):
        // the line lies on the edge at
        // once, keeping its length and moved the least, its start sliding
        // back along the edge as much as its end comes forward (FreeCAD's
        // engine moved nothing until the redundant relation went). Gone
        // (as the editor's `give_way` takes it), the line stays there.
        let started = s
            .apply("Line", vec![line([0.0, 10.0], [12.0, 14.0])])
            .await
            .new_geometry[0];
        let top = s.pick([-5.0, 10.0]);
        let ops = relate(
            Relation::Coincident,
            &[
                SketchItem::Point {
                    geo: started,
                    pos: PointPos::Start,
                },
                top,
            ],
            &s.model,
        );
        let on_edge = s.apply("On Entity", ops).await.new_constraints[0];
        let ops = relate(
            Relation::Collinear,
            &[s.pick([-5.0, 10.0]), SketchItem::Edge { geo: started }],
            &s.model,
        );
        let applied = s.apply_as_is("Collinear", ops).await;
        let solve = &applied.state.solve;
        assert_eq!(solve.status, SolveStatus::Redundant, "{solve:?}");
        assert_eq!(solve.redundant, vec![on_edge], "{solve:?}");
        let length = 160f64.sqrt();
        let start = s.model.point(started, PointPos::Start).unwrap();
        let end = s.model.point(started, PointPos::End).unwrap();
        assert!(
            close(start, [(12.0 - length) / 2.0, 10.0])
                && close(end, [(12.0 + length) / 2.0, 10.0]),
            "on the edge, its length kept, moved the least: {start:?} {end:?}"
        );
        s.apply(
            "Collinear",
            vec![SketchOp::DeleteConstraint {
                constraint: on_edge,
            }],
        )
        .await;
        for pos in [PointPos::Start, PointPos::End] {
            let q = s.model.point(started, pos).unwrap();
            assert!((q[1] - 10.0).abs() < 1e-6, "on the top edge: {q:?}");
        }
        // and nothing of the model alone
        assert_eq!(
            relations::fresh_ops(&s.model, Relation::Horizontal, &[right]),
            Err(relations::WhyNot::Theirs)
        );
        client.shutdown().await.unwrap();
    });
}
