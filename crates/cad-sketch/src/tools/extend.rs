//! Extend (Extend Entities): point at a curve with ends (a line,
//! an arc, a piece of an ellipse, a spline) near one end and it shows carried
//! on to the first curve that way; click and it is. Or press on an end and
//! drag it on as far as wanted. The tool stays for the next.

use super::{Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, curve_at};
use crate::edit;
use crate::geometry as g;
use cad_protocol::sketch::{GeoId, Geometry, Point2, PointPos, SketchOp};
use cad_words::sketch::tools_extend as words;
use std::f64::consts::TAU;

#[derive(Debug, Default)]
pub struct ExtendTool {
    cursor: Option<Point2>,
    /// The end pressed on and being dragged on.
    drag: Option<(GeoId, PointPos)>,
}

/// Whether the curve extended is construction: what it gains is part of
/// it, and is drawn as it is, whatever new geometry would be.
fn own_flag(ctx: &ToolContext<'_>, geo: GeoId) -> bool {
    ctx.model.geometry(geo).is_some_and(|g| g.construction)
}

/// Curve `geo`'s end `pos` dragged on towards `p`: where it reaches (on
/// its line or circle, beyond that end) and the piece it adds.
fn dragged_to(
    ctx: &ToolContext<'_>,
    geo: GeoId,
    pos: PointPos,
    p: Point2,
) -> Option<(Point2, Geometry)> {
    let me = ctx.model.geometry(geo)?.geometry.clone();
    match me {
        Geometry::Line { start, end } => {
            let t = edit::param(&me, p)?;
            let beyond = if pos == PointPos::End {
                t > 1.0 + 1e-6
            } else {
                t < -1e-6
            };
            let to = edit::point_at(&me, t)?;
            let from = if pos == PointPos::End { end } else { start };
            beyond.then_some((
                to,
                Geometry::Line {
                    start: from,
                    end: to,
                },
            ))
        }
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let a = g::angle(center, p);
            let room = TAU - (end_angle - start_angle);
            let gone = if pos == PointPos::End {
                (a - end_angle).rem_euclid(TAU)
            } else {
                (start_angle - a).rem_euclid(TAU)
            };
            if gone < 1e-6 || gone > room - 1e-6 {
                return None;
            }
            let to = g::add(center, [radius * a.cos(), radius * a.sin()]);
            let added = if pos == PointPos::End {
                Geometry::Arc {
                    center,
                    radius,
                    start_angle: end_angle,
                    end_angle: end_angle + gone,
                }
            } else {
                Geometry::Arc {
                    center,
                    radius,
                    start_angle: start_angle - gone,
                    end_angle: start_angle,
                }
            };
            Some((to, added))
        }
        // a piece of an ellipse goes on round it, a spline as its last span
        // goes on
        Geometry::EllipticalArc { .. }
        | Geometry::BSpline {
            periodic: false, ..
        } => edit::on_past_end(&me, pos, p),
        _ => None,
    }
}

/// The end of a curve under `p`, to drag on.
fn end_at(ctx: &ToolContext<'_>, p: Point2) -> Option<(GeoId, PointPos)> {
    let geo = curve_at(ctx, p)?;
    let me = &ctx.model.geometry(geo)?.geometry;
    if !edit::has_ends(me) {
        return None;
    }
    [PointPos::Start, PointPos::End]
        .into_iter()
        .filter_map(|pos| Some((pos, g::distance(g::point_of(me, pos)?, p))))
        .filter(|(_, d)| *d <= ctx.snap.tolerance * 2.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(pos, _)| (geo, pos))
}

/// What a click at `p` extends, and to where. Its hover too (`takes_at`).
fn reach_at(ctx: &ToolContext<'_>, p: Point2) -> Option<edit::Extension> {
    let geo = curve_at(ctx, p)?;
    edit::extend_near(ctx.model, geo, p)
}

impl ExtendTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn reach(&self, ctx: &ToolContext<'_>) -> Option<edit::Extension> {
        reach_at(ctx, self.cursor?)
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        if let Some((geo, pos)) = self.drag {
            let to = self.cursor.and_then(|p| dragged_to(ctx, geo, pos, p));
            return ToolOutput {
                hint: if to.is_some() {
                    words::RELEASE_TO_EXTEND_IT_TO_THERE.into()
                } else {
                    words::DRAG_ON_BEYOND_THE_END.into()
                },
                preview: to
                    .map(|(to, added)| {
                        vec![
                            Preview::Geometry {
                                geometry: added,
                                construction: own_flag(ctx, geo),
                            },
                            Preview::Vertex(to),
                        ]
                    })
                    .unwrap_or_default(),
                ..Default::default()
            };
        }
        let x = self.reach(ctx);
        ToolOutput {
            hint: match (&x, self.cursor.and_then(|p| curve_at(ctx, p))) {
                (Some(_), _) => words::CLICK_TO_EXTEND_IT_TO_THERE.into(),
                (None, Some(_)) => words::NOTHING_TO_REACH_THAT_WAY_POINT.into(),
                (None, None) => words::POINT_AT_A_CURVE_NEAR_THE.into(),
            },
            preview: x
                .map(|x| {
                    vec![
                        Preview::Geometry {
                            construction: own_flag(ctx, x.geo),
                            geometry: x.added,
                        },
                        Preview::Vertex(x.to),
                    ]
                })
                .unwrap_or_default(),
            ..Default::default()
        }
    }
}

