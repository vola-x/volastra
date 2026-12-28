//! Ellipse and Partial Ellipse: click the
//! centre, click the end of the major axis (its length and direction),
//! click to set the minor radius (the cursor's distance from the major
//! axis; past the major radius the two change places). A Partial
//! Ellipse's third click also starts the arc, where the ellipse is
//! towards the click, and a fourth ends it, counter-clockwise. The major
//! and minor radii can be typed while they are set; each typed one becomes
//! a dimension on its axis. The ellipse comes with its axes, construction
//! lines held to it, and its foci (the engine's, FreeCAD's), to dimension
//! and drag it by. The centre takes what it snapped to, an arc's ends
//! theirs. The tool stays for the next.

use super::{
    Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, hovering,
    relation_badge,
};
use crate::autoconstrain::{self, at, constraint, edge};
use crate::ellipse::Frame;
use crate::geometry;
use crate::snap::Snap;
use cad_protocol::sketch::{
    ConstraintKind, GeoRef, Geometry, Point2, PointPos, SketchOp, pending_geo,
};
use cad_words::sketch::tools_ellipse as words;
use std::f64::consts::{FRAC_PI_2, TAU};

#[derive(Debug, Default)]
pub struct EllipseTool {
    partial: bool,
    center: Option<Anchor>,
    /// The major axis's end, once clicked (or the typed radius along it).
    major: Option<Point2>,
    /// A partial ellipse's ellipse, once its minor radius is clicked, and
    /// where its arc starts (the parameter and the click).
    started: Option<(Frame, f64, Anchor)>,
    cursor: Option<Point2>,
    typed_major: Option<f64>,
    typed_minor: Option<f64>,
}

/// The ellipse with centre `c`, its major axis's end `m` and its minor
/// radius `b`: major the longer of the two (they change places when `b`
/// is longer), `None` when either is no size.
fn frame(c: Point2, m: Point2, b: f64) -> Option<Frame> {
    let d = geometry::sub(m, c);
    let a = geometry::length(d);
    if a < geometry::DEGENERATE || b < geometry::DEGENERATE {
        return None;
    }
    let angle = d[1].atan2(d[0]);
    Some(if b > a {
        Frame::new(c, b, a, angle + FRAC_PI_2)
    } else {
        Frame::new(c, a, b, angle)
    })
}

fn ellipse(f: &Frame) -> Geometry {
    Geometry::Ellipse {
        center: f.center,
        major_radius: f.a,
        minor_radius: f.b,
        angle: f.angle(),
    }
}

fn arc(f: &Frame, t0: f64, t1: f64) -> Geometry {
    let mut end = t1;
    while end <= t0 {
        end += TAU;
    }
    Geometry::EllipticalArc {
        center: f.center,
        major_radius: f.a,
        minor_radius: f.b,
        angle: f.angle(),
        start_angle: t0,
        end_angle: end,
    }
}

/// The ellipse's axes and foci as geometry held to it (`curve`, a
/// pending id; these the next four after it): what FreeCAD keeps, in its
/// order, so the axes take dimensions.
pub fn axes_ops(f: &Frame, curve: usize) -> Vec<SketchOp> {
    axes_ops_at(f, curve, curve + 1)
}

/// [`axes_ops`], the four among the batch's new curves from place `parts` on.
pub fn axes_ops_at(f: &Frame, curve: usize, parts: usize) -> Vec<SketchOp> {
    let (major, minor, foci) = f.axes();
    let mut ops = vec![
        SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: major[0],
                end: major[1],
            },
            construction: true,
        },
        SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: minor[0],
                end: minor[1],
            },
            construction: true,
        },
        SketchOp::AddGeometry {
            geometry: Geometry::Point { at: foci[0] },
            construction: true,
        },
        SketchOp::AddGeometry {
            geometry: Geometry::Point { at: foci[1] },
            construction: true,
        },
    ];
    let held = |geo, pos| SketchOp::AddConstraint {
        kind: ConstraintKind::InternalAlignment,
        first: GeoRef { geo, pos },
        second: Some(edge(pending_geo(curve))),
        third: None,
        value: None,
        driving: true,
        picked_first: None,
    };
    ops.push(held(pending_geo(parts), PointPos::None));
    ops.push(held(pending_geo(parts + 1), PointPos::None));
    ops.push(held(pending_geo(parts + 2), PointPos::Start));
    ops.push(held(pending_geo(parts + 3), PointPos::Start));
    ops
}

impl EllipseTool {
    pub fn new(partial: bool) -> Self {
        Self {
            partial,
            ..Self::default()
        }
    }

