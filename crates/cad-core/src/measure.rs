//! Measure's distances besides the shortest: where either
//! of two picks is round (a hole's face, a circular edge, a sphere), the
//! distance between their centres and the longest across them, both at
//! once with the shortest. Asking which of the three to show (arc and
//! circle conditions) is the usual way; a user switching back and forth asked for
//! all three together.
//!
//! The shortest is the engine's (`shape.distance`), exact between any two
//! elements. These two are worked out from what each pick is, its centre or
//! axis and its radius, with the two points each runs between, so the panel
//! and the view say the same.
//!
//! - **Centre**: a ring's or a ball's centre, a tube's axis, to the other's
//!   centre, axis, line, plane or point, at their nearest. A tube's axis and
//!   a line or plane it crosses have none.
//! - **Longest**: across the round pick to its far side, on it: an arc's
//!   within its ends, a round face's at the level of what it is measured to,
//!   kept within the face's ends where they are known, and within its sides
//!   where it does not go all the way round (a slot's end). A tube is
//!   measured only to what lies square to its axis (a point, a ball, a line
//!   or plane parallel to it, and while both go all the way round, a ring
//!   about a parallel axis or a parallel tube).

use glam::DVec3;

/// What a pick is, as these distances read it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Point(DVec3),
    /// A straight edge, as the line it lies on.
    Line {
        origin: DVec3,
        direction: DVec3,
    },
    /// A flat face, as the plane it lies on.
    Plane {
        origin: DVec3,
        normal: DVec3,
    },
    /// A circular edge or an arc: where an arc runs, none for a whole
    /// circle.
    Ring {
        centre: DVec3,
        normal: DVec3,
        radius: f64,
        arc: Option<Arc>,
    },
    /// A cylindrical face: a point on its axis, the axis, its radius, where
    /// its axis enters and leaves it where known, and where round the axis
    /// it runs when not all the way round.
    Tube {
        origin: DVec3,
        axis: DVec3,
        radius: f64,
        ends: Option<[DVec3; 2]>,
        arc: Option<Arc>,
    },
    Ball {
        centre: DVec3,
        radius: f64,
    },
}

/// Where an arc is on its circle: its first point, a point between, its
/// last point (a round face's, at any height: only the angle counts).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arc {
    pub start: DVec3,
    pub middle: DVec3,
    pub end: DVec3,
}

/// A distance: the point on the first pick and the point on the second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub ends: [DVec3; 2],
}

impl Span {
    fn new(a: DVec3, b: DVec3) -> Self {
        Self { ends: [a, b] }
    }

    pub fn length(&self) -> f64 {
        self.ends[0].distance(self.ends[1])
    }

    fn flipped(self) -> Self {
        Self::new(self.ends[1], self.ends[0])
    }
}

/// Directions this close to parallel (the sine between them) are.
const PARALLEL: f64 = 1e-6;

/// What a round pick is centred on, and what others are of themselves.
#[derive(Clone, Copy, Debug)]
enum Core {
    Point(DVec3),
    /// A point on it and its direction, unit.
    Line(DVec3, DVec3),
    /// A point on it and its normal, unit.
    Plane(DVec3, DVec3),
}

impl Pick {
    /// A ring, a tube or a ball: what has a centre apart from itself.
    pub fn round(&self) -> bool {
        matches!(
            self,
            Pick::Ring { .. } | Pick::Tube { .. } | Pick::Ball { .. }
        )
    }

    fn core(&self) -> Option<Core> {
        let unit = |v: DVec3| v.try_normalize();
        Some(match *self {
            Pick::Point(p) => Core::Point(p),
            Pick::Ring { centre, .. } | Pick::Ball { centre, .. } => Core::Point(centre),
            Pick::Line { origin, direction } => Core::Line(origin, unit(direction)?),
            Pick::Tube { origin, axis, .. } => Core::Line(origin, unit(axis)?),
            Pick::Plane { origin, normal } => Core::Plane(origin, unit(normal)?),
        })
    }
}

