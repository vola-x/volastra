//! Cursor snapping. Candidates in priority order: existing points (endpoints,
//! midpoints, centres, the origin, and a circle's or arc's quadrants: the
//! points level with or plumb over its centre), points on curves, alignment with existing
//! points (inference lines: same x and/or same y as a point, drawn
//! as dashed guides), then the grid. The winner is what the tool uses, and
//! what [`crate::autoconstrain`] turns into a relation.
//!
//! The model under the sketch (its underlay) snaps too, after the sketch's
//! own geometry at the same distance: its vertices, the ends, midpoints and
//! centres of its edges, and the edges themselves. Only what lies in the
//! sketch plane lines things up, so a busy part does not fill the view with
//! guides. A relation to it projects it first
//! ([`crate::underlay::resolve`]).

use crate::geometry;
use crate::model::{SketchModel, underlay_index};
use cad_protocol::sketch::{GeoId, Geometry, Point2, PointPos};
use cad_words::sketch::snap as words;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SnapKind {
    /// A named point of existing geometry (a line's `Mid` is its midpoint).
    Point {
        geo: GeoId,
        pos: PointPos,
    },
    Origin,
    /// On a curve, not at a named point.
    OnCurve {
        geo: GeoId,
    },
    /// A circle's or arc's point level with or plumb over its centre.
    /// FreeCAD has no such vertex (a circle has its edge and centre, an arc
    /// its ends and centre); on the curve and level or plumb with the
    /// centre holds a point there (checked in FreeCAD 1.1.4).
    Quadrant {
        geo: GeoId,
        at: Quadrant,
    },
    /// Lined up with existing points; see [`Snap::guides`]. No relation.
    Align,
    Grid,
    /// Nothing snapped (or inference suppressed).
    Free,
}

/// Where on a circle a quadrant point is, counter-clockwise from +x.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quadrant {
    Right,
    Top,
    Left,
    Bottom,
}

impl Quadrant {
    pub const ALL: [Quadrant; 4] = [
        Quadrant::Right,
        Quadrant::Top,
        Quadrant::Left,
        Quadrant::Bottom,
    ];

    /// Radians from +x.
    pub fn angle(self) -> f64 {
        use std::f64::consts::{FRAC_PI_2, PI};
        match self {
            Quadrant::Right => 0.0,
            Quadrant::Top => FRAC_PI_2,
            Quadrant::Left => PI,
            Quadrant::Bottom => 3.0 * FRAC_PI_2,
        }
    }

    /// Top and Bottom sit plumb over the centre, Left and Right level with it.
    pub fn plumb(self) -> bool {
        matches!(self, Quadrant::Top | Quadrant::Bottom)
    }
}

/// The quadrant points a curve has: all four of a circle, those an arc
/// covers; none for anything else.
pub fn quadrants(g: &Geometry) -> Vec<(Quadrant, Point2)> {
    let (center, radius, span) = match *g {
        Geometry::Circle { center, radius } => (center, radius, None),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => (center, radius, Some((start_angle, end_angle))),
        _ => return Vec::new(),
    };
    Quadrant::ALL
        .into_iter()
        .filter(|q| span.is_none_or(|(s, e)| geometry::angle_in_arc(q.angle(), s, e)))
        .map(|q| {
            let a = q.angle();
            (
                q,
                [center[0] + radius * a.cos(), center[1] + radius * a.sin()],
            )
        })
        .collect()
}

/// Points the cursor lines up with: `vertical` shares the cursor's x,
/// `horizontal` its y. The view draws a dashed guide from each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Guides {
    pub vertical: Option<Point2>,
    pub horizontal: Option<Point2>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snap {
    pub point: Point2,
    pub kind: SnapKind,
    #[serde(default)]
    pub guides: Guides,
}

impl Snap {
    pub fn free(point: Point2) -> Self {
        Self {
            point,
            kind: SnapKind::Free,
            guides: Guides::default(),
        }
    }

    /// Snapped to something that becomes a relation (point, origin, curve).
    pub fn is_relational(&self) -> bool {
        matches!(
            self.kind,
            SnapKind::Point { .. }
                | SnapKind::Origin
                | SnapKind::OnCurve { .. }
                | SnapKind::Quadrant { .. }
        )
    }

