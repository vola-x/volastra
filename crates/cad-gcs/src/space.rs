//! A sketch in space: the same
//! rows, diagnosis and steps as a sketch on a plane ([`crate::solve`],
//! [`crate::diagnose`], the verdict of [`crate::session`]) over three
//! coordinates a point, its relations the sketcher's own
//! (`cad_protocol::sketch::ConstraintKind`).
//!
//! What a relation means here:
//!
//! - **On a plane**: Horizontal, Vertical, a horizontal or vertical distance,
//!   and a distance or an angle whose `third` names a plane
//!   ([`GeoId::plane`]) are read on that plane, the one the view was normal
//!   to when it was added. Three such distances from three planes pin a point
//!   in space. Horizontal with no plane is malformed: it means nothing in
//!   space.
//! - **In space**: the rest, and a distance or an angle with no plane.
//! - **On the model**: a point on a face, a curve's end tangent to it, normal
//!   to it or as curved as it, read through [`Faces`]: each row is the tangent
//!   plane where the point is now, made again and solved again until the
//!   point rests ([`PASSES`]), as the face is OCCT's and no row can read it. An
//!   edge comes in as a curve with its poles held, so its rows are exact.
//!
//! A point's parameter along a curve it is on is an unknown of its own, one a
//! point and a curve, so a tangent and a point-on-curve on the same two share
//! it and are not read as saying the same thing twice.

use crate::build::{Role, Row, System};
use crate::diagnose::{self, Component, Diagnosis};
use crate::eqs::{self, Eq, NONE, Scalar};
use crate::geom::{Curves, Read};
use crate::linalg::SparseVec;
use crate::num::Num;
#[cfg(test)]
use crate::num::Slots;
use crate::session::{self, Solution};
use crate::solve::{self, Outcome, Problem, Target};
use cad_protocol::sketch::{
    Constraint, ConstraintKind as K, GeoId, GeoRef, PointPos, RefSlot, SketchState, SolveStatus,
    SpaceShape,
};
use std::collections::HashMap;

type V3 = [f64; 3];
/// The first of a point's three parameters.
type At = usize;

/// How many times a row of a face is made again where the point came to.
const PASSES: usize = 12;
/// A point has come to rest on a face within this (mm).
const REST: f64 = 1e-7;

/// A face where a point nearest it, as [`Faces`] reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub point: V3,
    /// Out of the face.
    pub normal: V3,
    /// Its second fundamental form there, world (`xx, xy, xz, yy, yz, zz`):
    /// how much it curves along a unit direction `t` is `tᵀ S t`.
    pub form: [f64; 6],
}

/// What a solve asks of the model.
pub trait Faces {
    /// External `external` (a [`SpaceShape::Face`]) nearest `p`, if it can say.
    fn near(&self, external: usize, p: V3) -> Option<Near>;
}

/// No model (a mock's): a relation to a face holds nothing.
pub struct NoFaces;

impl Faces for NoFaces {
    fn near(&self, _: usize, _: V3) -> Option<Near> {
        None
    }
}

fn v<T: Num>(a: V3) -> [T; 3] {
    [T::constant(a[0]), T::constant(a[1]), T::constant(a[2])]
}

fn sub3<T: Num>(a: [T; 3], b: [T; 3]) -> [T; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3<T: Num>(a: [T; 3], b: [T; 3]) -> T {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3<T: Num>(a: [T; 3], b: [T; 3]) -> [T; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn len3<T: Num>(a: [T; 3]) -> T {
    dot3(a, a).sqrt()
}

fn unit3<T: Num>(a: [T; 3]) -> [T; 3] {
    let l = len3(a);
    if l.value() < 1e-300 {
        return a;
    }
    [a[0] / l, a[1] / l, a[2] / l]
}

fn read3<T: Num>(r: &mut impl Read<T>, at: At) -> [T; 3] {
    [r.get(at), r.get(at + 1), r.get(at + 2)]
}

/// A B-spline in space, its poles in the arena from `at`, three to a pole; its
/// weights are constants.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spline3 {
    pub at: At,
    pub poles: usize,
    pub degree: usize,
    /// Its knots, repeated by their multiplicities.
    pub flat: Vec<f64>,
    /// Empty for a plain curve.
    pub weights: Vec<f64>,
}

impl Spline3 {
    fn new(
        at: At,
        poles: usize,
        degree: usize,
        knots: &[f64],
        mults: &[u32],
        weights: &[f64],
    ) -> Option<Spline3> {
        let mut flat = vec![];
        for (k, m) in knots.iter().zip(mults) {
            flat.extend(std::iter::repeat_n(*k, *m as usize));
        }
        (flat.len() == poles + degree + 1 && degree >= 1 && poles > degree).then(|| Spline3 {
            at,
            poles,
            degree,
            flat,
            weights: if weights.iter().all(|w| (*w - 1.0).abs() < 1e-12) {
                vec![]
            } else {
                weights.to_vec()
            },
        })
    }

    fn range(&self) -> (f64, f64) {
        (self.flat[self.degree], self.flat[self.poles])
    }

    /// The knot span `u` falls in, the last one for the end of the range.
    fn span(&self, u: f64) -> usize {
        let p = self.degree;
        let mut k = p;
        while k + 1 < self.poles && self.flat[k + 1] <= u {
            k += 1;
        }
        k
    }

    /// `N[k]` is basis function `span - p + k` of degree `p` at `u`.
    fn basis<T: Num>(&self, span: usize, u: T, p: usize) -> Vec<T> {
        let mut n = vec![T::constant(0.0); p + 1];
        n[0] = T::constant(1.0);
        let mut left = vec![T::constant(0.0); p + 1];
        let mut right = vec![T::constant(0.0); p + 1];
        for j in 1..=p {
            left[j] = u - T::constant(self.flat[span + 1 - j]);
            right[j] = T::constant(self.flat[span + j]) - u;
            let mut saved = T::constant(0.0);
            for r in 0..j {
                let temp = n[r] / (right[r + 1] + left[j - r]);
                n[r] = saved + right[r + 1] * temp;
                saved = left[j - r] * temp;
            }
            n[j] = saved;
        }
        n
    }

    /// The first derivatives of the basis of degree `p` at `span`, from that
    /// of degree `p - 1`, `low`.
    fn slopes<T: Num>(&self, span: usize, p: usize, low: &[T]) -> Vec<T> {
        let t = &self.flat;
        let first = span - p;
        let at = |i: usize| -> T {
            // low[k] is function span - (p - 1) + k
            if i <= first || i > span {
                T::constant(0.0)
            } else {
                low[i - (first + 1)]
            }
        };
        (0..=p)
            .map(|k| {
                let i = first + k;
                let a = t[i + p] - t[i];
                let b = t[i + p + 1] - t[i + 1];
                let left = if a > 0.0 {
                    at(i).scale(p as f64 / a)
                } else {
                    T::constant(0.0)
                };
                let right = if b > 0.0 {
                    at(i + 1).scale(p as f64 / b)
                } else {
                    T::constant(0.0)
                };
                left - right
            })
            .collect()
    }

    /// The curve at `u`, and its first and second derivatives.
    fn at<T: Num>(&self, r: &mut impl Read<T>, u: T) -> [[T; 3]; 3] {
        let [c0, c1, c2, _] = self.ders(r, u, 3);
        [c0, c1, c2]
    }

    /// The curve at `u` and its first three derivatives, for a Flow's rate.
    fn at4<T: Num>(&self, r: &mut impl Read<T>, u: T) -> [[T; 3]; 4] {
        self.ders(r, u, 4)
    }

    /// The curve at `u` and its derivatives, `orders` of them counting the
    /// curve itself (the rest zero).
    fn ders<T: Num>(&self, r: &mut impl Read<T>, u: T, orders: usize) -> [[T; 3]; 4] {
        let p = self.degree;
        let (lo, hi) = self.range();
        let k = self.span(u.value().clamp(lo, hi));
        let zero = || vec![T::constant(0.0); p + 1];
        // the basis's derivatives of order `o`: the degree `p - o` basis
        // raised by `slopes` `o` times
        let mut basis: Vec<Vec<T>> = vec![];
        for o in 0..orders {
            basis.push(if p >= o {
                let mut b = self.basis(k, u, p - o);
                for q in (p - o + 1)..=p {
                    b = self.slopes(k, q, &b);
                }
                b
            } else {
                zero()
            });
        }
        let mut a = [[T::constant(0.0); 3]; 4];
        let mut w = [T::constant(0.0); 4];
        for j in 0..=p {
            let i = k - p + j;
            let pole = read3(r, self.at + 3 * i);
            let weight = self.weights.get(i).copied().unwrap_or(1.0);
            for (o, ders) in basis.iter().enumerate() {
                let f = ders[j].scale(weight);
                w[o] = w[o] + f;
                for x in 0..3 {
                    a[o][x] = a[o][x] + f * pole[x];
                }
            }
        }
        // A = w C: C' = (A' - w' C) / w, C'' = (A'' - 2 w' C' - w'' C) / w,
        // C''' = (A''' - 3 w' C'' - 3 w'' C' - w''' C) / w
        let mut c = [[T::constant(0.0); 3]; 4];
        for x in 0..3 {
            c[0][x] = a[0][x] / w[0];
            if orders > 1 {
                c[1][x] = (a[1][x] - w[1] * c[0][x]) / w[0];
            }
            if orders > 2 {
                c[2][x] = (a[2][x] - (w[1] + w[1]) * c[1][x] - w[2] * c[0][x]) / w[0];
            }
            if orders > 3 {
                c[3][x] = (a[3][x]
                    - w[1].scale(3.0) * c[2][x]
                    - w[2].scale(3.0) * c[1][x]
                    - w[3] * c[0][x])
                    / w[0];
            }
        }
        c
    }

    fn bound(&self) -> usize {
        3 * (self.degree + 1) + 1
    }
}

/// A direction a row reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Dir {
    Between(At, At),
    /// Along a curve at a parameter.
    Along(usize, Scalar),
    /// Along arc [`Round`] at the point `at` of it.
    Round(Round, At),
    Fixed(V3),
}

/// An arc among the parameters: its start, centre and end, and which way its
/// plane faces, for where the three of them cannot say (a half circle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Round {
    start: At,
    center: At,
    end: At,
    facing: V3,
}

impl Round {
    /// Out of its plane, a unit: its facing at a half circle or within
    /// [`HALF_CIRCLE`] of one, where its three points cannot say it.
    fn normal<T: Num>(self, r: &mut impl Read<T>) -> [T; 3] {
        let c = read3(r, self.center);
        let from = sub3(read3(r, self.start), c);
        let n = cross3(from, sub3(read3(r, self.end), c));
        // its radii are one length: |from|² for the two
        if len3(n).value() <= HALF_CIRCLE * dot3(from, from).value() {
            return unit3(v(self.facing));
        }
        unit3(n)
    }
}

/// How near a half circle an arc is, as the sine of the angle between its
/// radii to its ends, where its three points no longer say its plane: the
/// cross product of two radii nearly opposite is the noise in them, and the
/// plane it gave turned at random. A slot on a plane square to no axis took
/// no radius: its half circles' ends a nanometre out of line
/// were read as a plane through that nanometre.
pub(crate) const HALF_CIRCLE: f64 = 1e-6;

impl Dir {
    fn read<T: Num>(self, c: &Curves, r: &mut impl Read<T>) -> [T; 3] {
        match self {
            Dir::Between(a, b) => sub3(read3(r, b), read3(r, a)),
            Dir::Along(s, u) => {
                let u = u.read(c, r);
                c.splines[s].at(r, u)[1]
            }
            Dir::Round(arc, at) => {
                let n = arc.normal(r);
                cross3(n, sub3(read3(r, at), read3(r, arc.center)))
            }
            Dir::Fixed(d) => v(d),
        }
    }

    fn bound(self, c: &Curves) -> usize {
        match self {
            Dir::Between(..) => 6,
            Dir::Along(s, _) => c.splines[s].bound(),
            Dir::Round(..) => 12,
            Dir::Fixed(_) => 0,
        }
    }
}

/// A curve's bend at a parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Bend {
    Straight,
    Of(usize, Scalar),
    /// Round a centre, at a point of the arc.
    About(At, At),
}

impl Bend {
    /// Its curvature vector: toward where it bends, as long as `1/radius`.
    fn read<T: Num>(self, c: &Curves, r: &mut impl Read<T>) -> [T; 3] {
        match self {
            Bend::Straight => v([0.0; 3]),
            Bend::Of(s, u) => {
                let u = u.read(c, r);
                let [_, d1, d2] = c.splines[s].at(r, u);
                let t = unit3(d1);
                let along = dot3(d2, t);
                let speed = dot3(d1, d1);
                [
                    (d2[0] - along * t[0]) / speed,
                    (d2[1] - along * t[1]) / speed,
                    (d2[2] - along * t[2]) / speed,
                ]
            }
            Bend::About(center, at) => {
                let d = sub3(read3(r, center), read3(r, at));
                let l2 = dot3(d, d);
                [d[0] / l2, d[1] / l2, d[2] / l2]
            }
        }
    }

    /// How its curvature vector changes by arc length, the way the curve runs
    /// (a Flow's): `dK/ds` of `K = (a × b) × a / |a|⁴`,
    /// from its first three derivatives `a`, `b`, `d`. Only what lies across
    /// the tangent is ever read, so an arc's, which runs along it (`-κ² T`),
    /// and a line's are nothing.
    fn rate<T: Num>(self, c: &Curves, r: &mut impl Read<T>) -> [T; 3] {
        match self {
            Bend::Straight | Bend::About(..) => v([0.0; 3]),
            Bend::Of(s, u) => {
                let u = u.read(c, r);
                let [_, a, b, d] = c.splines[s].at4(r, u);
                let w = cross3(a, b);
                let aa = dot3(a, a);
                let (a4, a6) = (aa * aa, aa * aa * aa);
                let speed = aa.sqrt();
                let ab = dot3(a, b);
                let k = cross3(w, a);
                let dk = {
                    let p = cross3(cross3(a, d), a);
                    let q = cross3(w, b);
                    [p[0] + q[0], p[1] + q[1], p[2] + q[2]]
                };
                let mut out = [T::constant(0.0); 3];
                for x in 0..3 {
                    out[x] = (dk[x] / a4 - (k[x] * ab).scale(4.0) / a6) / speed;
                }
                out
            }
        }
    }

    fn bound(self, c: &Curves) -> usize {
        match self {
            Bend::Straight => 0,
            Bend::Of(s, _) => c.splines[s].bound(),
            Bend::About(..) => 6,
        }
    }
}

/// The two directions square to `e`, from a reference not along it, fixed when
/// the row is made so a row's meaning does not jump as `e` turns.
fn across<T: Num>(e: [T; 3], reference: V3, which: u8) -> [T; 3] {
    let e = unit3(e);
    let first = unit3(cross3(e, v(reference)));
    if which == 0 { first } else { cross3(e, first) }
}

