//! Centrepoint Arc, in the usual order: click the centre, click where the
//! arc starts (its radius), then sweep round and click where it ends. It
//! runs the way the cursor went round from the start, either way and past
//! a half turn; Radius can be typed after the centre and at the end, and
//! Angle (the sweep, degrees) at the end. A typed radius becomes a Radius
//! dimension; a typed angle places the end exactly.
//!
//! The centre and the ends take whatever they snapped to; a start or an end on
//! a curve's end, the centre square to that curve there, leaves it tangent and
//! is held so, the tangent taking the place of the coincident. The protocol's
//! arcs run counter-clockwise, so an arc swept clockwise is sent from its
//! end to its start, and its relations follow.

use super::{
    Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, hovering,
    relation_badge,
};
use crate::autoconstrain::{self, at, constraint, edge};
use crate::geometry;
use crate::snap::Snap;
use cad_protocol::sketch::{ConstraintKind, Geometry, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_arc_center as words;
use std::f64::consts::{PI, TAU};

#[derive(Debug, Default)]
pub struct CenterArcTool {
    center: Option<Anchor>,
    start: Option<Anchor>,
    cursor: Option<Point2>,
    radius: Option<f64>,
    /// Degrees, positive counter-clockwise.
    angle: Option<f64>,
    /// How far the cursor has gone round from the start, radians, signed:
    /// it says which way the arc runs.
    swept: f64,
    /// The cursor's angle round the centre last time.
    last: Option<f64>,
}

/// The arc's centre, radius, start angle and signed sweep (radians).
struct Sweep {
    center: Point2,
    radius: f64,
    from: f64,
    sweep: f64,
    snap: Snap,
}

impl Sweep {
    fn arc(&self) -> (Geometry, bool) {
        let (a, b, reversed) = if self.sweep >= 0.0 {
            (self.from, self.from + self.sweep, false)
        } else {
            (self.from + self.sweep, self.from, true)
        };
        (
            Geometry::Arc {
                center: self.center,
                radius: self.radius,
                start_angle: a,
                end_angle: b,
            },
            reversed,
        )
    }

    fn end(&self) -> Point2 {
        let a = self.from + self.sweep;
        geometry::add(self.center, [self.radius * a.cos(), self.radius * a.sin()])
    }
}

impl CenterArcTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn reset(&mut self) {
        *self = Self {
            cursor: self.cursor,
            ..Self::default()
        };
    }

    /// The radius and where the start is, before it is clicked.
    fn rim(&self, c: Point2, ctx: &ToolContext<'_>) -> (f64, Point2, Snap) {
        let cursor = self.cursor.unwrap_or(c);
        if let Some(r) = self.radius {
            let dir = geometry::normalize(geometry::sub(cursor, c)).unwrap_or([1.0, 0.0]);
            let p = geometry::add(c, geometry::scale(dir, r));
            return (r, p, Snap::free(p));
        }
        let snap = ctx.snapper().snap(cursor, &[c], &[]);
        (geometry::distance(c, snap.point), snap.point, snap)
    }

    /// Follows the cursor round the centre: the sweep grows the way it
    /// goes, through a whole turn if need be.
    fn follow(&mut self) {
        let (Some(c), Some(_), Some(p)) = (self.center, self.start, self.cursor) else {
            return;
        };
        if geometry::distance(c.point, p) < 1e-9 {
            return;
        }
        let a = geometry::angle(c.point, p);
        if let Some(last) = self.last {
            let mut d = a - last;
            while d > PI {
                d -= TAU;
            }
            while d < -PI {
                d += TAU;
            }
            self.swept = (self.swept + d).clamp(-TAU, TAU);
        }
        self.last = Some(a);
    }

    fn sweep(&self, ctx: &ToolContext<'_>) -> Option<Sweep> {
        let c = self.center?;
        let s = self.start?;
        let from = geometry::angle(c.point, s.point);
        let radius = self
            .radius
            .unwrap_or_else(|| geometry::distance(c.point, s.point));
        let way = if self.swept < 0.0 { -1.0 } else { 1.0 };
        if let Some(deg) = self.angle {
            return Some(Sweep {
                center: c.point,
                radius,
                from,
                sweep: way * deg.abs().to_radians().min(TAU),
                snap: Snap::free(self.cursor.unwrap_or(s.point)),
            });
        }
        // the end on the circle, where the cursor (or its snap) points
        let cursor = self.cursor.unwrap_or(s.point);
        let snap = ctx.snapper().snap(cursor, &[c.point], &[]);
        let target = geometry::angle(c.point, snap.point);
        let mut sweep = target - from;
        // the way the cursor went, as many turns as it went
        if way > 0.0 {
            while sweep < 0.0 {
                sweep += TAU;
            }
        } else {
            while sweep > 0.0 {
                sweep -= TAU;
            }
        }
        if (sweep - self.swept).abs() > PI {
            sweep -= way * TAU;
        }
        let on_circle =
            (geometry::distance(c.point, snap.point) - radius).abs() < ctx.snap.tolerance;
        let snap = if on_circle {
            snap
        } else {
            Snap::free(snap.point)
        };
        Some(Sweep {
            center: c.point,
            radius,
            from,
            sweep,
            snap,
        })
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(c) = self.center else {
            return hovering(ctx, self.cursor, words::CLICK_THE_CENTRE);
        };
        if self.start.is_none() {
            let (r, p, snap) = self.rim(c.point, ctx);
            let mut preview = vec![];
            if r > geometry::DEGENERATE {
                preview.push(Preview::Geometry {
                    geometry: Geometry::Circle {
                        center: c.point,
                        radius: r,
                    },
                    construction: true,
                });
                preview.push(Preview::Geometry {
                    geometry: Geometry::Line {
                        start: c.point,
                        end: p,
                    },
                    construction: true,
                });
            }
            preview.extend([Preview::Vertex(c.point), Preview::Snap(snap)]);
            preview.extend(relation_badge(ctx, &snap));
            return ToolOutput {
                preview,
                fields: vec![Field {
                    label: words::RADIUS,
                    kind: FieldKind::Length,
                    value: r,
                    locked: self.radius.is_some(),
                    at: geometry::midpoint(c.point, p),
                }],
                hint: words::CLICK_WHERE_THE_ARC_STARTS_OR.into(),
                ..Default::default()
            };
        }
        let Some(sw) = self.sweep(ctx) else {
            return ToolOutput::default();
        };
        let (arc, _) = sw.arc();
        let end = sw.end();
        let start = self.start.map(|s| s.point).unwrap_or(end);
        let mut preview = vec![
            Preview::Geometry {
                geometry: arc,
                construction: ctx.construction,
            },
            Preview::Geometry {
                geometry: Geometry::Line {
                    start: c.point,
                    end: start,
                },
                construction: true,
            },
            Preview::Geometry {
                geometry: Geometry::Line {
                    start: c.point,
                    end,
                },
                construction: true,
            },
            Preview::Vertex(c.point),
            Preview::Vertex(start),
            Preview::Vertex(end),
            Preview::Snap(sw.snap),
        ];
        if autoconstrain::snapped_point(ctx.model, &sw.snap).is_some() {
            preview.extend(relation_badge(ctx, &sw.snap));
        }
        let mid = sw.from + sw.sweep / 2.0;
        let label = geometry::add(
            c.point,
            [sw.radius * 0.6 * mid.cos(), sw.radius * 0.6 * mid.sin()],
        );
        ToolOutput {
            preview,
            fields: vec![
                Field {
                    label: words::RADIUS,
                    kind: FieldKind::Length,
                    value: sw.radius,
                    locked: self.radius.is_some(),
                    at: geometry::midpoint(c.point, start),
                },
                Field {
                    label: words::ANGLE,
                    kind: FieldKind::Angle,
                    value: sw.sweep.abs().to_degrees(),
                    locked: self.angle.is_some(),
                    at: label,
                },
            ],
            hint: words::SWEEP_ROUND_AND_CLICK_THE_END.into(),
            ..Default::default()
        }
    }

    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let (Some(c), Some(s)) = (self.center, self.start) else {
            return self.output(ctx);
        };
        let Some(sw) = self.sweep(ctx) else {
            return self.output(ctx);
        };
        if sw.sweep.abs() < 1e-6 || sw.radius < geometry::DEGENERATE {
            let mut out = self.output(ctx);
            out.hint = words::SWEEP_ROUND_FROM_THE_START_TO.into();
            return out;
        }
        let (arc, reversed) = sw.arc();
        let new = pending_geo(0);
        let mut commit = vec![SketchOp::AddGeometry {
            geometry: arc,
            construction: ctx.construction,
        }];
        let (first, last) = if reversed {
            (PointPos::End, PointPos::Start)
        } else {
            (PointPos::Start, PointPos::End)
        };
        if ctx.infer {
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(new, PointPos::Mid),
                &c.snap,
            ));
            // the arc's radius there square to the curve's way: it leaves the
            // curve smoothly, and the tangent holds it there
            let tol = ctx.snap.tolerance;
            let square = |snap: &Snap, there: Point2| {
                let (r, dir) = super::curve_end(ctx, snap)?;
                (geometry::dot(geometry::sub(there, c.point), dir).abs() <= tol).then_some(r)
            };
            let tie = |pos: PointPos, snap: &Snap, there: Point2| match square(snap, there) {
                Some(r) => vec![constraint(
                    ConstraintKind::Tangent,
                    &[r, at(new, pos)],
                    None,
                )],
                None => autoconstrain::for_point(ctx.model, at(new, pos), snap),
            };
            if self.radius.is_none() {
                commit.extend(tie(first, &s.snap, s.point));
            }
            commit.extend(tie(last, &sw.snap, sw.end()));
        }
        if let Some(r) = self.radius {
            commit.push(constraint(ConstraintKind::Radius, &[edge(new)], Some(r)));
        }
        self.reset();
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = words::ARC;
        out
    }
}