/// Where `p` meets the line through `o` along unit `u` square to it.
fn foot(p: DVec3, o: DVec3, u: DVec3) -> DVec3 {
    o + u * (p - o).dot(u)
}

/// `p` on the plane through `o` with unit normal `n`.
fn onto_plane(p: DVec3, o: DVec3, n: DVec3) -> DVec3 {
    p - n * (p - o).dot(n)
}

fn parallel(u: DVec3, v: DVec3) -> bool {
    u.cross(v).length() < PARALLEL
}

/// `v` as a unit vector, or any unit vector square to `square_to` where it
/// has no length (a point on a tube's axis: every way across is as far).
fn unit_or(v: DVec3, square_to: DVec3) -> DVec3 {
    v.try_normalize()
        .unwrap_or_else(|| square_to.normalize_or_zero().any_orthonormal_vector())
}

/// The two cores at their nearest; none where a line crosses a plane (or
/// two planes meet), which have no distance between them to speak of.
fn nearest(a: Core, b: Core) -> Option<Span> {
    match (a, b) {
        (Core::Point(p), Core::Point(q)) => Some(Span::new(p, q)),
        (Core::Point(p), Core::Line(o, u)) => Some(Span::new(p, foot(p, o, u))),
        (Core::Point(p), Core::Plane(o, n)) => Some(Span::new(p, onto_plane(p, o, n))),
        (Core::Line(o1, u1), Core::Line(o2, u2)) => {
            if parallel(u1, u2) {
                return Some(Span::new(o1, foot(o1, o2, u2)));
            }
            // the common perpendicular of two skew lines
            let w = o1 - o2;
            let b = u1.dot(u2);
            let (d, e) = (u1.dot(w), u2.dot(w));
            let denom = 1.0 - b * b;
            let s = (b * e - d) / denom;
            let t = (e - b * d) / denom;
            Some(Span::new(o1 + u1 * s, o2 + u2 * t))
        }
        (Core::Line(o, u), Core::Plane(p, n)) => {
            (u.dot(n).abs() < PARALLEL).then(|| Span::new(o, onto_plane(o, p, n)))
        }
        (Core::Plane(..), Core::Plane(..)) => None,
        (x, y) => nearest(y, x).map(Span::flipped),
    }
}

/// The distance between the centres of `a` and `b` (a tube's axis for its
/// centre), where either is round; none where neither is, or where they
/// cross.
pub fn centre(a: &Pick, b: &Pick) -> Option<Span> {
    if !a.round() && !b.round() {
        return None;
    }
    nearest(a.core()?, b.core()?)
}

/// The longest distance across `a` and `b`, where either is round; none
/// where neither is, or where a tube does not lie square to the other (see
/// the module's header).
pub fn longest(a: &Pick, b: &Pick) -> Option<Span> {
    if !a.round() && !b.round() {
        return None;
    }
    far(a, b).or_else(|| far(b, a).map(Span::flipped))
}

/// `longest` with the round pick, or the one this knows how to read, first.
fn far(a: &Pick, b: &Pick) -> Option<Span> {
    match (*a, *b) {
        // a ball: as its centre, carried on by its radius away from the
        // other's end
        (Pick::Ball { centre, radius }, other) => {
            let s = match other {
                Pick::Ball { .. } | Pick::Ring { .. } | Pick::Tube { .. } => {
                    far(&other, &Pick::Point(centre))?.flipped()
                }
                _ => nearest(Core::Point(centre), other.core()?)?,
            };
            let away = unit_or(centre - s.ends[1], DVec3::Z);
            Some(Span::new(centre + away * radius, s.ends[1]))
        }
        (
            Pick::Ring {
                centre,
                normal,
                radius,
                arc,
            },
            other,
        ) => ring_far(centre, normal, radius, arc, &other),
        (
            Pick::Tube {
                origin,
                axis,
                radius,
                ends,
                arc,
            },
            other,
        ) => tube_far(origin, axis, radius, ends, arc, &other),
        _ => None,
    }
}

