//! Ellipses and their arcs in the sketch: points along
//! them by their own parameter (the eccentric angle from the major axis,
//! FreeCAD's), the parameter of the point nearest a cursor, samples to
//! draw and pick by, and the axes and foci the engine holds to them.

use crate::geometry::{self, add, distance, scale};
use cad_protocol::sketch::{Geometry, Point2};
use std::f64::consts::TAU;

/// An ellipse as the maths wants it: centre, radii, and the unit vectors
/// along its major (`u`) and minor (`v`) axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub center: Point2,
    pub a: f64,
    pub b: f64,
    pub u: Point2,
    pub v: Point2,
}

impl Frame {
    pub fn new(center: Point2, a: f64, b: f64, angle: f64) -> Self {
        let u = [angle.cos(), angle.sin()];
        Self {
            center,
            a,
            b,
            u,
            v: [-u[1], u[0]],
        }
    }

    /// The ellipse (or the ellipse of an arc) of `g`, and the arc's
    /// parameters (a whole ellipse runs 0 to 2 pi).
    pub fn of(g: &Geometry) -> Option<(Self, f64, f64)> {
        match *g {
            Geometry::Ellipse {
                center,
                major_radius,
                minor_radius,
                angle,
            } => Some((
                Self::new(center, major_radius, minor_radius, angle),
                0.0,
                TAU,
            )),
            Geometry::EllipticalArc {
                center,
                major_radius,
                minor_radius,
                angle,
                start_angle,
                end_angle,
            } => {
                let mut end = end_angle;
                while end <= start_angle {
                    end += TAU;
                }
                Some((
                    Self::new(center, major_radius, minor_radius, angle),
                    start_angle,
                    end,
                ))
            }
            _ => None,
        }
    }

    pub fn angle(&self) -> f64 {
        self.u[1].atan2(self.u[0])
    }

    pub fn point(&self, t: f64) -> Point2 {
        add(
            self.center,
            add(
                scale(self.u, self.a * t.cos()),
                scale(self.v, self.b * t.sin()),
            ),
        )
    }

    /// The direction it runs at `t` (counter-clockwise).
    pub fn tangent(&self, t: f64) -> Point2 {
        add(
            scale(self.u, -self.a * t.sin()),
            scale(self.v, self.b * t.cos()),
        )
    }

    /// `p` in the ellipse's own axes.
    fn local(&self, p: Point2) -> Point2 {
        let d = geometry::sub(p, self.center);
        [geometry::dot(d, self.u), geometry::dot(d, self.v)]
    }

    /// The parameter whose point is nearest `p` (on the whole ellipse):
    /// sampled, then refined by Newton's method.
    pub fn closest(&self, p: Point2) -> f64 {
        let q = self.local(p);
        let f = |t: f64| (self.a * t.cos() - q[0]).powi(2) + (self.b * t.sin() - q[1]).powi(2);
        let mut t = (0..64)
            .map(|i| i as f64 * TAU / 64.0)
            .min_by(|x, y| f(*x).total_cmp(&f(*y)))
            .unwrap_or(0.0);
        for _ in 0..12 {
            let (s, c) = t.sin_cos();
            // d/dt of half the squared distance, and its derivative
            let g =
                (self.b * self.b - self.a * self.a) * s * c + self.a * q[0] * s - self.b * q[1] * c;
            let h = (self.b * self.b - self.a * self.a) * (c * c - s * s)
                + self.a * q[0] * c
                + self.b * q[1] * s;
            if h.abs() < 1e-300 {
                break;
            }
            let next = t - g / h;
            if (next - t).abs() < 1e-14 {
                t = next;
                break;
            }
            t = next;
        }
        t.rem_euclid(TAU)
    }

    /// The parameter of the point of the ellipse in the direction of `p`
    /// from its centre: where a click puts an arc's end.
    pub fn parameter_towards(&self, p: Point2) -> f64 {
        let q = self.local(p);
        (q[1] / self.b).atan2(q[0] / self.a).rem_euclid(TAU)
    }