    fn reset(&mut self) {
        *self = Self {
            partial: self.partial,
            cursor: self.cursor,
            ..Self::default()
        };
    }

    fn snap(&self, ctx: &ToolContext<'_>, p: Point2) -> Snap {
        let placed: Vec<Point2> = self.center.iter().map(|c| c.point).collect();
        ctx.snapper().snap(p, &placed, &[])
    }

    /// The major axis's end the cursor gives, a typed radius held.
    fn major_end(&self, c: Point2, ctx: &ToolContext<'_>) -> (Point2, Snap) {
        let cursor = self.cursor.unwrap_or(c);
        if let Some(a) = self.typed_major {
            let dir = geometry::normalize(geometry::sub(cursor, c)).unwrap_or([1.0, 0.0]);
            let p = geometry::add(c, geometry::scale(dir, a));
            return (p, Snap::free(p));
        }
        let snap = self.snap(ctx, cursor);
        (snap.point, snap)
    }

    /// The minor radius the cursor gives (its distance from the major
    /// axis), a typed one held.
    fn minor(&self, c: Point2, m: Point2) -> f64 {
        if let Some(b) = self.typed_minor {
            return b;
        }
        let cursor = self.cursor.unwrap_or(m);
        let along = geometry::normalize(geometry::sub(m, c)).unwrap_or([1.0, 0.0]);
        geometry::cross(along, geometry::sub(cursor, c)).abs()
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(c) = self.center else {
            return hovering(ctx, self.cursor, words::CLICK_THE_CENTRE);
        };
        let construction = ctx.construction;
        let mut preview = vec![Preview::Vertex(c.point)];
        let mut fields = vec![];
        let hint = match (self.major, self.started) {
            (None, _) => {
                let (m, snap) = self.major_end(c.point, ctx);
                let a = geometry::distance(c.point, m);
                if a > geometry::DEGENERATE {
                    preview.push(Preview::Geometry {
                        geometry: Geometry::Circle {
                            center: c.point,
                            radius: a,
                        },
                        construction: true,
                    });
                    preview.push(Preview::Geometry {
                        geometry: Geometry::Line {
                            start: c.point,
                            end: m,
                        },
                        construction: true,
                    });
                }
                preview.push(Preview::Snap(snap));
                fields.push(Field {
                    label: words::MAJOR_RADIUS,
                    kind: FieldKind::Length,
                    value: a,
                    locked: self.typed_major.is_some(),
                    at: geometry::midpoint(c.point, m),
                });
                words::CLICK_THE_END_OF_THE_MAJOR
            }
            (Some(m), None) => {
                let b = self.minor(c.point, m);
                if let Some(f) = frame(c.point, m, b) {
                    preview.push(Preview::Geometry {
                        geometry: ellipse(&f),
                        construction: if self.partial { true } else { construction },
                    });
                    let (major, minor, _) = f.axes();
                    for axis in [major, minor] {
                        preview.push(Preview::Geometry {
                            geometry: Geometry::Line {
                                start: axis[0],
                                end: axis[1],
                            },
                            construction: true,
                        });
                    }
                }
                let at = self.cursor.unwrap_or(m);
                fields.push(Field {
                    label: words::MINOR_RADIUS,
                    kind: FieldKind::Length,
                    value: b,
                    locked: self.typed_minor.is_some(),
                    at,
                });
                if self.partial {
                    words::CLICK_WHERE_THE_ARC_STARTS_AT
                } else {
                    words::CLICK_TO_SET_THE_MINOR_RADIUS
                }
            }
            (Some(_), Some((f, t0, start))) => {
                let cursor = self.cursor.unwrap_or(start.point);
                let snap = self.snap(ctx, cursor);
                let t1 = f.parameter_towards(snap.point);
                preview.push(Preview::Geometry {
                    geometry: ellipse(&f),
                    construction: true,
                });
                if (t1 - t0).rem_euclid(TAU) > 1e-6 {
                    preview.push(Preview::Geometry {
                        geometry: arc(&f, t0, t1),
                        construction,
                    });
                }
                preview.extend([
                    Preview::Vertex(f.point(t0)),
                    Preview::Vertex(f.point(t1)),
                    Preview::Snap(snap),
                ]);
                preview.extend(relation_badge(ctx, &snap));
                words::CLICK_WHERE_THE_ARC_ENDS_COUNTER
            }
        };
        ToolOutput {
            preview,
            fields,
            hint: hint.into(),
            ..Default::default()
        }
    }

