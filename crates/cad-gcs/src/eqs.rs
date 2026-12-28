//! planegcs's equations (FreeCAD `planegcs/Constraints.cpp`), each a row:
//! its error ported near line for line, written once over [`Num`] so the
//! same code gives the residual (on `f64`) and the exact gradient (on
//! [`Dual`]). FreeCAD writes each gradient by hand; here the dual numbers
//! give it, touching only the unknowns the row reads.
//!
//! Each equation is one row, as each planegcs `Constraint` is: a coincident
//! is two `Equal`s, an end-to-end tangent a coincident and an angle via a
//! point. Scales computed when planegcs builds a constraint (`rescale`: a
//! slope at a knot) are taken when the system is built, as planegcs takes
//! them.
//!
//! Not carried: planegcs's Parallel and
//! Perpendicular are a cross and a dot product of the two lines scaled by
//! their lengths as built (`ConstraintParallel`, `ConstraintPerpendicular`,
//! Constraints.cpp), so shrinking both lines lowers the row as well as
//! turning one does, and a solve from lines the other way, or held the
//! other way, meets it by collapsing them. Here they are the angle between
//! the lines (`L2LAngle`, planegcs's own angle row), which only a turn
//! changes; a symmetry's half across its axis is read along the axis made
//! a unit (`Along`), which shrinking the axis does not change.

use crate::geom::{
    CurveRef, Curves, Kind, P, Point, Read, cross, dot, length, lin_comb_factor, normalized,
    rot90ccw, spline_value_at, sub,
};
use crate::num::{Dual, Num, Slots};

/// A number an equation reads: a parameter, a fixed value, or a
/// coordinate of a point (an arc's end, which is not a parameter).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Scalar {
    Param(usize),
    Fixed(f64),
    Coord(Point, usize),
}

impl Scalar {
    /// A point's coordinate, as a parameter where it is one.
    pub fn coord(p: Point, axis: usize) -> Scalar {
        match p {
            Point::Params(at) => Scalar::Param(at + axis),
            Point::Fixed(v) => Scalar::Fixed(v[axis]),
            _ => Scalar::Coord(p, axis),
        }
    }

    pub(crate) fn read<T: Num>(self, c: &Curves, r: &mut impl Read<T>) -> T {
        match self {
            Scalar::Param(p) => r.get(p),
            Scalar::Fixed(v) => T::constant(v),
            Scalar::Coord(p, axis) => c.point(p, r)[axis],
        }
    }
}

/// Where a point goes on an ellipse's axes (planegcs
/// `InternalAlignmentType`, the ellipse's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align {
    PositiveMajor,
    NegativeMajor,
    PositiveMinor,
    NegativeMinor,
    Focus2,
}

/// How two circles' rims are a distance apart, decided where they are
/// drawn and kept. FreeCAD keeps which of two circles
/// one inside the other is the bigger from when the distance was made
/// (`SketchObject::setOrientationDistance`, Sketch.cpp 3829-3839) but
/// picks apart or inside again at every evaluation from the circles as
/// they are (`ConstraintC2CDistance::errorgrad`, Constraints.cpp 2919-
/// 2980), so a radius made past the other's takes a circle drawn apart
/// round the other, or the small one of two concentric circles to the
/// bigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rims {
    /// Each centre outside the other circle: the gap between them.
    Apart,
    /// One inside the other: the gap from the inner out to the outer's
    /// rim, the first the outer where `first_bigger`.
    Inside { first_bigger: bool },
}

/// How a pattern steps from one copy to the next: along
/// a line, from its start to its end; or about an arc's centre (curve
/// index), by its sweep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Step {
    Line(Point, Point),
    Arc(usize),
}

/// One row.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Eq {
    /// A row of a sketch in space (`crate::space`).
    Space(crate::space::SpaceEq),
    /// `a - ratio b` (planegcs `Equal`, `Proportional`).
    Equal {
        a: Scalar,
        b: Scalar,
        ratio: f64,
    },
    /// `b - a - d` (`Difference`).
    Difference {
        a: Scalar,
        b: Scalar,
        d: f64,
    },
    /// `|p1 p2| - d` (`P2PDistance`; a point on a circle reads the radius
    /// as `d`).
    P2PDistance {
        p1: Point,
        p2: Point,
        d: Scalar,
    },
    /// The way from `p1` to `p2` at `angle + da` (`P2PAngle`).
    P2PAngle {
        p1: Point,
        p2: Point,
        angle: f64,
        da: f64,
    },
    /// `p` at `d` from the line, on the side `ccw` says (`P2LDistance`;
    /// a line tangent to a circle reads the radius as `d`).
    P2LDistance {
        p: Point,
        l1: Point,
        l2: Point,
        d: Scalar,
        ccw: bool,
    },
    PointOnLine {
        p: Point,
        l1: Point,
        l2: Point,
    },
    PointOnPerpBisector {
        p: Point,
        l1: Point,
        l2: Point,
    },
    /// How far `a2` is from `a1` along the line `b1 b2` (mm): two points
    /// symmetric about a line are at one place along it.
    Along {
        a1: Point,
        a2: Point,
        b1: Point,
        b2: Point,
    },
    /// The angle from the line `a1 a2` to the line `b1 b2`, less `angle`
    /// (radians, in (-π, π]): planegcs's `L2LAngle`; Parallel (0 or π) and
    /// Perpendicular (±π/2) too.
    L2LAngle {
        a1: Point,
        a2: Point,
        b1: Point,
        b2: Point,
        angle: f64,
    },
    MidpointOnLine {
        a1: Point,
        a2: Point,
        b1: Point,
        b2: Point,
    },
    TangentCircumf {
        c1: Point,
        c2: Point,
        r1: Scalar,
        r2: Scalar,
        internal: bool,
    },
    PointOnEllipse {
        p: Point,
        e: usize,
    },
    EllipseTangentLine {
        l1: Point,
        l2: Point,
        e: usize,
    },
    /// A point at one of an ellipse's axis ends or its second focus, by
    /// x (`axis` 0) or y (`InternalAlignmentPoint2Ellipse`).
    Point2Ellipse {
        e: usize,
        p: Point,
        align: Align,
        axis: usize,
    },
    /// Two ellipses' major radii equal (`EqualMajorAxesConic`).
    EqualMajor {
        e1: usize,
        e2: usize,
    },
    /// A point's coordinate on a B-spline at its parameter `u`, an unknown
    /// (`PointOnBSpline`, homogeneous: the point times the weight).
    PointOnSpline {
        p: Point,
        axis: usize,
        u: Scalar,
        c: usize,
    },
    /// A B-spline's parameter `u`, an unknown, at the curve's point
    /// nearest `p`: the curve's direction there square to the way to `p`
    /// (the foot of the perpendicular), in millimetres along the curve.
    /// One row, which pins the parameter and holds nothing else: where the
    /// other relations put `p` on the curve, the parameter is its own
    /// there, with neither a row too many nor a freedom (a tangent via a
    /// spline's end).
    SplineFoot {
        p: Point,
        u: Scalar,
        c: usize,
    },
    /// The angle between two curves' normals at a point (`AngleViaPoint`,
    /// `AngleViaTwoPoints` where `p2` differs, `AngleViaPointAndParam`
    /// where `u1` is set): `end1`/`end2` say which end of a B-spline the
    /// point is.
    Angle {
        c1: CurveRef,
        c2: CurveRef,
        p1: Point,
        p2: Point,
        u1: Option<Scalar>,
        u2: Option<Scalar>,
        end1: Option<bool>,
        end2: Option<bool>,
        angle: f64,
    },
    EqualLineLength {
        a1: Point,
        a2: Point,
        b1: Point,
        b2: Point,
    },
    /// Two circles' rims `d` apart, the way they were drawn (`Rims`).
    C2CDistance {
        c1: usize,
        c2: usize,
        d: f64,
        rims: Rims,
    },
    C2LDistance {
        c: usize,
        l: CurveRef,
        d: f64,
        ccw: bool,
        internal: bool,
    },
    P2CDistance {
        p: Point,
        c: usize,
        d: f64,
    },
    ArcLength {
        c: usize,
        d: f64,
    },
    /// Two curves' curvatures equal at the ends where they meet
    /// (`EqualCurvature`, the app's patch 0007); `same` is the tangency's
    /// way (its angle 0, not π).
    EqualCurvature {
        c1: usize,
        end1: bool,
        c2: usize,
        end2: bool,
        same: bool,
    },
    /// A curve's curvature at an end equal to another's where that end
    /// lies along it (`on`); `same` as for [`Eq::EqualCurvature`].
    CurvatureOn {
        c1: usize,
        end1: bool,
        on: Bend,
        same: bool,
    },
    /// Flow on a plane (G3), past an
    /// [`Eq::EqualCurvature`]: how fast the two curves' curvatures change
    /// along them at the ends where they meet, alike. A signed curvature's
    /// rate by arc length reads the same whichever way a curve runs, so it
    /// needs no `same`. Times `scale`, a length squared, so it is met as
    /// closely as a curvature or a length is ([`crate::solve::MET`]).
    EqualRate {
        c1: usize,
        end1: bool,
        c2: usize,
        end2: bool,
        scale: f64,
    },
    /// As [`Eq::EqualRate`], a curve's end on another where it lies along
    /// it (`on`), past a [`Eq::CurvatureOn`].
    RateOn {
        c1: usize,
        end1: bool,
        on: Bend,
        scale: f64,
    },
    /// A knot's point, a fixed combination of the poles round it
    /// (`WeightedLinearCombination`).
    KnotPoint {
        p: Point,
        axis: usize,
        c: usize,
        start: usize,
        factors: Vec<f64>,
    },
    /// A line along a B-spline at a knot (`SlopeAtBSplineKnot`).
    SlopeAtKnot {
        c: usize,
        l: CurveRef,
        start: usize,
        factors: Vec<f64>,
        slopes: Vec<f64>,
        scale: f64,
    },
    /// A control point's circle's radius is its weight, `e^s` (planegcs
    /// holds them `Equal`; here the weight's parameter is its log).
    WeightRadius {
        r: Scalar,
        c: usize,
        pole: usize,
    },
    /// A parameter held where it is (what a Fix holds of its geometry).
    Hold {
        param: usize,
        value: f64,
    },
    /// A pattern's copy's point: `to` where `from` goes
    /// by `k` steps, its `axis` coordinate.
    Patterned {
        from: Point,
        to: Point,
        step: Step,
        k: f64,
        axis: usize,
    },
    /// A pattern's copy's angle (an arc's start or end, an elliptical
    /// arc's): the original's, turned by `k` times the step arc's sweep
    /// where `turn` names it, a whole turn on the same.
    PatternedAngle {
        from: Scalar,
        to: Scalar,
        turn: Option<(usize, f64)>,
    },
    /// An offset's point, its `axis` coordinate: the
    /// B-spline `off` at its own parameter `at` where the curve `src` (a
    /// B-spline, an ellipse or an elliptical arc) is at `u` moved `d`
    /// along its normal, to the left of the way it runs (`d` less than 0:
    /// its right). An offset is fitted on its source's parameter, so `u`
    /// is `at` where the offset follows its source; an unknown where an
    /// end of it is cut where another curve's offset meets it.
    OffsetPoint {
        off: usize,
        at: f64,
        src: usize,
        u: Scalar,
        d: f64,
        axis: usize,
    },
    /// An offset's round: the arc `arc`'s start (`end`
    /// false) or end straight out from its centre along the normal of the
    /// curve `c` at its start or end (`c_end`), or, `at` given, of the
    /// B-spline `c` at that parameter (a sharp knot's way in or out),
    /// where the round meets that curve's offset: the cross of the two
    /// ways, each a unit.
    SquareTo {
        arc: usize,
        end: bool,
        c: usize,
        c_end: bool,
        at: Option<f64>,
    },
}

