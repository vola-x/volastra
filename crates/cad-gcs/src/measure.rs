//! What a dimension measures (mm, or degrees for an angle), as planegcs's
//! `evaluate` gives a driven (reference) dimension its value: from the
//! geometry as it is, nothing held.

use crate::build::{Ref, RelationIn, Target};
use crate::geom::{Curves, Kind, Plain, Point, sub};
use cad_protocol::sketch::{ConstraintKind, PointPos};

/// A point of a curve, as the rows read it.
fn point(curves: &Curves, r: Ref) -> Option<[f64; 2]> {
    let p = match r.target {
        Target::Axis(v) => match r.pos {
            PointPos::Start => Point::Fixed([0.0, 0.0]),
            PointPos::End => Point::Fixed(if v { [0.0, 1.0] } else { [1.0, 0.0] }),
            _ => return None,
        },
        Target::Missing => return None,
        Target::Curve(c) => {
            let curve = curves.curves.get(c)?;
            let at = curve.at;
            match (&curve.kind, r.pos) {
                (_, PointPos::None) => return None,
                (Kind::Point, _) => Point::Params(at),
                (Kind::Line, PointPos::Start) => Point::Params(at),
                (Kind::Line, PointPos::End) => Point::Params(at + 2),
                (Kind::Line, PointPos::Mid) => Point::LineMid(c),
                (Kind::Circle | Kind::Arc | Kind::Ellipse | Kind::EllipticalArc, PointPos::Mid) => {
                    Point::Params(at)
                }
                (Kind::Arc, PointPos::Start) => Point::ArcEnd(c, false),
                (Kind::Arc, PointPos::End) => Point::ArcEnd(c, true),
                (Kind::EllipticalArc, PointPos::Start) => Point::EllipseEnd(c, false),
                (Kind::EllipticalArc, PointPos::End) => Point::EllipseEnd(c, true),
                (Kind::BSpline(_), PointPos::Start) => Point::SplineEnd(c, false),
                (Kind::BSpline(_), PointPos::End) => Point::SplineEnd(c, true),
                _ => return None,
            }
        }
    };
    Some(curves.point(p, &mut Plain(&curves.values)))
}

fn line(curves: &Curves, t: Target) -> Option<([f64; 2], [f64; 2])> {
    match t {
        Target::Axis(v) => Some(([0.0, 0.0], if v { [0.0, 1.0] } else { [1.0, 0.0] })),
        Target::Curve(c) => {
            let curve = curves.curves.get(c)?;
            matches!(curve.kind, Kind::Line).then(|| {
                let v = &curves.values[curve.at..curve.at + 4];
                ([v[0], v[1]], [v[2], v[3]])
            })
        }
        Target::Missing => None,
    }
}

fn round(curves: &Curves, t: Target) -> Option<([f64; 2], f64)> {
    let Target::Curve(c) = t else { return None };
    let curve = curves.curves.get(c)?;
    curve.kind.is_round().then(|| {
        let v = &curves.values[curve.at..curve.at + 3];
        ([v[0], v[1]], v[2])
    })
}

fn signed(p: [f64; 2], (a, b): ([f64; 2], [f64; 2])) -> f64 {
    let d = sub(b, a);
    let len = d[0].hypot(d[1]);
    if len == 0.0 {
        return 0.0;
    }
    (d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0])) / len
}

/// planegcs's `vectorAngleHelper`: the angle from `a` to `b`, in (-π, π].
fn angle_between(a: [f64; 2], b: [f64; 2]) -> f64 {
    let t = a[1].atan2(a[0]);
    let (s, c) = t.sin_cos();
    let x = b[0] * c + b[1] * s;
    let y = -b[0] * s + b[1] * c;
    y.atan2(x)
}

