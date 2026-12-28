//! Polygon: click the centre, click a vertex. Its vertices
//! lie on a construction circle (an inscribed circle), its sides
//! are equal, so it stays regular as it is dragged or dimensioned, with
//! four freedoms left: where, how big, which way round. Radius, Sides and
//! Angle (the first vertex's, from the sketch's x axis) can be typed after
//! the centre, Tab moving between them; a typed radius becomes the
//! circle's Radius dimension. Sides stay for the next polygon (six to
//! start).
//!
//! The centre takes what it snapped to; the clicked vertex too, and one level
//! with the centre or upright from it, clicked or typed, stays so as a line
//! drawn that way does: without it a hexagon placed square was
//! still free to turn.

use super::{
    Anchor, Field, FieldKind, Preview, SketchTool, ToolContext, ToolEvent, ToolOutput, hovering,
    relation_badge,
};
use crate::autoconstrain::{self, at, constraint, edge};
use crate::geometry;
use crate::snap::Snap;
use cad_protocol::sketch::{ConstraintKind, Geometry, Point2, PointPos, SketchOp, pending_geo};
use cad_words::sketch::tools_polygon as words;
use std::f64::consts::TAU;

pub const DEFAULT_SIDES: usize = 6;
pub const MAX_SIDES: usize = 64;

#[derive(Debug)]
pub struct PolygonTool {
    center: Option<Anchor>,
    cursor: Option<Point2>,
    radius: Option<f64>,
    /// Degrees.
    angle: Option<f64>,
    sides: usize,
}

impl Default for PolygonTool {
    fn default() -> Self {
        Self {
            center: None,
            cursor: None,
            radius: None,
            angle: None,
            sides: DEFAULT_SIDES,
        }
    }
}

/// The vertices of a regular polygon: `n` round `c` at `r`, the first at
/// angle `a` (radians), counter-clockwise.
pub fn vertices(c: Point2, r: f64, a: f64, n: usize) -> Vec<Point2> {
    (0..n)
        .map(|k| {
            let t = a + TAU * k as f64 / n as f64;
            geometry::add(c, [r * t.cos(), r * t.sin()])
        })
        .collect()
}