/// Where `p` goes by `k` steps: moved along the step
/// line `k` times its way, or turned about the step arc's centre `k`
/// times its sweep.
fn stepped<T: Num>(curves: &Curves, step: Step, k: f64, p: P<T>, r: &mut impl Read<T>) -> P<T> {
    match step {
        Step::Line(s1, s2) => {
            let d = sub(curves.point(s2, r), curves.point(s1, r));
            [p[0] + d[0].scale(k), p[1] + d[1].scale(k)]
        }
        Step::Arc(c) => {
            let at = curves.at(c);
            let centre = [r.get(at), r.get(at + 1)];
            let turn = (r.get(at + 4) - r.get(at + 3)).scale(k);
            let (sin, cos) = (turn.sin(), turn.cos());
            let v = sub(p, centre);
            [
                centre[0] + v[0] * cos - v[1] * sin,
                centre[1] + v[0] * sin + v[1] * cos,
            ]
        }
    }
}

fn line_area<T: Num>(p0: P<T>, l1: P<T>, l2: P<T>) -> (T, T) {
    let (x0, y0, x1, y1, x2, y2) = (p0[0], p0[1], l1[0], l1[1], l2[0], l2[1]);
    let dx = x2 - x1;
    let dy = y2 - y1;
    let d = (dx * dx + dy * dy).sqrt();
    let area = -x0 * dy + y0 * dx + x1 * y2 - x2 * y1;
    (area, d)
}

/// The signed curvature of a curve at an end, as its parameter runs
/// (patch 0007's `endCurvatureDual`): a clamped B-spline's from its end
/// control points (The NURBS Book 3.3), an arc's `1/r`, a line's none.
fn end_curvature<T: Num>(curves: &Curves, c: usize, at_end: bool, r: &mut impl Read<T>) -> T {
    match curves.kind(c) {
        Kind::BSpline(s) => {
            let p = s.degree;
            let n = s.poles - 1;
            let t = &s.flat;
            if p < 2 || n < 2 || s.periodic || t.len() != n + p + 2 {
                return T::constant(0.0);
            }
            let idx = if at_end { [n, n - 1, n - 2] } else { [0, 1, 2] };
            let mut h = [[T::constant(0.0); 3]; 3];
            for (k, &i) in idx.iter().enumerate() {
                let (q, w) = curves.pole(c, i, r);
                h[k] = [q[0] * w, q[1] * w, w];
            }
            let (c1, c2, c3) = if at_end {
                let b = t[n + 1];
                (
                    p as f64 / (b - t[n]),
                    p as f64 / (b - t[n - 1]),
                    (p - 1) as f64 / (b - t[n]),
                )
            } else {
                let a = t[p];
                (
                    p as f64 / (t[p + 1] - a),
                    p as f64 / (t[p + 2] - a),
                    (p - 1) as f64 / (t[p + 1] - a),
                )
            };
            let mut a0 = [T::constant(0.0); 3];
            let mut a1 = [T::constant(0.0); 3];
            let mut a2 = [T::constant(0.0); 3];
            for k in 0..3 {
                a0[k] = h[0][k];
                if at_end {
                    let last = (h[0][k] - h[1][k]).scale(c1);
                    let before = (h[1][k] - h[2][k]).scale(c2);
                    a1[k] = last;
                    a2[k] = (last - before).scale(c3);
                } else {
                    let first = (h[1][k] - h[0][k]).scale(c1);
                    let next = (h[2][k] - h[1][k]).scale(c2);
                    a1[k] = first;
                    a2[k] = (next - first).scale(c3);
                }
            }
            let w = a0[2];
            let cx = a0[0] / w;
            let cy = a0[1] / w;
            let d1x = (a1[0] - a1[2] * cx) / w;
            let d1y = (a1[1] - a1[2] * cy) / w;
            let d2x = (a2[0] - (a1[2] * d1x).scale(2.0) - a2[2] * cx) / w;
            let d2y = (a2[1] - (a1[2] * d1y).scale(2.0) - a2[2] * cy) / w;
            let speed2 = d1x * d1x + d1y * d1y;
            if speed2.value() < 1e-300 {
                return T::constant(0.0);
            }
            let cube = speed2 * speed2.sqrt();
            (d1x * d2y - d1y * d2x) / cube
        }
        // an arc runs counter-clockwise
        Kind::Circle | Kind::Arc => T::constant(1.0) / curves.circle(c, r).1,
        // and a piece of an ellipse as its parameter does
        Kind::EllipticalArc => {
            let at = curves.at(c);
            let u = r.get(at + if at_end { 6 } else { 5 });
            let (cv, f1, b) = curves.ellipse(c, r);
            let a = Curves::major(cv, f1, b);
            let (su, cu) = (u.sin(), u.cos());
            let q = (a * su).square() + (b * cu).square();
            a * b / (q * q.sqrt())
        }
        _ => T::constant(0.0),
    }
}

