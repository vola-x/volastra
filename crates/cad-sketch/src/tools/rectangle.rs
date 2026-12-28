//! Corner rectangle: click a corner, click the opposite corner. Width and
//! Height can be typed in between (Tab switches); typed values hold while
//! the cursor picks the quadrant and become dimensions. Commits four lines
//! joined at the corners, two horizontal and two vertical, plus whatever
//! the two clicked corners snapped to. The tool stays for the next one.

use super::{Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput};
use crate::autoconstrain::{self, at, constraint, edge};
use crate::geometry;
use crate::snap::Snap;
use cad_protocol::sketch::{ConstraintKind, Geometry, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_rectangle as words;

#[derive(Debug, Default)]
pub struct RectangleTool {
    corner: Option<Anchor>,
    cursor: Option<Point2>,
    width: Option<f64>,
    height: Option<f64>,
}

/// The four corners counter-clockwise from the first click: `a`, `b` (same
/// y as `a`), `c` (opposite), `d` (same x as `a`).
pub fn corners(a: Point2, c: Point2) -> [Point2; 4] {
    [a, [c[0], a[1]], c, [a[0], c[1]]]
}

impl RectangleTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn opposite(&self, a: Point2, ctx: &ToolContext<'_>) -> (Point2, Snap) {
        let cursor = self.cursor.unwrap_or(a);
        if self.width.is_none() && self.height.is_none() {
            let snap = ctx.snapper().snap(cursor, &[a], &[]);
            return (snap.point, snap);
        }
        let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
        let snap = if self.width.is_some() && self.height.is_some() {
            Snap::free(cursor)
        } else {
            ctx.snapper().snap(cursor, &[a], &[])
        };
        let mut p = snap.point;
        if let Some(w) = self.width {
            p[0] = a[0] + sign(cursor[0] - a[0]) * w;
        }
        if let Some(h) = self.height {
            p[1] = a[1] + sign(cursor[1] - a[1]) * h;
        }
        let snap = if p == snap.point { snap } else { Snap::free(p) };
        (p, snap)
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(a) = self.corner else {
            return super::hovering(ctx, self.cursor, words::CLICK_THE_FIRST_CORNER);
        };
        let (c, snap) = self.opposite(a.point, ctx);
        let k = corners(a.point, c);
        let mut preview: Vec<Preview> = (0..4)
            .map(|i| Preview::Geometry {
                geometry: Geometry::Line {
                    start: k[i],
                    end: k[(i + 1) % 4],
                },
                construction: ctx.construction,
            })
            .collect();
        preview.extend(k.iter().map(|p| Preview::Vertex(*p)));
        preview.push(Preview::Snap(snap));
        if ctx.infer
            && let Some(kind) = autoconstrain::snap_relation(ctx.model, &snap)
        {
            preview.push(Preview::Relation { kind, at: c });
        }
        let fields = vec![
            Field {
                label: words::WIDTH,
                kind: FieldKind::Length,
                value: self.width.unwrap_or((c[0] - a.point[0]).abs()),
                locked: self.width.is_some(),
                at: geometry::midpoint(k[0], k[1]),
            },
            Field {
                label: words::HEIGHT,
                kind: FieldKind::Length,
                value: self.height.unwrap_or((c[1] - a.point[1]).abs()),
                locked: self.height.is_some(),
                at: geometry::midpoint(k[1], k[2]),
            },
        ];
        ToolOutput {
            preview,
            fields,
            hint: words::CLICK_THE_OPPOSITE_CORNER_OR_TYPE.into(),
            ..Default::default()
        }
    }

    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(a) = self.corner else {
            return self.output(ctx);
        };
        let (c, snap) = self.opposite(a.point, ctx);
        if (c[0] - a.point[0]).abs() < 1e-9 || (c[1] - a.point[1]).abs() < 1e-9 {
            let mut out = self.output(ctx);
            out.hint = words::A_RECTANGLE_NEEDS_A_WIDTH_AND.into();
            return out;
        }
        let k = corners(a.point, c);
        let mut commit: Vec<SketchOp> = (0..4)
            .map(|i| SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: k[i],
                    end: k[(i + 1) % 4],
                },
                construction: ctx.construction,
            })
            .collect();
        let l = |i: usize| pending_geo(i);
        for i in 0..4 {
            commit.push(constraint(
                ConstraintKind::Coincident,
                &[at(l(i), PointPos::End), at(l((i + 1) % 4), PointPos::Start)],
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
            commit.push(constraint(kind, &[edge(l(i))], None));
        }
        if ctx.infer {
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(l(0), PointPos::Start),
                &a.snap,
            ));
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(l(1), PointPos::End),
                &snap,
            ));
        }
        if let Some(w) = self.width {
            commit.push(constraint(ConstraintKind::Distance, &[edge(l(0))], Some(w)));
        }
        if let Some(h) = self.height {
            commit.push(constraint(ConstraintKind::Distance, &[edge(l(1))], Some(h)));
        }
        *self = Self {
            cursor: self.cursor,
            ..Self::default()
        };
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = words::RECTANGLE;
        out
    }
}