impl SketchTool for ExtendTool {
    fn id(&self) -> &'static str {
        "sketch.extend"
    }

    fn busy(&self) -> bool {
        self.drag.is_some()
    }

    /// The curve a click extends, or the one whose end is dragged on.
    fn takes_at(&self, p: Point2, ctx: &ToolContext<'_>) -> Option<crate::items::SketchItem> {
        let geo = match self.drag {
            Some((geo, _)) => geo,
            None => reach_at(ctx, p)?.geo,
        };
        Some(crate::items::SketchItem::Edge { geo })
    }

    fn strokes(&self) -> bool {
        true
    }

    fn press_drag(&mut self, p: Point2, ctx: &ToolContext<'_>) -> ToolOutput {
        // the end where the press was, dragged on
        if self.drag.is_none() {
            self.drag = self.cursor.and_then(|c| end_at(ctx, c));
        }
        self.cursor = Some(p);
        self.output(ctx)
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.drag = None;
                self.output(ctx)
            }
            ToolEvent::Click(p) if self.drag.is_some() => {
                self.cursor = Some(p);
                let (geo, pos) = self.drag.take().unwrap_or((GeoId(0), PointPos::End));
                let mut out = self.output(ctx);
                if let Some((to, _)) = dragged_to(ctx, geo, pos, p) {
                    out.commit = vec![SketchOp::Extend { geo, to, pos }];
                    out.commit_name = words::EXTEND;
                }
                out
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                let mut out = self.output(ctx);
                if let Some(x) = self.reach(ctx) {
                    out.commit = vec![SketchOp::Extend {
                        geo: x.geo,
                        to: x.to,
                        pos: x.pos,
                    }];
                    out.commit_name = words::EXTEND;
                }
                out
            }
            // Esc lets go of a drag first, as every tool's Esc ends what
            // is under way before it ends the tool.
            ToolEvent::Cancel => {
                let was_busy = self.busy();
                self.drag = None;
                let mut out = self.output(ctx);
                out.done = !was_busy;
                out
            }
            _ => self.output(ctx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::tools::test_support::ctx;
    use cad_protocol::sketch::{GeoId, Geometry, GeometryItem, PointPos, SketchState};

    #[test]
    fn a_line_reaches_the_next_one() {
        let line = |id, a, b| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction: false,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [20.0, -5.0], [20.0, 5.0]),
            ],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = ExtendTool::new();
        let out = t.handle(ToolEvent::Click([9.0, 0.1]), &c);
        assert_eq!(
            out.commit,
            vec![SketchOp::Extend {
                geo: GeoId(0),
                to: [20.0, 0.0],
                pos: PointPos::End
            }]
        );
    }

    /// What a construction line gains is shown as it is, dashed, whatever
    /// the tool would draw new.
    #[test]
    fn a_construction_line_reaching_on_is_shown_as_construction() {
        let line = |id, a, b, construction| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0], true),
                line(1, [20.0, -5.0], [20.0, 5.0], false),
            ],
            ..Default::default()
        });
        let c = ctx(&m);
        let mut t = ExtendTool::new();
        let out = t.handle(ToolEvent::Move([9.0, 0.1]), &c);
        assert!(
            out.preview.contains(&Preview::Geometry {
                geometry: Geometry::Line {
                    start: [10.0, 0.0],
                    end: [20.0, 0.0]
                },
                construction: true,
            }),
            "{:?}",
            out.preview
        );
    }

    #[test]
    fn an_end_dragged_on_extends_to_where_it_is_let_go() {
        use cad_protocol::sketch::{GeometryItem, SketchState};
        let m = crate::model::SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [10.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        let c = crate::tools::test_support::ctx(&m);
        let mut t = ExtendTool::new();
        t.handle(ToolEvent::Move([10.0, 0.1]), &c);
        let out = t.press_drag([17.0, 2.0], &c);
        assert!(t.busy());
        assert!(out.preview.contains(&Preview::Vertex([17.0, 0.0])));
        let out = t.handle(ToolEvent::Click([17.0, 2.0]), &c);
        assert_eq!(
            out.commit,
            vec![SketchOp::Extend {
                geo: GeoId(0),
                to: [17.0, 0.0],
                pos: PointPos::End
            }]
        );
        assert!(!t.busy());
    }

    #[test]
    fn esc_during_a_drag_lets_go_of_it_and_a_second_ends_the_tool() {
        use cad_protocol::sketch::{GeometryItem, SketchState};
        let m = crate::model::SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [10.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        let c = crate::tools::test_support::ctx(&m);
        let mut t = ExtendTool::new();
        t.handle(ToolEvent::Move([10.0, 0.1]), &c);
        t.press_drag([17.0, 2.0], &c);
        let out = t.handle(ToolEvent::Cancel, &c);
        assert!(!out.done, "the first Esc only lets go of the drag");
        assert!(out.commit.is_empty());
        assert!(!t.busy());
        assert!(t.handle(ToolEvent::Cancel, &c).done);
    }
}