/// A curve as bent where something lies along it, for
/// [`Eq::CurvatureOn`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Bend {
    /// A line: none.
    Straight,
    /// A circle or an arc: `1/r`.
    Round(usize),
    /// An ellipse or a piece of one, at the point `p` on it.
    Ellipse(usize, Point),
    /// A B-spline at its parameter `u`, an unknown.
    Spline(usize, Scalar),
}

/// A B-spline's signed curvature at `u`, `u` a number with a slope
/// (The NURBS Book 4.2, in homogeneous coordinates).
fn spline_curvature_at<T: Num>(curves: &Curves, c: usize, u: T, r: &mut impl Read<T>) -> T {
    let Kind::BSpline(s) = curves.kind(c) else {
        return T::constant(0.0);
    };
    let p = s.degree;
    if p < 2 {
        return T::constant(0.0);
    }
    let start = s.start_pole(u.value());
    let k = start + p;
    let n = p + 1;
    let mut h: [Vec<T>; 3] = [
        Vec::with_capacity(n),
        Vec::with_capacity(n),
        Vec::with_capacity(n),
    ];
    for i in 0..n {
        let (q, w) = curves.pole(c, start + i, r);
        h[0].push(q[0] * w);
        h[1].push(q[1] * w);
        h[2].push(w);
    }
    let flat = &s.flat;
    // each of x w, y w and w, and its first two derivatives at u
    let derived = |d: &[T]| -> (T, T, T) {
        let mut v = d.to_vec();
        let value = crate::geom::spline_value_at(u, k, p, &mut v, flat);
        let e: Vec<T> = (1..n)
            .map(|i| (d[i] - d[i - 1]).scale(p as f64 / (flat[start + i + p] - flat[start + i])))
            .collect();
        let mut v = e.clone();
        let first = crate::geom::spline_value_at(u, k, p - 1, &mut v, flat);
        let mut f: Vec<T> = (0..e.len() - 1)
            .map(|j| {
                (e[j + 1] - e[j])
                    .scale((p - 1) as f64 / (flat[start + j + p + 1] - flat[start + j + 2]))
            })
            .collect();
        let second = crate::geom::spline_value_at(u, k, p - 2, &mut f, flat);
        (value, first, second)
    };
    let (x, x1, x2) = derived(&h[0]);
    let (y, y1, y2) = derived(&h[1]);
    let (w, w1, w2) = derived(&h[2]);
    let (cx, cy) = (x / w, y / w);
    let d1x = (x1 - w1 * cx) / w;
    let d1y = (y1 - w1 * cy) / w;
    let d2x = (x2 - (w1 * d1x).scale(2.0) - w2 * cx) / w;
    let d2y = (y2 - (w1 * d1y).scale(2.0) - w2 * cy) / w;
    let speed2 = d1x * d1x + d1y * d1y;
    if speed2.value() < 1e-300 {
        return T::constant(0.0);
    }
    (d1x * d2y - d1y * d2x) / (speed2 * speed2.sqrt())
}

/// An ellipse's curvature at its point `p` (counter-clockwise, as its
/// parameter runs): `a b / (r1 r2)^(3/2)`, `r1` and `r2` how far `p` is
/// from its foci.
fn ellipse_curvature_at<T: Num>(curves: &Curves, c: usize, p: Point, r: &mut impl Read<T>) -> T {
    let (cv, f1, b) = curves.ellipse(c, r);
    let a = Curves::major(cv, f1, b);
    let f2 = [cv[0].scale(2.0) - f1[0], cv[1].scale(2.0) - f1[1]];
    let q = curves.point(p, r);
    let product = length(sub(q, f1)) * length(sub(q, f2));
    a * b / (product * product.sqrt())
}

/// How fast a signed curvature changes by arc length, from a curve's first
/// three derivatives by its own parameter: `κ = (v × a) / |v|³`, so
/// `dκ/ds = (v × j) / |v|⁴ - 3 (v × a)(v · a) / |v|⁶`. Reversing the curve
/// changes the sign of `κ` and of `s` both, so this reads the same either way.
fn rate_of<T: Num>(v: P<T>, a: P<T>, j: P<T>) -> T {
    let s2 = dot(v, v);
    if s2.value() < 1e-300 {
        return T::constant(0.0);
    }
    let s4 = s2 * s2;
    let turn = v[0] * a[1] - v[1] * a[0];
    let jerk = v[0] * j[1] - v[1] * j[0];
    jerk / s4 - (turn * dot(v, a)).scale(3.0) / (s4 * s2)
}

/// A rational curve's first three derivatives from its homogeneous ones
/// (`x w`, `y w`, `w` and theirs): `C = A / w`, `C' = (A' - w' C) / w`,
/// `C'' = (A'' - 2 w' C' - w'' C) / w`,
/// `C''' = (A''' - 3 w' C'' - 3 w'' C' - w''' C) / w`.
fn rational_derivatives<T: Num>(h: [[T; 3]; 4]) -> [P<T>; 3] {
    let w = h[0][2];
    let c0 = [h[0][0] / w, h[0][1] / w];
    let mut c1 = [T::constant(0.0); 2];
    let mut c2 = [T::constant(0.0); 2];
    let mut c3 = [T::constant(0.0); 2];
    for k in 0..2 {
        c1[k] = (h[1][k] - h[1][2] * c0[k]) / w;
        c2[k] = (h[2][k] - (h[1][2] * c1[k]).scale(2.0) - h[2][2] * c0[k]) / w;
        c3[k] = (h[3][k]
            - (h[1][2] * c2[k]).scale(3.0)
            - (h[2][2] * c1[k]).scale(3.0)
            - h[3][2] * c0[k])
            / w;
    }
    [c1, c2, c3]
}

/// How fast a curve's signed curvature changes by arc length at an end, as
/// its parameter runs (Flow on a plane): a clamped
/// B-spline's from its four end control points (their derivatives' control
/// points, The NURBS Book 3.3), a piece of an ellipse's from where its end is,
/// a line's and an arc's none.
fn end_rate<T: Num>(curves: &Curves, c: usize, at_end: bool, r: &mut impl Read<T>) -> T {
    match curves.kind(c) {
        Kind::BSpline(s) => {
            let p = s.degree;
            let n = s.poles - 1;
            let t = &s.flat;
            if p < 2 || n < 2 || s.periodic || t.len() != n + p + 2 {
                return T::constant(0.0);
            }
            // the control points nearest the end, in the curve's own order:
            // three, or four where it bends unevenly (a cubic or more)
            let m = if p >= 3 && n >= 3 { 4 } else { 3 };
            let first = if at_end { n + 1 - m } else { 0 };
            let mut q: Vec<[T; 3]> = (0..m)
                .map(|k| {
                    let (pt, w) = curves.pole(c, first + k, r);
                    [pt[0] * w, pt[1] * w, w]
                })
                .collect();
            // the k-th derivative's control points from the (k-1)-th's:
            // `(p - k + 1) / (t[i + p + 1] - t[i + k]) (Q[i + 1] - Q[i])`
            let mut at = [[T::constant(0.0); 3]; 4];
            at[0] = if at_end { q[m - 1] } else { q[0] };
            for k in 1..=3 {
                if q.len() < 2 || k > p {
                    break;
                }
                q = (0..q.len() - 1)
                    .map(|j| {
                        let i = first + j;
                        let f = (p - k + 1) as f64 / (t[i + p + 1] - t[i + k]);
                        [
                            (q[j + 1][0] - q[j][0]).scale(f),
                            (q[j + 1][1] - q[j][1]).scale(f),
                            (q[j + 1][2] - q[j][2]).scale(f),
                        ]
                    })
                    .collect();
                at[k] = if at_end { q[q.len() - 1] } else { q[0] };
            }
            let [d1, d2, d3] = rational_derivatives(at);
            rate_of(d1, d2, d3)
        }
        Kind::EllipticalArc => {
            let at = curves.at(c);
            let u = r.get(at + if at_end { 6 } else { 5 });
            let (cv, f1, b) = curves.ellipse(c, r);
            let a = Curves::major(cv, f1, b);
            // `x = a cos u`, `y = b sin u`: `κ = a b / q^(3/2)` with
            // `q = a² sin² u + b² cos² u`, so `dκ/ds = -3 a b (a² - b²) sin u cos u / q³`
            let (su, cu) = (u.sin(), u.cos());
            let q = (a * su).square() + (b * cu).square();
            -(a * b * (a.square() - b.square()) * su * cu).scale(3.0) / (q * q * q)
        }
        _ => T::constant(0.0),
    }
}

