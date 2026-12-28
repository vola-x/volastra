//! Insert Control Point: on a curve shown by its control
//! points, a click on a leg of the control polygon adds a control point
//! there, or a click on the curve one where the curve is; the curve keeps
//! its shape (a knot inserted, [`Nurbs::insert_knot`]), the control points
//! about the click giving way to one more on the legs between them. The
//! control polygon shows dashed as it will be, its new points lit, before
//! the click. The tool stays for the next.

use super::{Preview, SketchTool, ToolContext, ToolEvent, ToolOutput};
use crate::control_points;
use crate::geometry;
use crate::spline::Nurbs;
use cad_protocol::sketch::{GeoId, Geometry, Point2};
use cad_words::sketch::tools_control_point as words;

#[derive(Debug, Default)]
pub struct InsertControlPointTool {
    cursor: Option<Point2>,
}

/// Where a click at `p` adds a control point: the curve, it with the point
/// added, and where the new point is.
pub fn target(ctx: &ToolContext<'_>, p: Point2) -> Option<(GeoId, Nurbs, Nurbs)> {
    let (curve, old, u) = at(ctx, p)?;
    let new = old.insert_knot(u)?;
    Some((curve, old, new))
}

/// The curve a click at `p` adds a control point to, as it is seen, and its
/// parameter there: a 3D sketch's curve takes it at the same parameter where
/// it is in space (`control_points::reshape_in_space`).
fn at(ctx: &ToolContext<'_>, p: Point2) -> Option<(GeoId, Nurbs, f64)> {
    let mut best: Option<(f64, GeoId, Nurbs, f64)> = None;
    for (curve, _) in ctx.model.control_points() {
        let Some(nurbs) = ctx
            .model
            .geometry(curve)
            .and_then(|g| Nurbs::of(&g.geometry))
        else {
            continue;
        };
        // a leg of the control polygon: the new point lands on it
        for leg in 1..nurbs.poles.len() {
            let (a, b) = (nurbs.poles[leg - 1], nurbs.poles[leg]);
            let (q, t) = geometry::closest_on_segment(p, a, b);
            let d = geometry::distance(p, q);
            if d <= ctx.snap.tolerance
                && t > 0.0
                && t < 1.0
                && best.as_ref().is_none_or(|b| d < b.0)
                && let Some(u) = nurbs.leg_parameter(leg, t)
            {
                best = Some((d, curve, nurbs.clone(), u));
            }
        }
        // the curve itself
        let (u, d) = nurbs.closest(p);
        if d <= ctx.snap.tolerance && best.as_ref().is_none_or(|b| d < b.0) {
            best = Some((d, curve, nurbs.clone(), u));
        }
    }
    let (_, curve, old, u) = best?;
    // a parameter where no control point can go (a knot already as many
    // times as the degree, an end) is no target
    old.insert_knot(u)?;
    Some((curve, old, u))
}

impl InsertControlPointTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        if ctx.model.control_points().is_empty() {
            return ToolOutput {
                hint: words::NO_CURVE_SHOWS_ITS_CONTROL_POINTS.into(),
                ..Default::default()
            };
        }
        let mut preview = vec![];
        if let Some(p) = self.cursor
            && let Some((_, old, new)) = target(ctx, p)
        {
            preview.extend(new.poles.windows(2).map(|w| Preview::Geometry {
                geometry: Geometry::Line {
                    start: w[0],
                    end: w[1],
                },
                construction: true,
            }));
            preview.extend(
                new.poles
                    .iter()
                    .filter(|q| !old.poles.contains(q))
                    .map(|q| Preview::Vertex(*q)),
            );
        }
        ToolOutput {
            preview,
            hint: words::CLICK_THE_CONTROL_POLYGON_OR_THE.into(),
            ..Default::default()
        }
    }
}

