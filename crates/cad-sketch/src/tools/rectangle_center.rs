//! Center Rectangle: click the centre, click a corner. Width
//! and Height (the whole sides) can be typed in between, Tab switching;
//! typed values hold while the cursor picks the quadrant and become
//! dimensions. Commits four lines joined at the corners, two horizontal
//! and two vertical, two construction diagonals from corner to corner and
//! a point at the centre on the middle of a diagonal, which takes what
//! the centre click snapped to (the origin, an end, a curve); the corner
//! takes what it snapped to. The tool stays for the next one.

use super::{Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput};
use crate::autoconstrain::{self, at, constraint, edge};
use crate::geometry;
use crate::snap::Snap;
use cad_protocol::sketch::{ConstraintKind, Geometry, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_rectangle_center as words;

#[derive(Debug, Default)]
pub struct CenterRectangleTool {
    center: Option<Anchor>,
    cursor: Option<Point2>,
    width: Option<f64>,
    height: Option<f64>,
}

/// The four corners counter-clockwise round the centre `c`, from the one
/// below and left of it; `half` is half the width and height.
pub fn corners(c: Point2, half: Point2) -> [Point2; 4] {
    let [hx, hy] = half;
    [
        [c[0] - hx, c[1] - hy],
        [c[0] + hx, c[1] - hy],
        [c[0] + hx, c[1] + hy],
        [c[0] - hx, c[1] + hy],
    ]
}

impl CenterRectangleTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn reset(&mut self) {
        *self = Self {
            cursor: self.cursor,
            ..Self::default()
        };
    }

    /// Half the sides, and the corner the cursor gives with its snap.
    fn half(&self, c: Point2, ctx: &ToolContext<'_>) -> (Point2, Point2, Snap) {
        let cursor = self.cursor.unwrap_or(c);
        let snap = if self.width.is_some() && self.height.is_some() {
            Snap::free(cursor)
        } else {
            ctx.snapper().snap(cursor, &[c], &[])
        };
        let mut p = snap.point;
        let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
        if let Some(w) = self.width {
            p[0] = c[0] + sign(cursor[0] - c[0]) * w / 2.0;
        }
        if let Some(h) = self.height {
            p[1] = c[1] + sign(cursor[1] - c[1]) * h / 2.0;
        }
        let snap = if p == snap.point { snap } else { Snap::free(p) };
        ([(p[0] - c[0]).abs(), (p[1] - c[1]).abs()], p, snap)
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(c) = self.center else {
            return super::hovering(ctx, self.cursor, words::CLICK_THE_CENTRE);
        };
        let (half, corner, snap) = self.half(c.point, ctx);
        let k = corners(c.point, half);
        let mut preview: Vec<Preview> = (0..4)
            .map(|i| Preview::Geometry {
                geometry: Geometry::Line {
                    start: k[i],
                    end: k[(i + 1) % 4],
                },
                construction: ctx.construction,
            })
            .collect();
        for (a, b) in [(0, 2), (1, 3)] {
            preview.push(Preview::Geometry {
                geometry: Geometry::Line {
                    start: k[a],
                    end: k[b],
                },
                construction: true,
            });
        }
        preview.extend(k.iter().map(|p| Preview::Vertex(*p)));
        preview.push(Preview::Vertex(c.point));
        preview.push(Preview::Snap(snap));
        if ctx.infer
            && let Some(kind) = autoconstrain::snap_relation(ctx.model, &snap)
        {
            preview.push(Preview::Relation { kind, at: corner });
        }
        let fields = vec![
            Field {
                label: words::WIDTH,
                kind: FieldKind::Length,
                value: self.width.unwrap_or(half[0] * 2.0),
                locked: self.width.is_some(),
                at: geometry::midpoint(k[0], k[1]),
            },
            Field {
                label: words::HEIGHT,
                kind: FieldKind::Length,
                value: self.height.unwrap_or(half[1] * 2.0),
                locked: self.height.is_some(),
                at: geometry::midpoint(k[1], k[2]),
            },
        ];
        ToolOutput {
            preview,
            fields,
            hint: words::CLICK_A_CORNER_OR_TYPE_THE.into(),
            ..Default::default()
        }
    }

    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(c) = self.center else {
            return self.output(ctx);
        };
        let (half, corner, snap) = self.half(c.point, ctx);
        if half[0] < 1e-9 || half[1] < 1e-9 {
            let mut out = self.output(ctx);
            out.hint = words::A_RECTANGLE_NEEDS_A_WIDTH_AND.into();
            return out;
        }
        let k = corners(c.point, half);
        let line = |a: Point2, b: Point2, construction| SketchOp::AddGeometry {
            geometry: Geometry::Line { start: a, end: b },
            construction,
        };
        let mut commit: Vec<SketchOp> = (0..4)
            .map(|i| line(k[i], k[(i + 1) % 4], ctx.construction))
            .collect();
        commit.push(line(k[0], k[2], true));
        commit.push(line(k[1], k[3], true));
        // construction, as the diagonals: a Hole's positions made even with
        // the rectangle would take it for a hole
        commit.push(SketchOp::AddGeometry {
            geometry: Geometry::Point { at: c.point },
            construction: true,
        });
        let l = pending_geo;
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
        // the diagonals from corner to corner, the point at their middle
        for (d, a, b) in [(4, 0, 2), (5, 1, 3)] {
            commit.push(constraint(
                ConstraintKind::Coincident,
                &[at(l(d), PointPos::Start), at(l(a), PointPos::Start)],
                None,
            ));
            commit.push(constraint(
                ConstraintKind::Coincident,
                &[at(l(d), PointPos::End), at(l(b), PointPos::Start)],
                None,
            ));
        }
        let centre = at(l(6), PointPos::Start);
        commit.push(constraint(
            ConstraintKind::Midpoint,
            &[centre, edge(l(4))],
            None,
        ));
        if ctx.infer {
            commit.extend(autoconstrain::for_point(ctx.model, centre, &c.snap));
            // the corner clicked: which of the four it is
            let i = k
                .iter()
                .position(|p| geometry::distance(*p, corner) < 1e-9)
                .unwrap_or(2);
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(l(i), PointPos::Start),
                &snap,
            ));
        }
        if let Some(w) = self.width {
            commit.push(constraint(ConstraintKind::Distance, &[edge(l(0))], Some(w)));
        }
        if let Some(h) = self.height {
            commit.push(constraint(ConstraintKind::Distance, &[edge(l(1))], Some(h)));
        }
        self.reset();
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = words::CENTRE_RECTANGLE;
        out
    }
}