/// A ring's farthest point from `other`, and the point on `other` it is
/// measured to: on an arc, within its ends.
fn ring_far(
    centre: DVec3,
    normal: DVec3,
    radius: f64,
    arc: Option<Arc>,
    other: &Pick,
) -> Option<Span> {
    let n = normal.try_normalize()?;
    let (x, y) = in_plane(n);
    let at = |t: f64| centre + (x * t.cos() + y * t.sin()) * radius;
    let range = turn_of(centre, x, y, arc);
    match *other {
        Pick::Point(p) => {
            let t = most(range, |t| at(t).distance_squared(p));
            Some(Span::new(at(t), p))
        }
        Pick::Plane { origin, normal: m } => {
            let m = m.try_normalize()?;
            let t = most(range, |t| (at(t) - origin).dot(m).abs());
            let p = at(t);
            Some(Span::new(p, onto_plane(p, origin, m)))
        }
        Pick::Line { origin, direction } => {
            let u = direction.try_normalize()?;
            let t = most(range, |t| {
                let p = at(t);
                (p - foot(p, origin, u)).length_squared()
            });
            let p = at(t);
            Some(Span::new(p, foot(p, origin, u)))
        }
        Pick::Ring {
            centre: c2,
            normal: n2,
            radius: r2,
            arc: arc2,
        } => {
            let n2 = n2.try_normalize()?;
            let (x2, y2) = in_plane(n2);
            let b = |t: f64| c2 + (x2 * t.cos() + y2 * t.sin()) * r2;
            let range2 = turn_of(c2, x2, y2, arc2);
            let (s, t) = most2(range, range2, |s, t| at(s).distance_squared(b(t)));
            Some(Span::new(at(s), b(t)))
        }
        // a tube about an axis parallel to the ring's: `tube_far`'s
        Pick::Tube { .. } | Pick::Ball { .. } => None,
    }
}

/// The angles a ring covers, about `centre` from `x` towards `y`: the whole
/// turn, or an arc's from its start round through its middle to its end.
fn turn_of(centre: DVec3, x: DVec3, y: DVec3, arc: Option<Arc>) -> (f64, f64) {
    use std::f64::consts::TAU;
    let Some(a) = arc else {
        return (0.0, TAU);
    };
    let angle = |p: DVec3| {
        let q = p - centre;
        q.dot(y).atan2(q.dot(x))
    };
    let from = angle(a.start);
    // how far on from the start, going the positive way
    let on = |p: DVec3| (angle(p) - from).rem_euclid(TAU);
    let (middle, end) = (on(a.middle), on(a.end));
    if end < 1e-9 {
        // its ends meet: all the way round
        (0.0, TAU)
    } else if middle < end {
        (from, from + end)
    } else {
        (from - (TAU - end), from)
    }
}

/// A tube's far side from `other`, at the level of what it is measured to
/// (within the tube's ends where known), and the point on `other`; none
/// where `other` is not square to its axis. At that level the tube is a
/// ring, an arc where it does not go all the way round.
fn tube_far(
    origin: DVec3,
    axis: DVec3,
    radius: f64,
    ends: Option<[DVec3; 2]>,
    arc: Option<Arc>,
    other: &Pick,
) -> Option<Span> {
    let u = axis.try_normalize()?;
    // how far along the axis it runs, from `origin`
    let reach = ends.map(|[a, b]| {
        let (a, b) = ((a - origin).dot(u), (b - origin).dot(u));
        (a.min(b), a.max(b))
    });
    // the point on the axis level with `p`, within the tube
    let level = |p: DVec3| {
        let t = (p - origin).dot(u);
        origin + u * reach.map_or(t, |(lo, hi)| t.clamp(lo, hi))
    };
    let ring_at = |p: DVec3, other: &Pick| ring_far(level(p), u, radius, arc, other);
    match *other {
        Pick::Point(p) => ring_at(p, other),
        // square to the ring at any level: measured at the tube's own
        Pick::Line { direction, .. } if parallel(u, direction) => ring_at(origin, other),
        Pick::Plane { normal, .. } if normal.dot(u).abs() < PARALLEL => ring_at(origin, other),
        Pick::Tube {
            origin: o2,
            axis: a2,
            radius: r2,
            arc: None,
            ..
        } if arc.is_none() && parallel(u, a2) => {
            let g = foot(origin, o2, a2.normalize());
            let way = unit_or(g - origin, u);
            Some(Span::new(origin - way * radius, g + way * r2))
        }
        Pick::Ring {
            centre,
            normal,
            radius: r2,
            arc: None,
        } if arc.is_none() && parallel(u, normal) => {
            let f = level(centre);
            let way = unit_or(centre - f, u);
            Some(Span::new(f - way * radius, centre + way * r2))
        }
        _ => None,
    }
}

