//! Circle: click the centre, click a point on the circle (a
//! centre-and-radius Circle). Radius can be typed in between; a typed
//! radius holds while the cursor moves and becomes a Radius dimension.
//! The centre takes whatever it snapped to; a radius point that snapped to
//! an existing point (an end, a centre, the origin) puts that point on the
//! circle. The tool stays for the next circle.

use super::{
    Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, hovering,
    relation_badge,
};
use crate::autoconstrain::{self, at, constraint, edge};
use crate::geometry;
use crate::snap::Snap;
use cad_protocol::sketch::{ConstraintKind, Geometry, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_circle as words;

#[derive(Debug, Default)]
pub struct CircleTool {
    center: Option<Anchor>,
    cursor: Option<Point2>,
    radius: Option<f64>,
}

impl CircleTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn reset(&mut self) {
        *self = Self {
            cursor: self.cursor,
            ..Self::default()
        };
    }

    /// The radius and the point on the circle it was taken at.
    fn rim(&self, c: Point2, ctx: &ToolContext<'_>) -> (f64, Point2, Snap) {
        let cursor = self.cursor.unwrap_or(c);
        if let Some(r) = self.radius {
            let dir = geometry::normalize(geometry::sub(cursor, c)).unwrap_or([1.0, 0.0]);
            let p = geometry::add(c, geometry::scale(dir, r));
            return (r, p, Snap::free(p));
        }
        let snap = ctx.snapper().snap(cursor, &[c], &[]);
        // the rim on a curve where it would just touch it: there
        if let Some((_, q)) = self.touching(c, &snap, ctx) {
            return (geometry::distance(c, q), q, Snap::free(q));
        }
        (geometry::distance(c, snap.point), snap.point, snap)
    }

    /// The curve a rim about `c` snapped to `snap` would just touch, and
    /// where: the foot of the normal from the centre, near the snap.
    fn touching(
        &self,
        c: Point2,
        snap: &Snap,
        ctx: &ToolContext<'_>,
    ) -> Option<(cad_protocol::sketch::GeoId, Point2)> {
        if !ctx.infer || self.radius.is_some() {
            return None;
        }
        let crate::snap::SnapKind::OnCurve { geo } = snap.kind else {
            return None;
        };
        let curve = &ctx.model.geometry(geo)?.geometry;
        let q = crate::edit::foot_from(curve, c, snap.point)?;
        (geometry::distance(q, snap.point) <= 2.0 * ctx.snap.tolerance).then_some((geo, q))
    }

    /// The curve the rim touches, as the cursor stands.
    fn touched(&self, c: Point2, ctx: &ToolContext<'_>) -> Option<cad_protocol::sketch::GeoId> {
        let cursor = self.cursor.unwrap_or(c);
        let snap = ctx.snapper().snap(cursor, &[c], &[]);
        self.touching(c, &snap, ctx).map(|(g, _)| g)
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(c) = self.center else {
            return hovering(ctx, self.cursor, words::CLICK_THE_CENTRE);
        };
        let (r, p, snap) = self.rim(c.point, ctx);
        let mut preview = vec![];
        if r > geometry::DEGENERATE {
            preview.push(Preview::Geometry {
                geometry: Geometry::Circle {
                    center: c.point,
                    radius: r,
                },
                construction: ctx.construction,
            });
            // The radius it is drawn by.
            preview.push(Preview::Geometry {
                geometry: Geometry::Line {
                    start: c.point,
                    end: p,
                },
                construction: true,
            });
        }
        preview.extend([Preview::Vertex(c.point), Preview::Snap(snap)]);
        if autoconstrain::snapped_point(ctx.model, &snap).is_some() {
            preview.extend(relation_badge(ctx, &snap));
        }
        if self.touched(c.point, ctx).is_some() {
            preview.push(Preview::Relation {
                kind: ConstraintKind::Tangent,
                at: p,
            });
        }
        ToolOutput {
            preview,
            fields: vec![Field {
                label: words::RADIUS,
                kind: FieldKind::Length,
                value: r,
                locked: self.radius.is_some(),
                at: geometry::midpoint(c.point, p),
            }],
            hint: words::CLICK_A_POINT_ON_THE_CIRCLE.into(),
            ..Default::default()
        }
    }

    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(c) = self.center else {
            return self.output(ctx);
        };
        let (r, _, snap) = self.rim(c.point, ctx);
        if r < geometry::DEGENERATE {
            let mut out = self.output(ctx);
            out.hint = words::A_CIRCLE_NEEDS_A_RADIUS_CLICK.into();
            return out;
        }
        let touched = self.touched(c.point, ctx);
        let new = pending_geo(0);
        let mut commit = vec![SketchOp::AddGeometry {
            geometry: Geometry::Circle {
                center: c.point,
                radius: r,
            },
            construction: ctx.construction,
        }];
        if ctx.infer {
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(new, PointPos::Mid),
                &c.snap,
            ));
            commit.extend(autoconstrain::through_point(ctx.model, new, &snap));
        }
        if let Some(curve) = touched {
            commit.push(constraint(
                ConstraintKind::Tangent,
                &[edge(new), edge(curve)],
                None,
            ));
        }
        if let Some(r) = self.radius {
            commit.push(constraint(ConstraintKind::Radius, &[edge(new)], Some(r)));
        }
        self.reset();
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = words::CIRCLE;
        out
    }
}