/// An axis not near `d`.
fn reference_for(d: V3) -> V3 {
    let a = [d[0].abs(), d[1].abs(), d[2].abs()];
    if a[0] <= a[1] && a[0] <= a[2] {
        [1.0, 0.0, 0.0]
    } else if a[1] <= a[2] {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// The rows of a sketch in space.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SpaceEq {
    /// `(b - a)·dir - d`.
    Along { a: At, b: At, dir: V3, d: f64 },
    /// How far `a` to `b` is, seen on a plane of axes `(x, y)`, else in space.
    Apart {
        a: At,
        b: At,
        plane: Option<(V3, V3)>,
        d: f64,
    },
    /// How far `p` is from the line through `a` and `b`, likewise.
    FromLine {
        p: At,
        a: At,
        b: At,
        plane: Option<(V3, V3)>,
        d: f64,
    },
    /// `d` square to `e`: a component of `d` made a unit across `e`, 0 when
    /// they are in line.
    InLine {
        d: Dir,
        e: Dir,
        reference: V3,
        which: u8,
    },
    /// The cosine of the angle from `d` to `e`, seen on a plane or in space,
    /// less `cos`.
    Cosine {
        d: Dir,
        e: Dir,
        plane: Option<(V3, V3)>,
        cos: f64,
    },
    /// `a` to `b` as long as `c` to `d`.
    SameLength { a: At, b: At, c: At, d: At },
    /// `p` on the plane through `q` of normal `n`.
    OnPlane { p: At, q: V3, n: V3 },
    /// `p` in the plane of an arc.
    InPlaneOf { p: At, arc: Round },
    /// How much `bend` curves toward `n`, scaled, less `k`.
    BendsBy {
        bend: Bend,
        n: V3,
        k: f64,
        scale: f64,
    },
    /// The bends of `a` and `b` across a tangent `t`, the same, scaled.
    SameBend {
        a: Bend,
        b: Bend,
        t: Dir,
        reference: V3,
        which: u8,
        scale: f64,
    },
    /// The rates of `a`'s and `b`'s bends across a tangent `t`
    /// ([`Bend::rate`]), the same, scaled; `b`'s read the way `a` runs on
    /// (`sign`, -1 where `b` runs the other way there). A Flow's.
    SameRate {
        a: Bend,
        b: Bend,
        t: Dir,
        reference: V3,
        which: u8,
        sign: f64,
        scale: f64,
    },
    /// Axis `axis` of `p` and of a curve at a parameter, the same.
    OnSpline {
        p: At,
        curve: usize,
        u: Scalar,
        axis: usize,
    },
    /// Axis `axis` of `p` and of `a + t (b - a)`, the same.
    OnLine {
        p: At,
        a: At,
        b: At,
        t: usize,
        axis: usize,
    },
    /// Axis `axis` of `p` and the middle of `a` and `b`, the same.
    Middle { p: At, a: At, b: At, axis: usize },
    /// Axis `axis` of the middle of `p` and `q`, and `a + t (b - a)`, the same.
    MiddleOnLine {
        p: At,
        q: At,
        a: At,
        b: At,
        t: usize,
        axis: usize,
    },
}

impl SpaceEq {
    pub(crate) fn residual<T: Num>(&self, c: &Curves, r: &mut impl Read<T>) -> T {
        let seen = |d: [T; 3], plane: &Option<(V3, V3)>| -> [T; 3] {
            match plane {
                Some((x, y)) => {
                    let (u, w) = (dot3(d, v(*x)), dot3(d, v(*y)));
                    [u, w, T::constant(0.0)]
                }
                None => d,
            }
        };
        match self {
            SpaceEq::Along { a, b, dir, d } => {
                dot3(sub3(read3(r, *b), read3(r, *a)), v(*dir)) - T::constant(*d)
            }
            SpaceEq::Apart { a, b, plane, d } => {
                len3(seen(sub3(read3(r, *b), read3(r, *a)), plane)) - T::constant(*d)
            }
            SpaceEq::FromLine { p, a, b, plane, d } => {
                let (o, e) = (read3(r, *a), read3(r, *b));
                let along = unit3(seen(sub3(e, o), plane));
                let to = seen(sub3(read3(r, *p), o), plane);
                len3(cross3(to, along)) - T::constant(*d)
            }
            SpaceEq::InLine {
                d,
                e,
                reference,
                which,
            } => {
                let dd = unit3(d.read(c, r));
                let ee = e.read(c, r);
                dot3(dd, across(ee, *reference, *which))
            }
            SpaceEq::Cosine { d, e, plane, cos } => {
                let dd = unit3(seen(d.read(c, r), plane));
                let ee = unit3(seen(e.read(c, r), plane));
                dot3(dd, ee) - T::constant(*cos)
            }
            SpaceEq::SameLength { a, b, c: c1, d } => {
                len3(sub3(read3(r, *b), read3(r, *a))) - len3(sub3(read3(r, *d), read3(r, *c1)))
            }
            SpaceEq::OnPlane { p, q, n } => dot3(sub3(read3(r, *p), v(*q)), v(*n)),
            SpaceEq::InPlaneOf { p, arc } => {
                let n = arc.normal(r);
                dot3(sub3(read3(r, *p), read3(r, arc.center)), n)
            }
            SpaceEq::BendsBy { bend, n, k, scale } => {
                (dot3(bend.read(c, r), v(*n)) - T::constant(*k)).scale(*scale)
            }
            SpaceEq::SameBend {
                a,
                b,
                t,
                reference,
                which,
                scale,
            } => {
                let gap = sub3(a.read(c, r), b.read(c, r));
                let tt = t.read(c, r);
                dot3(gap, across(tt, *reference, *which)).scale(*scale)
            }
            SpaceEq::SameRate {
                a,
                b,
                t,
                reference,
                which,
                sign,
                scale,
            } => {
                let other = b.rate(c, r);
                let mine = a.rate(c, r);
                let gap = [
                    mine[0] - other[0].scale(*sign),
                    mine[1] - other[1].scale(*sign),
                    mine[2] - other[2].scale(*sign),
                ];
                let tt = t.read(c, r);
                dot3(gap, across(tt, *reference, *which)).scale(*scale)
            }
            SpaceEq::OnSpline { p, curve, u, axis } => {
                let u = u.read(c, r);
                let on = c.splines[*curve].at(r, u)[0];
                r.get(*p + *axis) - on[*axis]
            }
            SpaceEq::OnLine { p, a, b, t, axis } => {
                let (o, e) = (r.get(*a + *axis), r.get(*b + *axis));
                let t = r.get(*t);
                r.get(*p + *axis) - (o + t * (e - o))
            }
            SpaceEq::Middle { p, a, b, axis } => {
                r.get(*p + *axis) - (r.get(*a + *axis) + r.get(*b + *axis)).scale(0.5)
            }
            SpaceEq::MiddleOnLine {
                p,
                q,
                a,
                b,
                t,
                axis,
            } => {
                let (o, e) = (r.get(*a + *axis), r.get(*b + *axis));
                let t = r.get(*t);
                (r.get(*p + *axis) + r.get(*q + *axis)).scale(0.5) - (o + t * (e - o))
            }
        }
    }

    pub(crate) fn bound(&self, c: &Curves) -> usize {
        match self {
            SpaceEq::Along { .. } | SpaceEq::Apart { .. } => 6,
            SpaceEq::FromLine { .. } => 9,
            SpaceEq::InLine { d, e, .. } | SpaceEq::Cosine { d, e, .. } => d.bound(c) + e.bound(c),
            SpaceEq::SameLength { .. } => 12,
            SpaceEq::OnPlane { .. } => 3,
            SpaceEq::InPlaneOf { .. } => 12,
            SpaceEq::BendsBy { bend, .. } => bend.bound(c),
            SpaceEq::SameBend { a, b, t, .. } | SpaceEq::SameRate { a, b, t, .. } => {
                a.bound(c) + b.bound(c) + t.bound(c)
            }
            SpaceEq::OnSpline { curve, .. } => 3 + c.splines[*curve].bound(),
            SpaceEq::OnLine { .. } | SpaceEq::Middle { .. } => 3,
            SpaceEq::MiddleOnLine { .. } => 5,
        }
    }
}

/// Where a curve of the sketch is among the parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Point(At),
    Line(At, At),
    /// The curve's place in [`Curves::splines`], its first pole and its last.
    Spline(usize, At, At),
    Circle(At),
    Arc(Round),
    /// A whole circle: its seam, its centre and a point of it
    /// a quarter round on, which hold its plane as an arc's three points do.
    Whole(Round),
    /// A face: which external.
    Face(usize),
    /// A shape the solver cannot read, or an axis with no plane.
    None,
}

struct Builder<'a> {
    state: &'a SketchState,
    faces: &'a dyn Faces,
    sys: System,
    own: Vec<Place>,
    external: Vec<Place>,
    /// A point's parameter along a curve, one a point and a curve.
    feet: HashMap<(At, i32), (Foot, bool)>,
    /// Each parameter along a spline, and the spline's place in
    /// [`Curves::splines`]: what a drag keeps within the spline's span.
    spans: Vec<(usize, usize)>,
    on_face: Vec<(At, usize)>,
    fixed3: HashMap<[u64; 3], At>,
    /// Whether a row reads a face.
    reads_face: bool,
    /// The rows of the relation being read.
    rel: usize,
    role: Role,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Foot {
    Line(usize),
    Spline(usize),
    Round,
}

fn get3(values: &[f64], at: At) -> V3 {
    [values[at], values[at + 1], values[at + 2]]
}