impl SketchTool for CenterArcTool {
    fn id(&self) -> &'static str {
        "sketch.arc_center"
    }

    fn remap(&mut self, to: &dyn Fn(Point2) -> Point2) {
        for a in [&mut self.center, &mut self.start].into_iter().flatten() {
            a.remap(to);
        }
        self.cursor = self.cursor.map(to);
        // round the centre as it is seen now
        self.last = None;
    }

    fn busy(&self) -> bool {
        self.center.is_some()
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.follow();
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                let Some(c) = self.center else {
                    let snap = ctx.snapper().snap(p, &[], &[]);
                    self.center = Some(Anchor {
                        point: snap.point,
                        snap,
                    });
                    return self.output(ctx);
                };
                if self.start.is_none() {
                    let (r, point, snap) = self.rim(c.point, ctx);
                    if r < geometry::DEGENERATE {
                        let mut out = self.output(ctx);
                        out.hint = words::AN_ARC_NEEDS_A_RADIUS_CLICK.into();
                        return out;
                    }
                    self.start = Some(Anchor { point, snap });
                    self.swept = 0.0;
                    self.last = Some(geometry::angle(c.point, point));
                    return self.output(ctx);
                }
                self.follow();
                self.place(ctx)
            }
            ToolEvent::SetField { index, value } => {
                match index {
                    0 => self.radius = value.filter(|v| *v > 0.0),
                    1 if self.start.is_some() => self.angle = value.filter(|v| v.abs() > 1e-9),
                    _ => {}
                }
                self.output(ctx)
            }
            ToolEvent::Confirm => {
                if self.start.is_some() && (self.angle.is_some() || self.radius.is_some()) {
                    self.place(ctx)
                } else if let (Some(c), None, Some(_)) = (self.center, self.start, self.radius) {
                    // a typed radius: the start where the cursor points
                    let (_, point, _) = self.rim(c.point, ctx);
                    self.start = Some(Anchor {
                        point,
                        snap: Snap::free(point),
                    });
                    self.swept = 0.0;
                    self.last = Some(geometry::angle(c.point, point));
                    self.output(ctx)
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
    use crate::tools::test_support::{added, constraints, ctx};

    fn arc_of(ops: &[SketchOp]) -> (Point2, f64, f64, f64) {
        match added(ops).as_slice() {
            [
                Geometry::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                },
            ] => (*center, *radius, *start_angle, *end_angle),
            other => panic!("{other:?}"),
        }
    }

    fn sweep_to(tool: &mut CenterArcTool, ctx: &ToolContext<'_>, c: Point2, r: f64, degs: &[f64]) {
        for d in degs {
            let a = d.to_radians();
            tool.handle(
                ToolEvent::Move([c[0] + r * a.cos(), c[1] + r * a.sin()]),
                ctx,
            );
        }
    }

    #[test]
    fn counter_clockwise_from_the_start_on_the_origin() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CenterArcTool::new();
        tool.handle(ToolEvent::Click([0.1, 0.1]), &ctx);
        let out = tool.handle(ToolEvent::Move([20.0, 0.0]), &ctx);
        assert_eq!(out.fields[0].label, "Radius");
        assert!((out.fields[0].value - 20.0).abs() < 1e-9);
        tool.handle(ToolEvent::Click([20.0, 0.0]), &ctx);
        sweep_to(
            &mut tool,
            &ctx,
            [0.0, 0.0],
            20.0,
            &[30.0, 60.0, 90.0, 120.0],
        );
        let out = tool.handle(ToolEvent::Move([-10.0, 17.320508]), &ctx);
        assert!(
            (out.fields[1].value - 120.0).abs() < 1e-3,
            "{:?}",
            out.fields
        );
        let out = tool.handle(ToolEvent::Click([-10.0, 17.320508]), &ctx);
        let (c, r, a0, a1) = arc_of(&out.commit);
        assert_eq!(c, [0.0, 0.0]);
        assert!((r - 20.0).abs() < 1e-9);
        assert!(a0.abs() < 1e-9 && (a1.to_degrees() - 120.0).abs() < 1e-3);
        assert_eq!(
            constraints(&out.commit)[0],
            (
                ConstraintKind::Coincident,
                at(pending_geo(0), PointPos::Mid),
                Some(autoconstrain::origin()),
                None
            )
        );
        assert!(!tool.busy());
    }

    #[test]
    fn swept_clockwise_it_runs_the_other_way_and_past_a_half_turn() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CenterArcTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        tool.handle(ToolEvent::Click([20.0, 10.0]), &ctx);
        // clockwise round through 270 degrees, to the top
        sweep_to(
            &mut tool,
            &ctx,
            [10.0, 10.0],
            10.0,
            &[-30.0, -90.0, -150.0, -210.0, -260.0, -270.0],
        );
        let out = tool.handle(ToolEvent::Click([10.0, 20.0]), &ctx);
        let (_, _, a0, a1) = arc_of(&out.commit);
        // sent counter-clockwise: from the top (90) to the start (0 + 360)
        assert!((a1 - a0 - 1.5 * PI).abs() < 1e-6, "{a0} {a1}");
        assert!((a0.to_degrees() - 90.0).rem_euclid(360.0) < 1e-6);
    }

    #[test]
    fn typed_radius_and_angle() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = CenterArcTool::new();
        tool.handle(ToolEvent::Click([50.0, 50.0]), &ctx);
        tool.handle(ToolEvent::Move([60.0, 50.0]), &ctx);
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(15.0),
            },
            &ctx,
        );
        // Enter starts the arc at the typed radius, the cursor's way
        tool.handle(ToolEvent::Confirm, &ctx);
        assert!(tool.start.is_some());
        tool.handle(ToolEvent::Move([60.0, 55.0]), &ctx);
        tool.handle(
            ToolEvent::SetField {
                index: 1,
                value: Some(45.0),
            },
            &ctx,
        );
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        let (_, r, a0, a1) = arc_of(&out.commit);
        assert_eq!(r, 15.0);
        assert!((a1 - a0 - PI / 4.0).abs() < 1e-9);
        assert!(
            constraints(&out.commit)
                .iter()
                .any(|c| c.0 == ConstraintKind::Radius)
        );
    }
}