impl SketchTool for CircleTool {
    fn id(&self) -> &'static str {
        "sketch.circle"
    }

    fn busy(&self) -> bool {
        self.center.is_some()
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                if self.center.is_none() {
                    let snap = ctx.snapper().snap(p, &[], &[]);
                    self.center = Some(Anchor {
                        point: snap.point,
                        snap,
                    });
                    return self.output(ctx);
                }
                self.place(ctx)
            }
            ToolEvent::SetField { index: 0, value } => {
                self.radius = value.filter(|v| *v > 0.0);
                self.output(ctx)
            }
            ToolEvent::SetField { .. } => self.output(ctx),
            ToolEvent::Confirm => {
                if self.center.is_some() && self.radius.is_some() {
                    self.place(ctx)
                } else {
                    self.output(ctx)
                }
            }
            ToolEvent::Finish | ToolEvent::Cancel => {
                let was_busy = self.busy();
                self.reset();
                let mut out = self.output(ctx);
                out.done = matches!(event, ToolEvent::Cancel) && !was_busy;
                out
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::tools::test_support::{added, constraints, ctx, kinds};
    use cad_protocol::sketch::{GeoId, GeometryItem, SketchState};

    fn circle_of(ops: &[SketchOp]) -> (Point2, f64) {
        match added(ops).as_slice() {
            [Geometry::Circle { center, radius }] => (*center, *radius),
            other => panic!("{other:?}"),
        }
    }

    /// A line from (20, 0) to (20, 30).
    fn with_line() -> SketchModel {
        SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [20.0, 0.0],
                    end: [20.0, 30.0],
                },
                construction: false,
            }],
            ..Default::default()
        })
    }

    #[test]
    fn centre_on_the_origin_then_a_radius() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CircleTool::new();
        let out = tool.handle(ToolEvent::Move([0.2, -0.1]), &ctx);
        assert!(out.preview.iter().any(|p| matches!(
            p,
            Preview::Relation {
                kind: ConstraintKind::Coincident,
                ..
            }
        )));
        tool.handle(ToolEvent::Click([0.2, -0.1]), &ctx);
        assert!(tool.busy());
        let out = tool.handle(ToolEvent::Move([6.0, 8.0]), &ctx);
        assert_eq!(out.fields[0].label, "Radius");
        assert!((out.fields[0].value - 10.0).abs() < 1e-9);
        assert!(out.preview.iter().any(|p| matches!(
            p,
            Preview::Geometry {
                geometry: Geometry::Circle { .. },
                construction: false
            }
        )));
        let out = tool.handle(ToolEvent::Click([6.0, 8.0]), &ctx);
        assert_eq!(out.commit_name, "Circle");
        let (c, r) = circle_of(&out.commit);
        assert_eq!(c, [0.0, 0.0], "snapped to the origin");
        assert!((r - 10.0).abs() < 1e-9);
        let cons = constraints(&out.commit);
        assert_eq!(
            cons,
            [(
                ConstraintKind::Coincident,
                at(pending_geo(0), PointPos::Mid),
                Some(autoconstrain::origin()),
                None
            )]
        );
        assert!(!tool.busy() && !out.done, "ready for the next one");
    }

    #[test]
    fn a_radius_point_on_an_existing_point_holds_it_on_the_circle() {
        let model = with_line();
        let ctx = ctx(&model);
        let mut tool = CircleTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Click([19.8, 0.2]), &ctx);
        let (c, r) = circle_of(&out.commit);
        assert_eq!(c, [10.0, 10.0]);
        assert!((r - geometry::distance([10.0, 10.0], [20.0, 0.0])).abs() < 1e-9);
        assert_eq!(
            constraints(&out.commit),
            [(
                ConstraintKind::PointOnCurve,
                at(GeoId(0), PointPos::Start),
                Some(edge(pending_geo(0))),
                None
            )]
        );
    }

    #[test]
    fn a_centre_on_a_line_stays_on_it() {
        let model = with_line();
        let ctx = ctx(&model);
        let mut tool = CircleTool::new();
        tool.handle(ToolEvent::Click([20.2, 12.0]), &ctx);
        let out = tool.handle(ToolEvent::Click([28.0, 12.0]), &ctx);
        assert_eq!(circle_of(&out.commit).0, [20.0, 12.0]);
        assert_eq!(kinds(&out.commit), [ConstraintKind::PointOnCurve]);
        // A rim point on a curve (not a point, nor where it would just touch
        // it) adds nothing.
        tool.handle(ToolEvent::Click([5.0, 20.0]), &ctx);
        let out = tool.handle(ToolEvent::Click([20.2, 22.0]), &ctx);
        assert!((circle_of(&out.commit).1 - 15.0f64.hypot(2.0)).abs() < 1e-9);
        assert!(kinds(&out.commit).is_empty(), "{:?}", out.commit);
    }

    #[test]
    fn a_typed_radius_holds_and_becomes_a_dimension() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CircleTool::new();
        tool.handle(ToolEvent::Click([30.0, 30.0]), &ctx);
        tool.handle(ToolEvent::Move([31.0, 30.0]), &ctx);
        let out = tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(12.5),
            },
            &ctx,
        );
        assert!(out.fields[0].locked);
        assert_eq!(out.fields[0].value, 12.5);
        let out = tool.handle(ToolEvent::Move([30.0, 80.0]), &ctx);
        assert_eq!(out.fields[0].value, 12.5, "the cursor does not change it");
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        let (c, r) = circle_of(&out.commit);
        assert_eq!((c, r), ([30.0, 30.0], 12.5));
        assert_eq!(
            constraints(&out.commit),
            [(
                ConstraintKind::Radius,
                edge(pending_geo(0)),
                None,
                Some(12.5)
            )]
        );
        // The next circle starts unlocked.
        tool.handle(ToolEvent::Click([0.0, 50.0]), &ctx);
        let out = tool.handle(ToolEvent::Move([3.0, 50.0]), &ctx);
        assert!(!out.fields[0].locked);
    }

    #[test]
    fn no_circle_without_a_radius_and_enter_waits_for_one() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CircleTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        assert!(out.commit.is_empty() && tool.busy(), "nothing typed");
        let out = tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        assert!(out.commit.is_empty());
        assert!(out.hint.contains("needs a radius"));
        assert!(tool.busy());
    }

    #[test]
    fn right_click_and_escape_end_the_circle_then_escape_leaves() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CircleTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Finish, &ctx);
        assert!(out.commit.is_empty() && !out.done && !tool.busy());
        let out = tool.handle(ToolEvent::Finish, &ctx);
        assert!(!out.done, "a right-click leaves the tool running");
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Cancel, &ctx);
        assert!(out.commit.is_empty() && !out.done);
        assert!(tool.handle(ToolEvent::Cancel, &ctx).done);
    }

    #[test]
    fn construction_and_suppressed_inference() {
        let model = SketchModel::default();
        let mut c = ctx(&model);
        c.construction = true;
        c.infer = false;
        c.snap = crate::snap::SnapSettings::none(0.5);
        let mut tool = CircleTool::new();
        tool.handle(ToolEvent::Click([0.1, 0.1]), &c);
        let out = tool.handle(ToolEvent::Click([5.1, 0.1]), &c);
        assert!(matches!(
            out.commit[0],
            SketchOp::AddGeometry {
                construction: true,
                ..
            }
        ));
        assert_eq!(circle_of(&out.commit), ([0.1, 0.1], 5.0));
        assert!(kinds(&out.commit).is_empty());
    }
}