impl Builder<'_> {
    fn push(&mut self, values: &[f64], fixed: bool, owner: usize) -> At {
        let at = self.sys.curves.values.len();
        self.sys.curves.values.extend_from_slice(values);
        self.sys
            .fixed
            .extend(std::iter::repeat_n(fixed, values.len()));
        self.sys
            .owner
            .extend(std::iter::repeat_n(owner, values.len()));
        at
    }

    fn constant(&mut self, p: V3) -> At {
        let key = [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
        if let Some(at) = self.fixed3.get(&key) {
            return *at;
        }
        let at = self.push(&p, true, usize::MAX);
        self.fixed3.insert(key, at);
        at
    }

    fn place(&mut self, shape: &SpaceShape, external: Option<usize>, owner: usize) -> Place {
        let fixed = external.is_some();
        let point = |b: &mut Self, p: &V3| b.push(p, fixed, owner);
        match shape {
            SpaceShape::Point { at } => Place::Point(point(self, at)),
            SpaceShape::Line { start, end } => {
                let a = point(self, start);
                let b = point(self, end);
                Place::Line(a, b)
            }
            SpaceShape::Circle { center, .. } => Place::Circle(point(self, center)),
            SpaceShape::Arc {
                start,
                center,
                end,
                normal,
            } => {
                let arc = Round {
                    start: point(self, start),
                    center: point(self, center),
                    end: point(self, end),
                    facing: *normal,
                };
                // the engine's own: a circle's two radii are one
                if !fixed {
                    let role = std::mem::replace(&mut self.role, Role::Internal);
                    self.space(SpaceEq::SameLength {
                        a: arc.center,
                        b: arc.start,
                        c: arc.center,
                        d: arc.end,
                    });
                    self.role = role;
                }
                Place::Arc(arc)
            }
            SpaceShape::WholeCircle {
                start,
                center,
                normal,
            } => {
                // a point a quarter round from its seam, as far out: with the
                // seam and the centre, its plane, which then turns as freely
                // as an arc's
                let on = shape.circle_quarter().unwrap_or(*start);
                let quarter = sub3(on, *center);
                let round = Round {
                    start: point(self, start),
                    center: point(self, center),
                    end: point(self, &on),
                    facing: *normal,
                };
                // the engine's own: the quarter as far out as the seam and
                // square to it, and the seam kept from spinning round its
                // axis, which changes nothing of the circle; so a circle
                // alone has six freedoms, its centre, its plane and its
                // radius
                if !fixed {
                    let role = std::mem::replace(&mut self.role, Role::Internal);
                    self.space(SpaceEq::SameLength {
                        a: round.center,
                        b: round.start,
                        c: round.center,
                        d: round.end,
                    });
                    self.space(SpaceEq::Cosine {
                        d: Dir::Between(round.center, round.start),
                        e: Dir::Between(round.center, round.end),
                        plane: None,
                        cos: 0.0,
                    });
                    self.space(SpaceEq::Along {
                        a: round.center,
                        b: round.start,
                        dir: unit3(quarter),
                        d: 0.0,
                    });
                    self.role = role;
                }
                Place::Whole(round)
            }
            SpaceShape::BSpline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
            } => {
                let at = self.sys.curves.values.len();
                for p in poles {
                    point(self, p);
                }
                match Spline3::new(
                    at,
                    poles.len(),
                    *degree as usize,
                    knots,
                    multiplicities,
                    weights,
                ) {
                    Some(s) => {
                        self.sys.curves.splines.push(s);
                        Place::Spline(
                            self.sys.curves.splines.len() - 1,
                            at,
                            at + 3 * (poles.len() - 1),
                        )
                    }
                    None => Place::None,
                }
            }
            SpaceShape::Face => external.map_or(Place::None, Place::Face),
        }
    }

    fn row(&mut self, eq: Eq) {
        self.sys.rows.push(Row {
            eq,
            rel: self.rel,
            role: self.role,
        });
    }

    fn space(&mut self, eq: SpaceEq) {
        self.row(Eq::Space(eq));
    }

    fn same(&mut self, a: At, b: At) {
        for axis in 0..3 {
            self.row(Eq::Equal {
                a: Scalar::Param(a + axis),
                b: Scalar::Param(b + axis),
                ratio: 1.0,
            });
        }
    }

    fn values(&self, at: At) -> V3 {
        get3(&self.sys.curves.values, at)
    }

    /// The plane a relation is read on, as `(origin, x, y, normal)`.
    fn plane_of(&self, r: Option<GeoRef>) -> Option<[V3; 4]> {
        let k = r?.geo.as_plane()?;
        Some(self.state.space.as_ref()?.planes.get(k)?.frame)
    }

    fn target(&mut self, g: GeoId, plane: Option<[V3; 4]>) -> Place {
        if g.0 >= 0 {
            return self.own.get(g.0 as usize).copied().unwrap_or(Place::None);
        }
        if g.is_external() {
            return self
                .external
                .get((-3 - g.0) as usize)
                .copied()
                .unwrap_or(Place::None);
        }
        // an axis is the plane's, which the origin is on
        let Some([o, x, y, _]) = plane else {
            return Place::None;
        };
        let along = if g == GeoId::H_AXIS { x } else { y };
        let a = self.constant(o);
        let b = self.constant([o[0] + along[0], o[1] + along[1], o[2] + along[2]]);
        Place::Line(a, b)
    }

    /// The point a reference names.
    fn point(&mut self, r: GeoRef, plane: Option<[V3; 4]>) -> Option<At> {
        if r.geo.is_axis() && matches!(r.pos, PointPos::Start | PointPos::Mid) {
            let o = plane.map_or([0.0; 3], |p| p[0]);
            return Some(self.constant(o));
        }
        match (self.target(r.geo, plane), r.pos) {
            (Place::Point(a), _) => Some(a),
            (Place::Line(a, _), PointPos::Start) => Some(a),
            (Place::Line(_, b), PointPos::End) => Some(b),
            (Place::Spline(_, a, _), PointPos::Start) => Some(a),
            (Place::Spline(_, _, b), PointPos::End) => Some(b),
            (Place::Circle(a), PointPos::Mid) => Some(a),
            (Place::Arc(arc), PointPos::Start) => Some(arc.start),
            (Place::Arc(arc), PointPos::End) => Some(arc.end),
            (Place::Arc(arc), PointPos::Mid) => Some(arc.center),
            (Place::Whole(round), PointPos::Mid) => Some(round.center),
            // a whole circle's ends are its seam, where a view that sees it
            // as the closed spline it looks like has them
            (Place::Whole(round), PointPos::Start | PointPos::End) => Some(round.start),
            _ => None,
        }
    }

    /// The direction of a curve leaving forward at an end, and its bend there.
    fn end(&mut self, r: GeoRef, plane: Option<[V3; 4]>) -> Option<(Dir, Bend)> {
        match (self.target(r.geo, plane), r.pos) {
            (Place::Line(a, b), PointPos::Start | PointPos::End) => {
                Some((Dir::Between(a, b), Bend::Straight))
            }
            (Place::Spline(s, a, b), PointPos::Start | PointPos::End) => {
                let c = &self.sys.curves.splines[s];
                let (lo, hi) = c.range();
                let dir = if r.pos == PointPos::Start {
                    Dir::Between(a, a + 3)
                } else {
                    Dir::Between(b - 3, b)
                };
                let u = if r.pos == PointPos::Start { lo } else { hi };
                Some((dir, Bend::Of(s, Scalar::Fixed(u))))
            }
            (Place::Arc(arc), PointPos::Start | PointPos::End) => {
                let at = if r.pos == PointPos::Start {
                    arc.start
                } else {
                    arc.end
                };
                Some((Dir::Round(arc, at), Bend::About(arc.center, at)))
            }
            // a whole circle's ends, at its seam
            (Place::Whole(round), PointPos::Start | PointPos::End) => Some((
                Dir::Round(round, round.start),
                Bend::About(round.center, round.start),
            )),
            _ => None,
        }
    }

    /// `p` on curve `geo`: where along it, the rows that say so made once.
    fn foot(&mut self, p: At, geo: GeoId, plane: Option<[V3; 4]>) -> Option<(Dir, Bend)> {
        let place = self.target(geo, plane);
        let foot = match self.feet.get(&(p, geo.0)) {
            Some((f, _)) => *f,
            None => {
                let at = self.values(p);
                let foot = match place {
                    Place::Line(a, b) => {
                        let (o, e) = (self.values(a), self.values(b));
                        let d = sub3(e, o);
                        let t = dot3(sub3(at, o), d) / dot3(d, d).max(1e-300);
                        let t = self.push(&[t], false, usize::MAX);
                        for axis in 0..3 {
                            self.space(SpaceEq::OnLine { p, a, b, t, axis });
                        }
                        Foot::Line(t)
                    }
                    Place::Spline(s, ..) => {
                        let u = nearest_on(&self.sys.curves, s, at);
                        let u = self.push(&[u], false, usize::MAX);
                        self.spans.push((u, s));
                        for axis in 0..3 {
                            self.space(SpaceEq::OnSpline {
                                p,
                                curve: s,
                                u: Scalar::Param(u),
                                axis,
                            });
                        }
                        Foot::Spline(u)
                    }
                    // as far from its centre as its start, in its plane
                    Place::Arc(arc) | Place::Whole(arc) => {
                        self.space(SpaceEq::SameLength {
                            a: arc.center,
                            b: p,
                            c: arc.center,
                            d: arc.start,
                        });
                        self.space(SpaceEq::InPlaneOf { p, arc });
                        Foot::Round
                    }
                    _ => return None,
                };
                self.feet.insert((p, geo.0), (foot, true));
                foot
            }
        };
        Some(match (foot, place) {
            (Foot::Line(_), Place::Line(a, b)) => (Dir::Between(a, b), Bend::Straight),
            (Foot::Spline(u), Place::Spline(s, ..)) => (
                Dir::Along(s, Scalar::Param(u)),
                Bend::Of(s, Scalar::Param(u)),
            ),
            (Foot::Round, Place::Arc(arc) | Place::Whole(arc)) => {
                (Dir::Round(arc, p), Bend::About(arc.center, p))
            }
            _ => return None,
        })
    }

    /// `p` on face `k`, its row made once.
    fn on_face(&mut self, p: At, k: usize) -> Option<Near> {
        let near = self.faces.near(k, self.values(p));
        if !self.on_face.contains(&(p, k)) {
            self.on_face.push((p, k));
            let near = near?;
            self.space(SpaceEq::OnPlane {
                p,
                q: near.point,
                n: near.normal,
            });
        }
        self.reads_face = true;
        near
    }

    fn in_line(&mut self, d: Dir, e: Dir) {
        let now = dir_now(&self.sys.curves, e);
        let reference = reference_for(now);
        for which in 0..2 {
            self.space(SpaceEq::InLine {
                d,
                e,
                reference,
                which,
            });
        }
    }

    fn same_bend(&mut self, a: Bend, b: Bend, t: Dir) {
        let now = dir_now(&self.sys.curves, t);
        let reference = reference_for(now);
        let scale = len3(now).max(1e-9);
        for which in 0..2 {
            self.space(SpaceEq::SameBend {
                a,
                b,
                t,
                reference,
                which,
                scale,
            });
        }
    }

    /// A Flow's rows past an equal curvature: the rates
    /// of `a`'s bend (`d` the way its end runs on) and `b`'s (`e` its tangent
    /// there) the same across the tangent, `b`'s read the way `a` runs.
    fn same_rate(&mut self, a: Bend, b: Bend, d: Dir, e: Dir) {
        // neither can change how fast it bends (an arc, a line): nothing to say
        if !matches!(a, Bend::Of(..)) && !matches!(b, Bend::Of(..)) {
            return;
        }
        let now = dir_now(&self.sys.curves, d);
        let other = dir_now(&self.sys.curves, e);
        let sign = if dot3(now, other) < 0.0 { -1.0 } else { 1.0 };
        let reference = reference_for(now);
        let scale = dot3(now, now).max(1e-18);
        for which in 0..2 {
            self.space(SpaceEq::SameRate {
                a,
                b,
                t: d,
                reference,
                which,
                sign,
                scale,
            });
        }
    }

    /// `c`'s rows; `false` if it is malformed here.
    fn relation(&mut self, c: &Constraint) -> bool {
        // a plane's name in `third`; a symmetry's third is what it is about
        let plane = self.plane_of(c.third);
        let flat = plane.map(|[_, x, y, _]| (x, y));
        let second = c.second;
        match c.kind {
            K::Coincident => {
                let Some(s) = second else { return false };
                // a point coincident with a face: on it
                for (point, other) in [(c.first, s), (s, c.first)] {
                    if let Place::Face(k) = self.target(other.geo, plane) {
                        let Some(p) = self.point(point, plane) else {
                            return false;
                        };
                        self.on_face(p, k);
                        return true;
                    }
                }
                // the middle of a line
                let mid = |b: &mut Self, r: GeoRef| match (b.target(r.geo, plane), r.pos) {
                    (Place::Line(p, q), PointPos::Mid) => Some((p, q)),
                    _ => None,
                };
                if let (Some((a, b)), Some(p)) = (mid(self, s), self.point(c.first, plane)) {
                    for axis in 0..3 {
                        self.space(SpaceEq::Middle { p, a, b, axis });
                    }
                    return true;
                }
                if let (Some((a, b)), Some(p)) = (mid(self, c.first), self.point(s, plane)) {
                    for axis in 0..3 {
                        self.space(SpaceEq::Middle { p, a, b, axis });
                    }
                    return true;
                }
                match (self.point(c.first, plane), self.point(s, plane)) {
                    (Some(a), Some(b)) => {
                        self.same(a, b);
                        true
                    }
                    _ => false,
                }
            }
            K::PointOnCurve => {
                let Some(s) = second else { return false };
                let Some(p) = self.point(c.first, plane) else {
                    return false;
                };
                match self.target(s.geo, plane) {
                    Place::Face(k) => {
                        self.on_face(p, k);
                        true
                    }
                    _ => self.foot(p, s.geo, plane).is_some(),
                }
            }
            // on the plane named: the point, or each that
            // makes the curve, so all of it lies there
            K::OnPlane => {
                let Some([o, _, _, n]) = plane else {
                    return false;
                };
                let ats: Vec<At> = if c.first.pos != PointPos::None {
                    self.point(c.first, plane).into_iter().collect()
                } else {
                    match self.target(c.first.geo, plane) {
                        Place::Point(a) | Place::Circle(a) => vec![a],
                        Place::Line(a, b) => vec![a, b],
                        Place::Spline(_, a, b) => (a..=b).step_by(3).collect(),
                        // a whole circle's seam, centre and quarter: its plane
                        Place::Arc(r) | Place::Whole(r) => vec![r.start, r.center, r.end],
                        Place::Face(_) | Place::None => vec![],
                    }
                };
                if ats.is_empty() {
                    return false;
                }
                for p in ats {
                    self.space(SpaceEq::OnPlane { p, q: o, n });
                }
                true
            }
            K::Horizontal | K::Vertical | K::DistanceX | K::DistanceY => {
                let Some([o, x, y, _]) = plane else {
                    return false;
                };
                let (a, b) = match (self.target(c.first.geo, plane), c.first.pos, second) {
                    (Place::Line(a, b), PointPos::None, None) => (a, b),
                    (_, _, Some(s)) => match (self.point(c.first, plane), self.point(s, plane)) {
                        (Some(a), Some(b)) => (a, b),
                        _ => return false,
                    },
                    // a point alone: from the plane's origin
                    _ => {
                        let Some(b) = self.point(c.first, plane) else {
                            return false;
                        };
                        (self.constant(o), b)
                    }
                };
                let (dir, d) = match c.kind {
                    K::Horizontal => (y, 0.0),
                    K::Vertical => (x, 0.0),
                    K::DistanceX => (x, c.value.unwrap_or(0.0)),
                    _ => (y, c.value.unwrap_or(0.0)),
                };
                self.space(SpaceEq::Along { a, b, dir, d });
                true
            }
            K::Distance => {
                let d = c.value.unwrap_or(0.0);
                let first = self.target(c.first.geo, plane);
                match (first, c.first.pos, second) {
                    (Place::Line(a, b), PointPos::None, None) => {
                        self.space(SpaceEq::Apart {
                            a,
                            b,
                            plane: flat,
                            d,
                        });
                        true
                    }
                    (_, _, Some(s)) => {
                        let line = |b: &mut Self, r: GeoRef| match (b.target(r.geo, plane), r.pos) {
                            (Place::Line(p, q), PointPos::None) => Some((p, q)),
                            _ => None,
                        };
                        if let (Some((a, b)), Some(p)) = (line(self, s), self.point(c.first, plane))
                        {
                            self.space(SpaceEq::FromLine {
                                p,
                                a,
                                b,
                                plane: flat,
                                d,
                            });
                            return true;
                        }
                        match (self.point(c.first, plane), self.point(s, plane)) {
                            (Some(a), Some(b)) => {
                                self.space(SpaceEq::Apart {
                                    a,
                                    b,
                                    plane: flat,
                                    d,
                                });
                                true
                            }
                            _ => false,
                        }
                    }
                    _ => false,
                }
            }
            K::Angle => {
                let Some(s) = second else {
                    // a line against its plane's x axis
                    let (Place::Line(a, b), Some([_, x, _, _])) =
                        (self.target(c.first.geo, plane), plane)
                    else {
                        return false;
                    };
                    let cos = c.value.unwrap_or(0.0).to_radians().cos();
                    self.space(SpaceEq::Cosine {
                        d: Dir::Between(a, b),
                        e: Dir::Fixed(x),
                        plane: flat,
                        cos,
                    });
                    return true;
                };
                match (self.target(c.first.geo, plane), self.target(s.geo, plane)) {
                    (Place::Line(a, b), Place::Line(p, q)) => {
                        let cos = c.value.unwrap_or(0.0).to_radians().cos();
                        // from the ends that meet, when ends were picked
                        let d = if c.first.pos == PointPos::End {
                            Dir::Between(b, a)
                        } else {
                            Dir::Between(a, b)
                        };
                        let e = if s.pos == PointPos::End {
                            Dir::Between(q, p)
                        } else {
                            Dir::Between(p, q)
                        };
                        self.space(SpaceEq::Cosine {
                            d,
                            e,
                            plane: flat,
                            cos,
                        });
                        true
                    }
                    _ => false,
                }
            }
            K::Parallel | K::Perpendicular | K::Collinear => {
                let Some(s) = second else { return false };
                let line = |b: &mut Self, r: GeoRef| match b.target(r.geo, plane) {
                    Place::Line(p, q) => Some((p, q)),
                    _ => None,
                };
                // a curve's end square to a face: normal to it
                if c.kind == K::Perpendicular
                    && let Place::Face(k) = self.target(s.geo, plane)
                {
                    let Some(p) = self.point(c.first, plane) else {
                        return false;
                    };
                    let Some((d, _)) = self.end(c.first, plane) else {
                        return false;
                    };
                    let Some(near) = self.faces.near(k, self.values(p)) else {
                        return true;
                    };
                    self.reads_face = true;
                    self.in_line(d, Dir::Fixed(near.normal));
                    return true;
                }
                // a curve's end and another's end or edge: square where they
                // meet, as a tangent is along
                if c.kind == K::Perpendicular {
                    let (first, other) = if c.first.pos == PointPos::None {
                        (s, c.first)
                    } else {
                        (c.first, s)
                    };
                    if matches!(first.pos, PointPos::Start | PointPos::End) {
                        let Some(p) = self.point(first, plane) else {
                            return false;
                        };
                        let Some((d, _)) = self.end(first, plane) else {
                            return false;
                        };
                        let e = if other.pos != PointPos::None {
                            let Some(q) = self.point(other, plane) else {
                                return false;
                            };
                            let Some((e, _)) = self.end(other, plane) else {
                                return false;
                            };
                            self.same(p, q);
                            e
                        } else {
                            let Some((e, _)) = self.foot(p, other.geo, plane) else {
                                return false;
                            };
                            e
                        };
                        self.space(SpaceEq::Cosine {
                            d,
                            e,
                            plane: None,
                            cos: 0.0,
                        });
                        return true;
                    }
                }
                let (Some((a, b)), Some((p, q))) = (line(self, c.first), line(self, s)) else {
                    return false;
                };
                let (d, e) = (Dir::Between(a, b), Dir::Between(p, q));
                match c.kind {
                    K::Perpendicular => {
                        self.space(SpaceEq::Cosine {
                            d,
                            e,
                            plane: None,
                            cos: 0.0,
                        });
                    }
                    K::Parallel => self.in_line(d, e),
                    _ => {
                        self.in_line(d, e);
                        self.foot(a, s.geo, plane);
                    }
                }
                true
            }
            K::Tangent | K::Curvature | K::Flow => {
                let Some(s) = second else { return false };
                let (first, other) = if c.first.pos == PointPos::None {
                    (s, c.first)
                } else {
                    (c.first, s)
                };
                let Some(p) = self.point(first, plane) else {
                    return false;
                };
                let Some((d, bend)) = self.end(first, plane) else {
                    return false;
                };
                let g3 = c.kind == K::Flow;
                let g2 = c.kind == K::Curvature || g3;
                match self.target(other.geo, plane) {
                    // a face has no one rate its bend changes by
                    Place::Face(_) if g3 => false,
                    Place::Face(k) => {
                        let Some(near) = self.on_face(p, k) else {
                            return true;
                        };
                        let now = dir_now(&self.sys.curves, d);
                        // in the face at the end: a row across its normal
                        self.space(SpaceEq::Cosine {
                            d,
                            e: Dir::Fixed(near.normal),
                            plane: None,
                            cos: 0.0,
                        });
                        if g2 {
                            let t = unit3(now);
                            let [xx, xy, xz, yy, yz, zz] = near.form;
                            let k = xx * t[0] * t[0]
                                + yy * t[1] * t[1]
                                + zz * t[2] * t[2]
                                + 2.0 * (xy * t[0] * t[1] + xz * t[0] * t[2] + yz * t[1] * t[2]);
                            let scale = len3(now).max(1e-9);
                            self.space(SpaceEq::BendsBy {
                                bend,
                                n: near.normal,
                                k,
                                scale,
                            });
                        }
                        true
                    }
                    _ if other.pos != PointPos::None => {
                        let Some(q) = self.point(other, plane) else {
                            return false;
                        };
                        let Some((e, other_bend)) = self.end(other, plane) else {
                            return false;
                        };
                        self.same(p, q);
                        self.in_line(d, e);
                        if g2 {
                            self.same_bend(bend, other_bend, d);
                        }
                        if g3 {
                            self.same_rate(bend, other_bend, d, e);
                        }
                        true
                    }
                    _ => {
                        let Some((e, other_bend)) = self.foot(p, other.geo, plane) else {
                            return false;
                        };
                        self.in_line(d, e);
                        if g2 {
                            self.same_bend(bend, other_bend, d);
                        }
                        if g3 {
                            self.same_rate(bend, other_bend, d, e);
                        }
                        true
                    }
                }
            }
            K::Equal => {
                let Some(s) = second else { return false };
                match (self.target(c.first.geo, plane), self.target(s.geo, plane)) {
                    (Place::Line(a, b), Place::Line(p, q)) => {
                        self.space(SpaceEq::SameLength { a, b, c: p, d: q });
                        true
                    }
                    // a control point's weight: nothing moves it here
                    (Place::Circle(_), Place::Circle(_)) => true,
                    (Place::Arc(x) | Place::Whole(x), Place::Arc(y) | Place::Whole(y)) => {
                        self.space(SpaceEq::SameLength {
                            a: x.center,
                            b: x.start,
                            c: y.center,
                            d: y.start,
                        });
                        true
                    }
                    // a spline and an external one of one make: the same
                    // poles, as on a plane (`build.rs`), what holds a model's
                    // round edge projected; the weights are
                    // no unknowns here, so they are the same already
                    (Place::Spline(i, a, _), Place::Spline(j, b, _))
                        if c.first.geo.is_external() != s.geo.is_external() =>
                    {
                        let (x, y) = (&self.sys.curves.splines[i], &self.sys.curves.splines[j]);
                        let close = |p: &[f64], q: &[f64]| {
                            p.len() == q.len()
                                && p.iter().zip(q).all(|(u, v)| (u - v).abs() <= 1e-7)
                        };
                        let weight = |w: &[f64], k: usize| w.get(k).copied().unwrap_or(1.0);
                        let alike = x.poles == y.poles
                            && x.degree == y.degree
                            && close(&x.flat, &y.flat)
                            && (0..x.poles).all(|k| {
                                (weight(&x.weights, k) - weight(&y.weights, k)).abs() <= 1e-7
                            });
                        if !alike {
                            return false;
                        }
                        for k in 0..x.poles {
                            self.same(a + 3 * k, b + 3 * k);
                        }
                        true
                    }
                    _ => false,
                }
            }
            K::Radius | K::Diameter => {
                let (Place::Arc(arc) | Place::Whole(arc)) = self.target(c.first.geo, plane) else {
                    return false;
                };
                let Some(value) = c.value else { return false };
                let d = if c.kind == K::Diameter {
                    value / 2.0
                } else {
                    value
                };
                self.space(SpaceEq::Apart {
                    a: arc.center,
                    b: arc.start,
                    plane: None,
                    d,
                });
                true
            }
            K::Concentric => {
                let Some(s) = second else { return false };
                let centre = |b: &mut Self, r: GeoRef| match b.target(r.geo, plane) {
                    Place::Arc(arc) | Place::Whole(arc) => Some(arc.center),
                    _ => b.point(r, plane),
                };
                match (centre(self, c.first), centre(self, s)) {
                    (Some(p), Some(q)) => {
                        self.same(p, q);
                        true
                    }
                    _ => false,
                }
            }
            K::Other => true,
            K::Midpoint => {
                let Some(s) = second else { return false };
                let (Some(p), Place::Line(a, b)) =
                    (self.point(c.first, plane), self.target(s.geo, plane))
                else {
                    return false;
                };
                for axis in 0..3 {
                    self.space(SpaceEq::Middle { p, a, b, axis });
                }
                true
            }
            K::Symmetric => {
                let (Some(s), Some(t)) = (second, c.third) else {
                    return false;
                };
                let (Some(p), Some(q)) = (self.point(c.first, plane), self.point(s, plane)) else {
                    return false;
                };
                // about a point, or a line
                if let Some(m) = self.point(t, plane) {
                    for axis in 0..3 {
                        self.space(SpaceEq::Middle {
                            p: m,
                            a: p,
                            b: q,
                            axis,
                        });
                    }
                    return true;
                }
                let Place::Line(a, b) = self.target(t.geo, plane) else {
                    return false;
                };
                let (o, e) = (self.values(a), self.values(b));
                let mid = [
                    (self.values(p)[0] + self.values(q)[0]) / 2.0,
                    (self.values(p)[1] + self.values(q)[1]) / 2.0,
                    (self.values(p)[2] + self.values(q)[2]) / 2.0,
                ];
                let d = sub3(e, o);
                let t0 = dot3(sub3(mid, o), d) / dot3(d, d).max(1e-300);
                let t0 = self.push(&[t0], false, usize::MAX);
                for axis in 0..3 {
                    self.space(SpaceEq::MiddleOnLine {
                        p,
                        q,
                        a,
                        b,
                        t: t0,
                        axis,
                    });
                }
                self.space(SpaceEq::Cosine {
                    d: Dir::Between(p, q),
                    e: Dir::Between(a, b),
                    plane: None,
                    cos: 0.0,
                });
                true
            }
            K::Fix => {
                let places: Vec<At> = match (self.target(c.first.geo, plane), c.first.pos) {
                    (Place::Point(a), _) => vec![a],
                    (Place::Line(a, b), PointPos::None) => vec![a, b],
                    (Place::Spline(s, ..), PointPos::None) => {
                        let sp = &self.sys.curves.splines[s];
                        (0..sp.poles).map(|i| sp.at + 3 * i).collect()
                    }
                    _ => self.point(c.first, plane).into_iter().collect(),
                };
                if places.is_empty() {
                    return false;
                }
                let role = self.role;
                self.role = Role::Hold;
                for at in places {
                    for axis in 0..3 {
                        let value = self.sys.curves.values[at + axis];
                        self.row(Eq::Equal {
                            a: Scalar::Param(at + axis),
                            b: Scalar::Fixed(value),
                            ratio: 1.0,
                        });
                    }
                }
                self.role = role;
                true
            }
            K::InternalAlignment => {
                let Some(s) = second else { return false };
                let Place::Spline(sp, first, _) = self.target(s.geo, plane) else {
                    return false;
                };
                let role = self.role;
                self.role = Role::Internal;
                let done = match self.target(c.first.geo, plane) {
                    // a control point: by its order among the curve's
                    Place::Circle(a) => {
                        let order = self.state.constraints[..self.rel]
                            .iter()
                            .filter(|o| {
                                o.kind == K::InternalAlignment
                                    && o.second.map(|x| x.geo) == Some(s.geo)
                                    && self.is_circle(o.first.geo)
                            })
                            .count();
                        self.same(a, first + 3 * order);
                        true
                    }
                    // a knot's point: by its order
                    Place::Point(a) => {
                        let order = self.state.constraints[..self.rel]
                            .iter()
                            .filter(|o| {
                                o.kind == K::InternalAlignment
                                    && o.second.map(|x| x.geo) == Some(s.geo)
                                    && !self.is_circle(o.first.geo)
                            })
                            .count();
                        let curve = &self.sys.curves.splines[sp];
                        let mut knots: Vec<f64> = curve.flat.clone();
                        knots.dedup();
                        match knots.get(order) {
                            Some(u) => {
                                let u = Scalar::Fixed(*u);
                                for axis in 0..3 {
                                    self.space(SpaceEq::OnSpline {
                                        p: a,
                                        curve: sp,
                                        u,
                                        axis,
                                    });
                                }
                                true
                            }
                            None => false,
                        }
                    }
                    _ => false,
                };
                self.role = role;
                done
            }
            // a sketch's on a plane: no tool makes either in space
            K::Pattern | K::Offset => false,
        }
    }

    fn is_circle(&self, g: GeoId) -> bool {
        g.0 >= 0 && matches!(self.own.get(g.0 as usize), Some(Place::Circle(_)))
    }
}

