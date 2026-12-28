//! Straight Slot: click the first end's centre, click the
//! second's (its length and direction), then move out and click for its
//! width. Length can be typed at the second step and Width at the third;
//! a typed length holds while the cursor sets the direction and becomes a
//! dimension on its centreline, a typed width the ends' diameter.
//!
//! Commits two arcs and two lines joined end to end and tangent (one
//! relation each, the end-to-end tangent, which also joins them: an edge
//! tangency with a coincident would be redundant), the
//! two arcs equal, and a construction centreline from centre to centre,
//! horizontal or vertical when drawn so; the centres take what they
//! snapped to. The tool stays for the next slot.

use super::{
    Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, hovering,
    relation_badge,
};
use crate::autoconstrain::{self, at, constraint, edge};
use crate::geometry;
use crate::snap::Snap;
use cad_protocol::sketch::{ConstraintKind, Geometry, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_slot as words;
use std::f64::consts::PI;

#[derive(Debug, Default)]
pub struct SlotTool {
    first: Option<Anchor>,
    second: Option<Anchor>,
    cursor: Option<Point2>,
    length: Option<f64>,
    width: Option<f64>,
}

/// A slot's four curves: the arc round the first centre, the line from it
/// to the second's arc, that arc, the line back.
pub fn slot_curves(a: Point2, b: Point2, r: f64) -> Option<[Geometry; 4]> {
    let d = geometry::normalize(geometry::sub(b, a))?;
    let n = geometry::perp(d);
    let up = n[1].atan2(n[0]);
    let off = |p: Point2, s: f64| geometry::add(p, geometry::scale(n, s * r));
    Some([
        Geometry::Arc {
            center: a,
            radius: r,
            start_angle: up,
            end_angle: up + PI,
        },
        Geometry::Line {
            start: off(a, -1.0),
            end: off(b, -1.0),
        },
        Geometry::Arc {
            center: b,
            radius: r,
            start_angle: up + PI,
            end_angle: up + 2.0 * PI,
        },
        Geometry::Line {
            start: off(b, 1.0),
            end: off(a, 1.0),
        },
    ])
}

impl SlotTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn reset(&mut self) {
        *self = Self {
            cursor: self.cursor,
            ..Self::default()
        };
    }

    /// The second centre while it is being placed, and its snap and the
    /// relation (horizontal, vertical) its line would take.
    fn second_at(
        &self,
        a: Point2,
        ctx: &ToolContext<'_>,
    ) -> (Point2, Snap, Option<ConstraintKind>) {
        let cursor = self.cursor.unwrap_or(a);
        let snap = ctx.snapper().snap(cursor, &[a], &[]);
        let mut p = snap.point;
        let mut snap = snap;
        let tol = ctx.snap.tolerance;
        let mut axis = None;
        if !snap.is_relational() && ctx.snap.alignment {
            let (dx, dy) = ((p[0] - a[0]).abs(), (p[1] - a[1]).abs());
            if dy <= tol && dx > dy {
                p = [p[0], a[1]];
                axis = Some(ConstraintKind::Horizontal);
            } else if dx <= tol && dy > dx {
                p = [a[0], p[1]];
                axis = Some(ConstraintKind::Vertical);
            }
            snap = Snap::free(p);
        }
        if let Some(len) = self.length {
            let dir = geometry::normalize(geometry::sub(p, a)).unwrap_or([1.0, 0.0]);
            p = geometry::add(a, geometry::scale(dir, len));
            snap = Snap::free(p);
        }
        (p, snap, axis)
    }

    /// The radius at the third step, from the cursor's distance off the
    /// centreline (or the typed width).
    fn radius(&self, a: Point2, b: Point2) -> f64 {
        if let Some(w) = self.width {
            return w / 2.0;
        }
        let cursor = self.cursor.unwrap_or(b);
        let along = geometry::closest_on_segment(cursor, a, b).0;
        geometry::distance(cursor, along).max(geometry::DEGENERATE)
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(a) = self.first else {
            return hovering(ctx, self.cursor, words::CLICK_THE_FIRST_ENDS_CENTRE);
        };
        let Some(b) = self.second else {
            let (p, snap, axis) = self.second_at(a.point, ctx);
            let mut preview = vec![
                Preview::Geometry {
                    geometry: Geometry::Line {
                        start: a.point,
                        end: p,
                    },
                    construction: true,
                },
                Preview::Vertex(a.point),
                Preview::Vertex(p),
                Preview::Snap(snap),
            ];
            if let Some(kind) = axis.filter(|_| ctx.infer) {
                preview.push(Preview::Relation {
                    kind,
                    at: geometry::midpoint(a.point, p),
                });
            }
            preview.extend(relation_badge(ctx, &snap));
            return ToolOutput {
                preview,
                fields: vec![Field {
                    label: words::LENGTH,
                    kind: FieldKind::Length,
                    value: self
                        .length
                        .unwrap_or_else(|| geometry::distance(a.point, p)),
                    locked: self.length.is_some(),
                    at: geometry::midpoint(a.point, p),
                }],
                hint: words::CLICK_THE_SECOND_ENDS_CENTRE_OR.into(),
                ..Default::default()
            };
        };
        let r = self.radius(a.point, b.point);
        let mut preview: Vec<Preview> = slot_curves(a.point, b.point, r)
            .into_iter()
            .flatten()
            .map(|g| Preview::Geometry {
                geometry: g,
                construction: ctx.construction,
            })
            .collect();
        preview.push(Preview::Geometry {
            geometry: Geometry::Line {
                start: a.point,
                end: b.point,
            },
            construction: true,
        });
        preview.extend([Preview::Vertex(a.point), Preview::Vertex(b.point)]);
        let n = geometry::perp(
            geometry::normalize(geometry::sub(b.point, a.point)).unwrap_or([1.0, 0.0]),
        );
        ToolOutput {
            preview,
            fields: vec![Field {
                label: words::WIDTH,
                kind: FieldKind::Length,
                value: r * 2.0,
                locked: self.width.is_some(),
                at: geometry::add(b.point, geometry::scale(n, r)),
            }],
            hint: words::CLICK_FOR_THE_WIDTH_OR_TYPE.into(),
            ..Default::default()
        }
    }

    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let (Some(a), Some(b)) = (self.first, self.second) else {
            return self.output(ctx);
        };
        let r = self.radius(a.point, b.point);
        let Some(curves) = slot_curves(a.point, b.point, r) else {
            return self.output(ctx);
        };
        if r < 1e-6 {
            let mut out = self.output(ctx);
            out.hint = words::A_SLOT_NEEDS_A_WIDTH_MOVE.into();
            return out;
        }
        let mut commit: Vec<SketchOp> = curves
            .into_iter()
            .map(|geometry| SketchOp::AddGeometry {
                geometry,
                construction: ctx.construction,
            })
            .collect();
        commit.push(SketchOp::AddGeometry {
            geometry: Geometry::Line {
                start: a.point,
                end: b.point,
            },
            construction: true,
        });
        let g = pending_geo;
        // end to end, each a tangent: arc 0 -> line 1 -> arc 2 -> line 3
        for (x, y) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
            commit.push(constraint(
                ConstraintKind::Tangent,
                &[at(g(x), PointPos::End), at(g(y), PointPos::Start)],
                None,
            ));
        }
        commit.push(constraint(
            ConstraintKind::Equal,
            &[edge(g(0)), edge(g(2))],
            None,
        ));
        // the centreline holds the centres
        commit.push(constraint(
            ConstraintKind::Coincident,
            &[at(g(4), PointPos::Start), at(g(0), PointPos::Mid)],
            None,
        ));
        commit.push(constraint(
            ConstraintKind::Coincident,
            &[at(g(4), PointPos::End), at(g(2), PointPos::Mid)],
            None,
        ));
        let d = geometry::sub(b.point, a.point);
        if ctx.infer {
            if d[1].abs() < 1e-9 {
                commit.push(constraint(ConstraintKind::Horizontal, &[edge(g(4))], None));
            } else if d[0].abs() < 1e-9 {
                commit.push(constraint(ConstraintKind::Vertical, &[edge(g(4))], None));
            }
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(g(0), PointPos::Mid),
                &a.snap,
            ));
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(g(2), PointPos::Mid),
                &b.snap,
            ));
        }
        if let Some(len) = self.length {
            commit.push(constraint(
                ConstraintKind::Distance,
                &[edge(g(4))],
                Some(len),
            ));
        }
        if let Some(w) = self.width {
            commit.push(constraint(ConstraintKind::Diameter, &[edge(g(0))], Some(w)));
        }
        self.reset();
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = words::SLOT;
        out
    }
}