impl SketchTool for RectangleTool {
    fn id(&self) -> &'static str {
        "sketch.rectangle"
    }

    fn busy(&self) -> bool {
        self.corner.is_some()
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                if self.corner.is_none() {
                    let snap = ctx.snapper().snap(p, &[], &[]);
                    self.corner = Some(Anchor {
                        point: snap.point,
                        snap,
                    });
                    return self.output(ctx);
                }
                self.place(ctx)
            }
            ToolEvent::SetField { index, value } => {
                let value = value.filter(|v| *v > 0.0);
                match index {
                    0 => self.width = value,
                    1 => self.height = value,
                    _ => {}
                }
                self.output(ctx)
            }
            ToolEvent::Confirm => {
                if self.corner.is_some() && (self.width.is_some() || self.height.is_some()) {
                    self.place(ctx)
                } else {
                    self.output(ctx)
                }
            }
            ToolEvent::Finish | ToolEvent::Cancel => {
                let was_busy = self.busy();
                *self = Self {
                    cursor: self.cursor,
                    ..Self::default()
                };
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
    use crate::tools::test_support::{ctx, kinds};

    #[test]
    fn two_corners_make_a_closed_axis_aligned_rectangle() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = RectangleTool::new();
        tool.handle(ToolEvent::Click([0.2, -0.1]), &ctx);
        let out = tool.handle(ToolEvent::Move([30.0, 20.0]), &ctx);
        assert_eq!(
            out.preview
                .iter()
                .filter(|p| matches!(p, Preview::Geometry { .. }))
                .count(),
            4
        );
        assert_eq!(out.fields[0].value, 30.0);
        let out = tool.handle(ToolEvent::Click([30.0, 20.0]), &ctx);
        assert_eq!(out.commit_name, "Rectangle");
        assert_eq!(
            out.commit
                .iter()
                .filter(|op| matches!(op, SketchOp::AddGeometry { .. }))
                .count(),
            4
        );
        let kinds = kinds(&out.commit);
        let count = |k| kinds.iter().filter(|x| **x == k).count();
        // four corners + the first corner on the origin
        assert_eq!(count(ConstraintKind::Coincident), 5);
        assert_eq!(count(ConstraintKind::Horizontal), 2);
        assert_eq!(count(ConstraintKind::Vertical), 2);
        assert!(!tool.busy() && !out.done, "ready for the next one");
    }

    #[test]
    fn typed_width_and_height_follow_the_cursor_quadrant() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = RectangleTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        tool.handle(ToolEvent::Move([-5.0, 3.0]), &ctx);
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(40.0),
            },
            &ctx,
        );
        let out = tool.handle(
            ToolEvent::SetField {
                index: 1,
                value: Some(25.0),
            },
            &ctx,
        );
        assert!(out.fields.iter().all(|f| f.locked));
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        match &out.commit[1] {
            SketchOp::AddGeometry {
                geometry: Geometry::Line { start, end },
                ..
            } => {
                assert_eq!(*start, [-30.0, 10.0]);
                assert_eq!(*end, [-30.0, -15.0]);
            }
            other => panic!("{other:?}"),
        }
        let dims = out
            .commit
            .iter()
            .filter(|op| {
                matches!(
                    op,
                    SketchOp::AddConstraint {
                        kind: ConstraintKind::Distance,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(dims, 2);
    }

    #[test]
    fn a_flat_rectangle_is_refused() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = RectangleTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Click([30.0, 10.0]), &ctx);
        assert!(out.commit.is_empty());
        assert!(tool.busy());
    }
}