fn dir_now(c: &Curves, d: Dir) -> V3 {
    d.read(c, &mut crate::geom::Plain(&c.values))
}

/// Where along curve `s` comes nearest `p`.
fn nearest_on(c: &Curves, s: usize, p: V3) -> f64 {
    let curve = &c.splines[s];
    let (lo, hi) = curve.range();
    let mut plain = crate::geom::Plain(&c.values);
    const SAMPLES: usize = 64;
    let mut best = (lo, f64::INFINITY);
    for i in 0..=SAMPLES {
        let u = lo + (hi - lo) * i as f64 / SAMPLES as f64;
        let at = curve.at(&mut plain, u)[0];
        let d = sub3(at, p);
        let d = dot3(d, d);
        if d < best.1 {
            best = (u, d);
        }
    }
    // on along it, Newton's way
    let mut u = best.0;
    for _ in 0..8 {
        let [at, d1, d2] = curve.at(&mut plain, u);
        let r = sub3(at, p);
        let f = dot3(r, d1);
        let df = dot3(d1, d1) + dot3(r, d2);
        if df.abs() < 1e-300 {
            break;
        }
        u = (u - f / df).clamp(lo, hi);
    }
    u
}

struct Made {
    sys: System,
    own: Vec<Place>,
    reads_face: bool,
    /// The builder's: each parameter along a spline, and the spline.
    spans: Vec<(usize, usize)>,
}

fn build(state: &SketchState, faces: &dyn Faces) -> Made {
    let space = state.space.as_deref();
    let empty = Default::default();
    let space_ref: &cad_protocol::sketch::Space = space.unwrap_or(&empty);
    let mut b = Builder {
        state,
        faces,
        sys: System::default(),
        own: vec![],
        external: vec![],
        feet: HashMap::new(),
        spans: vec![],
        on_face: vec![],
        fixed3: HashMap::new(),
        reads_face: false,
        rel: 0,
        role: Role::User,
    };
    for (i, shape) in space_ref.geometry.iter().enumerate() {
        let p = b.place(shape, None, i);
        b.own.push(p);
    }
    for (k, shape) in space_ref.external.iter().enumerate() {
        let p = b.place(shape, Some(k), usize::MAX);
        b.external.push(p);
    }
    for (i, c) in state.constraints.iter().enumerate() {
        if !c.active || !c.driving {
            continue;
        }
        b.rel = i;
        b.role = Role::User;
        if !b.relation(c) {
            b.sys.malformed.push(i);
        }
    }
    b.sys.blocked = vec![false; b.own.len()];
    Made {
        reads_face: b.reads_face,
        own: b.own,
        spans: b.spans,
        sys: b.sys,
    }
}

/// After a drag's step, each point on a spline the step took past an end of
/// its span held at that end and the rest solved again, rounds until none is
/// past (`solve::bounded`, a sketch on a plane's, which reads its splines
/// from the system's curves). Without it a bridge's end dragged past the end
/// of the curve it lies on went on along the curve's extension, and the next
/// step, starting its place on the span again, threw it back along the
/// curve. `false` where it does not solve so.
fn within_spans(
    sys: &mut System,
    spans: &[(usize, usize)],
    params: &[usize],
    rows: &[usize],
) -> bool {
    let first = sys.rows.len();
    let mut ok = true;
    for round in 0.. {
        let mut held = false;
        for &(p, s) in spans {
            if params.binary_search(&p).is_err() {
                continue;
            }
            let Some(curve) = sys.curves.splines.get(s) else {
                continue;
            };
            let (a, b) = curve.range();
            let u = sys.curves.values[p];
            let slack = 1e-9 * (b - a);
            if u < a - slack || u > b + slack {
                sys.rows.push(Row {
                    eq: Eq::Hold {
                        param: p,
                        value: u.clamp(a, b),
                    },
                    rel: usize::MAX,
                    role: Role::Hold,
                });
                held = true;
            }
        }
        if !held {
            break;
        }
        if round == 4 {
            ok = false;
            break;
        }
        let with: Vec<usize> = rows.iter().copied().chain(first..sys.rows.len()).collect();
        let pb = Problem::new(sys, params, &with);
        if solve::solve(sys, &pb) != Outcome::Solved || !session::meets(sys, rows) {
            ok = false;
            break;
        }
    }
    sys.rows.truncate(first);
    ok
}

/// What a component is asked about each curve: whether its points can move.
fn functionals(m: &Made, comp: &Component) -> (Vec<SparseVec>, Vec<(usize, PointPos)>) {
    let mut unknown_of = crate::linalg::Places::new(m.sys.curves.values.len());
    for (k, &p) in comp.params.iter().enumerate() {
        unknown_of.put(p, k as u32);
    }
    let mut fs = vec![];
    let mut what = vec![];
    let mut point = |at: At, c: usize, pos: PointPos| {
        for axis in 0..3 {
            let k = unknown_of[at + axis];
            if k != NONE {
                fs.push(vec![(k, 1.0)]);
                what.push((c, pos));
            }
        }
    };
    for (c, place) in m.own.iter().enumerate() {
        match *place {
            Place::Point(a) => point(a, c, PointPos::Start),
            Place::Line(a, b) => {
                point(a, c, PointPos::Start);
                point(b, c, PointPos::End);
            }
            Place::Spline(s, a, b) => {
                point(a, c, PointPos::Start);
                point(b, c, PointPos::End);
                let curve = &m.sys.curves.splines[s];
                for i in 0..curve.poles {
                    point(curve.at + 3 * i, c, PointPos::None);
                }
            }
            Place::Circle(a) => point(a, c, PointPos::Mid),
            Place::Arc(arc) => {
                point(arc.start, c, PointPos::Start);
                point(arc.end, c, PointPos::End);
                point(arc.center, c, PointPos::Mid);
            }
            // its centre, and the two points of it that move as its radius
            // or its plane does (their spin is held)
            Place::Whole(round) => {
                point(round.center, c, PointPos::Mid);
                point(round.start, c, PointPos::None);
                point(round.end, c, PointPos::None);
            }
            Place::Face(_) | Place::None => {}
        }
    }
    (fs, what)
}

fn diagnose_at(m: &Made, comp: &Component) -> (Diagnosis, Vec<(usize, PointPos)>) {
    let (fs, what) = functionals(m, comp);
    let d = if comp.rows.is_empty() {
        Diagnosis {
            unknowns: comp.params.len(),
            rank: 0,
            free: (0..comp.params.len()).collect(),
            moves: fs.iter().map(|f| !f.is_empty()).collect(),
            ..Default::default()
        }
    } else {
        diagnose::diagnose(&m.sys, comp, &fs)
    };
    (d, what)
}

fn write_back(state: &mut SketchState, m: &Made) {
    let Some(space) = state.space.as_mut() else {
        return;
    };
    for (i, place) in m.own.iter().enumerate() {
        let values = &m.sys.curves.values;
        let Some(shape) = space.geometry.get_mut(i) else {
            continue;
        };
        let points: Vec<V3> = match *place {
            Place::Point(a) | Place::Circle(a) => vec![get3(values, a)],
            Place::Line(a, b) => vec![get3(values, a), get3(values, b)],
            Place::Spline(s, ..) => {
                let c = &m.sys.curves.splines[s];
                (0..c.poles).map(|k| get3(values, c.at + 3 * k)).collect()
            }
            Place::Arc(arc) => vec![
                get3(values, arc.start),
                get3(values, arc.center),
                get3(values, arc.end),
            ],
            // its plane where its seam, centre and quarter now put it
            Place::Whole(round) => {
                let (s, c, q) = (
                    get3(values, round.start),
                    get3(values, round.center),
                    get3(values, round.end),
                );
                if let SpaceShape::WholeCircle {
                    start,
                    center,
                    normal,
                } = shape
                {
                    let across = cross3(sub3(s, c), sub3(q, c));
                    if len3(across) > 1e-12 {
                        *normal = unit3(across);
                    }
                    *start = s;
                    *center = c;
                }
                continue;
            }
            Place::Face(_) | Place::None => continue,
        };
        *shape = shape.with_points(&points);
    }
    sync_top(state);
}

/// The sketch's own lists, seen straight down from where its curves are.
pub fn sync_top(state: &mut SketchState) {
    let Some(space) = state.space.as_ref() else {
        return;
    };
    for (item, shape) in state.geometry.iter_mut().zip(&space.geometry) {
        item.geometry = shape.top();
    }
    for (item, shape) in state.external.iter_mut().zip(&space.external) {
        item.geometry = shape.top();
    }
}

