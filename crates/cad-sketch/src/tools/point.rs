//! Point: each click places a sketch point where the cursor snaps, held to
//! what it snapped to (an end, a centre, the origin, a line's middle, a
//! curve). The tool stays until Escape; there is no gesture to end, so
//! the first Escape leaves it.

use super::{Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, hovering};
use crate::autoconstrain::{self, at};
use cad_protocol::sketch::{Geometry, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_point as words;

#[derive(Debug, Default)]
pub struct PointTool {
    cursor: Option<Point2>,
}

impl PointTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let mut out = hovering(ctx, self.cursor, words::CLICK_TO_PLACE_A_POINT_ESC);
        let at = out.preview.iter().find_map(|p| match p {
            Preview::Snap(s) => Some(s.point),
            _ => None,
        });
        out.preview.extend(at.map(Preview::Vertex));
        out
    }
}

impl SketchTool for PointTool {
    fn id(&self) -> &'static str {
        "sketch.point"
    }

    fn busy(&self) -> bool {
        false
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                let snap = ctx.snapper().snap(p, &[], &[]);
                let mut commit = vec![SketchOp::AddGeometry {
                    geometry: Geometry::Point { at: snap.point },
                    construction: ctx.construction,
                }];
                if ctx.infer {
                    commit.extend(autoconstrain::for_point(
                        ctx.model,
                        at(pending_geo(0), PointPos::Start),
                        &snap,
                    ));
                }
                let mut out = self.output(ctx);
                out.commit = commit;
                out.commit_name = words::POINT;
                out
            }
            ToolEvent::SetField { .. } | ToolEvent::Confirm | ToolEvent::Finish => self.output(ctx),
            ToolEvent::Cancel => {
                let mut out = self.output(ctx);
                out.done = true;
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
    use cad_protocol::sketch::{ConstraintKind, GeoId, GeometryItem, SketchState};

    fn with_line() -> SketchModel {
        SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 10.0],
                    end: [20.0, 10.0],
                },
                construction: false,
            }],
            ..Default::default()
        })
    }

    #[test]
    fn each_click_places_a_point_held_to_its_snap() {
        let model = with_line();
        let ctx = ctx(&model);
        let mut tool = PointTool::new();
        let out = tool.handle(ToolEvent::Move([10.1, 10.2]), &ctx);
        assert!(out.preview.contains(&Preview::Vertex([10.0, 10.0])));
        assert!(out.preview.iter().any(|p| matches!(
            p,
            Preview::Relation {
                kind: ConstraintKind::Midpoint,
                ..
            }
        )));
        let out = tool.handle(ToolEvent::Click([10.1, 10.2]), &ctx);
        assert_eq!(out.commit_name, "Point");
        assert_eq!(added(&out.commit), [Geometry::Point { at: [10.0, 10.0] }]);
        assert_eq!(kinds(&out.commit), [ConstraintKind::Midpoint]);
        let me = at(pending_geo(0), PointPos::Start);
        let out = tool.handle(ToolEvent::Click([0.2, 0.1]), &ctx);
        assert_eq!(
            constraints(&out.commit),
            [(
                ConstraintKind::Coincident,
                me,
                Some(autoconstrain::origin()),
                None
            )]
        );
        let out = tool.handle(ToolEvent::Click([5.0, 9.8]), &ctx);
        assert_eq!(added(&out.commit), [Geometry::Point { at: [5.0, 10.0] }]);
        assert_eq!(kinds(&out.commit), [ConstraintKind::PointOnCurve]);
        let out = tool.handle(ToolEvent::Click([7.0, -13.0]), &ctx);
        assert!(kinds(&out.commit).is_empty(), "free in space");
        assert!(!tool.busy());
    }

    #[test]
    fn right_click_and_enter_keep_the_tool_escape_leaves() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = PointTool::new();
        assert!(!tool.handle(ToolEvent::Finish, &ctx).done);
        assert!(!tool.handle(ToolEvent::Confirm, &ctx).done);
        let out = tool.handle(ToolEvent::Cancel, &ctx);
        assert!(out.done && out.commit.is_empty());
    }

    #[test]
    fn construction_and_suppressed_inference() {
        let model = SketchModel::default();
        let mut c = ctx(&model);
        c.construction = true;
        c.infer = false;
        c.snap = crate::snap::SnapSettings::none(0.5);
        let mut tool = PointTool::new();
        let out = tool.handle(ToolEvent::Click([0.1, 0.1]), &c);
        assert_eq!(
            out.commit,
            [SketchOp::AddGeometry {
                geometry: Geometry::Point { at: [0.1, 0.1] },
                construction: true
            }]
        );
    }
}