impl SketchTool for SlotTool {
    fn id(&self) -> &'static str {
        "sketch.slot"
    }

    fn busy(&self) -> bool {
        self.first.is_some()
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => {
                self.cursor = Some(p);
                self.output(ctx)
            }
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                let Some(a) = self.first else {
                    let snap = ctx.snapper().snap(p, &[], &[]);
                    self.first = Some(Anchor {
                        point: snap.point,
                        snap,
                    });
                    return self.output(ctx);
                };
                if self.second.is_none() {
                    let (point, snap, _) = self.second_at(a.point, ctx);
                    if geometry::distance(a.point, point) < geometry::DEGENERATE {
                        let mut out = self.output(ctx);
                        out.hint = words::A_SLOT_NEEDS_A_LENGTH_CLICK.into();
                        return out;
                    }
                    self.second = Some(Anchor { point, snap });
                    return self.output(ctx);
                }
                self.place(ctx)
            }
            ToolEvent::SetField { index: 0, value } => {
                let value = value.filter(|v| *v > 0.0);
                if self.second.is_some() {
                    self.width = value;
                } else {
                    self.length = value;
                }
                self.output(ctx)
            }
            ToolEvent::SetField { .. } => self.output(ctx),
            ToolEvent::Confirm => match (self.first, self.second) {
                (Some(a), None) if self.length.is_some() => {
                    let (point, snap, _) = self.second_at(a.point, ctx);
                    self.second = Some(Anchor { point, snap });
                    self.output(ctx)
                }
                (Some(_), Some(_)) if self.width.is_some() => self.place(ctx),
                _ => self.output(ctx),
            },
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
    fn three_clicks_make_a_slot_of_tangent_ends() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = SlotTool::new();
        tool.handle(ToolEvent::Click([0.1, 0.1]), &ctx);
        let out = tool.handle(ToolEvent::Move([30.0, 0.3]), &ctx);
        assert_eq!(out.fields[0].label, "Length");
        assert!((out.fields[0].value - 30.0).abs() < 1e-9, "snapped level");
        tool.handle(ToolEvent::Click([30.0, 0.3]), &ctx);
        let out = tool.handle(ToolEvent::Move([15.0, 5.0]), &ctx);
        assert_eq!(out.fields[0].label, "Width");
        assert!((out.fields[0].value - 10.0).abs() < 1e-9);
        let out = tool.handle(ToolEvent::Click([15.0, 5.0]), &ctx);
        assert_eq!(out.commit_name, "Slot");
        let geo = added(&out.commit);
        assert_eq!(geo.len(), 5);
        // the ends of each curve meet the next
        let ends: Vec<(Point2, Point2)> = geo[..4]
            .iter()
            .map(|g| {
                (
                    geometry::point_of(g, PointPos::Start).unwrap(),
                    geometry::point_of(g, PointPos::End).unwrap(),
                )
            })
            .collect();
        for i in 0..4 {
            let (next_start, end) = (ends[(i + 1) % 4].0, ends[i].1);
            assert!(geometry::distance(end, next_start) < 1e-9, "{i}: {ends:?}");
        }
        let k = kinds(&out.commit);
        let count = |x| k.iter().filter(|y| **y == x).count();
        assert_eq!(count(ConstraintKind::Tangent), 4);
        assert_eq!(count(ConstraintKind::Equal), 1);
        assert_eq!(count(ConstraintKind::Horizontal), 1);
        // two centreline ends, the first centre on the origin
        assert_eq!(count(ConstraintKind::Coincident), 3);
        assert!(!tool.busy());
    }

    #[test]
    fn typed_length_and_width_become_dimensions() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = SlotTool::new();
        tool.handle(ToolEvent::Click([10.0, 10.0]), &ctx);
        tool.handle(ToolEvent::Move([10.0, 30.0]), &ctx);
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(40.0),
            },
            &ctx,
        );
        tool.handle(ToolEvent::Confirm, &ctx);
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(8.0),
            },
            &ctx,
        );
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        let geo = added(&out.commit);
        assert_eq!(
            geo[4],
            Geometry::Line {
                start: [10.0, 10.0],
                end: [10.0, 50.0]
            }
        );
        let c = constraints(&out.commit);
        assert!(c.contains(&(
            ConstraintKind::Distance,
            edge(pending_geo(4)),
            None,
            Some(40.0)
        )));
        assert!(c.contains(&(
            ConstraintKind::Diameter,
            edge(pending_geo(0)),
            None,
            Some(8.0)
        )));
        assert!(kinds(&out.commit).contains(&ConstraintKind::Vertical));
    }
}