/// What to hold while solving: each parameter's wish, in a drag or to keep a
/// first pick put.
fn hold(m: &Made, wished: &[(GeoRef, Option<V3>)]) -> Vec<Target> {
    let mut out = vec![];
    // what a drag leaves where it is gives way to what it moves
    let dragged = wished.iter().any(|(_, to)| to.is_some());
    let mut point = |at: At, to: V3, weight: f64| {
        for (axis, value) in to.iter().enumerate() {
            out.push(Target {
                eq: Eq::Difference {
                    a: Scalar::Fixed(*value),
                    b: Scalar::Param(at + axis),
                    d: 0.0,
                },
                weight,
            });
        }
    };
    for (r, to) in wished {
        let weight = if dragged && to.is_none() {
            solve::HELD
        } else {
            1.0
        };
        if r.geo.0 < 0 {
            continue;
        }
        let Some(place) = m.own.get(r.geo.0 as usize) else {
            continue;
        };
        let values = &m.sys.curves.values;
        let mut one = |at: At, delta: Option<V3>| {
            let now = get3(values, at);
            let to = delta.map_or(now, |d| [now[0] + d[0], now[1] + d[1], now[2] + d[2]]);
            point(at, to, weight);
        };
        // a point goes where it is sent; a whole curve moves by as far
        let whole = |pts: &[At], one: &mut dyn FnMut(At, Option<V3>)| {
            let delta = to.map(|to| {
                let mut mean = [0.0; 3];
                for &a in pts {
                    let p = get3(values, a);
                    for x in 0..3 {
                        mean[x] += p[x] / pts.len() as f64;
                    }
                }
                sub3(to, mean)
            });
            for &a in pts {
                one(a, delta);
            }
        };
        let single = |at: At, one: &mut dyn FnMut(At, Option<V3>)| {
            let delta = to.map(|to| sub3(to, get3(values, at)));
            one(at, delta);
        };
        match (*place, r.pos) {
            (Place::Point(a), _) | (Place::Circle(a), _) => single(a, &mut one),
            (Place::Line(a, _), PointPos::Start) => single(a, &mut one),
            (Place::Line(_, b), PointPos::End) => single(b, &mut one),
            (Place::Line(a, b), _) => whole(&[a, b], &mut one),
            (Place::Spline(_, a, _), PointPos::Start) => single(a, &mut one),
            (Place::Spline(_, _, b), PointPos::End) => single(b, &mut one),
            (Place::Spline(s, ..), _) => {
                let c = &m.sys.curves.splines[s];
                let pts: Vec<At> = (0..c.poles).map(|k| c.at + 3 * k).collect();
                whole(&pts, &mut one);
            }
            (Place::Arc(arc), PointPos::Start) => single(arc.start, &mut one),
            (Place::Arc(arc), PointPos::End) => single(arc.end, &mut one),
            (Place::Arc(arc), PointPos::Mid) => single(arc.center, &mut one),
            (Place::Arc(arc), _) => whole(&[arc.start, arc.center, arc.end], &mut one),
            // a whole circle all of it: as far as its seam goes, by its ends,
            // else as far as its centre
            (Place::Whole(round), pos) => {
                let by = match pos {
                    PointPos::Start | PointPos::End => round.start,
                    _ => round.center,
                };
                let delta = to.map(|to| sub3(to, get3(values, by)));
                for a in [round.start, round.center, round.end] {
                    one(a, delta);
                }
            }
            _ => {}
        }
    }
    out
}

fn row_reads(sys: &System, eq: &Eq) -> Vec<usize> {
    struct Probe<'a> {
        values: &'a [f64],
        read: Vec<usize>,
    }
    impl Read<f64> for Probe<'_> {
        fn get(&mut self, p: usize) -> f64 {
            self.read.push(p);
            self.values[p]
        }
    }
    let mut probe = Probe {
        values: &sys.curves.values,
        read: vec![],
    };
    let _ = eq.residual(&sys.curves, &mut probe);
    probe.read
}

/// One pass: the sketch's rows met, as near `wished` as they let it. Returns
/// the solution's report, and whether anything moved.
fn pass(
    state: &mut SketchState,
    faces: &dyn Faces,
    wished: &[(GeoRef, Option<V3>)],
    still: &[usize],
    began: Option<&SketchState>,
) -> (Solution, Made, bool) {
    let mut m = build(state, faces);
    // a drag's sketch as it began: what it moves goes by as far from there,
    // the rest stays there as nearly as it can (`solve::Rest`)
    let began = began
        .map(|b| build(b, faces))
        .filter(|b| b.sys.curves.values.len() == m.sys.curves.values.len());
    // the curves a drag leaves exactly where they are, as constants while
    // each component solves
    let frozen = session::Frozen::of(&m.sys, still);
    let spans = m.spans.clone();
    let (comps, reads) = diagnose::components(&m.sys);
    let constant: Vec<usize> = (0..m.sys.rows.len())
        .filter(|&r| reads[r].is_empty())
        .collect();
    let start = m.sys.curves.values.clone();
    // relating has no such beginning: what it leaves free stays as near as it
    // can to where it was, not to where the relations first bring it
    let rest = solve::Rest::at(began.as_ref().map_or(&start, |b| &b.sys.curves.values));
    let targets = hold(began.as_ref().unwrap_or(&m), wished);
    let mut found: Vec<(Diagnosis, bool)> = Vec::with_capacity(comps.len());
    let mut asked = Vec::with_capacity(comps.len());
    // a malformed relation adds no rows: the rest solves without it, and
    // the status still names it
    let mut stuck = false;
    let mut failed = false;
    for comp in &comps {
        let reached: Vec<Target> = targets
            .iter()
            .filter(|t| {
                row_reads(&m.sys, &t.eq)
                    .iter()
                    .any(|p| comp.params.binary_search(p).is_ok())
            })
            .cloned()
            .collect();
        let met = comp
            .rows
            .iter()
            .all(|&r| eqs::value_of(&m.sys.rows[r].eq, &m.sys.curves).abs() <= solve::MET);
        let attempt = |sys: &mut System, rows: &[usize]| -> bool {
            frozen.hold(sys, true);
            let unknowns = frozen.unknowns(&comp.params);
            let pb = Problem::new(sys, &unknowns, rows);
            let out = if reached.is_empty() {
                solve::solve(sys, &pb)
            } else {
                let bounds: Vec<solve::Bound> = spans
                    .iter()
                    .filter(|(p, _)| unknowns.binary_search(p).is_ok())
                    .filter_map(|&(param, s)| {
                        let (least, most) = sys.curves.splines.get(s)?.range();
                        Some(solve::Bound { param, least, most })
                    })
                    .collect();
                match solve::drag(sys, &pb, &reached, &bounds, &rest) {
                    Outcome::Solved if !within_spans(sys, &spans, &unknowns, rows) => {
                        Outcome::Failed
                    }
                    out => out,
                }
            };
            frozen.hold(sys, false);
            out == Outcome::Solved && session::meets(sys, rows)
        };
        if (met && reached.is_empty()) || attempt(&mut m.sys, &comp.rows) {
            let (d, what) = diagnose_at(&m, comp);
            asked.push(what);
            found.push((d, true));
            continue;
        }
        for &p in &comp.params {
            m.sys.curves.values[p] = start[p];
        }
        let (d, what) = diagnose_at(&m, comp);
        asked.push(what);
        if !d.dependent.is_empty() || !d.dropped.is_empty() {
            let rows = session::accepted(&m.sys, comp, &d);
            if attempt(&mut m.sys, &rows)
                && d.dependent.iter().all(|(j, _)| {
                    eqs::value_of(&m.sys.rows[comp.rows[*j]].eq, &m.sys.curves).abs()
                        < session::REDUNDANT
                })
            {
                let (d, _) = diagnose_at(&m, comp);
                found.push((d, true));
                continue;
            }
            for &p in &comp.params {
                m.sys.curves.values[p] = start[p];
            }
        }
        if d.dependent.is_empty() {
            failed = true;
        } else {
            stuck = true;
        }
        found.push((d, false));
    }
    // a component that will not solve stays where it was drawn (put back
    // above), and so does every one sharing a curve or a relation with it;
    // the others are solved and dragged, so a relation that cannot hold
    // freezes only what it touches (FreeCAD moves nothing)
    let was: Vec<bool> = found.iter().map(|(_, s)| *s).collect();
    let held = session::held_with(&m.sys, &comps, &was);
    for (i, comp) in comps.iter().enumerate() {
        if was[i] && !held[i] {
            for &p in &comp.params {
                m.sys.curves.values[p] = start[p];
            }
            let (d, _) = diagnose_at(&m, comp);
            found[i] = (d, false);
        }
    }
    let moved = found.iter().any(|(_, solved)| *solved);
    let (mut out, _) = session::verdict(&m.sys, &comps, &found, &asked, &constant, &[]);
    // a relation is named as saying again what the others hold only when
    // all of it does: one that still holds something of its own cannot be
    // taken out without losing that. In space a closed loop of curves
    // tangent where they meet says its plane once more than it needs (a
    // slot, a belt round two arcs), and a half circle's plane is its facing,
    // so a slot's last two tangents each repeat a row and hold the rest. Their repeated rows are left out of the solve as the
    // engine's own are; a sketch on a plane keeps FreeCAD's partial
    // redundancy (`session::verdict`)
    out.partially_redundant.clear();
    out.status = session::status(&out, failed && out.conflicting.is_empty() && out.dof >= 0);
    if stuck || failed || !m.sys.malformed.is_empty() {
        out.free.clear();
    }
    (out, m, moved)
}

/// The points a shape is held by among the parameters: its own, and a whole
/// circle's quarter, so it is seen to move when its plane turns about its
/// seam.
fn held_by(shape: &SpaceShape) -> Vec<V3> {
    let mut out = shape.points();
    out.extend(shape.circle_quarter());
    out
}

/// Solves `state` in passes, `wished` the drag's points and where to, `still`
/// the curves it leaves exactly where they are (by their places).
fn run(
    state: &mut SketchState,
    faces: &dyn Faces,
    wished: &[(GeoRef, Option<V3>)],
    still: &[usize],
    began: Option<&SketchState>,
) {
    let mut last = Solution::default();
    for i in 0..PASSES {
        // what was asked of the drag holds at its first pass; the next ones
        // only bring it back onto the faces
        let (out, m, moved) = pass(state, faces, wished, still, began);
        let before = state.space.clone();
        if moved {
            write_back(state, &m);
        }
        last = out;
        if !m.reads_face || !moved {
            break;
        }
        // at rest: nothing went further than this since the last pass
        let rest = match (&before, &state.space) {
            (Some(a), Some(b)) => a.geometry.iter().zip(&b.geometry).all(|(x, y)| {
                held_by(x).iter().zip(held_by(y)).all(|(p, q)| {
                    let d = sub3(*p, q);
                    dot3(d, d).sqrt() < REST
                })
            }),
            _ => true,
        };
        if rest && i > 0 {
            break;
        }
    }
    measure_all(state);
    let id = |r: &usize| state.constraints[*r].id;
    state.solve = cad_protocol::sketch::SolveReport {
        status: last.status,
        dof: last.dof,
        conflicting: last.conflicting.iter().map(id).collect(),
        redundant: last.redundant.iter().map(id).collect(),
        partially_redundant: last.partially_redundant.iter().map(id).collect(),
        malformed: last.malformed.iter().map(id).collect(),
        free: last
            .free
            .iter()
            .map(|&(c, pos)| GeoRef {
                geo: GeoId(c as i32),
                pos,
            })
            .collect(),
        message: None,
    };
    state.solve.message = match last.status {
        SolveStatus::Failed => Some(crate::FAILED.into()),
        // Horizontal, Vertical and those distances with no plane: the plane
        // they need; anything else as on a plane, by its kind
        SolveStatus::Malformed => {
            use cad_protocol::sketch::ConstraintKind as K;
            let planeless = state.solve.malformed.first().and_then(|id| {
                state.constraints.iter().find(|c| c.id == *id).filter(|c| {
                    matches!(
                        c.kind,
                        K::Horizontal | K::Vertical | K::DistanceX | K::DistanceY | K::OnPlane
                    ) && !c.third.is_some_and(|r| r.geo.as_plane().is_some())
                })
            });
            match planeless {
                Some(_) => Some(cad_words::gcs::space::A_RELATION_HERE_CANNOT_BE.into()),
                None => crate::malformed_message(state, &state.solve.malformed),
            }
        }
        _ => None,
    };
}

/// Solves a sketch in space, in place: its curves moved to meet its relations
/// (left as they were when they conflict, are malformed or cannot be met), its
/// reference dimensions measured, `state.solve` the report.
pub fn solve_space(state: &mut SketchState, faces: &dyn Faces) {
    run(state, faces, &[], &[], None);
}

/// [`solve_space`] after the user added relations between what they picked:
/// what each named first stays put as far as the relations let it.
pub fn relate_space(
    state: &mut SketchState,
    faces: &dyn Faces,
    added: &[(cad_protocol::sketch::ConstraintId, RefSlot)],
) {
    let mut kept = vec![];
    for &(id, first) in added {
        let Some(c) = state.constraints.iter().find(|c| c.id == id) else {
            continue;
        };
        let refs = [Some(c.first), c.second, c.third];
        if let Some(r) = refs[first.index()] {
            kept.push((r, None));
        }
    }
    run(state, faces, &kept, &[], None);
}

/// A drag from its first step to its last: what it holds, the sketch as it
/// began, and its curves as the last step left them (a sketch changed since,
/// or drawn back to where the drag began, begins another).
#[derive(Clone)]
pub(crate) struct Gesture {
    first: GeoRef,
    along: Vec<GeoRef>,
    began: SketchState,
    left: Vec<SpaceShape>,
}

fn shapes(state: &SketchState) -> Vec<SpaceShape> {
    state
        .space
        .as_ref()
        .map(|s| s.geometry.clone())
        .unwrap_or_default()
}

/// A drag step: the point `pos` of `geo` to `to` (with `pos: none` the whole
/// curve, the middle of its points to `to`), `along` moving as far, the
/// relations kept and the rest moved as little as it can from where it was as
/// the drag began, which `solver` keeps from step to step. The verdict is
/// what it comes to.
pub fn drag_space(
    solver: &mut session::Solver,
    state: &mut SketchState,
    faces: &dyn Faces,
    geo: GeoId,
    pos: PointPos,
    to: V3,
    along: &[GeoRef],
) {
    let first = GeoRef { geo, pos };
    let mut gesture = solver
        .in_space
        .take()
        .filter(|g| {
            g.first == first
                && g.along == along
                && g.began.constraints.len() == state.constraints.len()
                && state.space.as_ref().is_some_and(|s| s.geometry == g.left)
        })
        .unwrap_or_else(|| Gesture {
            first,
            along: along.to_vec(),
            began: state.clone(),
            left: vec![],
        });
    let mut wished = vec![(first, Some(to))];
    if !along.is_empty()
        && let Some(from) = point_now(&gesture.began, first)
    {
        let by = sub3(to, from);
        for r in along {
            if let Some(p) = point_now(&gesture.began, *r) {
                wished.push((*r, Some([p[0] + by[0], p[1] + by[1], p[2] + by[2]])));
            }
        }
    }
    // what the ends of the spline it moves lie on stays exactly where it is: a bridge's diamond or
    // tension dragged edits the bridge alone
    let (still, about) = curves_held_on(state, first, &wished);
    // a tension dragged goes along the way its end leaves
    let mid = |geo: GeoId| {
        point_now(
            state,
            GeoRef {
                geo,
                pos: PointPos::Mid,
            },
        )
    };
    if let Some(l) = about
        && let (Some(e), Some(d), Some(o)) = (mid(l.end), point_now(state, first), mid(l.other))
    {
        wished[0].1 = Some(l.along(e, d, o, to));
    }
    let still: Vec<usize> = still
        .iter()
        .filter_map(|g| usize::try_from(g.0).ok())
        .collect();
    // a control point dragged moves alone, its curve's ends fixed: the rest moved as little as
    // the relations let it, and a relation reading every pole of the curve
    // (another curve's end on it) spread its correction to the curve's end
    // poles, and through them to the curves joined there. Not where what its
    // ends lie on holds still, which says how its other control points follow
    if still.is_empty() {
        let held = poles_held(state, first, &wished);
        wished.extend(held.into_iter().map(|r| (r, None)));
    }
    run(state, faces, &wished, &still, Some(&gesture.began));
    gesture.left = shapes(state);
    solver.in_space = Some(gesture);
}