impl SketchTool for InsertControlPointTool {
    fn id(&self) -> &'static str {
        "sketch.insert_control_point"
    }

    fn busy(&self) -> bool {
        false
    }

    /// The curve a click adds a control point to.
    fn takes_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<crate::items::SketchItem> {
        target(ctx, p).map(|(geo, _, _)| crate::items::SketchItem::Edge { geo })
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
                let made = match ctx.space {
                    // a 3D sketch's curve: the point goes in where the curve
                    // is in space, its shape kept exactly
                    Some(space) => at(ctx, p).and_then(|(curve, _, u)| {
                        control_points::reshape_in_space(space.truth, curve, |c| c.insert_knot(u))
                            .map(|(state, _, _)| control_points::restore_in_space(state))
                    }),
                    None => target(ctx, p).and_then(|(curve, _, new)| {
                        control_points::reshape(&ctx.model.state, curve, &new)
                            .map(control_points::restore)
                    }),
                };
                if let Some(op) = made {
                    out.commit = vec![op];
                    out.commit_name = words::INSERT_CONTROL_POINT;
                    out.preview.clear();
                }
                out
            }
            ToolEvent::SetField { .. } | ToolEvent::Confirm | ToolEvent::Finish => self.output(ctx),
            ToolEvent::Cancel => ToolOutput {
                done: true,
                ..Default::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::spline::by_poles;
    use crate::tools::test_support::ctx;
    use cad_protocol::sketch::{
        Constraint, ConstraintId, ConstraintKind, GeoRef, GeometryItem, PointPos, SketchOp,
        SketchState,
    };

    fn shown(poles: &[Point2]) -> SketchModel {
        let mut s = SketchState::default();
        s.geometry.push(GeometryItem {
            id: GeoId(0),
            geometry: by_poles(poles).unwrap(),
            construction: false,
        });
        for (k, p) in poles.iter().enumerate() {
            s.geometry.push(GeometryItem {
                id: GeoId(k as i32 + 1),
                geometry: Geometry::Circle {
                    center: *p,
                    radius: 1.0,
                },
                construction: true,
            });
            s.constraints.push(Constraint {
                id: ConstraintId(k as u32),
                kind: ConstraintKind::InternalAlignment,
                first: GeoRef {
                    geo: GeoId(k as i32 + 1),
                    pos: PointPos::Mid,
                },
                second: Some(GeoRef {
                    geo: GeoId(0),
                    pos: PointPos::None,
                }),
                third: None,
                value: None,
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            });
        }
        SketchModel::new(s)
    }

    #[test]
    fn a_click_on_a_leg_adds_a_control_point_there_and_the_tool_stays() {
        let poles = [[0.0, 0.0], [10.0, 20.0], [30.0, 20.0], [40.0, 0.0]];
        let model = shown(&poles);
        let ctx = ctx(&model);
        let mut tool = InsertControlPointTool::new();
        let on_leg = [20.0, 20.0];
        let out = tool.handle(ToolEvent::Move(on_leg), &ctx);
        assert!(
            out.preview.contains(&Preview::Vertex(on_leg)),
            "the new point shows where it goes: {:?}",
            out.preview
        );
        let out = tool.handle(ToolEvent::Click(on_leg), &ctx);
        assert_eq!(out.commit_name, "Insert Control Point");
        let [SketchOp::Restore { geometry, .. }] = out.commit.as_slice() else {
            panic!("{:?}", out.commit)
        };
        let Geometry::BSpline { poles: new, .. } = &geometry[0].geometry else {
            panic!()
        };
        assert_eq!(new.len(), 5);
        assert!(new.contains(&on_leg));
        assert!(!out.done);
        assert!(
            tool.handle(ToolEvent::Click([100.0, 100.0]), &ctx)
                .commit
                .is_empty(),
            "nothing there"
        );
        assert!(tool.handle(ToolEvent::Cancel, &ctx).done);
    }

    #[test]
    fn without_control_points_shown_it_says_so() {
        let model = SketchModel::default();
        let out = InsertControlPointTool::new().handle(ToolEvent::Move([0.0, 0.0]), &ctx(&model));
        assert!(out.hint.contains("Show Control Points"));
    }
}