impl PolygonTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn reset(&mut self) {
        *self = Self {
            cursor: self.cursor,
            sides: self.sides,
            ..Self::default()
        };
    }

    /// Radius, first vertex angle (radians), the vertex and its snap.
    fn shape(&self, c: Point2, ctx: &ToolContext<'_>) -> (f64, f64, Point2, Snap) {
        let cursor = self.cursor.unwrap_or(c);
        let snap = if self.radius.is_some() && self.angle.is_some() {
            Snap::free(cursor)
        } else {
            ctx.snapper().snap(cursor, &[c], &[])
        };
        let r = self
            .radius
            .unwrap_or_else(|| geometry::distance(c, snap.point));
        let a = match self.angle {
            Some(deg) => deg.to_radians(),
            None => geometry::angle(c, snap.point),
        };
        let p = geometry::add(c, [r * a.cos(), r * a.sin()]);
        let snap = if geometry::distance(p, snap.point) < 1e-9 {
            snap
        } else {
            Snap::free(p)
        };
        (r, a, p, snap)
    }

    /// The relation that keeps the first vertex, at angle `a` (radians), level
    /// with the centre or upright from it, where that is where it is.
    fn axis(&self, a: f64, ctx: &ToolContext<'_>) -> Option<ConstraintKind> {
        if !ctx.infer || !(ctx.snap.alignment || self.angle.is_some()) {
            return None;
        }
        let (sin, cos) = a.sin_cos();
        if sin.abs() < 1e-9 {
            Some(ConstraintKind::Horizontal)
        } else if cos.abs() < 1e-9 {
            Some(ConstraintKind::Vertical)
        } else {
            None
        }
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(c) = self.center else {
            return hovering(ctx, self.cursor, words::CLICK_THE_CENTRE);
        };
        let (r, a, p, snap) = self.shape(c.point, ctx);
        let mut preview = vec![];
        if r > geometry::DEGENERATE {
            let v = vertices(c.point, r, a, self.sides);
            for k in 0..v.len() {
                preview.push(Preview::Geometry {
                    geometry: Geometry::Line {
                        start: v[k],
                        end: v[(k + 1) % v.len()],
                    },
                    construction: ctx.construction,
                });
            }
            preview.push(Preview::Geometry {
                geometry: Geometry::Circle {
                    center: c.point,
                    radius: r,
                },
                construction: true,
            });
            preview.extend(v.iter().map(|q| Preview::Vertex(*q)));
        }
        preview.extend([Preview::Vertex(c.point), Preview::Snap(snap)]);
        if autoconstrain::snapped_point(ctx.model, &snap).is_some() {
            preview.extend(relation_badge(ctx, &snap));
        } else if let Some(kind) = self.axis(a, ctx).filter(|_| r > geometry::DEGENERATE) {
            preview.push(Preview::Relation { kind, at: p });
        }
        let deg = a.to_degrees().rem_euclid(360.0);
        ToolOutput {
            preview,
            fields: vec![
                Field {
                    label: words::RADIUS,
                    kind: FieldKind::Length,
                    value: r,
                    locked: self.radius.is_some(),
                    at: geometry::midpoint(c.point, p),
                },
                Field {
                    label: words::SIDES,
                    kind: FieldKind::Count,
                    value: self.sides as f64,
                    locked: false,
                    at: c.point,
                },
                Field {
                    label: words::ANGLE,
                    kind: FieldKind::Angle,
                    value: self.angle.unwrap_or(deg),
                    locked: self.angle.is_some(),
                    at: p,
                },
            ],
            hint: words::sides_sides_click_a_vertex_or(self.sides),
            ..Default::default()
        }
    }

    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(c) = self.center else {
            return self.output(ctx);
        };
        let (r, a, _, snap) = self.shape(c.point, ctx);
        if r < geometry::DEGENERATE {
            let mut out = self.output(ctx);
            out.hint = words::A_POLYGON_NEEDS_A_SIZE_CLICK.into();
            return out;
        }
        let n = self.sides;
        let v = vertices(c.point, r, a, n);
        let mut commit: Vec<SketchOp> = (0..n)
            .map(|k| SketchOp::AddGeometry {
                geometry: Geometry::Line {
                    start: v[k],
                    end: v[(k + 1) % n],
                },
                construction: ctx.construction,
            })
            .collect();
        commit.push(SketchOp::AddGeometry {
            geometry: Geometry::Circle {
                center: c.point,
                radius: r,
            },
            construction: true,
        });
        let g = pending_geo;
        let circle = g(n);
        for k in 0..n {
            commit.push(constraint(
                ConstraintKind::Coincident,
                &[at(g(k), PointPos::End), at(g((k + 1) % n), PointPos::Start)],
                None,
            ));
        }
        for k in 0..n {
            commit.push(constraint(
                ConstraintKind::PointOnCurve,
                &[at(g(k), PointPos::Start), edge(circle)],
                None,
            ));
        }
        // each side equal to the one before: a glyph on each, not all on one
        for k in 1..n {
            commit.push(constraint(
                ConstraintKind::Equal,
                &[edge(g(k - 1)), edge(g(k))],
                None,
            ));
        }
        if ctx.infer {
            commit.extend(autoconstrain::for_point(
                ctx.model,
                at(circle, PointPos::Mid),
                &c.snap,
            ));
            if self.radius.is_none() || self.angle.is_none() {
                commit.extend(autoconstrain::for_point(
                    ctx.model,
                    at(g(0), PointPos::Start),
                    &snap,
                ));
            }
            if let Some(kind) = self.axis(a, ctx) {
                let ends = [at(circle, PointPos::Mid), at(g(0), PointPos::Start)];
                commit.push(constraint(kind, &ends, None));
            }
        }
        if let Some(r) = self.radius {
            commit.push(constraint(ConstraintKind::Radius, &[edge(circle)], Some(r)));
        }
        self.reset();
        let mut out = self.output(ctx);
        out.commit = commit;
        out.commit_name = words::POLYGON;
        out
    }
}