    /// The geometry snapped to, a point or a curve of it.
    pub fn target(&self) -> Option<GeoId> {
        match self.kind {
            SnapKind::Point { geo, .. }
            | SnapKind::OnCurve { geo }
            | SnapKind::Quadrant { geo, .. } => Some(geo),
            _ => None,
        }
    }

    /// Snapped to the model under the sketch, not to sketch geometry.
    pub fn is_underlay(&self) -> bool {
        self.target()
            .is_some_and(|geo| underlay_index(geo).is_some())
    }

    /// Words for the status bar: "Snap: endpoint". `sketch`: what it
    /// snapped to of the underlay is another sketch's, said as the
    /// sketch's own is (a line's end comes as that sketch's vertex too).
    pub fn describe(&self, model: &SketchModel, sketch: bool) -> Option<&'static str> {
        if self.is_underlay() && !sketch {
            return Some(match self.kind {
                SnapKind::Point { geo, pos } => {
                    match (model.geometry(geo).map(|g| &g.geometry), pos) {
                        (Some(Geometry::Line { .. }), PointPos::Mid) => {
                            words::MODEL_EDGE_MIDPOINT.text()
                        }
                        (Some(g), PointPos::Mid) if has_centre(g) => {
                            words::MODEL_EDGE_CENTRE.text()
                        }
                        (Some(Geometry::Point { .. }), _) => words::MODEL_VERTEX.text(),
                        _ => words::MODEL_EDGE_END.text(),
                    }
                }
                SnapKind::Quadrant { .. } => words::MODEL_EDGE_QUADRANT.text(),
                _ => words::ON_MODEL_EDGE.text(),
            });
        }
        Some(match self.kind {
            SnapKind::Point { geo, pos } => match (model.geometry(geo).map(|g| &g.geometry), pos) {
                (Some(Geometry::Line { .. }), PointPos::Mid) => "midpoint",
                (Some(g), PointPos::Mid) if has_centre(g) => "centre",
                (Some(Geometry::Point { at }), _) if !model.underlay_end_at(geo, *at) => "point",
                _ => "endpoint",
            },
            SnapKind::Origin => "origin",
            SnapKind::OnCurve { .. } => words::ON_ENTITY.text(),
            SnapKind::Quadrant { .. } => "quadrant",
            SnapKind::Align => match (self.guides.vertical, self.guides.horizontal) {
                (Some(_), Some(_)) => "aligned",
                (Some(_), None) => words::VERTICAL_ALIGNMENT.text(),
                _ => words::HORIZONTAL_ALIGNMENT.text(),
            },
            SnapKind::Grid => "grid",
            SnapKind::Free => return None,
        })
    }
}

/// A circle, an ellipse or an arc of one: its `Mid` is its centre.
fn has_centre(g: &Geometry) -> bool {
    matches!(
        g,
        Geometry::Circle { .. }
            | Geometry::Arc { .. }
            | Geometry::Ellipse { .. }
            | Geometry::EllipticalArc { .. }
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapSettings {
    /// Pick radius in sketch units (the UI converts from pixels using the zoom).
    pub tolerance: f64,
    /// How near a point (an end, a centre, a quadrant) snaps, sketch units,
    /// before a curve beside it does; none: `tolerance` (Settings › Sketch's
    /// Point pick distance).
    pub points_reach: Option<f64>,
    pub grid: Option<f64>,
    pub points: bool,
    pub curves: bool,
    pub alignment: bool,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            tolerance: 0.5,
            points_reach: None,
            grid: None,
            points: true,
            curves: true,
            alignment: true,
        }
    }
}

impl SnapSettings {
    /// Everything off: the cursor is used as is (Cmd held).
    pub fn none(tolerance: f64) -> Self {
        Self {
            tolerance,
            points_reach: None,
            grid: None,
            points: false,
            curves: false,
            alignment: false,
        }
    }
}

pub struct Snapper<'a> {
    pub model: &'a SketchModel,
    pub settings: SnapSettings,
}

impl<'a> Snapper<'a> {
    pub fn new(model: &'a SketchModel, settings: SnapSettings) -> Self {
        Self { model, settings }
    }