/// How fast an ellipse's curvature changes by arc length at its point `p`
/// (counter-clockwise, as its parameter runs): with `X` and `Y` where `p` is
/// along its major and minor axes, `dκ/ds = -3 (a² - b²) X Y / q³`,
/// `q = a² Y² / b² + b² X² / a²`.
fn ellipse_rate_at<T: Num>(curves: &Curves, c: usize, p: Point, r: &mut impl Read<T>) -> T {
    let (cv, f1, b) = curves.ellipse(c, r);
    let a = Curves::major(cv, f1, b);
    let focal = sub(f1, cv);
    let f = length(focal);
    // a circle: no major axis, and its bend never changes
    if f.value() < 1e-12 {
        return T::constant(0.0);
    }
    let major = [focal[0] / f, focal[1] / f];
    let d = sub(curves.point(p, r), cv);
    let x = dot(d, major);
    let y = dot(d, rot90ccw(major));
    let q = (a * y / b).square() + (b * x / a).square();
    -((a.square() - b.square()) * x * y).scale(3.0) / (q * q * q)
}

/// A B-spline's rate of signed curvature by arc length at `u`, `u` a number
/// with a slope ([`spline_curvature_at`], one derivative further).
fn spline_rate_at<T: Num>(curves: &Curves, c: usize, u: T, r: &mut impl Read<T>) -> T {
    let Kind::BSpline(s) = curves.kind(c) else {
        return T::constant(0.0);
    };
    let p = s.degree;
    if p < 2 {
        return T::constant(0.0);
    }
    let start = s.start_pole(u.value());
    let k = start + p;
    let flat = &s.flat;
    // each of x w, y w and w, and its first three derivatives at u
    let derived = |d: Vec<T>| -> [T; 4] {
        let mut out = [T::constant(0.0); 4];
        let mut level = d;
        for (order, slot) in out.iter_mut().enumerate() {
            if order > p || level.is_empty() {
                break;
            }
            let mut v = level.clone();
            *slot = spline_value_at(u, k, p - order, &mut v, flat);
            if order == p || order == 3 {
                break;
            }
            // the next derivative's control points over this span
            let deg = p - order;
            level = (0..level.len() - 1)
                .map(|j| {
                    let i = start + j + order;
                    (level[j + 1] - level[j]).scale(deg as f64 / (flat[i + deg + 1] - flat[i + 1]))
                })
                .collect();
        }
        out
    };
    let mut h: [Vec<T>; 3] = [vec![], vec![], vec![]];
    for i in 0..=p {
        let (q, w) = curves.pole(c, start + i, r);
        h[0].push(q[0] * w);
        h[1].push(q[1] * w);
        h[2].push(w);
    }
    let [x, y, w] = h.map(derived);
    let at: [[T; 3]; 4] = std::array::from_fn(|o| [x[o], y[o], w[o]]);
    let [d1, d2, d3] = rational_derivatives(at);
    rate_of(d1, d2, d3)
}

/// A curve's signed curvature at an end, plain.
pub(crate) fn curvature_at_end(curves: &Curves, c: usize, at_end: bool) -> f64 {
    end_curvature(curves, c, at_end, &mut crate::geom::Plain(&curves.values))
}

/// A curve as it is drawn (`whole`: an arc or a piece of an ellipse the whole
/// way round), as samples with its way at each: what [`contact_seeds`] looks
/// along.
fn samples_of(curves: &Curves, c: usize, whole: bool) -> Vec<([f64; 2], [f64; 2])> {
    let mut r = crate::geom::Plain(&curves.values);
    let n: usize = 96;
    let at = |t: f64, r: &mut crate::geom::Plain| -> [f64; 2] {
        match curves.kind(c) {
            Kind::Point => curves.point(Point::Params(curves.at(c)), r),
            Kind::Line => {
                let (a, b) = curves.line(CurveRef::Curve(c), r);
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            }
            Kind::Circle | Kind::Arc => {
                let (cv, rad) = curves.circle(c, r);
                let (a0, a1) = if matches!(curves.kind(c), Kind::Arc) && !whole {
                    let at = curves.at(c);
                    (r.get(at + 3), r.get(at + 4))
                } else {
                    (0.0, std::f64::consts::TAU)
                };
                let a = a0 + (a1 - a0) * t;
                [cv[0] + rad * a.cos(), cv[1] + rad * a.sin()]
            }
            Kind::Ellipse | Kind::EllipticalArc => {
                let (a0, a1) = if matches!(curves.kind(c), Kind::EllipticalArc) && !whole {
                    let at = curves.at(c);
                    (r.get(at + 5), r.get(at + 6))
                } else {
                    (0.0, std::f64::consts::TAU)
                };
                curves.ellipse_value(c, a0 + (a1 - a0) * t, r)
            }
            Kind::BSpline(s) => {
                let (a, b) = s.domain();
                curves.spline_point(c, a + (b - a) * t, r)
            }
        }
    };
    let points: Vec<[f64; 2]> = (0..=n).map(|i| at(i as f64 / n as f64, &mut r)).collect();
    (0..=n)
        .map(|i| {
            let (p, q) = (points[i.saturating_sub(1)], points[(i + 1).min(n)]);
            (points[i], [q[0] - p[0], q[1] - p[1]])
        })
        .collect()
}

/// Where two curves as drawn may touch, the likeliest first: of the places
/// along them, the one where they are near and nearest to running the same way
/// (two that cross have no gap at the crossing, and are no nearer to tangent
/// there); then, by how near they come, the other places they come near. What
/// a tangent of two such curves starts from: where they touch already is among
/// them, whichever the likeliest looks.
pub(crate) fn contact_seeds(curves: &Curves, a: usize, b: usize) -> Vec<[f64; 2]> {
    let (sa, sb) = (samples_of(curves, a, false), samples_of(curves, b, false));
    // how far apart to weigh against how far from running together: a
    // quarter of the size of the smaller
    let size = |s: &[([f64; 2], [f64; 2])]| -> f64 {
        s.windows(2)
            .map(|w| (w[1].0[0] - w[0].0[0]).hypot(w[1].0[1] - w[0].0[1]))
            .sum()
    };
    let weigh = 0.25 * size(&sa).min(size(&sb)).max(1e-6);
    let mut best: Option<(f64, [f64; 2])> = None;
    for (p, u) in &sa {
        let lu = u[0].hypot(u[1]).max(1e-12);
        for (q, v) in &sb {
            let d = (p[0] - q[0]).hypot(p[1] - q[1]);
            let lv = v[0].hypot(v[1]).max(1e-12);
            let sin = ((u[0] * v[1] - u[1] * v[0]) / (lu * lv)).abs();
            let score = d + weigh * sin;
            if best.as_ref().is_none_or(|b| score < b.0) {
                best = Some((score, [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]));
            }
        }
    }
    let mut out: Vec<[f64; 2]> = best.map(|b| b.1).into_iter().collect();
    // the places the distance dips, the deepest first, each curve carried as
    // far as the relation holds it: along a B-spline or an ellipse, to the
    // other's line or circle where it has one
    let is_exact = |c: usize| matches!(curves.kind(c), Kind::Line | Kind::Circle | Kind::Arc);
    let (along, other) = if is_exact(a) { (b, a) } else { (a, b) };
    let walk = samples_of(curves, along, true);
    let others = samples_of(curves, other, true);
    let mut r = crate::geom::Plain(&curves.values);
    let nearest: Vec<(f64, [f64; 2])> = walk
        .iter()
        .map(|(p, _)| {
            let q: [f64; 2] = match curves.kind(other) {
                Kind::Line => {
                    let (s, e) = curves.line(CurveRef::Curve(other), &mut r);
                    let d = [e[0] - s[0], e[1] - s[1]];
                    let l2 = (d[0] * d[0] + d[1] * d[1]).max(1e-18);
                    let t = ((p[0] - s[0]) * d[0] + (p[1] - s[1]) * d[1]) / l2;
                    [s[0] + d[0] * t, s[1] + d[1] * t]
                }
                Kind::Circle | Kind::Arc => {
                    let (c, rad) = curves.circle(other, &mut r);
                    let d = [p[0] - c[0], p[1] - c[1]];
                    let l = d[0].hypot(d[1]).max(1e-12);
                    [c[0] + d[0] / l * rad, c[1] + d[1] / l * rad]
                }
                _ => others
                    .iter()
                    .map(|(q, _)| *q)
                    .min_by(|x, y| {
                        (x[0] - p[0])
                            .hypot(x[1] - p[1])
                            .total_cmp(&(y[0] - p[0]).hypot(y[1] - p[1]))
                    })
                    .unwrap_or(*p),
            };
            (
                (p[0] - q[0]).hypot(p[1] - q[1]),
                [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0],
            )
        })
        .collect();
    out.extend(dips(&nearest));
    out
}

