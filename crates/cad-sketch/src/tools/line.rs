//! Line / polyline tool, the reference implementation for the tool protocol.
//!
//! Click places the start, each further click places an end and starts the
//! next segment from it (polyline). Escape, Enter or a right-click ends the
//! chain and keeps the tool; a chain that closes on its own first point ends
//! by itself. While drawing, the segment snaps horizontal or vertical when
//! close (and says so with a badge; ended on a point or a curve, only where
//! that makes it exactly so), and Length and Angle can be typed: a
//! typed value holds while the cursor moves and becomes a dimension.
//!
//! Each committed segment carries its relations: coincident with the
//! previous segment, whatever its ends snapped to, horizontal or vertical.
//! A segment started on a curve's end snaps to leave it tangent, and is
//! held so (tangent inference): the tangent replaces the
//! coincident there. A segment ended on a curve where a line from its start
//! would touch it snaps to touch it, and is held tangent there.

use super::{Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput};
use crate::autoconstrain::{self, at, constraint, edge};
use crate::edit;
use crate::geometry;
use crate::snap::{Snap, SnapKind};
use cad_protocol::sketch::{
    ConstraintKind, GeoId, GeoRef, Geometry, Point2, PointPos, SketchOp, pending_geo,
};
use cad_words::sketch::tools_line as words;

#[derive(Debug, Default)]
pub struct LineTool {
    start: Option<Anchor>,
    /// The start is the end of the previous segment of the chain.
    chained: bool,
    /// Kernel id of the previous segment, once it is known.
    previous: Option<GeoId>,
    /// Kernel id of the chain's first segment, to close the loop.
    first: Option<GeoId>,
    cursor: Option<Point2>,
    length: Option<f64>,
    /// Degrees, counter-clockwise from the sketch's x axis.
    angle: Option<f64>,
}

/// Where the next end goes and why.
struct Target {
    end: Point2,
    snap: Snap,
    axis: Option<ConstraintKind>,
    /// The curve end the segment leaves tangent from.
    tangent: Option<GeoRef>,
    /// The curve its end touches.
    touches: Option<GeoId>,
}

/// The curve end a segment starts on, and the curve's direction there: the
/// segment may leave it tangent, either way. Not a line's: on along a line
/// is a horizontal or a collinear, by its own snaps.
fn arc_end(ctx: &ToolContext<'_>, start: &Anchor) -> Option<(GeoRef, Point2)> {
    let (r, dir) = super::curve_end(ctx, &start.snap)?;
    (!matches!(
        ctx.model.geometry(r.geo).map(|g| &g.geometry),
        Some(Geometry::Line { .. })
    ))
    .then_some((r, dir))
}

/// `p` onto the line through `start` along `dir` when within `tol` of it
/// (and away from `start`).
fn tangent_snap(start: Point2, dir: Point2, p: Point2, tol: f64) -> Option<Point2> {
    let v = geometry::sub(p, start);
    let along = geometry::dot(v, dir);
    (geometry::cross(dir, v).abs() <= tol && along.abs() > tol)
        .then(|| geometry::add(start, geometry::scale(dir, along)))
}