    /// `extra` are points of the gesture in progress that are not in the
    /// model yet (the first corner, the chain start): they take part in
    /// point snaps and alignment. `exclude` are geometry ids to ignore.
    ///
    /// What a curve keeps for itself (a control point's circle, a knot's
    /// point: `SketchModel::is_internal`) is a handle, not a curve: never
    /// one to snap on, nor its quadrants; its ring snaps as its point, and
    /// where the curve's own point is there too (a spline's end on its end
    /// control point) that one (a spline drawn from
    /// another's end took Point on Curve to the end's handle, which in
    /// space cannot be read, and the sketch froze).
    pub fn snap(&self, cursor: Point2, extra: &[Point2], exclude: &[GeoId]) -> Snap {
        let tol = self.settings.tolerance;
        let reach = self.settings.points_reach.unwrap_or(tol);
        // the handles, once for the whole search
        let internal: std::collections::HashSet<GeoId> = self
            .model
            .state
            .geometry
            .iter()
            .map(|g| g.id)
            .filter(|g| self.model.is_internal(*g))
            .collect();
        // a handle's ring: as far as its point is past it
        let ring = |geo: GeoId| -> f64 {
            match self.model.geometry(geo).map(|g| &g.geometry) {
                Some(Geometry::Circle { radius, .. }) if internal.contains(&geo) => *radius,
                _ => 0.0,
            }
        };

        if self.settings.points {
            let mut best: Option<(f64, Snap)> = None;
            // The sketch's own points first: at the same distance they win.
            let underlay = self
                .model
                .underlay_points()
                .into_iter()
                .map(|(geo, pos, p, _)| (geo, pos, p));
            let points: Vec<(GeoId, PointPos, Point2)> = self
                .model
                .all_points()
                .into_iter()
                .chain(underlay)
                .collect();
            for &(geo, pos, p) in &points {
                // a text's curves are not snapped to: a relation to them is
                // refused; its base point and box points
                // are, and all of a template's
                if exclude.contains(&geo) || !self.model.in_reach(geo) || self.model.is_untaken(geo)
                {
                    continue;
                }
                let d = geometry::distance(cursor, p);
                let d = if pos == PointPos::Mid {
                    (d - ring(geo)).max(0.0)
                } else {
                    d
                };
                if d <= reach && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                    let kind = if geo == GeoId::H_AXIS {
                        SnapKind::Origin
                    } else {
                        SnapKind::Point { geo, pos }
                    };
                    best = Some((
                        d,
                        Snap {
                            point: p,
                            kind,
                            guides: Guides::default(),
                        },
                    ));
                }
            }
            // a handle's point: the curve's own there, if it has one
            if let Some((
                d,
                Snap {
                    point,
                    kind: SnapKind::Point { geo, .. },
                    ..
                },
            )) = best
                && internal.contains(&geo)
                && let Some(&(own, pos, at)) = points.iter().find(|(g, _, q)| {
                    !internal.contains(g)
                        && !self.model.is_untaken(*g)
                        && !exclude.contains(g)
                        && self.model.in_reach(*g)
                        && geometry::distance(*q, point) < 1e-9
                })
            {
                best = Some((
                    d,
                    Snap {
                        point: at,
                        kind: SnapKind::Point { geo: own, pos },
                        guides: Guides::default(),
                    },
                ));
            }
            // Quadrants after the named points: at the same distance an
            // end or centre wins.
            for g in self
                .model
                .all_geometry()
                .chain(self.model.underlay_geometry())
            {
                if exclude.contains(&g.id)
                    || !self.model.in_reach(g.id)
                    || internal.contains(&g.id)
                    || self.model.is_untaken(g.id)
                {
                    continue;
                }
                for (at, p) in quadrants(&g.geometry) {
                    let d = geometry::distance(cursor, p);
                    if d <= reach && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                        best = Some((
                            d,
                            Snap {
                                point: p,
                                kind: SnapKind::Quadrant { geo: g.id, at },
                                guides: Guides::default(),
                            },
                        ));
                    }
                }
            }
            if let Some((_, snap)) = best {
                return snap;
            }
            for p in extra {
                if geometry::distance(cursor, *p) <= reach {
                    return Snap {
                        point: *p,
                        kind: SnapKind::Align,
                        guides: Guides {
                            vertical: Some(*p),
                            horizontal: Some(*p),
                        },
                    };
                }
            }
        }

        if self.settings.curves
            && let Some((item, _)) = self
                .model
                .all_geometry()
                .chain(self.model.underlay_geometry())
                .filter(|g| !exclude.contains(&g.id) && self.model.in_reach(g.id))
                .filter(|g| !internal.contains(&g.id) && !self.model.is_untaken(g.id))
                .filter(|g| !matches!(g.geometry, Geometry::Point { .. }))
                .filter_map(|g| geometry::distance_within(cursor, &g.geometry, tol).map(|d| (g, d)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            let (geo, g) = (item.id, &item.geometry);
            let point = match g {
                Geometry::Line { start, end } => {
                    geometry::closest_on_segment(cursor, *start, *end).0
                }
                Geometry::Circle { center, radius } | Geometry::Arc { center, radius, .. } => {
                    geometry::closest_on_circle(cursor, *center, *radius)
                }
                Geometry::BSpline { .. } => {
                    geometry::closest_on_polyline(cursor, &crate::spline::points(g))
                }
                Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
                    match crate::ellipse::Frame::of(g) {
                        Some((frame, t0, t1)) => {
                            let t = frame.closest(cursor);
                            if matches!(g, Geometry::Ellipse { .. })
                                || crate::ellipse::on_arc(t, t0, t1)
                            {
                                frame.point(t)
                            } else {
                                cursor
                            }
                        }
                        None => cursor,
                    }
                }
                _ => cursor,
            };
            return Snap {
                point,
                kind: SnapKind::OnCurve { geo },
                guides: Guides::default(),
            };
        }

        if self.settings.alignment {
            let flat = self
                .model
                .underlay_points()
                .into_iter()
                .filter(|(_, _, _, in_plane)| *in_plane)
                .map(|(geo, pos, p, _)| (geo, pos, p));
            let candidates = self
                .model
                .all_points()
                .into_iter()
                .chain(flat)
                .filter(|(geo, _, _)| !exclude.contains(geo) && self.model.in_reach(*geo))
                .map(|(_, _, p)| p)
                .chain(extra.iter().copied());
            let mut vertical: Option<(f64, Point2)> = None;
            let mut horizontal: Option<(f64, Point2)> = None;
            for p in candidates {
                let dx = (cursor[0] - p[0]).abs();
                let dy = (cursor[1] - p[1]).abs();
                // Prefer the nearest source among equally good alignments.
                let far = geometry::distance(cursor, p);
                if dx <= tol
                    && vertical.is_none_or(|(d, q)| {
                        dx < d - 1e-9
                            || (dx - d).abs() <= 1e-9 && far < geometry::distance(cursor, q)
                    })
                {
                    vertical = Some((dx, p));
                }
                if dy <= tol
                    && horizontal.is_none_or(|(d, q)| {
                        dy < d - 1e-9
                            || (dy - d).abs() <= 1e-9 && far < geometry::distance(cursor, q)
                    })
                {
                    horizontal = Some((dy, p));
                }
            }
            if vertical.is_some() || horizontal.is_some() {
                let x = vertical.map(|(_, p)| p[0]).unwrap_or(cursor[0]);
                let y = horizontal.map(|(_, p)| p[1]).unwrap_or(cursor[1]);
                return Snap {
                    point: [x, y],
                    kind: SnapKind::Align,
                    guides: Guides {
                        vertical: vertical.map(|(_, p)| p),
                        horizontal: horizontal.map(|(_, p)| p),
                    },
                };
            }
        }

        if let Some(grid) = self.settings.grid
            && grid > 0.0
        {
            return Snap {
                point: [
                    (cursor[0] / grid).round() * grid,
                    (cursor[1] / grid).round() * grid,
                ],
                kind: SnapKind::Grid,
                guides: Guides::default(),
            };
        }

        Snap::free(cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, SketchState};

    fn model() -> SketchModel {
        SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [10.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        })
    }

    #[test]
    fn snaps_to_the_quadrants_a_curve_has() {
        use std::f64::consts::FRAC_PI_2;
        let m = SketchModel::new(SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: Geometry::Circle {
                        center: [20.0, 20.0],
                        radius: 5.0,
                    },
                    construction: false,
                },
                // A quarter arc from +x round to +y: two quadrants, its ends.
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Arc {
                        center: [-20.0, 0.0],
                        radius: 4.0,
                        start_angle: 0.3,
                        end_angle: FRAC_PI_2 + 0.3,
                    },
                    construction: false,
                },
            ],
            ..Default::default()
        });
        let s = Snapper::new(&m, SnapSettings::default());
        let top = s.snap([20.2, 25.1], &[], &[]);
        assert_eq!(
            top.kind,
            SnapKind::Quadrant {
                geo: GeoId(0),
                at: Quadrant::Top
            }
        );
        assert!(geometry::distance(top.point, [20.0, 25.0]) < 1e-9);
        assert_eq!(top.describe(&m, false), Some("quadrant"));
        let left = s.snap([14.9, 19.8], &[], &[]);
        assert_eq!(
            left.kind,
            SnapKind::Quadrant {
                geo: GeoId(0),
                at: Quadrant::Left
            }
        );
        // The arc covers its top quadrant, not its right one (0 < 0.3).
        let arc_top = s.snap([-20.1, 4.1], &[], &[]);
        assert!(matches!(
            arc_top.kind,
            SnapKind::Quadrant {
                geo: GeoId(1),
                at: Quadrant::Top
            }
        ));
        let arc_right = s.snap([-16.0, 0.0], &[], &[]);
        assert!(!matches!(arc_right.kind, SnapKind::Quadrant { .. }));
        // Points off: no quadrants either, the curve is still there.
        let off = Snapper::new(
            &m,
            SnapSettings {
                points: false,
                ..SnapSettings::default()
            },
        );
        assert_eq!(
            off.snap([20.2, 25.1], &[], &[]).kind,
            SnapKind::OnCurve { geo: GeoId(0) }
        );
        assert_eq!(quadrants(&Geometry::Point { at: [0.0, 0.0] }), vec![]);
    }

    /// A control point's circle at a curve's end is its
    /// handle, not a curve: its ring snaps to the curve's end, never on it.
    #[test]
    fn a_handles_ring_snaps_to_the_curves_own_point() {
        use cad_protocol::sketch::{Constraint, ConstraintId, ConstraintKind, GeoRef};
        let m = SketchModel::new(SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: Geometry::Line {
                        start: [0.0, 0.0],
                        end: [10.0, 0.0],
                    },
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Circle {
                        center: [10.0, 0.0],
                        radius: 1.0,
                    },
                    construction: true,
                },
            ],
            constraints: vec![Constraint {
                id: ConstraintId(0),
                kind: ConstraintKind::InternalAlignment,
                first: GeoRef {
                    geo: GeoId(1),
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
            }],
            ..Default::default()
        });
        let s = Snapper::new(&m, SnapSettings::default());
        // on the ring, nearly its radius from the end
        let snap = s.snap([10.9, 0.3], &[], &[]);
        assert_eq!(
            snap.kind,
            SnapKind::Point {
                geo: GeoId(0),
                pos: PointPos::End
            }
        );
        assert_eq!(snap.point, [10.0, 0.0]);
        // its far side, past the point's reach: nothing of the handle
        let snap = s.snap([10.0, -1.4], &[], &[]);
        assert!(
            !matches!(snap.kind, SnapKind::OnCurve { geo: GeoId(1) }),
            "{snap:?}"
        );
        assert!(
            !matches!(snap.kind, SnapKind::Quadrant { geo: GeoId(1), .. }),
            "{snap:?}"
        );
    }

    #[test]
    fn snaps_to_endpoint_before_curve() {
        let m = model();
        let s = Snapper::new(&m, SnapSettings::default());
        let snap = s.snap([9.8, 0.2], &[], &[]);
        assert_eq!(
            snap.kind,
            SnapKind::Point {
                geo: GeoId(0),
                pos: PointPos::End
            }
        );
        assert_eq!(snap.point, [10.0, 0.0]);
        let on = s.snap([3.0, 0.3], &[], &[]);
        assert_eq!(on.kind, SnapKind::OnCurve { geo: GeoId(0) });
        assert_eq!(on.point, [3.0, 0.0]);
        let mid = s.snap([5.1, 0.1], &[], &[]);
        assert_eq!(
            mid.kind,
            SnapKind::Point {
                geo: GeoId(0),
                pos: PointPos::Mid
            }
        );
        assert_eq!(mid.describe(&m, false), Some("midpoint"));
    }

    #[test]
    fn aligns_with_existing_points_on_both_axes() {
        let m = model();
        let s = Snapper::new(&m, SnapSettings::default());
        let snap = s.snap([10.3, 7.0], &[], &[]);
        assert_eq!(snap.kind, SnapKind::Align);
        assert_eq!(snap.point, [10.0, 7.0]);
        assert_eq!(snap.guides.vertical, Some([10.0, 0.0]));
        // x from the line end, y from an extra point of the gesture
        let snap = s.snap([10.2, 4.8], &[[-3.0, 5.0]], &[]);
        assert_eq!(snap.point, [10.0, 5.0]);
        assert_eq!(snap.guides.horizontal, Some([-3.0, 5.0]));
        assert_eq!(snap.describe(&m, false), Some("aligned"));
    }

    fn with_underlay() -> SketchModel {
        use cad_protocol::methods::feature::ElementRef;
        let mut m = model();
        use cad_core::ids::{ElementKind, ElementName};
        let item =
            |element: (ElementKind, u32), geometry, in_plane| cad_protocol::sketch::UnderlayItem {
                source: ElementRef {
                    object: "Pad".into(),
                    element: ElementName::new(element.0, element.1),
                },
                geometry,
                in_plane,
                crosses: false,
                space: None,
            };
        m.set_underlay(vec![
            item(
                (ElementKind::Edge, 1),
                Geometry::Circle {
                    center: [20.0, 20.0],
                    radius: 5.0,
                },
                false,
            ),
            item(
                (ElementKind::Vertex, 1),
                Geometry::Point { at: [10.0, 0.0] },
                true,
            ),
            item(
                (ElementKind::Vertex, 2),
                Geometry::Point { at: [40.0, 7.0] },
                false,
            ),
        ]);
        m
    }

    #[test]
    fn snaps_to_the_model_underneath() {
        use crate::model::underlay_id;
        let m = with_underlay();
        let s = Snapper::new(&m, SnapSettings::default());
        // A circle's centre, though nothing is drawn there.
        let snap = s.snap([20.2, 19.9], &[], &[]);
        assert_eq!(
            snap.kind,
            SnapKind::Point {
                geo: underlay_id(0),
                pos: PointPos::Mid
            }
        );
        assert_eq!(snap.point, [20.0, 20.0]);
        assert!(snap.is_underlay());
        assert_eq!(snap.describe(&m, false), Some("model edge centre"));
        // Level with the centre: its quadrant.
        let quadrant = s.snap([25.3, 20.0], &[], &[]);
        assert_eq!(
            quadrant.kind,
            SnapKind::Quadrant {
                geo: underlay_id(0),
                at: Quadrant::Right
            }
        );
        assert_eq!(quadrant.point, [25.0, 20.0]);
        assert!(quadrant.is_underlay());
        assert_eq!(quadrant.describe(&m, false), Some("model edge quadrant"));
        // On its edge, away from the quadrants.
        let on = s.snap([23.7, 23.7], &[], &[]);
        assert_eq!(
            on.kind,
            SnapKind::OnCurve {
                geo: underlay_id(0)
            }
        );
        let d = 5.0 * std::f64::consts::FRAC_1_SQRT_2;
        assert!(geometry::distance(on.point, [20.0 + d, 20.0 + d]) < 1e-9);
        assert_eq!(on.describe(&m, false), Some("on model edge"));
        // A vertex under the line's end: the sketch's own point wins.
        let end = s.snap([9.9, 0.1], &[], &[]);
        assert_eq!(
            end.kind,
            SnapKind::Point {
                geo: GeoId(0),
                pos: PointPos::End
            }
        );
        // Only what lies in the plane lines things up.
        let free = s.snap([40.2, 30.0], &[], &[]);
        assert_eq!(free.kind, SnapKind::Free);
    }

    /// In a part's sketch (`set_seen_only`) a link to the model snaps
    /// only where what it links shows: one to an edge the
    /// underlay holds does; one whose source is hidden, left out of the
    /// underlay, does not, nor a crossing; one the model lost does, drawn
    /// where it was. A drawing's sketch snaps to all of them.
    #[test]
    fn links_to_what_is_hidden_snap_to_nothing() {
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::sketch::{ExternalLink, ExternalMode, GeometryItem};
        let mut m = with_underlay();
        let edge = |n| ElementName::new(ElementKind::Edge, n);
        let link = |object: &str, element, mode, missing| ExternalLink {
            object: object.into(),
            element,
            mode,
            missing,
        };
        m.state.external = [60.0, 70.0, 80.0, 90.0]
            .into_iter()
            .enumerate()
            .map(|(i, x)| GeometryItem {
                id: GeoId(-3 - i as i32),
                geometry: Geometry::Point { at: [x, 0.0] },
                construction: true,
            })
            .collect();
        m.state.external_links = vec![
            link("Pad", edge(1), ExternalMode::Projection, false),
            link("Hidden", edge(7), ExternalMode::Projection, false),
            link("Pad", edge(1), ExternalMode::Intersection, false),
            link("Gone", edge(2), ExternalMode::Projection, true),
        ];
        let snapped = |m: &SketchModel, x: f64| {
            matches!(
                Snapper::new(m, SnapSettings::default())
                    .snap([x + 0.1, 0.1], &[], &[])
                    .kind,
                SnapKind::Point { .. }
            )
        };
        assert!(snapped(&m, 60.0) && snapped(&m, 70.0) && snapped(&m, 80.0));
        m.set_seen_only(true);
        assert!(snapped(&m, 60.0), "a link to what shows");
        assert!(!snapped(&m, 70.0), "a link to what is hidden");
        assert!(!snapped(&m, 80.0), "a crossing");
        assert!(snapped(&m, 90.0), "a link the model lost, drawn");
    }

    /// Another sketch's geometry is said as the sketch's own: its line's
    /// end (which comes as its vertex too) an endpoint, a point of its own
    /// a point, an ellipse's middle its centre; the model's as the model's.
    #[test]
    fn another_sketchs_snaps_say_what_they_are() {
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::methods::feature::ElementRef;
        let mut m = model();
        let item = |element, geometry| cad_protocol::sketch::UnderlayItem {
            source: ElementRef {
                object: "Sketch1".into(),
                element,
            },
            geometry,
            in_plane: true,
            crosses: false,
            space: None,
        };
        m.set_underlay(vec![
            item(
                ElementName::new(ElementKind::Vertex, 1),
                Geometry::Point { at: [20.0, 40.0] },
            ),
            item(
                ElementName::new(ElementKind::Vertex, 2),
                Geometry::Point { at: [-30.0, 30.0] },
            ),
            item(
                ElementName::new(ElementKind::Edge, 1),
                Geometry::Line {
                    start: [0.0, 20.0],
                    end: [20.0, 40.0],
                },
            ),
            item(
                ElementName::new(ElementKind::Edge, 2),
                Geometry::Ellipse {
                    center: [50.0, 50.0],
                    major_radius: 6.0,
                    minor_radius: 3.0,
                    angle: 0.0,
                },
            ),
        ]);
        let s = Snapper::new(&m, SnapSettings::default());
        let words = |at: Point2| {
            let snap = s.snap(at, &[], &[]);
            (snap.describe(&m, true), snap.describe(&m, false))
        };
        assert_eq!(
            words([20.1, 39.9]),
            (Some("endpoint"), Some("model vertex"))
        );
        assert_eq!(words([-30.1, 30.2]), (Some("point"), Some("model vertex")));
        assert_eq!(
            words([50.1, 49.9]),
            (Some("centre"), Some("model edge centre"))
        );
    }

    #[test]
    fn suppressed_settings_return_the_cursor() {
        let m = model();
        let s = Snapper::new(&m, SnapSettings::none(0.5));
        let snap = s.snap([9.8, 0.2], &[], &[]);
        assert_eq!(snap, Snap::free([9.8, 0.2]));
    }
}