/// Of the places along a curve, each with how far it is from the other curve
/// and the place between them, those where the distance dips, the deepest
/// first, at most four.
fn dips(nearest: &[(f64, [f64; 2])]) -> Vec<[f64; 2]> {
    let n = nearest.len();
    let mut dips: Vec<(f64, [f64; 2])> = (0..n)
        .filter(|&i| {
            let d = nearest[i].0;
            (i == 0 || nearest[i - 1].0 >= d) && (i + 1 == n || nearest[i + 1].0 >= d)
        })
        .map(|i| nearest[i])
        .collect();
    dips.sort_by(|x, y| x.0.total_cmp(&y.0));
    dips.into_iter().take(4).map(|d| d.1).collect()
}

/// [`contact_seeds`] of curve `c` and an axis (`vertical` the V axis): the place along the curve nearest to running along the
/// axis close to it, then where the curve comes nearest the axis.
pub(crate) fn axis_contact_seeds(curves: &Curves, vertical: bool, c: usize) -> Vec<[f64; 2]> {
    // how far a place is off the axis, and its foot on it
    let off = |p: [f64; 2]| if vertical { p[0].abs() } else { p[1].abs() };
    let foot = |p: [f64; 2]| if vertical { [0.0, p[1]] } else { [p[0], 0.0] };
    let half = |p: [f64; 2]| {
        let q = foot(p);
        [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]
    };
    let samples = samples_of(curves, c, false);
    let size: f64 = samples
        .windows(2)
        .map(|w| (w[1].0[0] - w[0].0[0]).hypot(w[1].0[1] - w[0].0[1]))
        .sum();
    let weigh = 0.25 * size.max(1e-6);
    let mut best: Option<(f64, [f64; 2])> = None;
    for (p, u) in &samples {
        let lu = u[0].hypot(u[1]).max(1e-12);
        // the sine of the angle the curve makes with the axis
        let sin = if vertical { u[0] / lu } else { u[1] / lu }.abs();
        let score = off(*p) + weigh * sin;
        if best.as_ref().is_none_or(|b| score < b.0) {
            best = Some((score, half(*p)));
        }
    }
    let mut out: Vec<[f64; 2]> = best.map(|b| b.1).into_iter().collect();
    let nearest: Vec<(f64, [f64; 2])> = samples_of(curves, c, true)
        .iter()
        .map(|(p, _)| (off(*p), half(*p)))
        .collect();
    out.extend(dips(&nearest));
    out
}