impl SketchTool for PolygonTool {
    fn id(&self) -> &'static str {
        "sketch.polygon"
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
                match index {
                    0 => self.radius = value.filter(|v| *v > 0.0),
                    1 => {
                        if let Some(n) = value {
                            self.sides = (n.round() as usize).clamp(3, MAX_SIDES);
                        }
                    }
                    2 => self.angle = value,
                    _ => {}
                }
                self.output(ctx)
            }
            ToolEvent::Confirm => {
                if self.center.is_some() && self.radius.is_some() {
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
    fn a_hexagon_round_the_origin() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = PolygonTool::new();
        tool.handle(ToolEvent::Click([0.1, -0.1]), &ctx);
        let out = tool.handle(ToolEvent::Move([20.0, 0.0]), &ctx);
        assert_eq!(
            out.fields.iter().map(|f| f.label).collect::<Vec<_>>(),
            ["Radius", "Sides", "Angle"]
        );
        let out = tool.handle(ToolEvent::Click([20.0, 0.0]), &ctx);
        assert_eq!(out.commit_name, "Polygon");
        let geo = added(&out.commit);
        assert_eq!(geo.len(), 7, "six sides and the circle");
        assert_eq!(
            geo[6],
            Geometry::Circle {
                center: [0.0, 0.0],
                radius: 20.0
            }
        );
        let k = kinds(&out.commit);
        let count = |x| k.iter().filter(|y| **y == x).count();
        assert_eq!(
            count(ConstraintKind::Coincident),
            6 + 1,
            "sides and the origin"
        );
        assert_eq!(count(ConstraintKind::PointOnCurve), 6);
        assert_eq!(count(ConstraintKind::Equal), 5);
        assert!(!tool.busy());
    }

    /// A hexagon placed square was free to turn.
    #[test]
    fn a_vertex_level_with_the_centre_or_upright_stays_so() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let held = |to: Point2, typed: Option<f64>| {
            let mut tool = PolygonTool::new();
            tool.handle(ToolEvent::Click([30.0, 30.0]), &ctx);
            tool.handle(ToolEvent::Move(to), &ctx);
            if typed.is_some() {
                let field = ToolEvent::SetField {
                    index: 2,
                    value: typed,
                };
                tool.handle(field, &ctx);
            }
            let shown = tool.output(&ctx).preview;
            let shown = shown.iter().find_map(|p| match p {
                Preview::Relation { kind, .. } => Some(*kind),
                _ => None,
            });
            let out = tool.handle(ToolEvent::Click(to), &ctx);
            let kept = constraints(&out.commit).into_iter().find(|(kind, ..)| {
                matches!(kind, ConstraintKind::Horizontal | ConstraintKind::Vertical)
            });
            assert_eq!(shown, kept.map(|k| k.0), "the badge says what is kept");
            kept.map(|(kind, first, second, _)| (kind, first, second))
        };
        let ends = (
            at(pending_geo(6), PointPos::Mid),
            Some(at(pending_geo(0), PointPos::Start)),
        );
        let level = Some((ConstraintKind::Horizontal, ends.0, ends.1));
        let upright = Some((ConstraintKind::Vertical, ends.0, ends.1));
        assert_eq!(held([50.0, 30.0], None), level);
        assert_eq!(held([30.0, 10.0], None), upright);
        assert_eq!(held([47.0, 41.0], None), None);
        assert_eq!(held([47.0, 41.0], Some(90.0)), upright);
        assert_eq!(held([47.0, 41.0], Some(30.0)), None);
    }

    #[test]
    fn typed_sides_stay_and_a_typed_radius_is_a_dimension() {
        let model = SketchModel::default();
        let ctx = ctx(&model);
        let mut tool = PolygonTool::new();
        tool.handle(ToolEvent::Click([30.0, 30.0]), &ctx);
        tool.handle(ToolEvent::Move([40.0, 30.0]), &ctx);
        tool.handle(
            ToolEvent::SetField {
                index: 1,
                value: Some(8.0),
            },
            &ctx,
        );
        tool.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(12.0),
            },
            &ctx,
        );
        let out = tool.handle(ToolEvent::Confirm, &ctx);
        assert_eq!(added(&out.commit).len(), 9);
        assert!(constraints(&out.commit).contains(&(
            ConstraintKind::Radius,
            edge(pending_geo(8)),
            None,
            Some(12.0)
        )));
        // the next polygon has eight sides too
        tool.handle(ToolEvent::Click([0.0, 60.0]), &ctx);
        let out = tool.handle(ToolEvent::Move([5.0, 60.0]), &ctx);
        assert_eq!(out.fields[1].value, 8.0);
        // too few sides are three
        tool.handle(
            ToolEvent::SetField {
                index: 1,
                value: Some(2.0),
            },
            &ctx,
        );
        assert_eq!(tool.sides, 3);
    }
}
