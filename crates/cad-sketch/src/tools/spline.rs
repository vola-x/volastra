//! Spline through points: each click adds a point the curve passes
//! through; Enter, a right-click, a double-click (a click on the last
//! point) or Escape ends it and keeps what was placed, and a click on the
//! first point closes it. A spline needs two points; with fewer, ending
//! drops it. The tool stays for the next spline.
//!
//! The curve is [`crate::spline::interpolate`]'s, sent as an ordinary
//! B-spline. Its ends take whatever they snapped to; the points between
//! snap but are not held there (they are not points of the B-spline the
//! engine knows, only places it passed through). A closed spline holds its
//! end on its start.

use super::{
    Anchor, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, hovering, relation_badge,
};
use crate::autoconstrain::{self, at, constraint};
use crate::geometry;
use crate::spline::interpolate;
use cad_protocol::sketch::{ConstraintKind, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_spline as words;

#[derive(Debug, Default)]
pub struct SplineTool {
    points: Vec<Anchor>,
    cursor: Option<Point2>,
}

impl SplineTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn placed(&self) -> Vec<Point2> {
        self.points.iter().map(|a| a.point).collect()
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        if self.points.is_empty() {
            return hovering(ctx, self.cursor, words::CLICK_THE_FIRST_POINT);
        }
        let placed = self.placed();
        let snap = ctx
            .snapper()
            .snap(self.cursor.unwrap_or(placed[0]), &placed, &[]);
        let mut through = placed.clone();
        if placed
            .last()
            .is_none_or(|l| geometry::distance(*l, snap.point) > geometry::DEGENERATE)
        {
            through.push(snap.point);
        }
        let mut preview: Vec<Preview> = interpolate(&through)
            .map(|geometry| Preview::Geometry {
                geometry,
                construction: ctx.construction,
            })
            .into_iter()
            .collect();
        preview.extend(placed.iter().map(|p| Preview::Vertex(*p)));
        preview.push(Preview::Snap(snap));
        preview.extend(relation_badge(ctx, &snap));
        ToolOutput {
            preview,
            hint: if self.points.len() < 2 {
                words::CLICK_THE_NEXT_POINT.into()
            } else {
                words::CLICK_THE_NEXT_POINT_RIGHT_CLICK.into()
            },
            ..Default::default()
        }
    }

    /// Ends the spline: commits it when it has two points or more.
    fn end(&mut self, closed: bool, ctx: &ToolContext<'_>) -> ToolOutput {
        let points = std::mem::take(&mut self.points);
        let mut out = self.output(ctx);
        let Some(geometry) = interpolate(&points.iter().map(|a| a.point).collect::<Vec<_>>())
        else {
            return out;
        };
        let new = pending_geo(0);
        let mut commit = vec![SketchOp::AddGeometry {
            geometry,
            construction: ctx.construction,
        }];
        let (first, last) = (points[0], points[points.len() - 1]);
        if closed {
            commit.push(constraint(
                ConstraintKind::Coincident,
                &[at(new, PointPos::End), at(new, PointPos::Start)],
                None,
            ));
        }
        if ctx.infer {
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(new, PointPos::Start),
                &first.snap,
            ));
            if !closed {
                commit.extend(autoconstrain::for_point(
                    ctx.model,
                    at(new, PointPos::End),
                    &last.snap,
                ));
            }
        }
        out.commit = commit;
        out.commit_name = words::SPLINE;
        out
    }
}