impl Eq {
    /// The residual (0 when it holds).
    pub fn residual<T: Num>(&self, curves: &Curves, r: &mut impl Read<T>) -> T {
        match self {
            Eq::Space(row) => row.residual(curves, r),
            Eq::Equal { a, b, ratio } => a.read(curves, r) - b.read(curves, r).scale(*ratio),
            Eq::Difference { a, b, d } => b.read(curves, r) - a.read(curves, r) - T::constant(*d),
            Eq::P2PDistance { p1, p2, d } => {
                let a = curves.point(*p1, r);
                let b = curves.point(*p2, r);
                length(sub(a, b)) - d.read(curves, r)
            }
            Eq::P2PAngle { p1, p2, angle, da } => {
                let a = curves.point(*p1, r);
                let b = curves.point(*p2, r);
                let d = sub(b, a);
                let ang = angle + da;
                let (sa, ca) = ang.sin_cos();
                let x = d[0].scale(ca) + d[1].scale(sa);
                let y = -d[0].scale(sa) + d[1].scale(ca);
                y.atan2(x)
            }
            Eq::P2LDistance { p, l1, l2, d, ccw } => {
                let (area, len) = line_area(
                    curves.point(*p, r),
                    curves.point(*l1, r),
                    curves.point(*l2, r),
                );
                let dist = d.read(curves, r).abs();
                area / len - if *ccw { dist } else { -dist }
            }
            Eq::PointOnLine { p, l1, l2 } => {
                let (area, len) = line_area(
                    curves.point(*p, r),
                    curves.point(*l1, r),
                    curves.point(*l2, r),
                );
                area / len
            }
            Eq::PointOnPerpBisector { p, l1, l2 } => {
                let p0 = curves.point(*p, r);
                let p1 = curves.point(*l1, r);
                let p2 = curves.point(*l2, r);
                let d1 = sub(p0, p1);
                let d2 = sub(p0, p2);
                let dd = normalized(sub(p2, p1));
                dot(d1, dd) + dot(d2, dd)
            }
            Eq::Along { a1, a2, b1, b2 } => {
                let d = sub(curves.point(*a2, r), curves.point(*a1, r));
                let u = normalized(sub(curves.point(*b2, r), curves.point(*b1, r)));
                dot(d, u)
            }
            Eq::L2LAngle {
                a1,
                a2,
                b1,
                b2,
                angle,
            } => {
                let d1 = sub(curves.point(*a2, r), curves.point(*a1, r));
                let d2 = sub(curves.point(*b2, r), curves.point(*b1, r));
                let a = d1[1].atan2(d1[0]) + T::constant(*angle);
                let (ca, sa) = (a.cos(), a.sin());
                let x2 = d2[0] * ca + d2[1] * sa;
                let y2 = -d2[0] * sa + d2[1] * ca;
                y2.atan2(x2)
            }
            Eq::MidpointOnLine { a1, a2, b1, b2 } => {
                let p = curves.point(*a1, r);
                let q = curves.point(*a2, r);
                let mid = [(p[0] + q[0]).scale(0.5), (p[1] + q[1]).scale(0.5)];
                let (area, len) = line_area(mid, curves.point(*b1, r), curves.point(*b2, r));
                area / len
            }
            Eq::TangentCircumf {
                c1,
                c2,
                r1,
                r2,
                internal,
            } => {
                let d = sub(curves.point(*c1, r), curves.point(*c2, r));
                let dsq = d[0] * d[0] + d[1] * d[1];
                let (r1, r2) = (r1.read(curves, r), r2.read(curves, r));
                // concentric, tangency is equal radii (planegcs, its
                // singularity handled so)
                if dsq.value() < 1e-14 {
                    return r1 - r2;
                }
                if *internal {
                    dsq - (r1 - r2) * (r1 - r2)
                } else {
                    dsq - (r1 + r2) * (r1 + r2)
                }
            }
            Eq::PointOnEllipse { p, e } => {
                let p0 = curves.point(*p, r);
                let (c, f1, b) = curves.ellipse(*e, r);
                let two = T::constant(2.0);
                length(sub(p0, f1))
                    + length([p0[0] + f1[0] - two * c[0], p0[1] + f1[1] - two * c[1]])
                    - two * (b * b + dot(sub(f1, c), sub(f1, c))).sqrt()
            }
            Eq::EllipseTangentLine { l1, l2, e } => {
                let p1 = curves.point(*l1, r);
                let p2 = curves.point(*l2, r);
                let (c, f1, b) = curves.ellipse(*e, r);
                let f2 = [c[0].scale(2.0) - f1[0], c[1].scale(2.0) - f1[1]];
                let nl = normalized(rot90ccw(sub(p2, p1)));
                let dist = dot(sub(f1, p1), nl);
                let f1m = [
                    f1[0] - (dist * nl[0]).scale(2.0),
                    f1[1] - (dist * nl[1]).scale(2.0),
                ];
                length(sub(f2, f1m)) - Curves::major(c, f1, b).scale(2.0)
            }
            Eq::Point2Ellipse { e, p, align, axis } => {
                let (c, f1, b) = curves.ellipse(*e, r);
                let pv = curves.point(*p, r);
                let emaj = normalized(sub(f1, c));
                let emin = rot90ccw(emaj);
                let a = Curves::major(c, f1, b);
                let poa = match align {
                    Align::PositiveMajor => [c[0] + emaj[0] * a, c[1] + emaj[1] * a],
                    Align::NegativeMajor => [c[0] - emaj[0] * a, c[1] - emaj[1] * a],
                    Align::PositiveMinor => [c[0] + emin[0] * b, c[1] + emin[1] * b],
                    Align::NegativeMinor => [c[0] - emin[0] * b, c[1] - emin[1] * b],
                    Align::Focus2 => [c[0].scale(2.0) - f1[0], c[1].scale(2.0) - f1[1]],
                };
                pv[*axis] - poa[*axis]
            }
            Eq::EqualMajor { e1, e2 } => {
                let (c1, f1, b1) = curves.ellipse(*e1, r);
                let (c2, f2, b2) = curves.ellipse(*e2, r);
                Curves::major(c2, f2, b2) - Curves::major(c1, f1, b1)
            }
            Eq::PointOnSpline { p, axis, u, c } => {
                let Kind::BSpline(s) = curves.kind(*c) else {
                    return T::constant(0.0);
                };
                let u = u.read(curves, r);
                let start = s.start_pole(u.value());
                let k = start + s.degree;
                let mut d = Vec::with_capacity(s.degree + 1);
                let mut dw = Vec::with_capacity(s.degree + 1);
                for i in 0..=s.degree {
                    let (q, w) = curves.pole(*c, start + i, r);
                    d.push(q[*axis] * w);
                    dw.push(w);
                }
                let sum = spline_value_at(u, k, s.degree, &mut d, &s.flat);
                let wsum = spline_value_at(u, k, s.degree, &mut dw, &s.flat);
                // the true distance, not planegcs's `p w - x w`: multiplied
                // by the weight, a point far off is met by the weight going
                // to nothing, which the least squares then stays at
                curves.point(*p, r)[*axis] - sum / wsum
            }
            Eq::SplineFoot { p, u, c } => {
                if !matches!(curves.kind(*c), Kind::BSpline(_)) {
                    return T::constant(0.0);
                }
                let u = u.read(curves, r);
                // homogeneous: (p w - x) . t = (p - C) . C' w^3, and
                // w |t| = |C'| w^3
                let (x, w) = curves.spline_homogeneous_at(*c, u, r);
                let t = curves.spline_tangent_at(*c, u, r);
                let q = curves.point(*p, r);
                let off = [q[0] * w - x[0], q[1] * w - x[1]];
                dot(off, t) / (w * length(t))
            }
            Eq::Angle {
                c1,
                c2,
                p1,
                p2,
                u1,
                u2,
                end1,
                end2,
                angle,
            } => {
                let normal = |crv: &CurveRef,
                              p: &Point,
                              u: &Option<Scalar>,
                              end: &Option<bool>,
                              r: &mut _|
                 -> P<T> {
                    match (u, crv) {
                        (Some(u), CurveRef::Curve(c)) => {
                            let u = u.read(curves, r);
                            rot90ccw(curves.spline_tangent_at(*c, u, r))
                        }
                        _ => {
                            let at = curves.point(*p, r);
                            curves.normal(*crv, at, *end, r)
                        }
                    }
                };
                let n1 = normal(c1, p1, u1, end1, r);
                let n2 = normal(c2, p2, u2, end2, r);
                let (sa, ca) = angle.sin_cos();
                let n1r = [
                    n1[0].scale(ca) - n1[1].scale(sa),
                    n1[0].scale(sa) + n1[1].scale(ca),
                ];
                (-n2[0] * n1r[1] + n2[1] * n1r[0]).atan2(n2[0] * n1r[0] + n2[1] * n1r[1])
            }
            Eq::EqualLineLength { a1, a2, b1, b2 } => {
                let v1 = sub(curves.point(*a1, r), curves.point(*a2, r));
                let v2 = sub(curves.point(*b1, r), curves.point(*b2, r));
                length(v2) - length(v1)
            }
            Eq::C2CDistance { c1, c2, d, rims } => {
                let (ct1, r1) = curves.circle(*c1, r);
                let (ct2, r2) = curves.circle(*c2, r);
                let l = length(sub(ct1, ct2));
                match rims {
                    Rims::Apart => l - (r2 + r1 + T::constant(*d)),
                    Rims::Inside { first_bigger } => {
                        let (big, small) = if *first_bigger { (r1, r2) } else { (r2, r1) };
                        big - (small + l + T::constant(*d))
                    }
                }
            }
            Eq::C2LDistance {
                c,
                l,
                d,
                ccw,
                internal,
            } => {
                let (ct, rad) = curves.circle(*c, r);
                let (p1, p2) = curves.line(*l, r);
                let v_line = sub(p2, p1);
                let v_p1ct = sub(ct, p1);
                let area = cross(v_line, v_p1ct);
                let h = area / length(v_line);
                let target = if *internal {
                    rad - T::constant(d.abs())
                } else {
                    rad + T::constant(d.abs())
                };
                (if *ccw { target } else { -target }) - h
            }
            Eq::P2CDistance { p, c, d } => {
                let (ct, rad) = curves.circle(*c, r);
                let l = length(sub(ct, curves.point(*p, r)));
                if l.value() < rad.value() {
                    rad - T::constant(*d) - l
                } else {
                    rad + T::constant(*d) - l
                }
            }
            Eq::ArcLength { c, d } => {
                let at = curves.at(*c);
                let rad = r.get(at + 2);
                let mut start = r.get(at + 3);
                let mut end = r.get(at + 4);
                let tau = std::f64::consts::TAU;
                while start.value() < 0.0 {
                    start = start + T::constant(tau);
                }
                while end.value() < start.value() {
                    end = end + T::constant(tau);
                }
                rad * (end - start) - T::constant(*d)
            }
            Eq::EqualCurvature {
                c1,
                end1,
                c2,
                end2,
                same,
            } => {
                let k1 = end_curvature(curves, *c1, *end1, r);
                let k2 = end_curvature(curves, *c2, *end2, r);
                if *same { k1 - k2 } else { k1 + k2 }
            }
            Eq::CurvatureOn { c1, end1, on, same } => {
                let k1 = end_curvature(curves, *c1, *end1, r);
                let k2 = match on {
                    Bend::Straight => T::constant(0.0),
                    Bend::Round(c) => T::constant(1.0) / curves.circle(*c, r).1,
                    Bend::Ellipse(c, p) => ellipse_curvature_at(curves, *c, *p, r),
                    Bend::Spline(c, u) => {
                        let u = u.read(curves, r);
                        spline_curvature_at(curves, *c, u, r)
                    }
                };
                if *same { k1 - k2 } else { k1 + k2 }
            }
            Eq::EqualRate {
                c1,
                end1,
                c2,
                end2,
                scale,
            } => {
                let k1 = end_rate(curves, *c1, *end1, r);
                let k2 = end_rate(curves, *c2, *end2, r);
                (k1 - k2).scale(*scale)
            }
            Eq::RateOn {
                c1,
                end1,
                on,
                scale,
            } => {
                let k1 = end_rate(curves, *c1, *end1, r);
                let k2 = match on {
                    Bend::Straight | Bend::Round(_) => T::constant(0.0),
                    Bend::Ellipse(c, p) => ellipse_rate_at(curves, *c, *p, r),
                    Bend::Spline(c, u) => {
                        let u = u.read(curves, r);
                        spline_rate_at(curves, *c, u, r)
                    }
                };
                (k1 - k2).scale(*scale)
            }
            Eq::KnotPoint {
                p,
                axis,
                c,
                start,
                factors,
            } => {
                let mut sum = T::constant(0.0);
                let mut wsum = T::constant(0.0);
                for (i, f) in factors.iter().enumerate() {
                    let (q, w) = curves.pole(*c, start + i, r);
                    let wc = w.scale(*f);
                    wsum = wsum + wc;
                    sum = sum + q[*axis] * wc;
                }
                curves.point(*p, r)[*axis] * wsum - sum
            }
            Eq::SlopeAtKnot {
                c,
                l,
                start,
                factors,
                slopes,
                scale,
            } => {
                let zero = T::constant(0.0);
                let (mut xs, mut xss, mut ys, mut yss, mut ws, mut wss) =
                    (zero, zero, zero, zero, zero, zero);
                for i in 0..factors.len() {
                    let (q, w) = curves.pole(*c, start + i, r);
                    let wc = w.scale(factors[i]);
                    let wsc = w.scale(slopes[i]);
                    ws = ws + wc;
                    xs = xs + q[0] * wc;
                    ys = ys + q[1] * wc;
                    wss = wss + wsc;
                    xss = xss + q[0] * wsc;
                    yss = yss + q[1] * wsc;
                }
                let slopex = ws * xss - wss * xs;
                let slopey = ws * yss - wss * ys;
                let (p1, p2) = curves.line(*l, r);
                let dir = normalized(sub(p2, p1));
                (slopex * dir[1] - slopey * dir[0]).scale(*scale)
            }
            Eq::WeightRadius { r: rad, c, pole } => {
                let (_, w) = curves.pole(*c, *pole, r);
                rad.read(curves, r) - w
            }
            Eq::Hold { param, value } => r.get(*param) - T::constant(*value),
            Eq::Patterned {
                from,
                to,
                step,
                k,
                axis,
            } => {
                let p = curves.point(*from, r);
                let at = stepped(curves, *step, *k, p, r);
                curves.point(*to, r)[*axis] - at[*axis]
            }
            Eq::OffsetPoint {
                off,
                at,
                src,
                u,
                d,
                axis,
            } => {
                let p = curves.spline_point(*off, *at, r);
                let u = u.read(curves, r);
                let (q, way) = match curves.kind(*src) {
                    Kind::BSpline(_) => {
                        let (qw, w) = curves.spline_homogeneous_at(*src, u, r);
                        ([qw[0] / w, qw[1] / w], curves.spline_tangent_at(*src, u, r))
                    }
                    Kind::Ellipse | Kind::EllipticalArc => (
                        curves.ellipse_value(*src, u, r),
                        curves.ellipse_tangent(*src, u, r),
                    ),
                    _ => return T::constant(0.0),
                };
                if length(way).value() < 1e-300 {
                    return T::constant(0.0);
                }
                let n = normalized(rot90ccw(way));
                p[*axis] - q[*axis] - n[*axis].scale(*d)
            }
            Eq::SquareTo {
                arc,
                end,
                c,
                c_end,
                at: on,
            } => {
                let at = curves.at(*arc);
                let theta = r.get(at + if *end { 4 } else { 3 });
                let n = match on {
                    Some(u) => rot90ccw(curves.spline_tangent_at(*c, T::constant(*u), r)),
                    None => end_normal(curves, *c, *c_end, r),
                };
                if length(n).value() < 1e-300 {
                    return T::constant(0.0);
                }
                cross([theta.cos(), theta.sin()], normalized(n))
            }
            Eq::PatternedAngle { from, to, turn } => {
                let mut d = to.read(curves, r) - from.read(curves, r);
                if let Some((c, k)) = turn {
                    let at = curves.at(*c);
                    d = d - (r.get(at + 4) - r.get(at + 3)).scale(*k);
                }
                // a whole turn on is the same angle
                let turns = (d.value() / std::f64::consts::TAU).round();
                d - T::constant(turns * std::f64::consts::TAU)
            }
        }
    }

