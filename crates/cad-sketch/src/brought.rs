//! A sketch's curves where they are in space, as a Collapse brings them into
//! the Curves: the engine and the mock
//! kernel alike.
//!
//! A line comes as a line, an arc as an arc, a circle as a whole circle, a
//! point as a point and an open spline as itself. What a 3D sketch has no
//! shape for (an ellipse and its arcs, a closed spline) comes as the exact
//! rational B-spline it is, clamped, which only OCCT works out ([`Bring::Exact`]: the engine's
//! `cad_features::placed::space_of_curve`). Construction geometry (a
//! control point's handle with it), the points that are only a relation's
//! helpers, relations, dimensions and references to the model are not
//! brought.

use cad_protocol::sketch::{
    ConstraintKind as K, Geometry, Point2, Point3, SketchState, SpaceShape,
};
use std::collections::BTreeSet;

/// A sketch's plane in space: its origin and its axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct On {
    pub origin: Point3,
    pub x: Point3,
    pub y: Point3,
}

impl On {
    fn place(&self, p: Point2) -> Point3 {
        let mut out = self.origin;
        for (k, o) in out.iter_mut().enumerate() {
            *o += p[0] * self.x[k] + p[1] * self.y[k];
        }
        out
    }

    /// Counter-clockwise on the plane is counter-clockwise seen from the tip
    /// of this, x × y.
    fn normal(&self) -> Point3 {
        let (x, y) = (self.x, self.y);
        [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ]
    }
}

/// One curve brought.
#[derive(Clone, Debug, PartialEq)]
pub enum Bring {
    /// Where it is, as the Curves hold it.
    Shape(SpaceShape),
    /// Geometry `i` of the sketch, as the exact rational B-spline it is.
    Exact(usize),
}

/// What a sketch brings into the Curves, in its geometry's order: a sketch on
/// a plane placed by `on`, a 3D sketch as it is.
pub fn curves(state: &SketchState, on: &On) -> Vec<Bring> {
    curves_drawn(state, on)
        .into_iter()
        .map(|(b, _)| b)
        .collect()
}

/// [`curves`], each with the normal of the plane it was drawn on
/// (`Space::drawn`): a sketch's on a plane its plane's, a
/// 3D sketch's as it kept it; none for a point.
pub fn curves_drawn(state: &SketchState, on: &On) -> Vec<(Bring, Option<Point3>)> {
    let helpers = helper_points(state);
    let mut out = vec![];
    if let Some(space) = state.space.as_deref() {
        for (i, (item, shape)) in state.geometry.iter().zip(&space.geometry).enumerate() {
            if item.construction || helpers.contains(&i) {
                continue;
            }
            match shape {
                // a control point's handle, and a face only relations hold to
                SpaceShape::Circle { .. } | SpaceShape::Face => {}
                shape => out.push((
                    Bring::Shape(shape.clone()),
                    space.drawn_on(cad_protocol::sketch::GeoId(i as i32)),
                )),
            }
        }
        return out;
    }
    for (i, item) in state.geometry.iter().enumerate() {
        if item.construction || helpers.contains(&i) {
            continue;
        }
        let drawn = (!matches!(item.geometry, Geometry::Point { .. })).then(|| on.normal());
        let bring = match &item.geometry {
            Geometry::Point { at } => Bring::Shape(SpaceShape::Point { at: on.place(*at) }),
            Geometry::Line { start, end } => Bring::Shape(SpaceShape::Line {
                start: on.place(*start),
                end: on.place(*end),
            }),
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                let at =
                    |a: f64| on.place([center[0] + radius * a.cos(), center[1] + radius * a.sin()]);
                Bring::Shape(SpaceShape::Arc {
                    start: at(*start_angle),
                    center: on.place(*center),
                    end: at(*end_angle),
                    normal: on.normal(),
                })
            }
            Geometry::BSpline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
                periodic: false,
            } => Bring::Shape(SpaceShape::BSpline {
                poles: poles.iter().map(|p| on.place(*p)).collect(),
                weights: weights.clone(),
                knots: knots.clone(),
                multiplicities: multiplicities.clone(),
                degree: *degree,
            }),
            // a whole circle, its seam on the sketch's x axis as its edge's is
            Geometry::Circle { center, radius } => Bring::Shape(SpaceShape::WholeCircle {
                start: on.place([center[0] + radius, center[1]]),
                center: on.place(*center),
                normal: on.normal(),
            }),
            Geometry::Ellipse { .. }
            | Geometry::EllipticalArc { .. }
            | Geometry::BSpline { .. } => Bring::Exact(i),
        };
        out.push((bring, drawn));
    }
    out
}