    /// The batch for the ellipse `f` (or its arc `t0` to `t1`): it, its
    /// axes and foci, the relations its snaps bring, a dimension for each
    /// radius typed.
    fn commit(
        &mut self,
        ctx: &ToolContext<'_>,
        f: Frame,
        span: Option<(f64, Snap, f64, Snap)>,
    ) -> ToolOutput {
        let Some(c) = self.center else {
            return self.output(ctx);
        };
        let new = pending_geo(0);
        let mut commit = vec![SketchOp::AddGeometry {
            geometry: match span {
                Some((t0, _, t1, _)) => arc(&f, t0, t1),
                None => ellipse(&f),
            },
            construction: ctx.construction,
        }];
        commit.extend(axes_ops(&f, 0));
        if ctx.infer {
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(new, PointPos::Mid),
                &c.snap,
            ));
            if let Some((_, s0, _, s1)) = &span {
                commit.extend(autoconstrain::for_point(
                    ctx.model,
                    at(new, PointPos::Start),
                    s0,
                ));
                commit.extend(autoconstrain::for_point(
                    ctx.model,
                    at(new, PointPos::End),
                    s1,
                ));
            }
        }
        // The typed radii as their axes' lengths: the major axis is the
        // first line added after the ellipse, the minor the second; when
        // the minor came out longer the two changed places.
        let swapped = self
            .major
            .is_some_and(|m| f.a > geometry::distance(c.point, m) + 1e-9);
        for (typed, line) in [(self.typed_major, 1), (self.typed_minor, 2)] {
            if let Some(r) = typed {
                let line = if swapped { 3 - line } else { line };
                commit.push(constraint(
                    ConstraintKind::Distance,
                    &[edge(pending_geo(line))],
                    Some(2.0 * r),
                ));
            }
        }
        self.reset();
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = if self.partial {
            words::PARTIAL_ELLIPSE
        } else {
            words::ELLIPSE
        };
        out
    }

    /// The click (or Enter with the field typed) that ends a step.
    fn step(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(c) = self.center else {
            return self.output(ctx);
        };
        match (self.major, self.started) {
            (None, _) => {
                let (m, _) = self.major_end(c.point, ctx);
                if geometry::distance(c.point, m) < geometry::DEGENERATE {
                    let mut out = self.output(ctx);
                    out.hint = words::AN_ELLIPSE_NEEDS_A_SIZE_CLICK.into();
                    return out;
                }
                self.major = Some(m);
                self.output(ctx)
            }
            (Some(m), None) => {
                let b = self.minor(c.point, m);
                let Some(f) = frame(c.point, m, b) else {
                    let mut out = self.output(ctx);
                    out.hint = words::AN_ELLIPSE_NEEDS_A_MINOR_RADIUS.into();
                    return out;
                };
                if !self.partial {
                    return self.commit(ctx, f, None);
                }
                let at = self.cursor.unwrap_or(m);
                let snap = self.snap(ctx, at);
                let t0 = f.parameter_towards(at);
                self.started = Some((
                    f,
                    t0,
                    Anchor {
                        point: f.point(t0),
                        snap: Snap::free(f.point(t0)),
                    },
                ));
                // its start snapped to a point only if it lies on the ellipse
                if let Some((_, _, start)) = &mut self.started
                    && geometry::distance(snap.point, start.point) < ctx.snap.tolerance
                {
                    start.snap = snap;
                }
                self.output(ctx)
            }
            (Some(_), Some((f, t0, start))) => {
                let snap = self.snap(ctx, self.cursor.unwrap_or(start.point));
                let t1 = f.parameter_towards(snap.point);
                if (t1 - t0).rem_euclid(TAU) < 1e-6 {
                    return self.output(ctx);
                }
                let end = if geometry::distance(snap.point, f.point(t1)) < ctx.snap.tolerance {
                    snap
                } else {
                    Snap::free(f.point(t1))
                };
                self.commit(ctx, f, Some((t0, start.snap, t1, end)))
            }
        }
    }
}