/// What stays where it is while `dragged` moves: where it is a control point
/// of a curve, or a curve's end, the curve's other control points, but those
/// that move with the drag (`wished`, the curve whole there holding nothing)
/// and any where the dragged one is (an end's pole, an end dragged). Which
/// poles is the rule a sketch on a plane has (`session::held_poles`).
fn poles_held(
    state: &SketchState,
    dragged: GeoRef,
    wished: &[(GeoRef, Option<V3>)],
) -> Vec<GeoRef> {
    let mid = |geo: GeoId| GeoRef {
        geo,
        pos: PointPos::Mid,
    };
    with_poles(state, dragged, wished, |of| {
        session::held_poles(
            dragged.geo,
            matches!(dragged.pos, PointPos::Start | PointPos::End),
            of,
        )
    })
    .unwrap_or_default()
    .into_iter()
    .map(mid)
    .collect()
}

/// The curves a drag of `dragged` leaves exactly where they are: those the
/// ends of the spline it moves are held on, but those it moves too
/// (`session::held_on`, a sketch on a plane's too); and where it drags the
/// control point next to an end held smooth there, the end's own control
/// point (`session::leaves_from`).
fn curves_held_on(
    state: &SketchState,
    dragged: GeoRef,
    wished: &[(GeoRef, Option<V3>)],
) -> (Vec<GeoId>, Option<session::Leaving<GeoId>>) {
    let holds: Vec<session::Hold<GeoId>> = state
        .constraints
        .iter()
        .filter(|c| c.active)
        .filter_map(|c| {
            // a plane it is read on is no third thing
            let third = c.third.is_some_and(|r| r.geo.as_plane().is_none());
            session::end_held_on(
                c.kind,
                (c.first.geo, c.first.pos),
                c.second.map(|s| (s.geo, s.pos)),
                third,
            )
        })
        .collect();
    if holds.is_empty() {
        return (vec![], None);
    }
    with_poles(state, dragged, wished, |of| {
        let still = session::held_on(dragged.geo, &holds, of);
        let about = session::leaves_from(dragged.geo, &holds, &still, of);
        (still, about)
    })
    .unwrap_or_default()
}