    /// The distance from the centre to each focus.
    pub fn focal(&self) -> f64 {
        (self.a * self.a - self.b * self.b).max(0.0).sqrt()
    }

    /// The major and minor axes (from the end on `u`'s, `v`'s side), and
    /// the foci (on `u`'s side first): what FreeCAD keeps for an ellipse,
    /// in its order.
    pub fn axes(&self) -> ([Point2; 2], [Point2; 2], [Point2; 2]) {
        let f = self.focal();
        (
            [self.point(0.0), self.point(std::f64::consts::PI)],
            [
                add(self.center, scale(self.v, self.b)),
                add(self.center, scale(self.v, -self.b)),
            ],
            [
                add(self.center, scale(self.u, f)),
                add(self.center, scale(self.u, -f)),
            ],
        )
    }
}

/// Points along an ellipse or elliptical arc, about one per `step`
/// radians of its parameter.
pub fn points(g: &Geometry, step: f64) -> Vec<Point2> {
    let Some((frame, t0, t1)) = Frame::of(g) else {
        return vec![];
    };
    let n = (((t1 - t0) / step.max(1e-3)).ceil() as usize).clamp(8, 720);
    (0..=n)
        .map(|i| frame.point(t0 + (t1 - t0) * i as f64 / n as f64))
        .collect()
}

/// Whether parameter `t` lies on the arc from `t0` to `t1` (counter-
/// clockwise).
pub fn on_arc(t: f64, t0: f64, t1: f64) -> bool {
    geometry::angle_in_arc(t, t0, t1)
}

/// Distance from `p` to an ellipse or elliptical arc.
pub fn distance_to(p: Point2, g: &Geometry) -> f64 {
    let Some((frame, t0, t1)) = Frame::of(g) else {
        return f64::INFINITY;
    };
    let t = frame.closest(p);
    if matches!(g, Geometry::Ellipse { .. }) || on_arc(t, t0, t1) {
        distance(p, frame.point(t))
    } else {
        distance(p, frame.point(t0)).min(distance(p, frame.point(t1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_parameters_and_nearest() {
        let f = Frame::new([5.0, 3.0], 20.0, 10.0, 30f64.to_radians());
        // FreeCAD 26.3's for the same ellipse (Part.Ellipse(S2, C))
        let p = f.point(0.0);
        assert!((p[0] - 22.320508075688775).abs() < 1e-9 && (p[1] - 13.0).abs() < 1e-9);
        let (major, minor, foci) = f.axes();
        assert!(distance(major[1], [-12.320508075688775, -7.0]) < 1e-9);
        assert!(distance(minor[0], [0.0, 11.660254037844387]) < 1e-9);
        assert!(distance(foci[0], [20.0, 11.660254037844386]) < 1e-9);
        for t in [0.3, 1.0, 2.5, 4.0, 6.0] {
            let q = f.point(t);
            assert!((f.closest(q) - t).abs() < 1e-9, "{t}");
            assert!((f.parameter_towards(q) - t).abs() < 1e-9, "{t}");
            // a point off it, along the normal, is nearest the same point
            let n = geometry::perp(geometry::normalize(f.tangent(t)).unwrap());
            assert!((f.closest(add(q, scale(n, 2.0))) - t).abs() < 1e-6);
        }
        let arc = Geometry::EllipticalArc {
            center: [0.0, 0.0],
            major_radius: 10.0,
            minor_radius: 5.0,
            angle: 0.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::FRAC_PI_2,
        };
        assert!((distance_to([0.0, 7.0], &arc) - 2.0).abs() < 1e-9);
        assert!(
            (distance_to([-12.0, 0.0], &arc) - distance([-12.0, 0.0], [0.0, 5.0])).abs() < 1e-9,
            "off the arc: its nearer end"
        );
        assert_eq!(points(&arc, 0.01).first(), Some(&[10.0, 0.0]));
    }
}
