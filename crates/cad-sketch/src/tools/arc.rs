//! 3 Point Arc, in the usual order: click the start, click the end, then
//! a point the arc passes through, which sets its size and which way it
//! bulges. Radius can be typed at the third step; a typed radius holds
//! while the cursor picks the side (and the short or the long way round)
//! and becomes a Radius dimension.
//!
//! The ends take whatever they snapped to; a third point that snapped to
//! an existing point puts that point on the arc. An end on a curve's end, the
//! third point near where the arc would leave that curve smoothly, snaps to
//! leave it tangent and is held so, the tangent taking the place of the
//! coincident there. Three points in line make
//! no arc: the tool says so and waits for a third point off the line. The
//! protocol's arcs run counter-clockwise, so an arc clicked clockwise is
//! sent from the second click to the first, and its relations follow.

use super::{
    Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, hovering,
    relation_badge,
};
use crate::autoconstrain::{self, at, constraint, edge};
use crate::geometry;
use crate::snap::Snap;
use cad_protocol::sketch::{ConstraintKind, Geometry, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_arc as words;

#[derive(Debug, Default)]
pub struct ArcTool {
    start: Option<Anchor>,
    end: Option<Anchor>,
    cursor: Option<Point2>,
    radius: Option<f64>,
}

/// The third step: the arc (if the points make one), whether it runs from
/// the end click to the start click, and where the cursor snapped.
struct Bulge {
    arc: Option<(Geometry, bool)>,
    snap: Snap,
    /// Which click's end it leaves tangent (the first's, else the second's),
    /// and the curve's end it leaves.
    tangent: Option<(bool, cad_protocol::sketch::GeoRef)>,
}

/// The arc from `s` to `e` that leaves `s` along the line of `dir`, as
/// [`geometry::arc_through`] gives it. `None` where `e` lies on that line.
fn arc_leaving(s: Point2, e: Point2, dir: Point2) -> Option<(Geometry, bool, Point2)> {
    let n = geometry::perp(dir);
    let chord = geometry::sub(e, s);
    let h = geometry::dot(chord, n);
    if h.abs() < 1e-9 {
        return None;
    }
    let r = geometry::dot(chord, chord) / (2.0 * h);
    let centre = geometry::add(s, geometry::scale(n, r));
    // the short way from one to the other: through the chord's middle on out
    let mid = geometry::midpoint(s, e);
    let out = geometry::normalize(geometry::sub(mid, centre)).unwrap_or(geometry::scale(n, -1.0));
    let through = geometry::add(centre, geometry::scale(out, r.abs()));
    let (arc, reversed) = geometry::arc_through(s, e, through)?;
    Some((arc, reversed, through))
}

impl ArcTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn reset(&mut self) {
        *self = Self {
            cursor: self.cursor,
            ..Self::default()
        };
    }

    fn bulge(&self, s: Point2, e: Point2, ctx: &ToolContext<'_>) -> Bulge {
        let cursor = self.cursor.unwrap_or(e);
        if let Some(r) = self.radius {
            return Bulge {
                arc: geometry::arc_with_radius(s, e, r, cursor),
                snap: Snap::free(cursor),
                tangent: None,
            };
        }
        let snap = ctx.snapper().snap(cursor, &[s, e], &[]);
        if ctx.infer && !snap.is_relational() {
            let (a, b) = (self.start, self.end);
            let leaving = |at: Option<Anchor>, other: Point2, first: bool| {
                let (r, dir) = super::curve_end(ctx, &at?.snap)?;
                let from = at?.point;
                let (arc, reversed, through) = arc_leaving(from, other, dir)?;
                // near that arc's bulge, by the point clicked through
                let near = geometry::distance_to_curve(cursor, &arc) <= 2.0 * ctx.snap.tolerance;
                let _ = through;
                near.then_some((arc, reversed, first, r))
            };
            if let Some((arc, reversed, first, r)) =
                leaving(a, e, true).or_else(|| leaving(b, s, false))
            {
                // made from the end it leaves, so the order swaps for the second
                let reversed = if first { reversed } else { !reversed };
                return Bulge {
                    arc: Some((arc, reversed)),
                    snap: Snap::free(cursor),
                    tangent: Some((first, r)),
                };
            }
        }
        Bulge {
            arc: geometry::arc_through(s, e, snap.point),
            snap,
            tangent: None,
        }
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(s) = self.start else {
            return hovering(ctx, self.cursor, words::CLICK_THE_START_POINT);
        };
        let Some(e) = self.end else {
            let snap = ctx
                .snapper()
                .snap(self.cursor.unwrap_or(s.point), &[s.point], &[]);
            let mut preview = vec![
                Preview::Geometry {
                    geometry: Geometry::Line {
                        start: s.point,
                        end: snap.point,
                    },
                    construction: true,
                },
                Preview::Vertex(s.point),
                Preview::Vertex(snap.point),
                Preview::Snap(snap),
            ];
            preview.extend(relation_badge(ctx, &snap));
            return ToolOutput {
                preview,
                hint: words::CLICK_THE_END_POINT.into(),
                ..Default::default()
            };
        };
        let b = self.bulge(s.point, e.point, ctx);
        let mut preview = vec![];
        let (radius, label_at, hint) = match &b.arc {
            Some((
                arc @ Geometry::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                },
                _,
            )) => {
                preview.push(Preview::Geometry {
                    geometry: arc.clone(),
                    construction: ctx.construction,
                });
                let mid = (start_angle + end_angle) / 2.0;
                let top = geometry::add(*center, [radius * mid.cos(), radius * mid.sin()]);
                (*radius, top, words::CLICK_A_POINT_ON_THE_ARC)
            }
            _ => {
                preview.push(Preview::Geometry {
                    geometry: Geometry::Line {
                        start: s.point,
                        end: e.point,
                    },
                    construction: true,
                });
                (
                    geometry::distance(s.point, e.point) / 2.0,
                    geometry::midpoint(s.point, e.point),
                    words::MOVE_OFF_THE_LINE_BETWEEN_THE,
                )
            }
        };
        preview.extend([
            Preview::Vertex(s.point),
            Preview::Vertex(e.point),
            Preview::Snap(b.snap),
        ]);
        if autoconstrain::snapped_point(ctx.model, &b.snap).is_some() {
            preview.extend(relation_badge(ctx, &b.snap));
        }
        if let Some((first, _)) = b.tangent {
            preview.push(Preview::Relation {
                kind: ConstraintKind::Tangent,
                at: if first { s.point } else { e.point },
            });
        }
        ToolOutput {
            preview,
            fields: vec![Field {
                label: words::RADIUS,
                kind: FieldKind::Length,
                value: self.radius.unwrap_or(radius),
                locked: self.radius.is_some(),
                at: label_at,
            }],
            hint: hint.into(),
            ..Default::default()
        }
    }

    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let (Some(s), Some(e)) = (self.start, self.end) else {
            return self.output(ctx);
        };
        let b = self.bulge(s.point, e.point, ctx);
        let Some((arc, reversed)) = b.arc else {
            let mut out = self.output(ctx);
            out.hint = words::THE_THREE_POINTS_ARE_IN_LINE.into();
            return out;
        };
        let new = pending_geo(0);
        let mut commit = vec![SketchOp::AddGeometry {
            geometry: arc,
            construction: ctx.construction,
        }];
        let (first, second) = if reversed {
            (PointPos::End, PointPos::Start)
        } else {
            (PointPos::Start, PointPos::End)
        };
        if ctx.infer {
            // left tangent: the tangent holds it there
            match b.tangent {
                Some((true, r)) => commit.push(constraint(
                    ConstraintKind::Tangent,
                    &[r, at(new, first)],
                    None,
                )),
                _ => commit.extend(autoconstrain::for_point(ctx.model, at(new, first), &s.snap)),
            }
            match b.tangent {
                Some((false, r)) => commit.push(constraint(
                    ConstraintKind::Tangent,
                    &[r, at(new, second)],
                    None,
                )),
                _ => commit.extend(autoconstrain::for_point(
                    ctx.model,
                    at(new, second),
                    &e.snap,
                )),
            }
            commit.extend(autoconstrain::through_point(ctx.model, new, &b.snap));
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

impl SketchTool for ArcTool {
    fn id(&self) -> &'static str {
        "sketch.arc_three_point"
    }

    fn remap(&mut self, to: &dyn Fn(Point2) -> Point2) {
        for a in [&mut self.start, &mut self.end].into_iter().flatten() {
            a.remap(to);
        }
        self.cursor = self.cursor.map(to);
    }

    fn busy(&self) -> bool {
        self.start.is_some()
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                match (self.start, self.end) {
                    (None, _) => {
                        let snap = ctx.snapper().snap(p, &[], &[]);
                        self.start = Some(Anchor {
                            point: snap.point,
                            snap,
                        });
                        self.output(ctx)
                    }
                    (Some(s), None) => {
                        let snap = ctx.snapper().snap(p, &[s.point], &[]);
                        if geometry::distance(s.point, snap.point) < geometry::DEGENERATE {
                            let mut out = self.output(ctx);
                            out.hint = words::AN_ARC_NEEDS_TWO_DIFFERENT_ENDS.into();
                            return out;
                        }
                        self.end = Some(Anchor {
                            point: snap.point,
                            snap,
                        });
                        self.output(ctx)
                    }
                    (Some(_), Some(_)) => self.place(ctx),
                }
            }
            ToolEvent::SetField { index: 0, value } if self.end.is_some() => {
                self.radius = value.filter(|v| *v > 0.0);
                self.output(ctx)
            }
            ToolEvent::SetField { .. } => self.output(ctx),
            ToolEvent::Confirm => {
                if self.end.is_some() && self.radius.is_some() {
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

    fn arc_of(ops: &[SketchOp]) -> Geometry {
        match added(ops).as_slice() {
            [g @ Geometry::Arc { .. }] => g.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn ends(g: &Geometry) -> (Point2, Point2) {
        (
            geometry::point_of(g, PointPos::Start).unwrap(),
            geometry::point_of(g, PointPos::End).unwrap(),
        )
    }

    fn near(a: Point2, b: Point2) -> bool {
        geometry::distance(a, b) < 1e-9
    }

    /// A line from (-30, 0) to (-30, 20).
    fn with_line() -> SketchModel {
        SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [-30.0, 0.0],
                    end: [-30.0, 20.0],
                },
                construction: false,
            }],
            ..Default::default()
        })
    }

    #[test]
    fn start_end_then_a_point_on_the_arc() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = ArcTool::new();
        tool.handle(ToolEvent::Click([10.0, 5.0]), &ctx);
        let out = tool.handle(ToolEvent::Move([-10.0, 5.0]), &ctx);
        assert!(out.fields.is_empty(), "no radius before there are two ends");
        assert!(out.preview.iter().any(|p| matches!(
            p,
            Preview::Geometry {
                geometry: Geometry::Line { .. },
                construction: true
            }
        )));
        tool.handle(ToolEvent::Click([-10.0, 5.0]), &ctx);
        let out = tool.handle(ToolEvent::Move([0.0, 15.0]), &ctx);
        assert_eq!(out.fields[0].label, "Radius");
        assert!((out.fields[0].value - 10.0).abs() < 1e-9);
        let out = tool.handle(ToolEvent::Click([0.0, 15.0]), &ctx);
        assert_eq!(out.commit_name, "Arc");
        let arc = arc_of(&out.commit);
        let Geometry::Arc { center, radius, .. } = arc else {
            unreachable!()
        };
        assert!(near(center, [0.0, 5.0]) && (radius - 10.0).abs() < 1e-9);
        // counter-clockwise from the first click over the top
        let (s, e) = ends(&arc);
        assert!(near(s, [10.0, 5.0]) && near(e, [-10.0, 5.0]));
        assert!(kinds(&out.commit).is_empty(), "free in space");
        assert!(!tool.busy() && !out.done, "ready for the next arc");
    }

    #[test]
    fn a_clockwise_arc_keeps_its_relations_on_the_right_ends() {
        // From the origin to the line's top end, bulging down and left:
        // clockwise, so the protocol's start is the second click.
        let model = with_line();
        let ctx = ctx(&model);
        let mut tool = ArcTool::new();
        tool.handle(ToolEvent::Click([0.1, 0.2]), &ctx);
        tool.handle(ToolEvent::Click([-29.8, 19.9]), &ctx);
        let out = tool.handle(ToolEvent::Click([-20.0, 5.0]), &ctx);
        let arc = arc_of(&out.commit);
        let (s, e) = ends(&arc);
        assert!(near(s, [-30.0, 20.0]) && near(e, [0.0, 0.0]), "{s:?} {e:?}");
        let new = pending_geo(0);
        assert_eq!(
            constraints(&out.commit),
            [
                (
                    ConstraintKind::Coincident,
                    at(new, PointPos::End),
                    Some(autoconstrain::origin()),
                    None
                ),
                (
                    ConstraintKind::Coincident,
                    at(new, PointPos::Start),
                    Some(at(GeoId(0), PointPos::End)),
                    None
                ),
            ]
        );
    }

    #[test]
    fn a_third_point_on_an_existing_point_holds_it_on_the_arc() {
        let model = with_line();
        let ctx = ctx(&model);
        let mut tool = ArcTool::new();
        tool.handle(ToolEvent::Click([-40.0, 10.0]), &ctx);
        tool.handle(ToolEvent::Click([-20.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Move([-30.2, 0.1]), &ctx);
        assert!(out.preview.iter().any(|p| matches!(
            p,
            Preview::Relation {
                kind: ConstraintKind::Coincident,
                ..
            }
        )));
        let out = tool.handle(ToolEvent::Click([-30.2, 0.1]), &ctx);
        let arc = arc_of(&out.commit);
        assert!(geometry::distance_to_curve([-30.0, 0.0], &arc) < 1e-9);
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
    fn a_typed_radius_holds_and_the_cursor_picks_the_side() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = ArcTool::new();
        tool.handle(ToolEvent::Click([20.0, 20.0]), &ctx);
        let out = tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(9.0),
            },
            &ctx,
        );
        assert!(out.fields.is_empty(), "nothing to type before the end");
        tool.handle(ToolEvent::Click([32.0, 20.0]), &ctx);
        tool.handle(ToolEvent::Move([26.0, 17.0]), &ctx);
        let out = tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(10.0),
            },
            &ctx,
        );
        assert!(out.fields[0].locked && out.fields[0].value == 10.0);
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        let arc = arc_of(&out.commit);
        let Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } = arc
        else {
            unreachable!()
        };
        assert_eq!(radius, 10.0);
        assert!(center[1] > 20.0, "bulges down, centre above: {center:?}");
        assert!(
            end_angle - start_angle < std::f64::consts::PI,
            "the short way"
        );
        assert_eq!(
            constraints(&out.commit),
            [(
                ConstraintKind::Radius,
                edge(pending_geo(0)),
                None,
                Some(10.0)
            )]
        );
    }

    #[test]
    fn three_points_in_line_wait_for_a_better_third() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = ArcTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        assert!(out.hint.contains("two different ends"));
        tool.handle(ToolEvent::Click([30.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Click([20.0, 10.0]), &ctx);
        assert!(out.commit.is_empty());
        assert!(out.hint.contains("in a straight line"), "{}", out.hint);
        assert!(tool.busy(), "still on the third point");
        let out = tool.handle(ToolEvent::Click([20.0, 14.0]), &ctx);
        assert_eq!(out.commit_name, "Arc");
    }

    #[test]
    fn right_click_and_escape_end_the_arc_then_escape_leaves() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = ArcTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        tool.handle(ToolEvent::Click([20.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Finish, &ctx);
        assert!(out.commit.is_empty() && !out.done && !tool.busy());
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        let out = tool.handle(ToolEvent::Cancel, &ctx);
        assert!(!out.done && !tool.busy());
        assert!(tool.handle(ToolEvent::Cancel, &ctx).done);
    }

    #[test]
    fn construction_arcs_and_suppressed_inference() {
        let model = SketchModel::default();
        let mut c = ctx(&model);
        c.construction = true;
        c.infer = false;
        c.snap = crate::snap::SnapSettings::none(0.5);
        let mut tool = ArcTool::new();
        tool.handle(ToolEvent::Click([0.1, 0.0]), &c);
        tool.handle(ToolEvent::Click([10.0, 0.0]), &c);
        let out = tool.handle(ToolEvent::Click([5.0, 3.0]), &c);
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
