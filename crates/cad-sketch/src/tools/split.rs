//! Split Entities: click a curve and it is
//! cut in two there (a circle or an ellipse opens there into one arc), at
//! the point it snaps to when that is on the curve (an intersection, a
//! point of another curve), else at the point of it nearest the click. The
//! piece up to the point keeps its relations; the piece from it is new,
//! joined end to end. The tool stays for the next.

use super::{Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, curve_at};
use crate::edit;
use crate::geometry as g;
use cad_protocol::sketch::{GeoId, Point2, PointPos, SketchOp};
use cad_words::sketch::tools_split as words;

#[derive(Debug, Default)]
pub struct SplitTool {
    cursor: Option<Point2>,
}

/// Where a click at `p` splits which curve: a point on it, not at an end.
fn split_point(ctx: &ToolContext<'_>, p: Point2) -> Option<(GeoId, Point2)> {
    let geo = curve_at(ctx, p)?;
    let me = &ctx.model.geometry(geo)?.geometry;
    let snap = ctx.snapper().snap(p, &[], &[]).point;
    let on = |q: Point2| g::distance_to_curve(q, me) < 1e-6;
    let at = if on(snap) { snap } else { p };
    let at = match edit::split_at(ctx.model, geo, at)? {
        edit::SplitPlan::Two { at, .. } | edit::SplitPlan::Open { at, .. } => at,
    };
    let ends = [PointPos::Start, PointPos::End]
        .into_iter()
        .filter_map(|pos| g::point_of(me, pos));
    for e in ends {
        if g::distance(e, at) < 1e-6 {
            return None;
        }
    }
    Some((geo, at))
}

impl SplitTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let at = self.cursor.and_then(|p| split_point(ctx, p));
        ToolOutput {
            preview: at.map(|(_, q)| Preview::Vertex(q)).into_iter().collect(),
            hint: if at.is_some() {
                words::CLICK_TO_SPLIT_THE_CURVE_THERE.into()
            } else {
                words::CLICK_A_CURVE_WHERE_TO_SPLIT.into()
            },
            ..Default::default()
        }
    }
}

impl SketchTool for SplitTool {
    fn id(&self) -> &'static str {
        "sketch.split"
    }

    fn busy(&self) -> bool {
        false
    }

    fn takes_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<crate::items::SketchItem> {
        split_point(ctx, p).map(|(geo, _)| crate::items::SketchItem::Edge { geo })
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                let mut out = self.output(ctx);
                if let Some((geo, at)) = split_point(ctx, p) {
                    out.commit = vec![SketchOp::Split { geo, at }];
                    out.commit_name = words::SPLIT_ENTITIES;
                }
                out
            }
            ToolEvent::Cancel => ToolOutput {
                done: true,
                ..self.output(ctx)
            },
            _ => self.output(ctx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::tools::test_support::ctx;
    use cad_protocol::sketch::{Geometry, GeometryItem, SketchState};

    #[test]
    fn a_click_on_a_line_splits_it_there_at_a_crossing_if_near() {
        let line = |id, a, b| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction: false,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [30.0, 0.0]),
                line(1, [10.0, -5.0], [10.0, 5.0]),
            ],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = SplitTool::new();
        let out = t.handle(ToolEvent::Click([20.0, 0.1]), &c);
        assert_eq!(
            out.commit,
            vec![SketchOp::Split {
                geo: GeoId(0),
                at: [20.0, 0.0]
            }]
        );
        // near the crossing: there exactly
        let out = t.handle(ToolEvent::Click([10.2, 0.1]), &c);
        assert_eq!(
            out.commit,
            vec![SketchOp::Split {
                geo: GeoId(0),
                at: [10.0, 0.0]
            }]
        );
        assert!(
            t.handle(ToolEvent::Click([0.0, 0.1]), &c).commit.is_empty(),
            "not at an end"
        );
    }
}