/// Two unit vectors square to each other and to unit `n`.
fn in_plane(n: DVec3) -> (DVec3, DVec3) {
    let x = n.any_orthonormal_vector();
    (x, n.cross(x))
}

/// Where `f` of an angle is greatest within `range`: sampled, then
/// narrowed (golden section) about the best sample, its ends weighed too.
fn most(range: (f64, f64), f: impl Fn(f64) -> f64) -> f64 {
    const SAMPLES: usize = 360;
    let (lo, hi) = range;
    let step = (hi - lo) / SAMPLES as f64;
    let best = (0..=SAMPLES)
        .map(|i| lo + i as f64 * step)
        .max_by(|a, b| f(*a).total_cmp(&f(*b)))
        .unwrap_or(lo);
    let t = narrow(&f, (best - step).max(lo), (best + step).min(hi));
    [t, lo, hi]
        .into_iter()
        .max_by(|a, b| f(*a).total_cmp(&f(*b)))
        .unwrap_or(t)
}

/// Where `f` of two angles is greatest within their ranges: sampled, then
/// narrowed one angle at a time.
fn most2(r1: (f64, f64), r2: (f64, f64), f: impl Fn(f64, f64) -> f64) -> (f64, f64) {
    const SAMPLES: usize = 120;
    let (s1, s2) = (
        (r1.1 - r1.0) / SAMPLES as f64,
        (r2.1 - r2.0) / SAMPLES as f64,
    );
    let mut best = (r1.0, r2.0, f64::MIN);
    for i in 0..=SAMPLES {
        for j in 0..=SAMPLES {
            let (s, t) = (r1.0 + i as f64 * s1, r2.0 + j as f64 * s2);
            let v = f(s, t);
            if v > best.2 {
                best = (s, t, v);
            }
        }
    }
    let (mut s, mut t) = (best.0, best.1);
    let (mut w1, mut w2) = (s1, s2);
    for _ in 0..30 {
        s = narrow(&|x| f(x, t), (s - w1).max(r1.0), (s + w1).min(r1.1));
        t = narrow(&|x| f(s, x), (t - w2).max(r2.0), (t + w2).min(r2.1));
        w1 *= 0.5;
        w2 *= 0.5;
    }
    (s, t)
}

/// Golden-section search for the greatest `f` between `lo` and `hi`.
fn narrow(f: &dyn Fn(f64) -> f64, mut lo: f64, mut hi: f64) -> f64 {
    let g = (5f64.sqrt() - 1.0) / 2.0;
    let mut a = hi - g * (hi - lo);
    let mut b = lo + g * (hi - lo);
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..80 {
        if fa > fb {
            hi = b;
            b = a;
            fb = fa;
            a = hi - g * (hi - lo);
            fa = f(a);
        } else {
            lo = a;
            a = b;
            fa = fb;
            b = lo + g * (hi - lo);
            fb = f(b);
        }
    }
    (lo + hi) / 2.0
}