impl LineTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn end_chain(&mut self) {
        *self = Self {
            cursor: self.cursor,
            ..Self::default()
        };
    }

    fn target(&self, anchor: &Anchor, ctx: &ToolContext<'_>) -> Target {
        let start = anchor.point;
        let cursor = self.cursor.unwrap_or(start);
        let tol = ctx.snap.tolerance;
        let free = |end| Target {
            end,
            snap: Snap::free(end),
            axis: None,
            tangent: None,
            touches: None,
        };
        if let Some(deg) = self.angle {
            let dir = [deg.to_radians().cos(), deg.to_radians().sin()];
            let len = self
                .length
                .unwrap_or_else(|| geometry::dot(geometry::sub(cursor, start), dir).max(0.0));
            let mut t = free(geometry::add(start, geometry::scale(dir, len)));
            t.axis = axis_for_angle(deg);
            return t;
        }
        let snap = ctx.snapper().snap(cursor, &[start], &[]);
        if let Some(len) = self.length {
            // Direction from the cursor, still snapping to the axes.
            let mut p = cursor;
            let mut axis = None;
            if ctx.snap.alignment {
                (p, axis) = axis_snap(start, p, tol);
            }
            let dir = geometry::normalize(geometry::sub(p, start)).unwrap_or([1.0, 0.0]);
            let mut t = free(geometry::add(start, geometry::scale(dir, len)));
            t.axis = axis;
            return t;
        }
        // ending on a curve where a line from the start would touch it: there
        if ctx.infer
            && let SnapKind::OnCurve { geo } = snap.kind
            && let Some(curve) = ctx.model.geometry(geo)
            && !matches!(
                curve.geometry,
                Geometry::Line { .. } | Geometry::Point { .. }
            )
            && let Some(q) = edit::touched_from(&curve.geometry, start, snap.point)
            && geometry::distance(q, snap.point) <= 4.0 * tol
        {
            return Target {
                end: q,
                snap: Snap::free(q),
                axis: None,
                tangent: None,
                touches: Some(geo),
            };
        }
        // on something of the sketch's, it goes just there: level or upright
        // when that is where it is, as a profile closed on the point its last
        // corner was lined up with. Where the rest holds it so
        // already, the editor takes it out again (`leave_out_failing`)
        if snap.is_relational() {
            return Target {
                end: snap.point,
                snap,
                axis: (ctx.infer && ctx.snap.alignment)
                    .then(|| axis_snap(start, snap.point, 1e-7).1)
                    .flatten(),
                tangent: None,
                touches: None,
            };
        }
        // leaving an arc's end along it: tangent, before horizontal and
        // vertical (an arc ending level is left level by its tangent)
        if ctx.infer
            && let Some((r, dir)) = arc_end(ctx, anchor)
            && let Some(end) = tangent_snap(start, dir, snap.point, tol)
        {
            return Target {
                end,
                snap: Snap::free(end),
                axis: None,
                tangent: Some(r),
                touches: None,
            };
        }
        if !ctx.snap.alignment {
            return Target {
                end: snap.point,
                snap,
                axis: None,
                tangent: None,
                touches: None,
            };
        }
        let (end, axis) = axis_snap(start, snap.point, tol);
        let mut snap = snap;
        match axis {
            // The start itself is the horizontal guide now: drop the one the
            // snapper found, keep a vertical alignment with something else.
            Some(ConstraintKind::Horizontal) => snap.guides.horizontal = None,
            Some(ConstraintKind::Vertical) => snap.guides.vertical = None,
            _ => {}
        }
        if snap.guides.vertical.is_none() && snap.guides.horizontal.is_none() {
            snap.kind = SnapKind::Free;
        }
        snap.point = end;
        Target {
            end,
            snap,
            axis,
            tangent: None,
            touches: None,
        }
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(start) = self.start else {
            return super::hovering(ctx, self.cursor, words::CLICK_THE_START_POINT);
        };
        let t = self.target(&start, ctx);
        let mut preview = vec![
            Preview::Geometry {
                geometry: Geometry::Line {
                    start: start.point,
                    end: t.end,
                },
                construction: ctx.construction,
            },
            Preview::Vertex(start.point),
            Preview::Vertex(t.end),
            Preview::Snap(t.snap),
        ];
        if let Some(axis) = t.axis
            && (ctx.infer || self.angle.is_some())
        {
            preview.push(Preview::Relation {
                kind: axis,
                at: geometry::midpoint(start.point, t.end),
            });
        }
        if ctx.infer
            && let Some(kind) = autoconstrain::snap_relation(ctx.model, &t.snap)
        {
            preview.push(Preview::Relation { kind, at: t.end });
        }
        if t.tangent.is_some() {
            preview.push(Preview::Relation {
                kind: ConstraintKind::Tangent,
                at: start.point,
            });
        }
        if t.touches.is_some() {
            preview.push(Preview::Relation {
                kind: ConstraintKind::Tangent,
                at: t.end,
            });
        }
        let d = geometry::sub(t.end, start.point);
        let deg = d[1].atan2(d[0]).to_degrees();
        let fields = vec![
            Field {
                label: words::LENGTH,
                kind: FieldKind::Length,
                value: self.length.unwrap_or(geometry::length(d)),
                locked: self.length.is_some(),
                at: geometry::midpoint(start.point, t.end),
            },
            Field {
                label: words::ANGLE,
                kind: FieldKind::Angle,
                value: self
                    .angle
                    .unwrap_or(if deg < 0.0 { deg + 360.0 } else { deg }),
                locked: self.angle.is_some(),
                at: start.point,
            },
        ];
        ToolOutput {
            preview,
            fields,
            hint: if self.chained {
                words::CLICK_THE_NEXT_POINT_OR_TYPE.into()
            } else {
                words::CLICK_THE_END_POINT_OR_TYPE.into()
            },
            ..Default::default()
        }
    }

    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(start) = self.start else {
            return self.output(ctx);
        };
        let t = self.target(&start, ctx);
        if geometry::distance(start.point, t.end) < 1e-9 {
            let mut out = self.output(ctx);
            out.hint = words::A_LINE_NEEDS_TWO_DIFFERENT_POINTS.into();
            return out;
        }
        let new = pending_geo(0);
        let mut commit = vec![SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: start.point,
                end: t.end,
            },
            construction: ctx.construction,
        }];
        let me_start = at(new, PointPos::Start);
        let me_end = at(new, PointPos::End);
        match (self.chained, self.previous) {
            (true, Some(prev)) => commit.push(constraint(
                ConstraintKind::Coincident,
                &[me_start, at(prev, PointPos::End)],
                None,
            )),
            // left tangent from an arc's end: the tangent holds it there
            _ if t.tangent.is_some() => commit.push(constraint(
                ConstraintKind::Tangent,
                &[me_start, t.tangent.expect("checked")],
                None,
            )),
            _ if ctx.infer => {
                commit.extend(autoconstrain::for_point(ctx.model, me_start, &start.snap))
            }
            _ => {}
        }
        if ctx.infer {
            commit.extend(autoconstrain::for_point(ctx.model, me_end, &t.snap));
        }
        if let Some(curve) = t.touches {
            commit.push(constraint(
                ConstraintKind::Tangent,
                &[me_end, edge(curve)],
                None,
            ));
        }
        if let Some(axis) = t.axis
            && (ctx.infer || self.angle.is_some())
        {
            commit.push(constraint(axis, &[edge(new)], None));
        } else if let Some(deg) = self.angle {
            commit.push(constraint(ConstraintKind::Angle, &[edge(new)], Some(deg)));
        }
        if let Some(len) = self.length {
            commit.push(constraint(
                ConstraintKind::Distance,
                &[edge(new)],
                Some(len),
            ));
        }

        let closed = self.first.is_some_and(|first| {
            t.snap.kind
                == SnapKind::Point {
                    geo: first,
                    pos: PointPos::Start,
                }
        });
        if closed {
            self.end_chain();
        } else {
            self.start = Some(Anchor {
                point: t.end,
                snap: Snap::free(t.end),
            });
            self.chained = true;
            self.previous = None;
            self.length = None;
            self.angle = None;
        }
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = words::LINE;
        if closed {
            out.hint = words::CLOSED_CLICK_TO_START_ANOTHER_LINE.into();
        }
        out
    }
}