    /// The most unknowns the row can read (a bound, for its dual's slots).
    pub fn bound(&self, curves: &Curves) -> usize {
        let point = |p: &Point| -> usize {
            match p {
                Point::Params(_) => 2,
                Point::Fixed(_) => 0,
                Point::LineMid(_) => 4,
                Point::ArcEnd(..) => 4,
                Point::EllipseEnd(..) => 6,
                Point::SplineEnd(c, _) => match curves.kind(*c) {
                    Kind::BSpline(s) => 3 * (s.degree + 1),
                    _ => 0,
                },
            }
        };
        let scalar = |s: &Scalar| -> usize {
            match s {
                Scalar::Param(_) => 1,
                Scalar::Fixed(_) => 0,
                Scalar::Coord(p, _) => point(p),
            }
        };
        let curve = |c: &CurveRef| -> usize {
            match c {
                CurveRef::Axis(_) => 0,
                CurveRef::Curve(c) => match curves.kind(*c) {
                    Kind::BSpline(s) => 3 * (s.degree + 1),
                    k => curves.curves[*c].len.min(match k {
                        Kind::EllipticalArc => 7,
                        _ => 5,
                    }),
                },
            }
        };
        match self {
            Eq::Space(row) => row.bound(curves),
            Eq::Equal { a, b, .. } | Eq::Difference { a, b, .. } => scalar(a) + scalar(b),
            Eq::P2PDistance { p1, p2, d } => point(p1) + point(p2) + scalar(d),
            Eq::P2PAngle { p1, p2, .. } => point(p1) + point(p2),
            Eq::P2LDistance { p, l1, l2, d, .. } => point(p) + point(l1) + point(l2) + scalar(d),
            Eq::PointOnLine { p, l1, l2 } | Eq::PointOnPerpBisector { p, l1, l2 } => {
                point(p) + point(l1) + point(l2)
            }
            Eq::Along { a1, a2, b1, b2 }
            | Eq::L2LAngle { a1, a2, b1, b2, .. }
            | Eq::MidpointOnLine { a1, a2, b1, b2 }
            | Eq::EqualLineLength { a1, a2, b1, b2 } => {
                point(a1) + point(a2) + point(b1) + point(b2)
            }
            Eq::TangentCircumf { c1, c2, r1, r2, .. } => {
                point(c1) + point(c2) + scalar(r1) + scalar(r2)
            }
            Eq::PointOnEllipse { p, .. } => point(p) + 5,
            Eq::EllipseTangentLine { l1, l2, .. } => point(l1) + point(l2) + 5,
            Eq::Point2Ellipse { p, .. } => point(p) + 5,
            Eq::EqualMajor { .. } => 10,
            Eq::PointOnSpline { p, u, c, .. } | Eq::SplineFoot { p, u, c } => {
                point(p) + scalar(u) + curve(&CurveRef::Curve(*c))
            }
            Eq::Angle {
                c1,
                c2,
                p1,
                p2,
                u1,
                u2,
                ..
            } => {
                curve(c1)
                    + curve(c2)
                    + point(p1)
                    + point(p2)
                    + u1.as_ref().map_or(0, scalar)
                    + u2.as_ref().map_or(0, scalar)
            }
            Eq::C2CDistance { .. } => 6,
            Eq::C2LDistance { l, .. } => 3 + curve(l).min(4),
            Eq::P2CDistance { p, .. } => point(p) + 3,
            Eq::ArcLength { .. } => 5,
            Eq::EqualCurvature { c1, c2, .. } => {
                curve(&CurveRef::Curve(*c1)).min(9) + curve(&CurveRef::Curve(*c2)).min(9)
            }
            Eq::CurvatureOn { c1, on, .. } => {
                curve(&CurveRef::Curve(*c1)).min(9)
                    + match on {
                        Bend::Straight => 0,
                        Bend::Round(_) => 3,
                        Bend::Ellipse(_, p) => 5 + point(p),
                        Bend::Spline(c, u) => curve(&CurveRef::Curve(*c)) + scalar(u),
                    }
            }
            // a rate reads one control point more at an end than a curvature
            Eq::EqualRate { c1, c2, .. } => {
                curve(&CurveRef::Curve(*c1)).min(12) + curve(&CurveRef::Curve(*c2)).min(12)
            }
            Eq::RateOn { c1, on, .. } => {
                curve(&CurveRef::Curve(*c1)).min(12)
                    + match on {
                        Bend::Straight | Bend::Round(_) => 0,
                        Bend::Ellipse(_, p) => 5 + point(p),
                        Bend::Spline(c, u) => curve(&CurveRef::Curve(*c)) + scalar(u),
                    }
            }
            Eq::KnotPoint { p, factors, .. } => point(p) + 3 * factors.len(),
            Eq::SlopeAtKnot { l, factors, .. } => 3 * factors.len() + curve(l).min(4),
            Eq::WeightRadius { r, .. } => scalar(r) + 1,
            Eq::Hold { .. } => 1,
            Eq::Patterned { from, to, step, .. } => {
                point(from)
                    + point(to)
                    + match step {
                        Step::Line(s1, s2) => point(s1) + point(s2),
                        Step::Arc(_) => 4,
                    }
            }
            Eq::PatternedAngle { from, to, turn } => {
                scalar(from) + scalar(to) + if turn.is_some() { 2 } else { 0 }
            }
            Eq::OffsetPoint { off, src, u, .. } => {
                curve(&CurveRef::Curve(*off)) + curve(&CurveRef::Curve(*src)) + scalar(u)
            }
            Eq::SquareTo { c, .. } => 1 + curve(&CurveRef::Curve(*c)),
        }
    }
}