/// The points of a sketch that are only a relation's helpers: each a point a
/// relation puts on, at or about another of its sketch's own curves (a curve's
/// end, a midpoint, a symmetry's centre). A point only dimensioned or fixed is
/// the user's, and is brought.
fn helper_points(state: &SketchState) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    for c in &state.constraints {
        if matches!(
            c.kind,
            K::Distance | K::DistanceX | K::DistanceY | K::Radius | K::Diameter | K::Angle | K::Fix
        ) {
            continue;
        }
        let refs: Vec<i32> = [Some(c.first), c.second, c.third]
            .into_iter()
            .flatten()
            .map(|r| r.geo.0)
            .filter(|g| *g >= 0)
            .collect();
        for &g in &refs {
            let point = matches!(
                state.geometry.get(g as usize).map(|i| &i.geometry),
                Some(Geometry::Point { .. })
            );
            if point && refs.iter().any(|o| *o != g) {
                out.insert(g as usize);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{Constraint, ConstraintId, GeoId, GeoRef, GeometryItem, PointPos};

    fn item(i: i32, geometry: Geometry, construction: bool) -> GeometryItem {
        GeometryItem {
            id: GeoId(i),
            geometry,
            construction,
        }
    }

    /// On a plane tilted about x: a line, an arc, a point on the line's end (a
    /// helper), a point of its own, a construction line and a circle.
    #[test]
    fn a_sketch_brings_its_curves_where_they_are_and_leaves_its_helpers() {
        let c = std::f64::consts::FRAC_1_SQRT_2;
        let on = On {
            origin: [0.0, 0.0, 5.0],
            x: [1.0, 0.0, 0.0],
            y: [0.0, c, c],
        };
        let state = SketchState {
            geometry: vec![
                item(
                    0,
                    Geometry::Line {
                        start: [0.0, 0.0],
                        end: [10.0, 0.0],
                    },
                    false,
                ),
                item(
                    1,
                    Geometry::Arc {
                        center: [0.0, 0.0],
                        radius: 4.0,
                        start_angle: 0.0,
                        end_angle: std::f64::consts::FRAC_PI_2,
                    },
                    false,
                ),
                item(2, Geometry::Point { at: [10.0, 0.0] }, false),
                item(3, Geometry::Point { at: [3.0, 3.0] }, false),
                item(
                    4,
                    Geometry::Line {
                        start: [0.0, 0.0],
                        end: [0.0, 9.0],
                    },
                    true,
                ),
                item(
                    5,
                    Geometry::Circle {
                        center: [20.0, 0.0],
                        radius: 2.0,
                    },
                    false,
                ),
            ],
            constraints: vec![Constraint {
                id: ConstraintId(0),
                kind: K::Coincident,
                first: GeoRef {
                    geo: GeoId(2),
                    pos: PointPos::Start,
                },
                second: Some(GeoRef {
                    geo: GeoId(0),
                    pos: PointPos::End,
                }),
                third: None,
                value: None,
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            }],
            ..SketchState::default()
        };
        let got = curves(&state, &on);
        assert_eq!(got.len(), 4, "{got:?}");
        assert_eq!(
            got[0],
            Bring::Shape(SpaceShape::Line {
                start: [0.0, 0.0, 5.0],
                end: [10.0, 0.0, 5.0],
            })
        );
        let Bring::Shape(SpaceShape::Arc {
            start, end, normal, ..
        }) = &got[1]
        else {
            panic!("{:?}", got[1]);
        };
        assert_eq!(*start, [4.0, 0.0, 5.0]);
        assert!((end[1] - 4.0 * c).abs() < 1e-12 && (end[2] - 5.0 - 4.0 * c).abs() < 1e-12);
        assert!(
            (normal[1] + c).abs() < 1e-12 && (normal[2] - c).abs() < 1e-12,
            "{normal:?}"
        );
        assert_eq!(
            got[2],
            Bring::Shape(SpaceShape::Point {
                at: [3.0, 3.0 * c, 5.0 + 3.0 * c],
            })
        );
        assert_eq!(
            got[3],
            Bring::Shape(SpaceShape::WholeCircle {
                start: [22.0, 0.0, 5.0],
                center: [20.0, 0.0, 5.0],
                normal: [0.0, -c, c],
            })
        );
    }
}
