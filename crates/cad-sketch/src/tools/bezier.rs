//! Bezier: a curve by its control points (Style Spline). Each click places a
//! control point; the curve starts on the first and ends on the last, pulled
//! toward those between, its control polygon dashed while it is drawn. Enter,
//! a right-click, a double-click (a click on the last point) or Escape ends it
//! and keeps what was placed: three points at least. Cubic unless a degree is
//! typed (2 to 7, kept for the next curve): degree + 1 points make one Bezier;
//! more, a B-spline ([`crate::spline::by_poles_of_degree`]); fewer, the degree
//! they allow. Its control points come with it as geometry held to it
//! (`SketchOp::ShowControlPoints`), to drag and dimension. Its ends take
//! whatever they snapped to; the points between snap but are not held there.
//! Started on a curve's end, the second point near that curve's way on snaps
//! onto it, and the curve leaves tangent and is held so, the tangent taking
//! the place of the coincident; likewise ended on one with the last leg along
//! it. The tool stays for the next curve.

use super::{
    Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, hovering,
    relation_badge,
};
use crate::autoconstrain::{self, at};
use crate::geometry;
use crate::spline::{DEGREE, DEGREES, by_poles_of_degree};
use cad_protocol::sketch::{Geometry, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_bezier as words;

/// Fewer control points make no curve worth the name (two: a line).
const MIN_POINTS: usize = 3;

#[derive(Debug)]
pub struct BezierTool {
    points: Vec<Anchor>,
    cursor: Option<Point2>,
    degree: usize,
}

impl Default for BezierTool {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            cursor: None,
            degree: DEGREE,
        }
    }
}

impl BezierTool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Where the next point goes: as it snapped, or, the second, onto the way
    /// on of the curve the first is on the end of.
    fn next_point(&self, ctx: &ToolContext<'_>, p: Point2) -> crate::snap::Snap {
        let placed = self.placed();
        let snap = ctx.snapper().snap(p, &placed, &[]);
        if ctx.infer
            && let [only] = self.points.as_slice()
            && !snap.is_relational()
            && let Some((_, dir)) = super::curve_end(ctx, &only.snap)
        {
            let v = geometry::sub(snap.point, only.point);
            let along = geometry::dot(v, dir);
            if geometry::cross(dir, v).abs() <= ctx.snap.tolerance
                && along.abs() > ctx.snap.tolerance
            {
                let on = geometry::add(only.point, geometry::scale(dir, along));
                return crate::snap::Snap::free(on);
            }
        }
        snap
    }

    /// The degree, typed: a whole number in [`DEGREES`].
    fn degree_field(&self, at: Point2) -> Field {
        Field {
            label: words::DEGREE,
            kind: FieldKind::Count,
            value: self.degree as f64,
            locked: false,
            at,
        }
    }

    fn placed(&self) -> Vec<Point2> {
        self.points.iter().map(|a| a.point).collect()
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        if self.points.is_empty() {
            let mut out = hovering(
                ctx,
                self.cursor,
                words::click_the_first_control_point_degree(self.degree),
            );
            out.fields = vec![self.degree_field(self.cursor.unwrap_or([0.0, 0.0]))];
            return out;
        }
        let placed = self.placed();
        let snap = self.next_point(ctx, self.cursor.unwrap_or(placed[0]));
        let mut poles = placed.clone();
        if placed
            .last()
            .is_none_or(|l| geometry::distance(*l, snap.point) > geometry::DEGENERATE)
        {
            poles.push(snap.point);
        }
        let mut preview: Vec<Preview> = by_poles_of_degree(&poles, self.degree)
            .map(|geometry| Preview::Geometry {
                geometry,
                construction: ctx.construction,
            })
            .into_iter()
            .collect();
        // The control polygon, dashed.
        preview.extend(poles.windows(2).map(|w| Preview::Geometry {
            geometry: Geometry::Line {
                start: w[0],
                end: w[1],
            },
            construction: true,
        }));
        preview.extend(placed.iter().map(|p| Preview::Vertex(*p)));
        preview.push(Preview::Snap(snap));
        preview.extend(relation_badge(ctx, &snap));
        ToolOutput {
            preview,
            hint: if self.points.len() < MIN_POINTS - 1 {
                words::click_the_next_control_point_degree(self.degree)
            } else {
                words::click_the_next_control_point_right(self.degree)
            },
            fields: vec![self.degree_field(snap.point)],
            ..Default::default()
        }
    }

    /// Ends the curve: commits it when it has enough control points.
    fn end(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let points = std::mem::take(&mut self.points);
        let mut out = self.output(ctx);
        if points.len() < MIN_POINTS {
            return out;
        }
        let Some(geometry) = by_poles_of_degree(
            &points.iter().map(|a| a.point).collect::<Vec<_>>(),
            self.degree,
        ) else {
            return out;
        };
        let new = pending_geo(0);
        let mut commit = vec![
            SketchOp::AddGeometry {
                geometry,
                construction: ctx.construction,
            },
            SketchOp::ShowControlPoints { geo: new },
        ];
        if ctx.infer {
            let (first, last) = (&points[0], &points[points.len() - 1]);
            // its end leg along the curve it leaves: tangent, which holds it
            // there, for a coincident
            let along = |end: &Anchor, next: &Anchor| {
                let (r, dir) = super::curve_end(ctx, &end.snap)?;
                let leg = geometry::sub(next.point, end.point);
                (geometry::cross(dir, leg).abs() <= 1e-6 * geometry::length(leg).max(1e-9))
                    .then_some(r)
            };
            match along(first, &points[1]) {
                Some(r) => commit.push(crate::autoconstrain::constraint(
                    cad_protocol::sketch::ConstraintKind::Tangent,
                    &[at(new, PointPos::Start), r],
                    None,
                )),
                None => commit.extend(autoconstrain::for_point(
                    ctx.model,
                    at(new, PointPos::Start),
                    &first.snap,
                )),
            }
            match along(last, &points[points.len() - 2]) {
                Some(r) => commit.push(crate::autoconstrain::constraint(
                    cad_protocol::sketch::ConstraintKind::Tangent,
                    &[at(new, PointPos::End), r],
                    None,
                )),
                None => commit.extend(autoconstrain::for_point(
                    ctx.model,
                    at(new, PointPos::End),
                    &last.snap,
                )),
            }
        }
        out.commit = commit;
        out.commit_name = words::CURVE_CONTROL_POINT;
        out
    }
}