/// What the dimension `r` measures; `None` for what is not a dimension,
/// or a dimension the geometry it names does not take.
pub(crate) fn measure(curves: &Curves, r: &RelationIn) -> Option<f64> {
    let first = r.first;
    match r.kind {
        ConstraintKind::Distance => match r.second {
            // a length by its edge; a point alone measures nothing
            None => {
                let Target::Curve(c) = first.target else {
                    return None;
                };
                if first.pos != PointPos::None {
                    return None;
                }
                let curve = curves.curves.get(c)?;
                let v = &curves.values[curve.at..];
                match curve.kind {
                    Kind::Line => Some((v[2] - v[0]).hypot(v[3] - v[1])),
                    Kind::Arc => {
                        let tau = std::f64::consts::TAU;
                        let mut start = v[3];
                        let mut end = v[4];
                        while start < 0.0 {
                            start += tau;
                        }
                        while end < start {
                            end += tau;
                        }
                        Some(v[2] * (end - start))
                    }
                    _ => None,
                }
            }
            Some(s) if s.pos != PointPos::None => {
                let (a, b) = (point(curves, first)?, point(curves, s)?);
                Some((b[0] - a[0]).hypot(b[1] - a[1]))
            }
            Some(s) if first.pos == PointPos::None => {
                let (c1, r1) = round(curves, first.target)?;
                if let Some(l) = line(curves, s.target) {
                    let h = signed(c1, l).abs();
                    return Some(if h < r1 { r1 - h } else { h - r1 });
                }
                let (c2, r2) = round(curves, s.target)?;
                let d = (c2[0] - c1[0]).hypot(c2[1] - c1[1]);
                let (small, big) = (r1.min(r2), r1.max(r2));
                Some(if d > big && d > small {
                    d - big - small
                } else {
                    big - small - d
                })
            }
            Some(s) => {
                let p = point(curves, first)?;
                if let Some(l) = line(curves, s.target) {
                    return Some(signed(p, l).abs());
                }
                let (c, rad) = round(curves, s.target)?;
                let h = (p[0] - c[0]).hypot(p[1] - c[1]);
                Some(if h < rad { rad - h } else { h - rad })
            }
        },
        ConstraintKind::DistanceX | ConstraintKind::DistanceY => {
            let axis = usize::from(r.kind == ConstraintKind::DistanceY);
            match r.second {
                Some(s) if s.pos != PointPos::None => {
                    Some(point(curves, s)?[axis] - point(curves, first)?[axis])
                }
                Some(_) => None,
                None if first.pos == PointPos::None => {
                    let Target::Curve(_) = first.target else {
                        return None;
                    };
                    let (a, b) = line(curves, first.target)?;
                    Some(b[axis] - a[axis])
                }
                None => Some(point(curves, first)?[axis]),
            }
        }
        ConstraintKind::Angle => {
            let directed = |r: Ref| -> Option<[f64; 2]> {
                let (a, b) = line(curves, r.target)?;
                Some(match r.pos {
                    PointPos::End => sub(a, b),
                    _ => sub(b, a),
                })
            };
            let radians = match r.second {
                None => {
                    let Target::Curve(c) = first.target else {
                        return None;
                    };
                    if first.pos != PointPos::None {
                        return None;
                    }
                    let curve = curves.curves.get(c)?;
                    match curve.kind {
                        Kind::Line => {
                            let d = directed(Ref {
                                pos: PointPos::Start,
                                ..first
                            })?;
                            d[1].atan2(d[0])
                        }
                        Kind::Arc => {
                            let v = &curves.values[curve.at..];
                            let s = [v[3].cos(), v[3].sin()];
                            let e = [v[4].cos(), v[4].sin()];
                            angle_between(s, e)
                        }
                        _ => return None,
                    }
                }
                Some(s) => angle_between(directed(first)?, directed(s)?),
            };
            Some((radians % std::f64::consts::TAU).to_degrees())
        }
        ConstraintKind::Radius | ConstraintKind::Other if first.pos == PointPos::None => {
            Some(round(curves, first.target)?.1)
        }
        ConstraintKind::Diameter if first.pos == PointPos::None => {
            Some(2.0 * round(curves, first.target)?.1)
        }
        // the whole width about a centreline
        ConstraintKind::Diameter if r.second.is_some() => {
            let distance = RelationIn {
                kind: ConstraintKind::Distance,
                ..r.clone()
            };
            Some(2.0 * measure(curves, &distance)?)
        }
        ConstraintKind::Offset => offset(curves, r),
        _ => None,
    }
}

/// How far an offset's curve is from the curve it offsets (cad-
/// 6vzf), signed as its tie is (to the left of the way the curve runs
/// more than 0): a line's start from the other's carrier, an arc's or a
/// circle's radius less the other's, a spline's middle Greville place
/// from its source's point there; a corner's round, its radius.
fn offset(curves: &Curves, r: &RelationIn) -> Option<f64> {
    let Target::Curve(off) = r.second?.target else {
        return None;
    };
    let curve = |c: usize| curves.curves.get(c);
    let at = curve(off)?.at;
    let v = &curves.values;
    if r.first.pos != PointPos::None {
        return matches!(curve(off)?.kind, Kind::Arc).then(|| v[at + 2]);
    }
    let Target::Curve(src) = r.first.target else {
        return None;
    };
    let from = curve(src)?.at;
    match (&curve(src)?.kind, &curve(off)?.kind) {
        (Kind::Line, Kind::Line) => {
            let (a, b, p) = (
                [v[from], v[from + 1]],
                [v[from + 2], v[from + 3]],
                [v[at], v[at + 1]],
            );
            let d = sub(b, a);
            let len = d[0].hypot(d[1]);
            (len > 1e-12).then(|| (d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0])) / len)
        }
        (Kind::Arc | Kind::Circle, Kind::Arc | Kind::Circle) => Some(v[from + 2] - v[at + 2]),
        (Kind::BSpline(_), Kind::Arc) => Some(v[at + 2]),
        (Kind::BSpline(_) | Kind::Ellipse | Kind::EllipticalArc, Kind::BSpline(o)) => {
            let i = o.poles / 2;
            let t = o.flat.get(i + 1..=i + o.degree)?.iter().sum::<f64>() / o.degree as f64;
            let mut read = Plain(v);
            let p = curves.spline_point(off, t, &mut read);
            let (q, way) = match curves.kind(src) {
                Kind::BSpline(_) => {
                    let (qw, w) = curves.spline_homogeneous_at(src, t, &mut read);
                    (
                        [qw[0] / w, qw[1] / w],
                        curves.spline_tangent_at(src, t, &mut read),
                    )
                }
                _ => (
                    curves.ellipse_value(src, t, &mut read),
                    curves.ellipse_tangent(src, t, &mut read),
                ),
            };
            let len = way[0].hypot(way[1]);
            (len > 1e-300).then(|| ((p[0] - q[0]) * -way[1] + (p[1] - q[1]) * way[0]) / len)
        }
        _ => None,
    }
}