impl SketchTool for SplineTool {
    fn id(&self) -> &'static str {
        "sketch.spline"
    }

    fn busy(&self) -> bool {
        !self.points.is_empty()
    }

    fn remap(&mut self, to: &dyn Fn(Point2) -> Point2) {
        for p in &mut self.points {
            p.remap(to);
        }
        self.cursor = self.cursor.map(to);
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                let placed = self.placed();
                let snap = ctx.snapper().snap(p, &placed, &[]);
                // The second click of a double-click lands on the last point.
                if let Some(last) = placed.last()
                    && geometry::distance(*last, snap.point).min(geometry::distance(*last, p))
                        <= ctx.snap.tolerance
                {
                    return self.end(false, ctx);
                }
                let closes = placed.len() >= 2
                    && geometry::distance(placed[0], snap.point) < geometry::DEGENERATE;
                self.points.push(Anchor {
                    point: snap.point,
                    snap,
                });
                if closes {
                    return self.end(true, ctx);
                }
                self.output(ctx)
            }
            ToolEvent::SetField { .. } => self.output(ctx),
            ToolEvent::Confirm | ToolEvent::Finish => self.end(false, ctx),
            ToolEvent::Cancel => {
                let was_busy = self.busy();
                let mut out = self.end(false, ctx);
                out.done = !was_busy;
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
    use cad_protocol::sketch::{GeoId, Geometry, GeometryItem, SketchState};

    fn spline_of(ops: &[SketchOp]) -> Geometry {
        match added(ops).as_slice() {
            [g @ Geometry::BSpline { .. }] => g.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn passes(g: &Geometry, q: Point2) -> bool {
        geometry::distance_to_curve(q, g) < 0.05
    }

    #[test]
    fn clicks_add_points_and_enter_ends_through_all_of_them() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = SplineTool::new();
        let pts = [[5.0, 5.0], [15.0, 12.0], [30.0, 8.0], [42.0, 16.0]];
        for p in pts {
            let out = tool.handle(ToolEvent::Click(p), &ctx);
            assert!(out.commit.is_empty());
        }
        let out = tool.handle(ToolEvent::Move([50.0, 2.0]), &ctx);
        assert!(out.fields.is_empty());
        let preview = out
            .preview
            .iter()
            .find_map(|p| match p {
                Preview::Geometry { geometry, .. } => Some(geometry.clone()),
                _ => None,
            })
            .unwrap();
        assert!(passes(&preview, [50.0, 2.0]), "follows the cursor");
        assert_eq!(
            out.preview
                .iter()
                .filter(|p| matches!(p, Preview::Vertex(_)))
                .count(),
            4
        );
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        assert_eq!(out.commit_name, "Spline");
        let g = spline_of(&out.commit);
        for p in pts {
            assert!(passes(&g, p), "misses {p:?}");
        }
        assert!(!passes(&g, [50.0, 2.0]), "the cursor is not a point");
        assert!(matches!(&g, Geometry::BSpline { poles, degree: 3, .. } if poles.len() == 4));
        assert!(kinds(&out.commit).is_empty());
        assert!(!tool.busy() && !out.done, "ready for the next");
    }

    #[test]
    fn a_double_click_or_a_right_click_ends_it() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = SplineTool::new();
        tool.handle(ToolEvent::Click([5.0, 5.0]), &ctx);
        tool.handle(ToolEvent::Click([15.0, 12.0]), &ctx);
        tool.handle(ToolEvent::Click([25.0, 4.0]), &ctx);
        let out = tool.handle(ToolEvent::Click([25.0, 4.0]), &ctx);
        assert_eq!(out.commit_name, "Spline");
        assert!(
            matches!(spline_of(&out.commit), Geometry::BSpline { poles, .. } if poles.len() == 3)
        );
        tool.handle(ToolEvent::Click([5.0, 30.0]), &ctx);
        tool.handle(ToolEvent::Click([15.0, 40.0]), &ctx);
        let out = tool.handle(ToolEvent::Finish, &ctx);
        assert!(matches!(
            spline_of(&out.commit),
            Geometry::BSpline { degree: 1, .. }
        ));
        assert!(!out.done);
    }

    #[test]
    fn one_point_is_no_spline_and_escape_then_leaves() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = SplineTool::new();
        tool.handle(ToolEvent::Click([5.0, 5.0]), &ctx);
        let out = tool.handle(ToolEvent::Click([5.1, 5.0]), &ctx);
        assert!(out.commit.is_empty(), "a double-click on one point");
        assert!(!tool.busy());
        tool.handle(ToolEvent::Click([5.0, 5.0]), &ctx);
        let out = tool.handle(ToolEvent::Cancel, &ctx);
        assert!(out.commit.is_empty() && !out.done);
        assert!(tool.handle(ToolEvent::Cancel, &ctx).done);
    }

    #[test]
    fn escape_keeps_what_was_placed() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = SplineTool::new();
        tool.handle(ToolEvent::Click([5.0, 5.0]), &ctx);
        tool.handle(ToolEvent::Click([15.0, 12.0]), &ctx);
        let out = tool.handle(ToolEvent::Cancel, &ctx);
        assert_eq!(out.commit_name, "Spline");
        assert!(!out.done, "the first Escape ends the spline, not the tool");
    }

    #[test]
    fn its_ends_take_their_snaps_and_its_middle_does_not() {
        let model = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [20.0, 0.0],
                    end: [20.0, 30.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        let ctx = ctx(&model);
        let mut tool = SplineTool::new();
        tool.handle(ToolEvent::Click([0.2, 0.1]), &ctx);
        tool.handle(ToolEvent::Click([20.1, 15.0]), &ctx);
        tool.handle(ToolEvent::Click([19.9, 29.8]), &ctx);
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        let g = spline_of(&out.commit);
        assert!(passes(&g, [20.0, 15.0]), "snapped, not held");
        let new = pending_geo(0);
        assert_eq!(
            constraints(&out.commit),
            [
                (
                    ConstraintKind::Coincident,
                    at(new, PointPos::Start),
                    Some(autoconstrain::origin()),
                    None
                ),
                (
                    ConstraintKind::Coincident,
                    at(new, PointPos::End),
                    Some(at(GeoId(0), PointPos::End)),
                    None
                ),
            ]
        );
    }

    #[test]
    fn a_click_on_the_first_point_closes_it() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = SplineTool::new();
        for p in [[10.0, 10.0], [30.0, 10.0], [20.0, 25.0]] {
            tool.handle(ToolEvent::Click(p), &ctx);
        }
        let out = tool.handle(ToolEvent::Click([10.2, 10.1]), &ctx);
        let g = spline_of(&out.commit);
        assert_eq!(
            geometry::point_of(&g, PointPos::End),
            Some([10.0, 10.0]),
            "on the first point"
        );
        let new = pending_geo(0);
        assert_eq!(
            constraints(&out.commit),
            [(
                ConstraintKind::Coincident,
                at(new, PointPos::End),
                Some(at(new, PointPos::Start)),
                None
            )]
        );
        assert!(!tool.busy());
    }

    #[test]
    fn construction_and_suppressed_inference() {
        let model = SketchModel::default();
        let mut c = ctx(&model);
        c.construction = true;
        c.infer = false;
        c.snap = crate::snap::SnapSettings::none(0.5);
        let mut tool = SplineTool::new();
        tool.handle(ToolEvent::Click([0.1, 0.1]), &c);
        tool.handle(ToolEvent::Click([10.0, 4.0]), &c);
        let out = tool.handle(ToolEvent::Confirm, &c);
        assert!(matches!(
            out.commit[0],
            SketchOp::AddGeometry {
                construction: true,
                ..
            }
        ));
        assert!(kinds(&out.commit).is_empty());
    }
}