impl SketchTool for BezierTool {
    fn id(&self) -> &'static str {
        "sketch.bezier"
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

    fn fields_idle(&self) -> bool {
        true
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
                let snap = self.next_point(ctx, p);
                // The second click of a double-click lands on the last point.
                if let Some(last) = placed.last()
                    && geometry::distance(*last, snap.point).min(geometry::distance(*last, p))
                        <= ctx.snap.tolerance
                {
                    return self.end(ctx);
                }
                self.points.push(Anchor {
                    point: snap.point,
                    snap,
                });
                self.output(ctx)
            }
            ToolEvent::SetField { value, .. } => {
                if let Some(v) = value {
                    self.degree =
                        (v.round().max(0.0) as usize).clamp(*DEGREES.start(), *DEGREES.end());
                }
                self.output(ctx)
            }
            ToolEvent::Confirm | ToolEvent::Finish => self.end(ctx),
            ToolEvent::Cancel => {
                let was_busy = self.busy();
                let mut out = self.end(ctx);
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
    use crate::spline::by_poles;
    use crate::tools::test_support::{added, ctx};

    #[test]
    fn clicks_place_control_points_and_enter_keeps_the_curve() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = BezierTool::new();
        let pts = [[0.0, 0.0], [10.0, 20.0], [30.0, 20.0], [40.0, 0.0]];
        for p in pts {
            assert!(tool.handle(ToolEvent::Click(p), &ctx).commit.is_empty());
        }
        let out = tool.handle(ToolEvent::Move([50.0, 10.0]), &ctx);
        let dashed = out
            .preview
            .iter()
            .filter(|p| {
                matches!(
                    p,
                    Preview::Geometry {
                        construction: true,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(dashed, 4, "the control polygon to the cursor");
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        assert_eq!(out.commit_name, "Curve (Control Point)");
        match added(&out.commit).as_slice() {
            [
                Geometry::BSpline {
                    poles,
                    degree,
                    knots,
                    multiplicities,
                    ..
                },
            ] => {
                assert_eq!(poles.as_slice(), &pts, "the clicks are its control points");
                assert_eq!(*degree, 3);
                assert_eq!(knots, &vec![0.0, 1.0], "one Bezier segment");
                assert_eq!(multiplicities, &vec![4, 4]);
            }
            other => panic!("{other:?}"),
        }
        assert!(
            out.commit.iter().any(
                |op| matches!(op, SketchOp::ShowControlPoints { geo } if *geo == pending_geo(0))
            )
        );
        assert!(!tool.busy(), "ready for the next");
    }

    #[test]
    fn a_typed_degree_makes_the_curve_and_stays_for_the_next() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = BezierTool::new();
        let out = tool.handle(ToolEvent::Move([0.0, 0.0]), &ctx);
        assert_eq!(out.fields[0].label, "Degree");
        assert_eq!(out.fields[0].value, 3.0);
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(5.0),
            },
            &ctx,
        );
        for i in 0..6 {
            tool.handle(
                ToolEvent::Click([i as f64 * 10.0, (i % 2) as f64 * 10.0]),
                &ctx,
            );
        }
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        assert!(matches!(
            added(&out.commit).as_slice(),
            [Geometry::BSpline { degree: 5, poles, .. }] if poles.len() == 6
        ));
        let out = tool.handle(ToolEvent::Move([0.0, 0.0]), &ctx);
        assert_eq!(out.fields[0].value, 5.0, "kept for the next curve");
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(12.0),
            },
            &ctx,
        );
        let out = tool.handle(ToolEvent::Move([0.0, 0.0]), &ctx);
        assert_eq!(out.fields[0].value, 7.0, "at most 7");
    }

    #[test]
    fn two_points_make_no_curve() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = BezierTool::new();
        tool.handle(ToolEvent::Click([0.0, 0.0]), &ctx);
        tool.handle(ToolEvent::Click([10.0, 0.0]), &ctx);
        assert!(tool.handle(ToolEvent::Confirm, &ctx).commit.is_empty());
    }

    #[test]
    fn more_points_make_a_cubic_b_spline_on_them() {
        let g = by_poles(&[
            [0.0, 0.0],
            [5.0, 5.0],
            [10.0, 0.0],
            [15.0, 5.0],
            [20.0, 0.0],
        ])
        .unwrap();
        let Geometry::BSpline {
            degree,
            knots,
            multiplicities,
            ..
        } = g
        else {
            panic!()
        };
        assert_eq!(degree, 3);
        assert_eq!(knots, vec![0.0, 0.5, 1.0]);
        assert_eq!(multiplicities, vec![4, 1, 4]);
        let three = by_poles(&[[0.0, 0.0], [5.0, 5.0], [10.0, 0.0]]).unwrap();
        assert!(
            matches!(three, Geometry::BSpline { degree: 2, .. }),
            "a quadratic Bezier"
        );
    }
}