/// A curve's normal at its start or end (`at_end`), not a unit, to the
/// left of the way it runs or the other way (an offset's round only asks
/// its line): a line's square to it, an arc's along its radius there, a
/// B-spline's or an elliptical arc's square to its tangent.
fn end_normal<T: Num>(curves: &Curves, c: usize, at_end: bool, r: &mut impl Read<T>) -> P<T> {
    let at = curves.at(c);
    match curves.kind(c) {
        Kind::Line => {
            let (a, b) = curves.line(CurveRef::Curve(c), r);
            rot90ccw(sub(b, a))
        }
        Kind::Arc => {
            let theta = r.get(at + if at_end { 4 } else { 3 });
            [theta.cos(), theta.sin()]
        }
        Kind::EllipticalArc => {
            let u = r.get(at + if at_end { 6 } else { 5 });
            rot90ccw(curves.ellipse_tangent(c, u, r))
        }
        Kind::BSpline(s) => {
            let (a, b) = s.domain();
            let u = T::constant(if at_end { b } else { a });
            rot90ccw(curves.spline_tangent_at(c, u, r))
        }
        _ => [T::constant(0.0), T::constant(0.0)],
    }
}

/// Reads parameters as duals: an unknown seeded in its slot when its slot
/// falls in the window `[from, from + N)`, everything else a constant.
pub(crate) struct Seeded<'a, const N: usize> {
    pub values: &'a [f64],
    /// What follows other parameters is read through them ([`Curves::carried`]).
    pub carried: &'a [Option<crate::geom::Carried>],
    /// Each parameter's unknown, or `NONE` for a constant.
    pub unknown_of: &'a [u32],
    pub slots: &'a mut Slots,
    pub from: usize,
}

/// No unknown: the parameter is a constant.
pub(crate) const NONE: u32 = u32::MAX;

impl<const N: usize> Read<Dual<N>> for Seeded<'_, N> {
    #[inline]
    fn get(&mut self, p: usize) -> Dual<N> {
        if let Some(Some(c)) = self.carried.get(p) {
            return c.read(self);
        }
        let v = self.values[p];
        let u = self.unknown_of[p];
        if u == NONE {
            return Dual::constant(v);
        }
        let s = self.slots.slot(u as usize);
        if s >= self.from && s < self.from + N {
            Dual::seed(v, s - self.from)
        } else {
            Dual::constant(v)
        }
    }
}

/// A row's value and its gradient: (unknown, slope) pairs, summed where an
/// unknown is read twice, zeros left out.
pub(crate) fn gradient(
    eq: &Eq,
    curves: &Curves,
    unknown_of: &[u32],
    slots: &mut Slots,
    out: &mut Vec<(u32, f64)>,
) -> f64 {
    out.clear();
    let bound = eq.bound(curves);
    if bound <= 4 {
        windows::<4>(eq, curves, unknown_of, slots, out)
    } else if bound <= 8 {
        windows::<8>(eq, curves, unknown_of, slots, out)
    } else if bound <= 16 {
        windows::<16>(eq, curves, unknown_of, slots, out)
    } else {
        windows::<32>(eq, curves, unknown_of, slots, out)
    }
}

fn windows<const N: usize>(
    eq: &Eq,
    curves: &Curves,
    unknown_of: &[u32],
    slots: &mut Slots,
    out: &mut Vec<(u32, f64)>,
) -> f64 {
    let mut from = 0;
    let mut value = f64::NAN;
    loop {
        slots.clear();
        let d: Dual<N> = eq.residual(
            curves,
            &mut Seeded::<N> {
                values: &curves.values,
                carried: &curves.carried,
                unknown_of,
                slots,
                from,
            },
        );
        if from == 0 {
            value = d.v;
        }
        for (k, g) in d.d.iter().enumerate() {
            if *g != 0.0 && g.is_finite() {
                out.push((slots.unknowns[from + k] as u32, *g));
            }
        }
        from += N;
        if slots.unknowns.len() <= from {
            break;
        }
    }
    // each unknown has one slot, so one entry: sorted for the matrix
    out.sort_unstable_by_key(|x| x.0);
    value
}

/// The row's plain value.
pub(crate) fn value_of(eq: &Eq, curves: &Curves) -> f64 {
    eq.residual(curves, &mut crate::geom::Plain(&curves.values))
}

/// The factors of a knot's point among the poles round it, and the first
/// of those poles (`System::addConstraintInternalAlignmentKnotPoint`).
pub(crate) fn knot_factors(curves: &Curves, c: usize, knot: usize) -> Option<(usize, Vec<f64>)> {
    let Kind::BSpline(s) = curves.kind(c) else {
        return None;
    };
    if knot >= s.knots.len() {
        return None;
    }
    let mut numpoles = (s.degree + 1).saturating_sub(s.mults[knot]);
    if numpoles == 0 {
        numpoles = 1;
    }
    let mut start: usize = s.mults[1..=knot].iter().sum();
    if !s.periodic && start >= s.poles {
        start = s.poles - 1;
    }
    let mut factors = vec![1.0 / numpoles as f64; numpoles];
    if numpoles > 1 {
        for (i, f) in factors.iter_mut().enumerate() {
            *f = lin_comb_factor(s, s.knots[knot], start + s.degree, start + i, s.degree);
        }
    }
    Some((start, factors))
}

/// The factors and slope factors of a B-spline's tangent at a knot
/// (`ConstraintSlopeAtBSplineKnot`'s set-up).
pub(crate) fn slope_factors(
    curves: &Curves,
    c: usize,
    knot: usize,
) -> Option<(usize, Vec<f64>, Vec<f64>)> {
    let Kind::BSpline(s) = curves.kind(c) else {
        return None;
    };
    let numpoles = (s.degree + 1).checked_sub(s.mults[knot])?;
    if numpoles < 2 {
        return None;
    }
    let mut start: usize = s.mults[1..=knot].iter().sum();
    if !s.periodic && start >= s.poles {
        start = s.poles - 1;
    }
    let x = s.knots[knot];
    let temp: Vec<f64> = (0..=numpoles)
        .map(|i| {
            lin_comb_factor(s, x, start + s.degree, start + i, s.degree - 1)
                / (s.flat[start + s.degree + i] - s.flat[start + i])
        })
        .collect();
    let factors = (0..numpoles)
        .map(|i| lin_comb_factor(s, x, start + s.degree, start + i, s.degree))
        .collect();
    let slopes = (0..numpoles)
        .map(|i| s.degree as f64 * (temp[i] - temp[i + 1]))
        .collect();
    Some((start, factors, slopes))
}

/// `1/|slope|` at a knot when the system is built (planegcs's rescale).
pub(crate) fn slope_scale(curves: &Curves, c: usize, start: usize, slopes: &[f64]) -> f64 {
    let mut r = crate::geom::Plain(&curves.values);
    let (mut sx, mut sy) = (0.0, 0.0);
    for (i, f) in slopes.iter().enumerate() {
        let (q, _) = curves.pole(c, start + i, &mut r);
        sx += q[0] * f;
        sy += q[1] * f;
    }
    let l = (sx * sx + sy * sy).sqrt();
    if l > 0.0 { 1.0 / l } else { 1.0 }
}

/// The angle from the line `a1 a2` to the line `b1 b2` as they are, in
/// (-π, π].
pub(crate) fn angle_between(curves: &Curves, a1: Point, a2: Point, b1: Point, b2: Point) -> f64 {
    let mut r = crate::geom::Plain(&curves.values);
    let d1 = sub(curves.point(a2, &mut r), curves.point(a1, &mut r));
    let d2 = sub(curves.point(b2, &mut r), curves.point(b1, &mut r));
    cross(d1, d2).atan2(dot(d1, d2))
}

/// A point's place, plain.
pub(crate) fn place(curves: &Curves, p: Point) -> [f64; 2] {
    curves.point(p, &mut crate::geom::Plain(&curves.values))
}

/// A spline's value at a fixed parameter, plain (knot points).
#[allow(dead_code)]
pub(crate) fn spline_at(curves: &Curves, c: usize, u: f64) -> [f64; 2] {
    curves.spline_point(c, u, &mut crate::geom::Plain(&curves.values))
}