/// Snaps `p` onto the horizontal or vertical through `start` when within
/// `tol`, returning the relation that implies.
fn axis_snap(start: Point2, p: Point2, tol: f64) -> (Point2, Option<ConstraintKind>) {
    let dx = (p[0] - start[0]).abs();
    let dy = (p[1] - start[1]).abs();
    if dy <= tol && dx > dy {
        ([p[0], start[1]], Some(ConstraintKind::Horizontal))
    } else if dx <= tol && dy > dx {
        ([start[0], p[1]], Some(ConstraintKind::Vertical))
    } else {
        (p, None)
    }
}

fn axis_for_angle(deg: f64) -> Option<ConstraintKind> {
    let m = deg.rem_euclid(180.0);
    if m.abs() < 1e-9 || (m - 180.0).abs() < 1e-9 {
        Some(ConstraintKind::Horizontal)
    } else if (m - 90.0).abs() < 1e-9 {
        Some(ConstraintKind::Vertical)
    } else {
        None
    }
}

impl SketchTool for LineTool {
    fn id(&self) -> &'static str {
        "sketch.line"
    }

    fn busy(&self) -> bool {
        self.start.is_some()
    }

    fn remap(&mut self, to: &dyn Fn(Point2) -> Point2) {
        if let Some(s) = &mut self.start {
            s.remap(to);
        }
        self.cursor = self.cursor.map(to);
    }

    fn committed(&mut self, new_geometry: &[GeoId]) {
        if let Some(id) = new_geometry.first() {
            if self.chained {
                self.previous = Some(*id);
                self.first.get_or_insert(*id);
            } else {
                self.first = None;
            }
        }
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                if self.start.is_none() {
                    let snap = ctx.snapper().snap(p, &[], &[]);
                    self.start = Some(Anchor {
                        point: snap.point,
                        snap,
                    });
                    self.chained = false;
                    return self.output(ctx);
                }
                self.place(ctx)
            }
            ToolEvent::SetField { index, value } => {
                match index {
                    0 => self.length = value.filter(|v| *v > 0.0),
                    1 => self.angle = value,
                    _ => {}
                }
                self.output(ctx)
            }
            ToolEvent::Confirm => {
                if self.start.is_some() && (self.length.is_some() || self.angle.is_some()) {
                    self.place(ctx)
                } else {
                    self.end_chain();
                    self.output(ctx)
                }
            }
            ToolEvent::Finish => {
                self.end_chain();
                self.output(ctx)
            }
            ToolEvent::Cancel => {
                let was_busy = self.busy();
                self.end_chain();
                let mut out = self.output(ctx);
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
    use crate::tools::test_support::{ctx, kinds};
    use cad_protocol::sketch::{GeometryItem, SketchState};

    fn line_of(ops: &[SketchOp]) -> (Point2, Point2) {
        match &ops[0] {
            SketchOp::AddGeometry {
                geometry: Geometry::Line { start, end },
                ..
            } => (*start, *end),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn two_clicks_commit_a_horizontal_line_from_the_origin() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = LineTool::new();
        let out = tool.handle(ToolEvent::Click([0.1, 0.0]), &ctx);
        assert!(out.commit.is_empty());
        let out = tool.handle(ToolEvent::Move([10.0, 0.3]), &ctx);
        assert!(out.preview.iter().any(|p| matches!(
            p,
            Preview::Relation {
                kind: ConstraintKind::Horizontal,
                ..
            }
        )));
        assert_eq!(out.fields[0].label, "Length");
        let out = tool.handle(ToolEvent::Click([10.0, 0.3]), &ctx);
        assert_eq!(out.commit_name, "Line");
        assert_eq!(
            line_of(&out.commit),
            ([0.0, 0.0], [10.0, 0.0]),
            "snapped flat"
        );
        let kinds = kinds(&out.commit);
        assert_eq!(
            kinds,
            [ConstraintKind::Coincident, ConstraintKind::Horizontal]
        );
        assert!(!out.done, "polyline continues");
        assert!(tool.busy());
        let out = tool.handle(ToolEvent::Cancel, &ctx);
        assert!(!out.done, "first escape ends the chain, tool stays active");
        let out = tool.handle(ToolEvent::Cancel, &ctx);
        assert!(out.done);
    }

    #[test]
    fn chain_links_to_the_previous_segment_once_its_id_is_known() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = LineTool::new();
        tool.handle(ToolEvent::Click([5.0, 5.0]), &ctx);
        let first = tool.handle(ToolEvent::Click([20.0, 9.0]), &ctx);
        assert!(kinds(&first.commit).is_empty(), "free in space");
        tool.committed(&[GeoId(7)]);
        let second = tool.handle(ToolEvent::Click([20.3, 30.0]), &ctx);
        assert_eq!(line_of(&second.commit), ([20.0, 9.0], [20.0, 30.0]));
        assert!(second.commit.iter().any(|op| matches!(
            op,
            SketchOp::AddConstraint {
                kind: ConstraintKind::Coincident,
                second: Some(r),
                ..
            } if r.geo == GeoId(7) && r.pos == PointPos::End
        )));
        assert!(kinds(&second.commit).contains(&ConstraintKind::Vertical));
    }

    #[test]
    fn typed_length_and_angle_place_the_end_and_become_dimensions() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = LineTool::new();
        tool.handle(ToolEvent::Click([20.0, 20.0]), &ctx);
        tool.handle(ToolEvent::Move([30.0, 25.0]), &ctx);
        let out = tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(10.0),
            },
            &ctx,
        );
        assert!(out.fields[0].locked);
        assert!((out.fields[0].value - 10.0).abs() < 1e-12);
        tool.handle(
            ToolEvent::SetField {
                index: 1,
                value: Some(90.0),
            },
            &ctx,
        );
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        let (a, b) = line_of(&out.commit);
        assert_eq!(a, [20.0, 20.0]);
        assert!((b[0] - 20.0).abs() < 1e-9 && (b[1] - 30.0).abs() < 1e-9);
        let kinds = kinds(&out.commit);
        assert!(kinds.contains(&ConstraintKind::Vertical));
        assert!(kinds.contains(&ConstraintKind::Distance));
        // fields reset for the next segment
        let out = tool.handle(ToolEvent::Move([40.0, 40.0]), &ctx);
        assert!(!out.fields[0].locked);
    }

    #[test]
    fn closing_on_the_first_point_ends_the_chain() {
        // The first segment exists in the model by the time the loop closes.
        let model = SketchModel::new(SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: Geometry::Line {
                        start: [0.0, 10.0],
                        end: [10.0, 10.0],
                    },
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Line {
                        start: [10.0, 10.0],
                        end: [10.0, 20.0],
                    },
                    construction: false,
                },
            ],
            ..Default::default()
        });
        let ctx = ctx(&model);
        let mut tool = LineTool::new();
        tool.handle(ToolEvent::Click([0.0, 10.0]), &ctx);
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        tool.committed(&[GeoId(0)]);
        tool.handle(ToolEvent::Click([10.0, 20.0]), &ctx);
        tool.committed(&[GeoId(1)]);
        let out = tool.handle(ToolEvent::Click([0.1, 10.1]), &ctx);
        assert_eq!(line_of(&out.commit).1, [0.0, 10.0]);
        assert!(!tool.busy(), "closed");
        assert!(!out.done, "the tool stays");
    }

    #[test]
    fn a_line_leaving_an_arcs_end_along_it_is_tangent() {
        // a quarter arc from (10, 0) round to (0, 10): leaving its end
        // to the left continues it
        let m = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Arc {
                    center: [0.0, 0.0],
                    radius: 10.0,
                    start_angle: 0.0,
                    end_angle: std::f64::consts::FRAC_PI_2,
                },
                construction: false,
            }],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = LineTool::new();
        t.handle(ToolEvent::Click([0.0, 10.0]), &c);
        let out = t.handle(ToolEvent::Move([-12.0, 10.3]), &c);
        assert!(out.preview.iter().any(|p| matches!(
            p,
            Preview::Relation {
                kind: ConstraintKind::Tangent,
                ..
            }
        )));
        let out = t.handle(ToolEvent::Click([-12.0, 10.3]), &c);
        let (a, b) = line_of(&out.commit);
        assert!(geometry::distance(a, [0.0, 10.0]) < 1e-9);
        assert!(geometry::distance(b, [-12.0, 10.0]) < 1e-9, "{b:?}");
        assert_eq!(
            kinds(&out.commit),
            [ConstraintKind::Tangent],
            "the tangent, not a coincident and a horizontal"
        );
    }

    #[test]
    fn suppressed_inference_adds_nothing() {
        let model = SketchModel::default();
        let mut c = ctx(&model);
        c.infer = false;
        c.snap = crate::snap::SnapSettings::none(0.5);
        let mut tool = LineTool::new();
        tool.handle(ToolEvent::Click([0.1, 0.0]), &c);
        let out = tool.handle(ToolEvent::Click([10.0, 0.3]), &c);
        assert_eq!(line_of(&out.commit), ([0.1, 0.0], [10.0, 0.3]));
        assert!(kinds(&out.commit).is_empty());
    }
}