/// `f` given what `session::held_poles` and `session::held_on` ask of a
/// sketch in space as a drag of `dragged` moves `wished`; none for a sketch
/// on a plane.
fn with_poles<R>(
    state: &SketchState,
    dragged: GeoRef,
    wished: &[(GeoRef, Option<V3>)],
    f: impl FnOnce(&session::Poles<'_, GeoId>) -> R,
) -> Option<R> {
    let space = state.space.as_ref()?;
    let shape = |g: GeoId| {
        usize::try_from(g.0)
            .ok()
            .and_then(|i| space.geometry.get(i))
    };
    let aligned: Vec<(Option<GeoId>, Option<GeoId>)> = state
        .constraints
        .iter()
        .filter(|c| c.kind == K::InternalAlignment && c.active)
        .map(|c| (Some(c.first.geo), c.second.map(|s| s.geo)))
        .collect();
    let at = point_now(state, dragged);
    let there = |at: V3, p: V3| {
        let d = sub3(p, at);
        dot3(d, d).sqrt() <= 1e-9 * (1.0 + dot3(at, at).sqrt())
    };
    let mid = |geo: GeoId| GeoRef {
        geo,
        pos: PointPos::Mid,
    };
    Some(f(&session::Poles {
        spline: &|g| matches!(shape(g), Some(SpaceShape::BSpline { .. })),
        circle: &|g| matches!(shape(g), Some(SpaceShape::Circle { .. })),
        aligned: &aligned,
        whole: &|g| {
            wished
                .iter()
                .any(|(r, _)| r.geo == g && r.pos == PointPos::None)
        },
        moves: &|g| wished.iter().any(|(w, _)| w.geo == g),
        apart: &|g| at.is_some_and(|at| point_now(state, mid(g)).is_some_and(|p| !there(at, p))),
    }))
}

/// Where a reference is now: a point's place, a curve's the middle of its
/// points.
pub fn point_now(state: &SketchState, r: GeoRef) -> Option<V3> {
    let space = state.space.as_ref()?;
    let shape = if r.geo.0 >= 0 {
        space.geometry.get(r.geo.0 as usize)?
    } else if r.geo.is_external() {
        space.external.get((-3 - r.geo.0) as usize)?
    } else {
        return (r.geo.is_axis()).then_some([0.0; 3]);
    };
    match (shape, r.pos) {
        (SpaceShape::Point { at }, _) => Some(*at),
        (SpaceShape::WholeCircle { start, .. }, PointPos::Start | PointPos::End) => Some(*start),
        (SpaceShape::Circle { center, .. } | SpaceShape::WholeCircle { center, .. }, _) => {
            Some(*center)
        }
        (SpaceShape::Line { start, .. }, PointPos::Start) => Some(*start),
        (SpaceShape::Line { end, .. }, PointPos::End) => Some(*end),
        (SpaceShape::BSpline { poles, .. }, PointPos::Start) => poles.first().copied(),
        (SpaceShape::BSpline { poles, .. }, PointPos::End) => poles.last().copied(),
        (SpaceShape::Arc { start, .. }, PointPos::Start) => Some(*start),
        (SpaceShape::Arc { end, .. }, PointPos::End) => Some(*end),
        (SpaceShape::Arc { center, .. }, PointPos::Mid) => Some(*center),
        (SpaceShape::Face, _) => None,
        (shape, _) => {
            let pts = shape.points();
            let n = pts.len().max(1) as f64;
            let mut mean = [0.0; 3];
            for p in &pts {
                for x in 0..3 {
                    mean[x] += p[x] / n;
                }
            }
            Some(mean)
        }
    }
}

/// What a dimension measures as the sketch stands: on its plane if it names
/// one, in space otherwise.
pub fn measure(state: &SketchState, c: &Constraint) -> Option<f64> {
    let plane = c
        .third
        .and_then(|r| r.geo.as_plane())
        .and_then(|k| state.space.as_ref()?.planes.get(k).map(|p| p.frame));
    let flat = |d: V3| -> V3 {
        match plane {
            Some([_, x, y, _]) => [dot3(d, x), dot3(d, y), 0.0],
            None => d,
        }
    };
    let ends = |r: GeoRef| -> Option<(V3, V3)> {
        let start = point_now(
            state,
            GeoRef {
                geo: r.geo,
                pos: PointPos::Start,
            },
        )?;
        let end = point_now(
            state,
            GeoRef {
                geo: r.geo,
                pos: PointPos::End,
            },
        )?;
        Some((start, end))
    };
    match c.kind {
        K::Distance => match c.second {
            None => {
                let (a, b) = ends(c.first)?;
                Some(len3(flat(sub3(b, a))))
            }
            Some(s) if s.pos == PointPos::None => {
                let (a, b) = ends(s)?;
                let p = point_now(state, c.first)?;
                let along = unit3(flat(sub3(b, a)));
                Some(len3(cross3(flat(sub3(p, a)), along)))
            }
            Some(s) => {
                let a = point_now(state, c.first)?;
                let b = point_now(state, s)?;
                Some(len3(flat(sub3(b, a))))
            }
        },
        K::DistanceX | K::DistanceY => {
            let [o, x, y, _] = plane?;
            let (a, b) = match c.second {
                None if c.first.pos == PointPos::None => ends(c.first)?,
                None => (o, point_now(state, c.first)?),
                Some(s) => (point_now(state, c.first)?, point_now(state, s)?),
            };
            Some(dot3(sub3(b, a), if c.kind == K::DistanceX { x } else { y }))
        }
        K::Angle => {
            let (a, b) = ends(c.first)?;
            let d = flat(sub3(b, a));
            let e = match c.second {
                Some(s) => {
                    let (p, q) = ends(s)?;
                    flat(sub3(q, p))
                }
                None => flat(plane?[1]),
            };
            let cos = dot3(unit3(d), unit3(e)).clamp(-1.0, 1.0);
            Some(cos.acos().to_degrees())
        }
        _ => None,
    }
}

fn measure_all(state: &mut SketchState) {
    let mut values = vec![];
    for (i, c) in state.constraints.iter().enumerate() {
        if !c.driving
            && let Some(v) = measure(state, c)
        {
            values.push((i, v));
        }
    }
    for (i, v) in values {
        state.constraints[i].value = Some(v);
    }
}

/// How much a shape of a sketch in space curves along it: points on it and the
/// curvature vector at each, for a comb.
pub fn comb_of(shape: &SpaceShape, per_span: usize) -> Vec<(V3, V3)> {
    let as_spline = shape.as_spline();
    let SpaceShape::BSpline {
        poles,
        weights,
        knots,
        multiplicities,
        degree,
    } = &as_spline
    else {
        return vec![];
    };
    let Some(curve) = Spline3::new(
        0,
        poles.len(),
        *degree as usize,
        knots,
        multiplicities,
        weights,
    ) else {
        return vec![];
    };
    let values: Vec<f64> = poles.iter().flatten().copied().collect();
    let mut r = crate::geom::Plain(&values);
    let mut out = vec![];
    for w in knots.windows(2) {
        for i in 0..per_span {
            let u = w[0] + (w[1] - w[0]) * i as f64 / per_span as f64;
            let [at, d1, d2] = curve.at(&mut r, u);
            let t = unit3(d1);
            let along = dot3(d2, t);
            let speed = dot3(d1, d1).max(1e-300);
            out.push((
                at,
                [
                    (d2[0] - along * t[0]) / speed,
                    (d2[1] - along * t[1]) / speed,
                    (d2[2] - along * t[2]) / speed,
                ],
            ));
        }
    }
    if let Some(u) = knots.last() {
        let [at, d1, d2] = curve.at(&mut r, *u);
        let t = unit3(d1);
        let along = dot3(d2, t);
        let speed = dot3(d1, d1).max(1e-300);
        out.push((
            at,
            [
                (d2[0] - along * t[0]) / speed,
                (d2[1] - along * t[1]) / speed,
                (d2[2] - along * t[2]) / speed,
            ],
        ));
    }
    out
}

/// A row of the rows' worst difference from central differences, for tests.
#[cfg(test)]
fn gradient_error(state: &SketchState, faces: &dyn Faces) -> f64 {
    let m = build(state, faces);
    let n = m.sys.curves.values.len();
    let unknown_of: Vec<u32> = (0..n)
        .map(|p| if m.sys.fixed[p] { NONE } else { p as u32 })
        .collect();
    let mut slots = Slots::default();
    let mut out = vec![];
    let mut worst = 0.0f64;
    for row in &m.sys.rows {
        let mut c = m.sys.curves.clone();
        eqs::gradient(&row.eq, &c, &unknown_of, &mut slots, &mut out);
        let exact = out.clone();
        for p in 0..n {
            if m.sys.fixed[p] {
                continue;
            }
            let x = c.values[p];
            let h = 1e-6 * (1.0 + x.abs());
            c.values[p] = x + h;
            let fp = eqs::value_of(&row.eq, &c);
            c.values[p] = x - h;
            let fm = eqs::value_of(&row.eq, &c);
            c.values[p] = x;
            let fd = (fp - fm) / (2.0 * h);
            let g = exact
                .iter()
                .find(|(u, _)| *u as usize == p)
                .map_or(0.0, |x| x.1);
            worst = worst.max((fd - g).abs() / (1.0 + g.abs()));
        }
    }
    worst
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{ConstraintId, GeometryItem, Space, SpacePlane};

    fn sketch(shapes: Vec<SpaceShape>, external: Vec<SpaceShape>) -> SketchState {
        let geometry = shapes
            .iter()
            .enumerate()
            .map(|(i, s)| GeometryItem {
                id: GeoId(i as i32),
                geometry: s.top(),
                construction: false,
            })
            .collect();
        let ext = external
            .iter()
            .enumerate()
            .map(|(i, s)| GeometryItem {
                id: GeoId(-3 - i as i32),
                geometry: s.top(),
                construction: true,
            })
            .collect();
        SketchState {
            geometry,
            external: ext,
            space: Some(Box::new(Space {
                geometry: shapes,
                external,
                planes: vec![
                    SpacePlane {
                        object: None,
                        label: "Top Plane".into(),
                        frame: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                    },
                    SpacePlane {
                        object: None,
                        label: "Front Plane".into(),
                        frame: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
                    },
                    SpacePlane {
                        object: None,
                        label: "Right Plane".into(),
                        frame: [[0.0; 3], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
                    },
                ],
                relations: vec![],
                joined: vec![],
                drawn: vec![],
            })),
            ..Default::default()
        }
    }

    fn rel(
        id: u32,
        kind: K,
        first: GeoRef,
        second: Option<GeoRef>,
        third: Option<GeoRef>,
        value: Option<f64>,
    ) -> Constraint {
        Constraint {
            id: ConstraintId(id),
            kind,
            first,
            second,
            third,
            value,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        }
    }

    fn at(g: i32, pos: PointPos) -> GeoRef {
        GeoRef { geo: GeoId(g), pos }
    }

    fn edge(g: i32) -> GeoRef {
        at(g, PointPos::None)
    }

    fn point(p: V3) -> SpaceShape {
        SpaceShape::Point { at: p }
    }

    fn line(a: V3, b: V3) -> SpaceShape {
        SpaceShape::Line { start: a, end: b }
    }

    fn cubic(p: [V3; 4]) -> SpaceShape {
        SpaceShape::BSpline {
            poles: p.to_vec(),
            weights: vec![],
            knots: vec![0.0, 1.0],
            multiplicities: vec![4, 4],
            degree: 3,
        }
    }

    fn pts(state: &SketchState, g: usize) -> Vec<V3> {
        state.space.as_ref().unwrap().geometry[g].points()
    }

    fn close(a: V3, b: V3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
    }

    #[test]
    fn a_free_point_has_three_freedoms_and_a_line_six() {
        let mut s = sketch(
            vec![point([1.0, 2.0, 3.0]), line([0.0; 3], [1.0, 1.0, 1.0])],
            vec![],
        );
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Ok);
        assert_eq!(s.solve.dof, 9);
    }

    #[test]
    fn three_dimensions_from_three_planes_pin_a_point_in_space() {
        // top, then front, then right
        let mut s = sketch(vec![point([1.0, 2.0, 3.0])], vec![]);
        let origin = at(-1, PointPos::Start);
        s.constraints = vec![
            rel(
                0,
                K::DistanceX,
                origin,
                Some(at(0, PointPos::Start)),
                Some(GeoRef {
                    geo: GeoId::plane(0),
                    pos: PointPos::None,
                }),
                Some(10.0),
            ),
            rel(
                1,
                K::DistanceY,
                origin,
                Some(at(0, PointPos::Start)),
                Some(GeoRef {
                    geo: GeoId::plane(0),
                    pos: PointPos::None,
                }),
                Some(20.0),
            ),
            rel(
                2,
                K::DistanceY,
                origin,
                Some(at(0, PointPos::Start)),
                Some(GeoRef {
                    geo: GeoId::plane(1),
                    pos: PointPos::None,
                }),
                Some(30.0),
            ),
        ];
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Ok);
        assert_eq!(s.solve.dof, 0);
        assert!(close(pts(&s, 0)[0], [10.0, 20.0, 30.0]), "{:?}", pts(&s, 0));
        // and seen from above the sketch's own list follows
        assert_eq!(
            s.geometry[0].geometry,
            cad_protocol::sketch::Geometry::Point { at: [10.0, 20.0] }
        );
    }

    #[test]
    fn a_fourth_dimension_on_the_same_axis_conflicts_and_nothing_moves() {
        let mut s = sketch(vec![point([1.0, 2.0, 3.0])], vec![]);
        let origin = at(-1, PointPos::Start);
        let top = Some(GeoRef {
            geo: GeoId::plane(0),
            pos: PointPos::None,
        });
        let front = Some(GeoRef {
            geo: GeoId::plane(1),
            pos: PointPos::None,
        });
        s.constraints = vec![
            rel(
                0,
                K::DistanceX,
                origin,
                Some(at(0, PointPos::Start)),
                top,
                Some(10.0),
            ),
            rel(
                1,
                K::DistanceX,
                origin,
                Some(at(0, PointPos::Start)),
                front,
                Some(11.0),
            ),
        ];
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Conflicting);
        assert!(close(pts(&s, 0)[0], [1.0, 2.0, 3.0]));
    }

    #[test]
    fn horizontal_is_read_on_its_plane_and_means_nothing_without_one() {
        let mut s = sketch(vec![line([0.0; 3], [5.0, 3.0, 2.0])], vec![]);
        s.constraints = vec![rel(
            0,
            K::Horizontal,
            edge(0),
            None,
            Some(GeoRef {
                geo: GeoId::plane(0),
                pos: PointPos::None,
            }),
            None,
        )];
        solve_space(&mut s, &NoFaces);
        let p = pts(&s, 0);
        assert!(
            (p[1][1] - p[0][1]).abs() < 1e-9,
            "level seen from above: {p:?}"
        );
        assert!((p[1][2] - p[0][2]).abs() > 1.0, "free to climb: {p:?}");
        assert_eq!(s.solve.dof, 5);

        let mut s = sketch(vec![line([0.0; 3], [5.0, 3.0, 2.0])], vec![]);
        s.constraints = vec![rel(0, K::Horizontal, edge(0), None, None, None)];
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Malformed);
    }

    #[test]
    fn a_length_with_no_plane_is_true_and_with_one_is_as_seen() {
        let mut s = sketch(vec![line([0.0; 3], [3.0, 0.0, 4.0])], vec![]);
        s.constraints = vec![rel(0, K::Distance, edge(0), None, None, Some(10.0))];
        solve_space(&mut s, &NoFaces);
        let p = pts(&s, 0);
        let d = sub3(p[1], p[0]);
        assert!((len3(d) - 10.0).abs() < 1e-7);

        let mut s = sketch(vec![line([0.0; 3], [3.0, 0.0, 4.0])], vec![]);
        s.constraints = vec![rel(
            0,
            K::Distance,
            edge(0),
            None,
            Some(GeoRef {
                geo: GeoId::plane(0),
                pos: PointPos::None,
            }),
            Some(10.0),
        )];
        solve_space(&mut s, &NoFaces);
        let p = pts(&s, 0);
        let d = sub3(p[1], p[0]);
        assert!(
            ((d[0] * d[0] + d[1] * d[1]).sqrt() - 10.0).abs() < 1e-7,
            "{d:?}"
        );
    }

    #[test]
    fn coincident_tangent_and_equal_curvature_join_two_curves_in_space() {
        let a = cubic([
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 2.0],
            [20.0, 5.0, 4.0],
            [30.0, 10.0, 8.0],
        ]);
        let b = cubic([
            [31.0, 11.0, 9.0],
            [40.0, 20.0, 9.0],
            [50.0, 22.0, 20.0],
            [60.0, 25.0, 30.0],
        ]);
        let mut s = sketch(vec![a, b], vec![]);
        s.constraints = vec![rel(
            0,
            K::Curvature,
            at(0, PointPos::End),
            Some(at(1, PointPos::Start)),
            None,
            None,
        )];
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
        let (p, q) = (pts(&s, 0), pts(&s, 1));
        assert!(close(p[3], q[0]), "joined");
        let (t1, t2) = (unit3(sub3(p[3], p[2])), unit3(sub3(q[1], q[0])));
        assert!(len3(cross3(t1, t2)) < 1e-6, "tangent {t1:?} {t2:?}");
        let (m, n) = (
            build(&s, &NoFaces),
            comb_of(&s.space.as_ref().unwrap().geometry[0], 4),
        );
        let _ = m;
        let (first, last) = (
            n.last().unwrap().1,
            comb_of(&s.space.as_ref().unwrap().geometry[1], 4)[0].1,
        );
        assert!(
            len3(sub3(first, last)) < 1e-6,
            "curvature {first:?} {last:?}"
        );
    }

    /// A Bezier's point at `t`, by de Casteljau: what a test reads a curve by
    /// without the solver's own code.
    fn bezier(poles: &[V3], t: f64) -> V3 {
        let mut q = poles.to_vec();
        while q.len() > 1 {
            q = q
                .windows(2)
                .map(|w| {
                    [
                        w[0][0] + (w[1][0] - w[0][0]) * t,
                        w[0][1] + (w[1][1] - w[0][1]) * t,
                        w[0][2] + (w[1][2] - w[0][2]) * t,
                    ]
                })
                .collect();
        }
        q[0]
    }

    /// A Bezier's tangent, curvature vector and the curvature vector's rate by
    /// arc length at `t`, by differences: a test's own reading.
    fn frame_at(poles: &[V3], t: f64) -> (V3, V3, V3) {
        let h = 1e-3;
        let f = |dt: f64| bezier(poles, t + dt);
        let comb = |w: [f64; 5]| -> V3 {
            let ps = [f(-2.0 * h), f(-h), f(0.0), f(h), f(2.0 * h)];
            let mut o = [0.0; 3];
            for (k, p) in ps.iter().enumerate() {
                for x in 0..3 {
                    o[x] += w[k] * p[x];
                }
            }
            o
        };
        let a = comb([0.0, -0.5 / h, 0.0, 0.5 / h, 0.0]);
        let b = comb([0.0, 1.0 / (h * h), -2.0 / (h * h), 1.0 / (h * h), 0.0]);
        let d = comb([
            -0.5 / (h * h * h),
            1.0 / (h * h * h),
            0.0,
            -1.0 / (h * h * h),
            0.5 / (h * h * h),
        ]);
        let w = cross3(a, b);
        let aa = dot3(a, a);
        let k = cross3(w, a).map(|x| x / (aa * aa));
        let p = cross3(cross3(a, d), a);
        let q = cross3(w, b);
        let ab = dot3(a, b);
        let rate = [0, 1, 2].map(|x| {
            ((p[x] + q[x]) / (aa * aa) - 4.0 * cross3(w, a)[x] * ab / (aa * aa * aa)) / aa.sqrt()
        });
        (unit3(a), k, rate)
    }

    fn across_of(v: V3, t: V3) -> V3 {
        let along = dot3(v, t);
        [
            v[0] - along * t[0],
            v[1] - along * t[1],
            v[2] - along * t[2],
        ]
    }

    #[test]
    fn a_flow_holds_a_curves_end_on_an_edge_with_its_bend_changing_alike() {
        // an edge curving in space, and a quintic leaving near its middle
        let edge_poles = [
            [0.0, 0.0, 0.0],
            [10.0, 4.0, 1.0],
            [20.0, 12.0, -2.0],
            [30.0, 14.0, 3.0],
        ];
        let start = bezier(&edge_poles, 0.4);
        let bridge = SpaceShape::BSpline {
            poles: vec![
                [start[0] + 0.5, start[1] + 0.3, start[2] + 0.4],
                [start[0] + 4.0, start[1] + 6.0, start[2] + 1.0],
                [start[0] + 8.0, start[1] + 13.0, start[2] + 3.0],
                [start[0] + 12.0, start[1] + 19.0, start[2] + 6.0],
                [start[0] + 15.0, start[1] + 24.0, start[2] + 10.0],
                [start[0] + 18.0, start[1] + 28.0, start[2] + 15.0],
            ],
            weights: vec![],
            knots: vec![0.0, 1.0],
            multiplicities: vec![6, 6],
            degree: 5,
        };
        let mut s = sketch(vec![bridge], vec![cubic(edge_poles)]);
        let e = edge(-3);
        s.constraints = vec![
            rel(
                0,
                K::PointOnCurve,
                at(0, PointPos::Start),
                Some(e),
                None,
                None,
            ),
            rel(1, K::Flow, at(0, PointPos::Start), Some(e), None, None),
        ];
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
        assert!(s.solve.redundant.is_empty(), "{:?}", s.solve);
        let poles = pts(&s, 0);
        // where it came to rest on the edge
        let mut best = (0.0, f64::INFINITY);
        for i in 0..=20000 {
            let u = i as f64 / 20000.0;
            let d = len3(sub3(bezier(&edge_poles, u), poles[0]));
            if d < best.1 {
                best = (u, d);
            }
        }
        assert!(best.1 < 1e-3, "on the edge: {best:?}");
        let (t1, k1, r1) = frame_at(&poles, 0.0);
        let (t2, k2, r2) = frame_at(&edge_poles, best.0);
        assert!(len3(cross3(t1, t2)) < 1e-3, "tangent {t1:?} {t2:?}");
        assert!(len3(sub3(k1, k2)) < 1e-3, "as bent {k1:?} {k2:?}");
        // read the way the bridge runs on
        let sign = if dot3(t1, t2) < 0.0 { -1.0 } else { 1.0 };
        let (a, b) = (across_of(r1, t1), across_of(r2.map(|x| x * sign), t1));
        let size = len3(b).max(1e-3);
        assert!(len3(sub3(a, b)) < 0.02 * size, "rate {a:?} {b:?}");
        // the first four poles hold: 12 less 8, where it sits, and three of
        // its shape (its tension and two more), with the last two's six
        assert_eq!(s.solve.dof, 18 - 8, "{:?}", s.solve);
    }

    /// A point on a control point's circle,
    /// a handle with no plane, cannot be read in space. It holds nothing, the
    /// sentence names it, and the rest still solves and drags: before, one
    /// such relation froze the whole sketch.
    #[test]
    fn a_relation_that_cannot_be_read_freezes_nothing_else() {
        let mut s = sketch(
            vec![
                line([0.0; 3], [10.0, 0.0, 0.0]),
                line([10.5, 0.0, 0.0], [10.0, 5.0, 2.0]),
                SpaceShape::Circle {
                    center: [30.0, 0.0, 0.0],
                    radius: 1.0,
                },
            ],
            vec![],
        );
        s.constraints = vec![
            rel(
                0,
                K::Coincident,
                at(0, PointPos::End),
                Some(at(1, PointPos::Start)),
                None,
                None,
            ),
            rel(
                1,
                K::PointOnCurve,
                at(1, PointPos::End),
                Some(edge(2)),
                None,
                None,
            ),
        ];
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Malformed, "{:?}", s.solve);
        assert_eq!(s.solve.malformed, vec![ConstraintId(1)]);
        let said = s.solve.message.clone().unwrap_or_default();
        assert!(said.contains("a point on a curve"), "{said}");
        // the join still holds: solved
        assert!(close(pts(&s, 0)[1], pts(&s, 1)[0]), "{:?}", pts(&s, 1));
        // and the first line's start drags, the second following at the join
        drag_space(
            &mut session::Solver::new(),
            &mut s,
            &NoFaces,
            GeoId(0),
            PointPos::Start,
            [0.0, 0.0, 4.0],
            &[],
        );
        assert!(close(pts(&s, 0)[0], [0.0, 0.0, 4.0]), "{:?}", pts(&s, 0));
        assert!(close(pts(&s, 0)[1], pts(&s, 1)[0]));
    }

    #[test]
    fn a_flow_to_a_face_is_malformed() {
        let mut s = sketch(
            vec![cubic([
                [0.0, 0.0, 12.0],
                [5.0, 0.0, 14.0],
                [10.0, 0.0, 16.0],
                [15.0, 0.0, 20.0],
            ])],
            vec![SpaceShape::Face],
        );
        s.constraints = vec![rel(
            0,
            K::Flow,
            at(0, PointPos::Start),
            Some(edge(-3)),
            None,
            None,
        )];
        solve_space(&mut s, &Ball);
        assert_eq!(s.solve.status, SolveStatus::Malformed);
    }

    #[test]
    fn a_point_on_an_edge_slides_along_it_and_a_tangent_shares_where_it_is() {
        let edge_curve = cubic([
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [20.0, 10.0, 0.0],
            [30.0, 10.0, 0.0],
        ]);
        let curve = cubic([
            [9.0, 3.0, 5.0],
            [9.0, 10.0, 5.0],
            [9.0, 15.0, 12.0],
            [9.0, 20.0, 20.0],
        ]);
        let mut s = sketch(vec![curve], vec![edge_curve]);
        let e = GeoRef {
            geo: GeoId(-3),
            pos: PointPos::None,
        };
        s.constraints = vec![
            rel(
                0,
                K::PointOnCurve,
                at(0, PointPos::Start),
                Some(e),
                None,
                None,
            ),
            rel(1, K::Tangent, at(0, PointPos::Start), Some(e), None, None),
        ];
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
        assert!(s.solve.redundant.is_empty(), "{:?}", s.solve);
        let p = pts(&s, 0);
        assert!(p[0][2].abs() < 1e-6, "on the edge: {p:?}");
    }

    /// A ball of radius 10 about the origin.
    struct Ball;
    impl Faces for Ball {
        fn near(&self, _: usize, p: V3) -> Option<Near> {
            let n = unit3(p);
            let k = -1.0 / 10.0;
            Some(Near {
                point: [n[0] * 10.0, n[1] * 10.0, n[2] * 10.0],
                normal: n,
                // curves away from its outward normal, the same every way
                form: [k, 0.0, 0.0, k, 0.0, k],
            })
        }
    }

    #[test]
    fn a_point_on_a_curved_face_comes_to_rest_on_it() {
        let mut s = sketch(vec![point([3.0, 4.0, 20.0])], vec![SpaceShape::Face]);
        let f = GeoRef {
            geo: GeoId(-3),
            pos: PointPos::None,
        };
        s.constraints = vec![rel(
            0,
            K::PointOnCurve,
            at(0, PointPos::Start),
            Some(f),
            None,
            None,
        )];
        solve_space(&mut s, &Ball);
        assert_eq!(s.solve.status, SolveStatus::Ok);
        assert_eq!(s.solve.dof, 2, "slides over it");
        assert!(
            (len3(pts(&s, 0)[0]) - 10.0).abs() < 1e-5,
            "{:?}",
            pts(&s, 0)
        );
    }

    #[test]
    fn a_curve_leaves_a_face_tangent_and_as_curved_as_it() {
        let c = cubic([
            [0.0, 0.0, 12.0],
            [5.0, 0.0, 11.0],
            [10.0, 0.0, 9.0],
            [20.0, 0.0, 2.0],
        ]);
        let mut s = sketch(vec![c], vec![SpaceShape::Face]);
        let f = GeoRef {
            geo: GeoId(-3),
            pos: PointPos::None,
        };
        s.constraints = vec![rel(
            0,
            K::Curvature,
            at(0, PointPos::Start),
            Some(f),
            None,
            None,
        )];
        solve_space(&mut s, &Ball);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
        let p = pts(&s, 0);
        let n = unit3(p[0]);
        assert!((len3(p[0]) - 10.0).abs() < 1e-4, "on it: {:?}", p[0]);
        let t = unit3(sub3(p[1], p[0]));
        assert!(dot3(t, n).abs() < 1e-4, "tangent: {t:?} {n:?}");
        let k = comb_of(&s.space.as_ref().unwrap().geometry[0], 4)[0].1;
        assert!((dot3(k, n) + 0.1).abs() < 1e-3, "curved as it: {k:?}");
    }

    #[test]
    fn a_drag_takes_the_point_and_leaves_what_it_can() {
        let mut s = sketch(vec![line([0.0; 3], [10.0, 0.0, 0.0])], vec![]);
        s.constraints = vec![rel(0, K::Fix, at(0, PointPos::Start), None, None, None)];
        solve_space(&mut s, &NoFaces);
        drag_space(
            &mut session::Solver::new(),
            &mut s,
            &NoFaces,
            GeoId(0),
            PointPos::End,
            [1.0, 2.0, 30.0],
            &[],
        );
        let p = pts(&s, 0);
        assert!(close(p[1], [1.0, 2.0, 30.0]), "{p:?}");
        assert!(close(p[0], [0.0; 3]), "{p:?}");
    }

    #[test]
    fn a_first_pick_stays_put() {
        let mut s = sketch(vec![point([1.0, 1.0, 1.0]), point([5.0, 5.0, 5.0])], vec![]);
        s.constraints = vec![rel(
            7,
            K::Coincident,
            at(0, PointPos::Start),
            Some(at(1, PointPos::Start)),
            None,
            None,
        )];
        relate_space(&mut s, &NoFaces, &[(ConstraintId(7), RefSlot::Second)]);
        assert!(close(pts(&s, 1)[0], [5.0, 5.0, 5.0]), "{:?}", pts(&s, 1));
        assert!(close(pts(&s, 0)[0], [5.0, 5.0, 5.0]), "{:?}", pts(&s, 0));
    }

    #[test]
    fn relating_moves_what_it_leaves_free_the_least() {
        // a handle a long way off the edge it is made tangent to goes straight
        // across to it, neither lengthened nor swung further
        let mut s = sketch(
            vec![cubic([
                [0.0; 3],
                [-46.0, 27.0, 73.0],
                [28.0, 19.0, 70.0],
                [60.0, 0.0, 40.0],
            ])],
            vec![line([0.0; 3], [0.0, 0.0, 10.0])],
        );
        s.constraints = vec![rel(
            0,
            K::Tangent,
            at(0, PointPos::Start),
            Some(edge(-3)),
            None,
            None,
        )];
        relate_space(&mut s, &NoFaces, &[(ConstraintId(0), RefSlot::First)]);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
        let p = pts(&s, 0);
        assert!(close(p[0], [0.0; 3]), "{p:?}");
        let across = [p[1][0], p[1][1], p[1][2] - 73.0];
        assert!(len3(across) < 0.05, "{p:?}");
        assert!(close(p[2], [28.0, 19.0, 70.0]), "{p:?}");
    }

    #[test]
    fn exact_gradients_agree_with_differences() {
        let a = cubic([
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 2.0],
            [20.0, 5.0, 4.0],
            [30.0, 10.0, 8.0],
        ]);
        let b = cubic([
            [31.0, 11.0, 9.0],
            [40.0, 20.0, 9.0],
            [50.0, 22.0, 20.0],
            [60.0, 25.0, 30.0],
        ]);
        let l = line([1.0, 2.0, 3.0], [9.0, 8.0, 7.0]);
        let m = line([2.0, 0.0, 1.0], [7.0, 3.0, 9.0]);
        let mut s = sketch(
            vec![a, b, l, m, point([4.0, 5.0, 6.0])],
            vec![SpaceShape::Face],
        );
        let f = GeoRef {
            geo: GeoId(-3),
            pos: PointPos::None,
        };
        let top = Some(GeoRef {
            geo: GeoId::plane(0),
            pos: PointPos::None,
        });
        s.constraints = vec![
            rel(
                0,
                K::Curvature,
                at(0, PointPos::End),
                Some(at(1, PointPos::Start)),
                None,
                None,
            ),
            rel(1, K::Parallel, edge(2), Some(edge(3)), None, None),
            rel(2, K::Perpendicular, edge(2), Some(edge(3)), None, None),
            rel(3, K::Equal, edge(2), Some(edge(3)), None, None),
            rel(4, K::Distance, edge(2), None, top, Some(4.0)),
            rel(
                5,
                K::Distance,
                at(4, PointPos::Start),
                Some(edge(2)),
                None,
                Some(4.0),
            ),
            rel(6, K::Angle, edge(2), Some(edge(3)), top, Some(30.0)),
            rel(7, K::Horizontal, edge(3), None, top, None),
            rel(
                8,
                K::PointOnCurve,
                at(4, PointPos::Start),
                Some(edge(0)),
                None,
                None,
            ),
            rel(9, K::Curvature, at(0, PointPos::Start), Some(f), None, None),
            rel(
                10,
                K::Midpoint,
                at(4, PointPos::Start),
                Some(edge(3)),
                None,
                None,
            ),
        ];
        let e = gradient_error(&s, &Ball);
        assert!(e < 1e-5, "worst {e}");
    }

    fn arc(start: V3, center: V3, end: V3, normal: V3) -> SpaceShape {
        SpaceShape::Arc {
            start,
            center,
            end,
            normal,
        }
    }

    #[test]
    fn an_arc_stays_round_tilts_to_what_it_is_held_to_and_takes_a_radius() {
        let mut s = sketch(
            vec![
                arc(
                    [10.0, 0.0, 0.0],
                    [0.0, 0.0, 0.0],
                    [0.0, 10.0, 0.0],
                    [0.0, 0.0, 1.0],
                ),
                point([0.0, 12.0, 5.0]),
            ],
            vec![],
        );
        solve_space(&mut s, &NoFaces);
        // a centre and two ends, less one for the one radius
        assert_eq!(s.solve.dof, 8 + 3, "{:?}", s.solve);
        // its end brought up out of its plane: the arc tilts to reach it
        s.constraints.push(rel(
            0,
            K::Coincident,
            at(0, PointPos::End),
            Some(at(1, PointPos::Start)),
            None,
            None,
        ));
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
        let p = pts(&s, 0);
        let radii = |p: &Vec<V3>| {
            let d = |a: V3, b: V3| len3(sub3(a, b));
            (d(p[0], p[1]), d(p[2], p[1]))
        };
        let (a, b) = radii(&p);
        assert!((a - b).abs() < 1e-7, "still round: {a} {b}");
        assert!(close(p[2], pts(&s, 1)[0]), "{p:?}");
        // a radius holds, and is what it measures
        s.constraints
            .push(rel(1, K::Radius, edge(0), None, None, Some(20.0)));
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
        let (a, b) = radii(&pts(&s, 0));
        assert!(
            (a - 20.0).abs() < 1e-6 && (b - 20.0).abs() < 1e-6,
            "{a} {b}"
        );
    }

    #[test]
    fn a_curve_leaves_an_arc_tangent_and_a_point_rides_on_it() {
        let mut s = sketch(
            vec![
                arc(
                    [10.0, 0.0, 0.0],
                    [0.0, 0.0, 0.0],
                    [0.0, 10.0, 0.0],
                    [0.0, 0.0, 1.0],
                ),
                line([0.0, 10.0, 0.0], [10.0, 25.0, 3.0]),
                point([7.0, 8.0, 1.0]),
            ],
            vec![],
        );
        s.constraints.push(rel(
            0,
            K::Tangent,
            at(0, PointPos::End),
            Some(at(1, PointPos::Start)),
            None,
            None,
        ));
        s.constraints.push(rel(
            1,
            K::PointOnCurve,
            at(2, PointPos::Start),
            Some(edge(0)),
            None,
            None,
        ));
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
        let a = pts(&s, 0);
        let l = pts(&s, 1);
        // at its end, the line along the arc: square to the radius there
        let radius = sub3(a[2], a[1]);
        let way = unit3(sub3(l[1], l[0]));
        assert!(dot3(way, unit3(radius)).abs() < 1e-6, "{way:?} {radius:?}");
        assert!(close(a[2], l[0]));
        // the point on its circle, in its plane
        let q = pts(&s, 2)[0];
        let n = unit3(cross3(sub3(a[0], a[1]), sub3(a[2], a[1])));
        assert!(dot3(sub3(q, a[1]), n).abs() < 1e-6, "{q:?}");
        let r = len3(sub3(a[0], a[1]));
        assert!((len3(sub3(q, a[1])) - r).abs() < 1e-6, "{q:?}");
    }

    /// A slot as a script draws it on the plane `[origin, x, y, normal]`: two lines and two half circles, tangent where they
    /// meet, the half circles' radii equal.
    fn slot_on(frame: [V3; 4]) -> SketchState {
        let [o, x, y, n] = frame;
        let up = |p: [f64; 2]| -> V3 {
            [
                o[0] + p[0] * x[0] + p[1] * y[0],
                o[1] + p[0] * x[1] + p[1] * y[1],
                o[2] + p[0] * x[2] + p[1] * y[2],
            ]
        };
        let mut s = sketch(
            vec![
                line(up([-12.0, 12.0]), up([-4.0, 12.0])),
                arc(up([-4.0, 12.0]), up([-4.0, 15.0]), up([-4.0, 18.0]), n),
                line(up([-4.0, 18.0]), up([-12.0, 18.0])),
                arc(up([-12.0, 18.0]), up([-12.0, 15.0]), up([-12.0, 12.0]), n),
            ],
            vec![],
        );
        s.constraints = (0..4)
            .map(|k| {
                rel(
                    k as u32,
                    K::Tangent,
                    at(k, PointPos::End),
                    Some(at((k + 1) % 4, PointPos::Start)),
                    None,
                    None,
                )
            })
            .collect();
        s.constraints
            .push(rel(4, K::Equal, edge(1), Some(edge(3)), None, None));
        s
    }

    /// A slot on a plane square to X.
    fn slot() -> SketchState {
        slot_on([
            [20.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
        ])
    }

    /// A plane square to no axis, as a script gives one by its normal and x.
    fn tilted() -> [V3; 4] {
        let n = unit3([0.3, 0.5, 0.8]);
        let along = n[0];
        let x = unit3([1.0 - n[0] * along, -n[1] * along, -n[2] * along]);
        [[5.0, 10.0, 20.0], x, cross3(n, x), n]
    }

    /// A slot's tangents each still hold its ends together and the way it
    /// turns there: a closed loop of them in space says its plane once more
    /// than it needs, and a half circle's plane is its facing, so two of them
    /// repeat a row each. Neither is said twice, as neither can be taken out; a radius still moves it as a slot, on a plane square
    /// to an axis or to none.
    #[test]
    fn a_slot_in_space_is_not_over_defined_and_keeps_its_tangents() {
        for mut s in [slot(), slot_on(tilted())] {
            solve_space(&mut s, &NoFaces);
            assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
            assert!(s.solve.redundant.is_empty(), "{:?}", s.solve);
            assert!(s.solve.partially_redundant.is_empty(), "{:?}", s.solve);
            s.constraints
                .push(rel(5, K::Radius, edge(1), None, None, Some(4.0)));
            solve_space(&mut s, &NoFaces);
            assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
            // each line, an arc it meets, and which of the arc's points it meets
            for (l, a, end) in [(0, 1, 0), (2, 1, 2), (2, 3, 0), (0, 3, 2)] {
                let (line, arc) = (pts(&s, l), pts(&s, a));
                assert!(
                    (len3(sub3(arc[0], arc[1])) - 4.0).abs() < 1e-6,
                    "radius {arc:?}"
                );
                assert!(close(line[if end == 0 { 1 } else { 0 }], arc[end]));
                // the line leaves the arc's end square to the radius there
                let way = unit3(sub3(line[1], line[0]));
                let radius = unit3(sub3(arc[end], arc[1]));
                assert!(dot3(way, radius).abs() < 1e-6, "{way:?} {radius:?}");
            }
        }
    }

    /// What a slot really says twice is still named: a tangent repeated
    /// whole, and two radii that disagree conflict.
    #[test]
    fn a_slot_in_space_still_names_what_it_says_twice() {
        let mut s = slot();
        s.constraints.push(rel(
            5,
            K::Tangent,
            at(0, PointPos::End),
            Some(at(1, PointPos::Start)),
            None,
            None,
        ));
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Redundant, "{:?}", s.solve);
        assert_eq!(s.solve.redundant, vec![ConstraintId(5)], "{:?}", s.solve);
        let mut s = slot();
        s.constraints
            .push(rel(5, K::Radius, edge(1), None, None, Some(3.0)));
        s.constraints
            .push(rel(6, K::Radius, edge(3), None, None, Some(4.0)));
        solve_space(&mut s, &NoFaces);
        assert_eq!(s.solve.status, SolveStatus::Conflicting, "{:?}", s.solve);
    }

    /// A free part's curves: 300 splines, in chains of three
    /// tangent where they meet with a distance across each chain, its first
    /// end held. What one drag step and one curve added cost.
    fn three_hundred() -> SketchState {
        let mut shapes = vec![];
        let mut rels = vec![];
        for c in 0..100 {
            let y = c as f64 * 7.0;
            let first = shapes.len() as i32;
            for k in 0..3 {
                let x = k as f64 * 30.0;
                shapes.push(cubic([
                    [x, y, 0.0],
                    [x + 10.0, y + 3.0, 2.0],
                    [x + 20.0, y - 3.0, 4.0],
                    [x + 30.0, y, 0.0],
                ]));
            }
            let id = |rels: &Vec<Constraint>| rels.len() as u32;
            for k in 0..2 {
                rels.push(rel(
                    id(&rels),
                    K::Tangent,
                    at(first + k, PointPos::End),
                    Some(at(first + k + 1, PointPos::Start)),
                    None,
                    None,
                ));
            }
            rels.push(rel(
                id(&rels),
                K::Distance,
                at(first, PointPos::Start),
                Some(at(first + 2, PointPos::End)),
                None,
                Some(90.0),
            ));
        }
        let mut s = sketch(shapes, vec![]);
        s.constraints = rels;
        s
    }

    /// The drag step and the added curve stay well inside the app's tenth of
    /// a second on 300 splines: only what a change reaches is solved.
    #[test]
    fn three_hundred_splines_drag_and_grow_in_budget() {
        let mut s = three_hundred();
        solve_space(&mut s, &NoFaces);
        assert_ne!(s.solve.status, SolveStatus::Failed, "{:?}", s.solve);
        let before: Vec<Vec<V3>> = (3..300).map(|g| pts(&s, g)).collect();
        let t = std::time::Instant::now();
        drag_space(
            &mut session::Solver::new(),
            &mut s,
            &NoFaces,
            GeoId(1),
            PointPos::Start,
            [32.0, 4.0, 3.0],
            &[],
        );
        let drag = t.elapsed();
        // nothing of the other chains moved
        for (g, was) in (3..300).zip(&before) {
            assert_eq!(&pts(&s, g), was, "curve {g} moved");
        }
        let mut grown = s.clone();
        let t = std::time::Instant::now();
        grown.space.as_mut().unwrap().geometry.push(cubic([
            [0.0, -20.0, 0.0],
            [10.0, -17.0, 2.0],
            [20.0, -23.0, 4.0],
            [30.0, -20.0, 0.0],
        ]));
        grown.geometry.push(GeometryItem {
            id: GeoId(300),
            geometry: grown.space.as_ref().unwrap().geometry[300].top(),
            construction: false,
        });
        let n = grown.constraints.len() as u32;
        grown.constraints.push(rel(
            n,
            K::Coincident,
            at(300, PointPos::Start),
            Some(at(0, PointPos::Start)),
            None,
            None,
        ));
        relate_space(&mut grown, &NoFaces, &[(ConstraintId(n), RefSlot::Second)]);
        let add = t.elapsed();
        eprintln!("300 splines: a drag step {drag:?}, a curve added {add:?}");
        // the app's budget (cad-ui's `perf::BUDGET`), in a debug build too
        let budget = std::time::Duration::from_millis(100);
        assert!(drag < budget, "a drag step took {drag:?}");
        assert!(add < budget, "a curve added took {add:?}");
    }

    #[test]
    fn an_arc_as_a_spline_runs_round_it_exactly_the_long_way_too() {
        let shape = arc(
            [10.0, 0.0, 5.0],
            [0.0, 0.0, 5.0],
            [0.0, -10.0, 5.0],
            [0.0, 0.0, 1.0],
        );
        let teeth = comb_of(&shape, 8);
        assert!(!teeth.is_empty());
        for (at, _) in &teeth {
            let r = (at[0] * at[0] + at[1] * at[1]).sqrt();
            assert!((r - 10.0).abs() < 1e-9, "{at:?}");
            assert!((at[2] - 5.0).abs() < 1e-9, "{at:?}");
        }
        // three quarters round: through (-10, 0), not the short way past (10, -10)
        assert!(
            teeth.iter().any(|(p, _)| p[0] < -9.0),
            "the long way round: {teeth:?}"
        );
    }
}