impl SketchTool for CenterRectangleTool {
    fn id(&self) -> &'static str {
        "sketch.rectangle_center"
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
                if self.center.is_some() && (self.width.is_some() || self.height.is_some()) {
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

    #[test]
    fn centre_on_the_origin_then_a_corner() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CenterRectangleTool::new();
        tool.handle(ToolEvent::Click([0.2, -0.1]), &ctx);
        let out = tool.handle(ToolEvent::Move([20.0, 10.0]), &ctx);
        assert_eq!(out.fields[0].value, 40.0, "the whole width");
        assert_eq!(out.fields[1].value, 20.0);
        let out = tool.handle(ToolEvent::Click([20.0, 10.0]), &ctx);
        assert_eq!(out.commit_name, "Centre Rectangle");
        let geo = added(&out.commit);
        assert_eq!(geo.len(), 7, "four sides, two diagonals, the centre");
        assert_eq!(
            geo[0],
            Geometry::Line {
                start: [-20.0, -10.0],
                end: [20.0, -10.0]
            }
        );
        assert_eq!(geo[6], Geometry::Point { at: [0.0, 0.0] });
        // the centre as the diagonals: a Hole takes no place there
        let building = |op: &&SketchOp| {
            matches!(
                op,
                SketchOp::AddGeometry {
                    construction: true,
                    ..
                }
            )
        };
        assert_eq!(out.commit.iter().filter(building).count(), 3);
        assert!(out.commit.iter().any(|op| matches!(
            op,
            SketchOp::AddGeometry {
                construction: true,
                geometry: Geometry::Line { start, end }
            } if *start == [-20.0, -10.0] && *end == [20.0, 10.0]
        )));
        let k = kinds(&out.commit);
        let count = |x| k.iter().filter(|y| **y == x).count();
        // corners, diagonal ends, and the centre on the origin
        assert_eq!(count(ConstraintKind::Coincident), 4 + 4 + 1);
        assert_eq!(count(ConstraintKind::Horizontal), 2);
        assert_eq!(count(ConstraintKind::Vertical), 2);
        assert_eq!(count(ConstraintKind::Midpoint), 1);
        assert!(constraints(&out.commit).contains(&(
            ConstraintKind::Coincident,
            at(pending_geo(6), PointPos::Start),
            Some(autoconstrain::origin()),
            None
        )));
        assert!(!tool.busy() && !out.done);
    }

    #[test]
    fn typed_sides_become_dimensions() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CenterRectangleTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        tool.handle(ToolEvent::Move([5.0, 3.0]), &ctx);
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(30.0),
            },
            &ctx,
        );
        let out = tool.handle(
            ToolEvent::SetField {
                index: 1,
                value: Some(16.0),
            },
            &ctx,
        );
        assert!(out.fields.iter().all(|f| f.locked));
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        assert_eq!(
            added(&out.commit)[0],
            Geometry::Line {
                start: [-5.0, 2.0],
                end: [25.0, 2.0]
            }
        );
        let dims: Vec<f64> = constraints(&out.commit)
            .into_iter()
            .filter(|c| c.0 == ConstraintKind::Distance)
            .filter_map(|c| c.3)
            .collect();
        assert_eq!(dims, vec![30.0, 16.0]);
    }

    #[test]
    fn a_flat_one_is_refused() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CenterRectangleTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Click([30.0, 10.0]), &ctx);
        assert!(out.commit.is_empty());
        assert!(tool.busy());
    }
}