impl SketchTool for EllipseTool {
    fn id(&self) -> &'static str {
        if self.partial {
            "sketch.partial_ellipse"
        } else {
            "sketch.ellipse"
        }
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
                self.step(ctx)
            }
            ToolEvent::SetField { index: 0, value } => {
                let value = value.filter(|v| *v > 0.0);
                if self.major.is_none() {
                    self.typed_major = value;
                } else if self.started.is_none() {
                    self.typed_minor = value;
                }
                self.output(ctx)
            }
            ToolEvent::SetField { .. } => self.output(ctx),
            ToolEvent::Confirm => {
                let typed = match (self.major, self.started) {
                    (None, _) => self.typed_major.is_some(),
                    (Some(_), None) => self.typed_minor.is_some(),
                    _ => false,
                };
                if self.center.is_some() && typed {
                    self.step(ctx)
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

    #[test]
    fn three_clicks_make_an_ellipse_with_its_axes_held_to_it() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = EllipseTool::new(false);
        tool.handle(ToolEvent::Click([0.1, 0.1]), &ctx);
        let out = tool.handle(ToolEvent::Move([20.0, 20.0]), &ctx);
        assert_eq!(out.fields[0].label, "Major radius");
        tool.handle(ToolEvent::Click([20.0, 20.0]), &ctx);
        let out = tool.handle(ToolEvent::Move([0.0, 10.0]), &ctx);
        assert_eq!(out.fields[0].label, "Minor radius");
        let out = tool.handle(ToolEvent::Click([0.0, 10.0]), &ctx);
        assert_eq!(out.commit_name, "Ellipse");
        let made = added(&out.commit);
        let Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } = made[0]
        else {
            panic!("{made:?}")
        };
        assert_eq!(center, [0.0, 0.0], "snapped to the origin");
        assert!((major_radius - 800f64.sqrt()).abs() < 1e-9);
        assert!((minor_radius - 50f64.sqrt()).abs() < 1e-9, "{minor_radius}");
        assert!((angle - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
        assert_eq!(made.len(), 5, "the ellipse, its axes and its foci");
        let held: Vec<_> = constraints(&out.commit)
            .into_iter()
            .filter(|c| c.0 == ConstraintKind::InternalAlignment)
            .collect();
        assert_eq!(held.len(), 4);
        assert!(
            constraints(&out.commit)
                .iter()
                .any(|c| c.0 == ConstraintKind::Coincident && c.1.pos == PointPos::Mid),
            "its centre on the origin"
        );
        assert!(!tool.busy(), "ready for the next");
    }

    #[test]
    fn typed_radii_are_dimensions_on_the_axes() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = EllipseTool::new(false);
        tool.handle(ToolEvent::Click([30.0, 30.0]), &ctx);
        tool.handle(ToolEvent::Move([40.0, 30.0]), &ctx);
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(25.0),
            },
            &ctx,
        );
        tool.handle(ToolEvent::Confirm, &ctx);
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(10.0),
            },
            &ctx,
        );
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        let dims: Vec<_> = constraints(&out.commit)
            .into_iter()
            .filter(|c| c.0 == ConstraintKind::Distance)
            .collect();
        assert_eq!(dims.len(), 2);
        assert_eq!(dims[0].1.geo, pending_geo(1));
        assert_eq!(dims[0].3, Some(50.0), "the major axis, a diameter");
        assert_eq!(dims[1].1.geo, pending_geo(2));
        assert_eq!(dims[1].3, Some(20.0));
    }

    #[test]
    fn a_partial_ellipse_runs_counter_clockwise_from_the_third_click_to_the_fourth() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = EllipseTool::new(true);
        tool.handle(ToolEvent::Click([50.0, 50.0]), &ctx);
        tool.handle(ToolEvent::Click([70.0, 50.0]), &ctx);
        // minor radius 10, the arc starting straight up
        assert!(
            tool.handle(ToolEvent::Click([50.0, 60.0]), &ctx)
                .commit
                .is_empty()
        );
        let out = tool.handle(ToolEvent::Click([30.0, 50.0]), &ctx);
        assert_eq!(out.commit_name, "Partial Ellipse");
        match added(&out.commit)[0] {
            Geometry::EllipticalArc {
                major_radius,
                minor_radius,
                start_angle,
                end_angle,
                ..
            } => {
                assert!((major_radius - 20.0).abs() < 1e-9);
                assert!((minor_radius - 10.0).abs() < 1e-9);
                assert!((start_angle - FRAC_PI_2).abs() < 1e-9, "{start_angle}");
                assert!(
                    (end_angle - std::f64::consts::PI).abs() < 1e-9,
                    "{end_angle}"
                );
            }
            ref other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_minor_radius_past_the_major_turns_the_ellipse() {
        let f = frame([0.0, 0.0], [10.0, 0.0], 30.0).unwrap();
        assert!((f.a - 30.0).abs() < 1e-9 && (f.b - 10.0).abs() < 1e-9);
        assert!((f.angle() - FRAC_PI_2).abs() < 1e-9);
        assert!(frame([0.0, 0.0], [10.0, 0.0], 0.0).is_none());
    }
}
