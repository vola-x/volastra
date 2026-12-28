//! A FreeCAD sketch as one of ours: its curves as they are drawn there, its
//! relations and dimensions in our terms, what it takes from the model linked
//! again, on the plane or the face it is on.
//!
//! The file's drawing is the truth: relations are kept only where solving them
//! leaves every curve where the file has it. Those that do not (one the file
//! had wrong, one of a kind there is none of here) are left out, first alone,
//! then with every other of their kind of trouble: the drawing stays exact,
//! with less holding it.

use super::{Run, Why, standard};
use cad_fcstd::sketch::{At, Curve, Ref, Relation, RelationKind as R, Shape};
use cad_fcstd::{Kind, Link, Object, Placement};
use cad_features::{Feature, Plane, Sketch};
use cad_gcs::Solver;
use cad_model::ObjectId;
use cad_protocol::methods::sketch as ps;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind as K, DimLabel, GeoId, GeoRef, Geometry, GeometryItem,
    PointPos, SketchOp, SketchState, SolveStatus,
};

/// How far a curve may move as its relations are solved and still be where the
/// file has it, mm: the file's own solver stops some millionths off.
const PUT: f64 = 1e-4;

/// A placement's frame as a sketch's plane.
pub(super) fn plane_of(p: &Placement) -> Plane {
    Plane {
        origin: p.at,
        x_axis: p.turned([1.0, 0.0, 0.0]),
        y_axis: p.turned([0.0, 1.0, 0.0]),
        normal: p.turned([0.0, 0.0, 1.0]),
    }
}

fn near(a: [f64; 3], b: [f64; 3], by: f64) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= by)
}

/// Whether two planes are one, and set out alike: a drawing on one is where it
/// is on the other.
pub(super) fn same_plane(a: &Plane, b: &Plane) -> bool {
    let turn = 1e-7;
    near(a.origin, b.origin, 1e-5)
        && near(a.x_axis, b.x_axis, turn)
        && near(a.y_axis, b.y_axis, turn)
        && near(a.normal, b.normal, turn)
}

fn geometry(c: &Shape) -> Option<Geometry> {
    let g = match c {
        Shape::Point(at) => Geometry::Point { at: *at },
        Shape::Line(start, end) => Geometry::Line {
            start: *start,
            end: *end,
        },
        Shape::Circle { centre, radius } => Geometry::Circle {
            center: *centre,
            radius: *radius,
        },
        Shape::Arc {
            centre,
            radius,
            from,
            to,
        } => Geometry::Arc {
            center: *centre,
            radius: *radius,
            start_angle: *from,
            end_angle: *to,
        },
        Shape::Ellipse {
            centre,
            major,
            minor,
            angle,
        } => Geometry::Ellipse {
            center: *centre,
            major_radius: *major,
            minor_radius: *minor,
            angle: *angle,
        },
        Shape::EllipseArc {
            centre,
            major,
            minor,
            angle,
            from,
            to,
        } => Geometry::EllipticalArc {
            center: *centre,
            major_radius: *major,
            minor_radius: *minor,
            angle: *angle,
            start_angle: *from,
            end_angle: *to,
        },
        Shape::Spline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
        } => Geometry::BSpline {
            poles: poles.clone(),
            weights: weights.clone(),
            knots: knots.clone(),
            multiplicities: multiplicities.clone(),
            degree: *degree,
            periodic: *periodic,
        },
        Shape::Unknown(_) => return None,
    };
    sound(&g).then_some(g)
}

/// Whether a curve is one the solver and the drawing can take: a file may say
/// anything.
fn sound(g: &Geometry) -> bool {
    let Geometry::BSpline {
        poles,
        weights,
        knots,
        multiplicities,
        degree,
        periodic,
    } = g
    else {
        return true;
    };
    let p = *degree as usize;
    let total: usize = multiplicities.iter().map(|m| *m as usize).sum();
    let (first, last) = match multiplicities.as_slice() {
        [a, .., b] => (*a as usize, *b as usize),
        _ => return false,
    };
    let whole = if *periodic {
        // its poles go round, and so does its last knot; the solver takes one
        // knot where it closes
        first == 1 && last == 1 && total - last == poles.len()
    } else {
        first == p + 1 && last == p + 1 && total == poles.len() + p + 1
    };
    (1..=25).contains(&p)
        && whole
        && poles.len() > usize::from(*periodic)
        && knots.len() == multiplicities.len()
        && knots.windows(2).all(|w| w[1] > w[0])
        && multiplicities
            .iter()
            .all(|m| (1..=p + 1).contains(&(*m as usize)))
        && (weights.is_empty() || weights.len() == poles.len())
        && weights.iter().all(|w| *w > 0.0)
}

/// Where one of the file's external curves came in: a link's, or drawn again
/// in the sketch and held where it was; none where it could be neither.
#[derive(Clone, Copy, Debug)]
enum Came {
    Linked {
        at: usize,
        /// Our end is the file's start.
        turned: bool,
    },
    Drawn(usize),
    Not,
}

fn flat(a: [f64; 2], b: [f64; 2], by: f64) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= by
}

/// Whether `ours` is the curve `theirs` is, and whether the other way round.
fn same_curve(ours: &Geometry, theirs: &Geometry) -> Option<bool> {
    let by = 1e-4;
    match (ours, theirs) {
        (Geometry::Point { at: a }, Geometry::Point { at: b }) => flat(*a, *b, by).then_some(false),
        (Geometry::Line { start: a, end: b }, Geometry::Line { start: c, end: d }) => {
            if flat(*a, *c, by) && flat(*b, *d, by) {
                Some(false)
            } else {
                (flat(*a, *d, by) && flat(*b, *c, by)).then_some(true)
            }
        }
        (
            Geometry::Circle {
                center: a,
                radius: r,
            }
            | Geometry::Arc {
                center: a,
                radius: r,
                ..
            },
            Geometry::Circle {
                center: b,
                radius: q,
            }
            | Geometry::Arc {
                center: b,
                radius: q,
                ..
            },
        ) => (flat(*a, *b, by) && (r - q).abs() <= by).then_some(false),
        _ => None,
    }
}

/// The farthest any curve of `now` is from where `was` has it.
fn moved(was: &[GeometryItem], now: &[GeometryItem]) -> f64 {
    use Geometry as G;
    let d = |a: &[f64; 2], b: &[f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    // an arc's ends and an ellipse's by where they are, not by their angle
    let round = |c: &[f64; 2], r: f64, t: f64| [c[0] + r * t.cos(), c[1] + r * t.sin()];
    was.iter()
        .zip(now)
        .map(|(a, b)| match (&a.geometry, &b.geometry) {
            (G::Point { at: a }, G::Point { at: b }) => d(a, b),
            (G::Line { start: a, end: b }, G::Line { start: c, end: e }) => d(a, c).max(d(b, e)),
            (
                G::Circle {
                    center: a,
                    radius: r,
                },
                G::Circle {
                    center: b,
                    radius: q,
                },
            ) => d(a, b).max((r - q).abs()),
            (
                G::Arc {
                    center: a,
                    radius: r,
                    start_angle: s,
                    end_angle: e,
                },
                G::Arc {
                    center: b,
                    radius: q,
                    start_angle: t,
                    end_angle: f,
                },
            ) => d(&round(a, *r, *s), &round(b, *q, *t))
                .max(d(&round(a, *r, *e), &round(b, *q, *f)))
                .max((r - q).abs()),
            (
                G::Ellipse {
                    center: a,
                    major_radius: r,
                    minor_radius: s,
                    angle: t,
                },
                G::Ellipse {
                    center: b,
                    major_radius: q,
                    minor_radius: u,
                    angle: v,
                },
            ) => d(&round(a, *r, *t), &round(b, *q, *v))
                .min(d(&round(a, -*r, *t), &round(b, *q, *v)))
                .max(d(a, b))
                .max((s - u).abs()),
            (
                G::EllipticalArc {
                    center: a,
                    major_radius: r,
                    minor_radius: s,
                    start_angle: e,
                    end_angle: g,
                    ..
                },
                G::EllipticalArc {
                    center: b,
                    major_radius: q,
                    minor_radius: u,
                    start_angle: f,
                    end_angle: h,
                    ..
                },
            ) => d(a, b)
                .max((r - q).abs())
                .max((s - u).abs())
                .max(r * ((e - f).sin().abs().max((g - h).sin().abs()))),
            (G::BSpline { poles: a, .. }, G::BSpline { poles: b, .. }) if a.len() == b.len() => {
                a.iter().zip(b).map(|(a, b)| d(a, b)).fold(0.0, f64::max)
            }
            _ => f64::INFINITY,
        })
        .fold(
            0.0,
            |m, x| if x.is_nan() { f64::INFINITY } else { m.max(x) },
        )
}

/// The file's relations as ours, over curves numbered as the file has them.
struct Relating<'a> {
    curves: &'a [GeometryItem],
    came: &'a [Came],
    linked: &'a [GeometryItem],
}

impl Relating<'_> {
    /// What the file's `r` is here, or none where that is not in the sketch.
    fn at(&self, r: Ref) -> Option<GeoRef> {
        let mut pos = match r.at {
            At::Curve => PointPos::None,
            At::Start => PointPos::Start,
            At::End => PointPos::End,
            At::Centre => PointPos::Mid,
        };
        let geo = if r.curve >= 0 {
            let i = usize::try_from(r.curve).ok()?;
            (i < self.curves.len()).then_some(())?;
            i as i32
        } else if r.curve >= -2 {
            r.curve as i32
        } else {
            match *self.came.get(usize::try_from(-3 - r.curve).ok()?)? {
                Came::Linked { at, turned } => {
                    pos = match pos {
                        PointPos::Start if turned => PointPos::End,
                        PointPos::End if turned => PointPos::Start,
                        p => p,
                    };
                    -3 - at as i32
                }
                Came::Drawn(i) => i as i32,
                Came::Not => return None,
            }
        };
        Some(GeoRef {
            geo: GeoId(geo),
            pos,
        })
    }

    fn curve(&self, g: GeoId) -> Option<&Geometry> {
        if g.0 >= 0 {
            self.curves.get(g.0 as usize)
        } else if g.0 <= -3 {
            self.linked.get((-3 - g.0) as usize)
        } else {
            None
        }
        .map(|i| &i.geometry)
    }

    fn is_line(&self, g: GeoRef) -> bool {
        g.pos == PointPos::None
            && (g.geo.is_axis() || matches!(self.curve(g.geo), Some(Geometry::Line { .. })))
    }

    fn is_round(&self, g: GeoRef) -> bool {
        matches!(
            self.curve(g.geo),
            Some(Geometry::Circle { .. } | Geometry::Arc { .. })
        )
    }

    /// One of the file's relations as one of ours; none where there is none
    /// for it, or it takes something that is not here.
    fn one(&self, r: &Relation) -> Option<Constraint> {
        let refs = r
            .refs
            .iter()
            .map(|x| self.at(*x))
            .collect::<Option<Vec<_>>>()?;
        let edge = |g: GeoRef| GeoRef {
            geo: g.geo,
            pos: PointPos::None,
        };
        let end = |g: GeoRef, pos| GeoRef { geo: g.geo, pos };
        let mut first = *refs.first()?;
        let mut second = refs.get(1).copied();
        let mut third = refs.get(2).copied();
        let mut value = None;
        let kind = match r.kind {
            R::Coincident => match second {
                Some(s)
                    if first.pos == PointPos::Mid
                        && s.pos == PointPos::Mid
                        && self.is_round(first)
                        && self.is_round(s) =>
                {
                    (first, second) = (edge(first), Some(edge(s)));
                    K::Concentric
                }
                _ => K::Coincident,
            },
            R::Horizontal => K::Horizontal,
            R::Vertical => K::Vertical,
            R::Parallel => K::Parallel,
            R::Perpendicular => K::Perpendicular,
            R::Tangent => match second {
                Some(s) if third.is_none() && self.is_line(first) && self.is_line(s) => {
                    K::Collinear
                }
                _ => K::Tangent,
            },
            R::Equal => K::Equal,
            R::PointOn => K::PointOnCurve,
            R::Symmetric => match (second, third) {
                (Some(s), Some(m))
                    if s.geo == first.geo
                        && matches!(
                            (first.pos, s.pos),
                            (PointPos::Start, PointPos::End) | (PointPos::End, PointPos::Start)
                        )
                        && m.pos != PointPos::None
                        && self.is_line(edge(first)) =>
                {
                    (first, second, third) = (m, Some(edge(first)), None);
                    K::Midpoint
                }
                _ => K::Symmetric,
            },
            R::Internal => K::InternalAlignment,
            R::Fixed => {
                (first, second, third) = (edge(first), None, None);
                K::Fix
            }
            R::Distance => K::Distance,
            R::DistanceX | R::DistanceY => {
                // of a line whole: between its ends
                if second.is_none() && first.pos == PointPos::None {
                    second = Some(end(first, PointPos::End));
                    first = end(first, PointPos::Start);
                }
                if r.kind == R::DistanceX {
                    K::DistanceX
                } else {
                    K::DistanceY
                }
            }
            R::Radius => K::Radius,
            R::Diameter => K::Diameter,
            R::Angle => K::Angle,
            R::Refraction | R::Weight | R::Unknown(_) => return None,
        };
        if kind.is_dimensional() {
            let v = r.value?;
            value = Some(if kind == K::Angle { v.to_degrees() } else { v });
        }
        // where the file has a text nobody moved
        let unplaced = if matches!(kind, K::Radius | K::Diameter) {
            [10.0, 10.0]
        } else {
            [10.0, 0.0]
        };
        Some(Constraint {
            id: ConstraintId(0),
            kind,
            first,
            second,
            third,
            value,
            name: Some(r.name.clone()).filter(|n| !n.is_empty()),
            driving: r.driving,
            active: r.active,
            label: r
                .label
                .filter(|l| kind.is_dimensional() && *l != unplaced)
                .map(|[distance, position]| DimLabel { distance, position }),
            expression: None,
        })
    }
}

fn numbered(relations: &[Constraint]) -> Vec<Constraint> {
    relations
        .iter()
        .enumerate()
        .map(|(i, c)| Constraint {
            id: ConstraintId(i as u32),
            ..c.clone()
        })
        .collect()
}

/// `state` with as many of `relations` as leave its curves where they are,
/// solved: how many were left out.
fn hold(state: &mut SketchState, tags: &[u64], relations: Vec<Constraint>) -> usize {
    let drawn = state.geometry.clone();
    let all = relations.len();
    let solved = |state: &SketchState, with: &[Constraint]| {
        let mut s = state.clone();
        s.constraints = numbered(with);
        cad_gcs::solve_with(&mut Solver::new(), &mut s, Some(tags));
        s
    };
    let good = |s: &SketchState| {
        matches!(
            s.solve.status,
            SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
        ) && moved(&drawn, &s.geometry) <= PUT
    };
    let mut kept = relations;
    // what the solver names as wrong goes, a few rounds of it
    for _ in 0..8 {
        let s = solved(state, &kept);
        let named: std::collections::HashSet<u32> = s
            .solve
            .malformed
            .iter()
            .chain(&s.solve.conflicting)
            .chain(&s.solve.redundant)
            .map(|c| c.0)
            .collect();
        if named.is_empty() {
            if good(&s) {
                *state = s;
                return all - kept.len();
            }
            break;
        }
        let mut at = 0;
        kept.retain(|_| {
            at += 1;
            !named.contains(&(at - 1))
        });
    }
    // else those that are not met as drawn, found by halves: a set that moves
    // the drawing is split until what moves it is alone
    fn sort(
        group: &[Constraint],
        keep: &mut Vec<Constraint>,
        tries: &mut usize,
        ok: &dyn Fn(&[Constraint]) -> bool,
    ) {
        if group.is_empty() || *tries == 0 {
            return;
        }
        *tries -= 1;
        let mut with = keep.clone();
        with.extend_from_slice(group);
        if ok(&with) {
            *keep = with;
        } else if group.len() > 1 {
            let (a, b) = group.split_at(group.len() / 2);
            sort(a, keep, tries, ok);
            sort(b, keep, tries, ok);
        }
    }
    let mut keep = vec![];
    let ok = |with: &[Constraint]| good(&solved(state, with));
    sort(&kept, &mut keep, &mut 80, &ok);
    let s = solved(state, &keep);
    if good(&s) {
        *state = s;
        return all - keep.len();
    }
    state.constraints.clear();
    cad_gcs::solve_with(&mut Solver::new(), state, Some(tags));
    state.geometry = drawn;
    all
}

/// A curve of a shape as a sketch has it, on the plane `p`; none for one there
/// is no curve in a sketch for, or that is not on the plane.
fn traced(shape: &cad_occt::Shape, edge: u32, p: &Plane) -> Option<Geometry> {
    use cad_occt::geom::{Curve as C, CurveHandle};
    let curve = CurveHandle::of_edge(shape, edge).ok()?;
    let (mut first, mut last, ..) = curve.range().ok()?;
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    let flat = |q: [f64; 3]| {
        let v = [0, 1, 2].map(|i| q[i] - p.origin[i]);
        (dot(v, p.normal).abs() <= 1e-4).then(|| [dot(v, p.x_axis), dot(v, p.y_axis)])
    };
    let (start, end) = (
        flat(curve.value(first).ok()?)?,
        flat(curve.value(last).ok()?)?,
    );
    let mut basis = curve.describe().ok()?;
    if let C::Trimmed {
        basis: b,
        first: f,
        last: l,
    } = basis
    {
        (basis, first, last) = (*b, f, l);
    }
    let square = |z: [f64; 3]| {
        let along = dot(z, p.normal);
        (along.abs() > 1.0 - 1e-9).then_some(along > 0.0)
    };
    let way = |x: [f64; 3]| dot(x, p.y_axis).atan2(dot(x, p.x_axis));
    let whole = (last - first).abs() >= std::f64::consts::TAU - 1e-9;
    Some(match basis {
        C::Line { .. } => Geometry::Line { start, end },
        C::Circle { frame, radius } => {
            let center = flat(frame.origin)?;
            let up = square(frame.z)?;
            if whole {
                Geometry::Circle { center, radius }
            } else {
                let at = |q: [f64; 2]| (q[1] - center[1]).atan2(q[0] - center[0]);
                let (a, mut b) = if up {
                    (at(start), at(end))
                } else {
                    (at(end), at(start))
                };
                if b <= a {
                    b += std::f64::consts::TAU;
                }
                Geometry::Arc {
                    center,
                    radius,
                    start_angle: a,
                    end_angle: b,
                }
            }
        }
        C::Ellipse {
            frame,
            major,
            minor,
        } => {
            let center = flat(frame.origin)?;
            let up = square(frame.z)?;
            let angle = way(frame.x);
            if whole {
                Geometry::Ellipse {
                    center,
                    major_radius: major,
                    minor_radius: minor,
                    angle,
                }
            } else {
                let (a, b) = if up { (first, last) } else { (-last, -first) };
                Geometry::EllipticalArc {
                    center,
                    major_radius: major,
                    minor_radius: minor,
                    angle,
                    start_angle: a,
                    end_angle: b,
                }
            }
        }
        C::Bezier { poles, weights } => {
            let degree = u32::try_from(poles.len()).ok()?.checked_sub(1)?;
            Geometry::BSpline {
                poles: poles.into_iter().map(flat).collect::<Option<_>>()?,
                weights,
                knots: vec![0.0, 1.0],
                multiplicities: vec![degree + 1; 2],
                degree,
                periodic: false,
            }
        }
        C::BSpline {
            degree,
            poles,
            weights,
            knots,
            multiplicities,
            periodic,
        } => {
            let all = (knots.first()? - first).abs() < 1e-9 && (knots.last()? - last).abs() < 1e-9;
            if !all {
                return None;
            }
            Geometry::BSpline {
                poles: poles.into_iter().map(flat).collect::<Option<_>>()?,
                weights,
                knots,
                multiplicities,
                degree,
                periodic,
            }
        }
        _ => return None,
    })
}

/// A curve's two ends, where it has them.
fn ends(g: &Geometry) -> Option<[[f64; 2]; 2]> {
    let on = |c: &[f64; 2], r: f64, t: f64| [c[0] + r * t.cos(), c[1] + r * t.sin()];
    match g {
        Geometry::Line { start, end } => Some([*start, *end]),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => Some([
            on(center, *radius, *start_angle),
            on(center, *radius, *end_angle),
        ]),
        Geometry::BSpline {
            poles, periodic, ..
        } if !periodic => Some([*poles.first()?, *poles.last()?]),
        _ => None,
    }
}

impl Run<'_> {
    /// A sketch drawn over a flat shape of the file's (a drawing no sketch
    /// made, a copy of a face): its curves, their ends joined.
    pub(super) fn trace(
        &mut self,
        o: &Object,
        elements: &[String],
    ) -> Result<(ObjectId, Placement), Why> {
        let key = format!("{}\0{}", o.name, elements.join("\0"));
        if let Some(t) = self.traced.get(&key) {
            return t.clone();
        }
        let out = self.all_or_nothing(|run| run.trace_anew(o, elements));
        self.traced.insert(key, out.clone());
        out
    }

    fn trace_anew(
        &mut self,
        o: &Object,
        elements: &[String],
    ) -> Result<(ObjectId, Placement), Why> {
        let gone = || Why::reference(format!("{} {}", o.name, elements.join(" ")));
        let saved = self.saved(&o.name).ok_or_else(gone)?;
        let faces = elements
            .iter()
            .filter_map(|e| e.strip_prefix("Face")?.parse::<u32>().ok())
            .map(|f| saved.shape.sub_shape(cad_occt::Kind::Face, f))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| gone())?;
        let shape = match faces.as_slice() {
            [] => saved.shape.clone(),
            [one] => one.clone(),
            many => cad_occt::Shape::compound(many).map_err(|_| gone())?,
        };
        let edges = shape.describe().map_err(|_| gone())?;
        // a drawing of thousands of curves is no sketch to edit
        if edges.edges.is_empty() || edges.edges.len() > 2000 || edges.solids > 0 {
            return Err(Why::setting("a profile that is no flat drawing"));
        }
        let own = self.own(o);
        let points = shape.sample(3, 0).map_err(|_| gone())?;
        let place = [
            own,
            Placement::NONE,
            // the front and the right planes
            Placement {
                at: [0.0; 3],
                turn: [
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                    0.0,
                    std::f64::consts::FRAC_1_SQRT_2,
                ],
            },
            Placement {
                at: [0.0; 3],
                turn: [0.5, 0.5, 0.5, 0.5],
            },
        ]
        .into_iter()
        .find_map(|p| {
            // moved along its own normal to where the drawing is
            let n = p.turned([0.0, 0.0, 1.0]);
            let off = |q: &[f64; 3]| (0..3).map(|i| (q[i] - p.at[i]) * n[i]).sum::<f64>();
            let first = off(points.first()?);
            points
                .iter()
                .all(|q| (off(q) - first).abs() < 1e-5)
                .then(|| {
                    let by = if first.abs() < 1e-7 { 0.0 } else { first };
                    Placement {
                        at: [0, 1, 2].map(|i| p.at[i] + by * n[i]),
                        ..p
                    }
                })
        })
        .ok_or_else(|| Why::setting("a profile that is no flat drawing"))?;
        let want = plane_of(&place);
        let curves = (1..=edges.edges.len() as u32)
            .filter(|i| !edges.edges[*i as usize - 1].degenerated)
            .map(|i| traced(&shape, i, &want).filter(sound))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| Why::setting("a curve of a kind there is none of"))?;
        let mut joins = vec![];
        let at = |c: usize, k: usize| GeoRef {
            geo: GeoId(c as i32),
            pos: [PointPos::Start, PointPos::End][k],
        };
        let ends: Vec<(usize, usize, [f64; 2])> = curves
            .iter()
            .enumerate()
            .filter_map(|(i, g)| Some((i, ends(g)?)))
            .flat_map(|(i, e)| [(i, 0, e[0]), (i, 1, e[1])])
            .collect();
        for (n, (i, k, p)) in ends.iter().enumerate() {
            let meets = |(j, _, q): &&(usize, usize, [f64; 2])| j != i && flat(*p, *q, 1e-6);
            if let Some((j, l, _)) = ends[n + 1..].iter().find(meets) {
                joins.push(Constraint {
                    kind: K::Coincident,
                    first: at(*i, *k),
                    second: Some(at(*j, *l)),
                    ..fixed(*i)
                });
            }
        }
        // a step's own face is no drawing the user named
        let label = self.label(o).filter(|_| elements.is_empty());
        let id = self.draw(&want, label.as_deref(), curves, joins)?;
        Ok((id, place))
    }

    /// A sketch where `want` is, of `curves`, with as many of `relations` as
    /// leave them where they are.
    pub(super) fn draw(
        &mut self,
        want: &Plane,
        label: Option<&str>,
        curves: Vec<Geometry>,
        relations: Vec<Constraint>,
    ) -> Result<ObjectId, Why> {
        let support = self.support_at(want);
        let (plane, on, on_plane) =
            crate::sketch_model::support(self.d, &support, None).map_err(Why::refused)?;
        let mut s = Sketch {
            on,
            on_plane,
            ..Sketch::new(plane, serde_json::to_value(&support).unwrap_or_default())
        };
        for (i, geometry) in curves.into_iter().enumerate() {
            s.state.geometry.push(GeometryItem {
                id: GeoId(i as i32),
                geometry,
                construction: false,
            });
            let t = s.mint();
            s.tags.push(t);
        }
        let tags = s.tags.clone();
        hold(&mut s.state, &tags, relations);
        let id = self.put(label, Feature::Sketch(s));
        crate::sketch_model::rebase(&mut self.d.model);
        self.build(id)?;
        Ok(id)
    }

    /// A sketch where `want` is, on `support`: a circle `wide` across about each
    /// of the `links` of sketch `from`, which are at `at`; all as large as the
    /// first, which has the one dimension.
    pub(super) fn rings(
        &mut self,
        want: &Plane,
        support: ps::SketchSupport,
        from: &cad_core::ids::ObjectName,
        links: &[String],
        at: &[(usize, [f64; 2])],
        wide: f64,
    ) -> Result<ObjectId, Why> {
        let (plane, on, on_plane) =
            crate::sketch_model::support(self.d, &support, None).map_err(Why::refused)?;
        if !same_plane(&plane, want) {
            return Err(Why::reference("the plane of the holes"));
        }
        let mut s = Sketch {
            on,
            on_plane,
            ..Sketch::new(plane, serde_json::to_value(&support).unwrap_or_default())
        };
        for (i, (_, centre)) in at.iter().enumerate() {
            s.state.geometry.push(GeometryItem {
                id: GeoId(i as i32),
                geometry: Geometry::Circle {
                    center: *centre,
                    radius: wide / 2.0,
                },
                construction: false,
            });
            let t = s.mint();
            s.tags.push(t);
        }
        let id = self.put(None, Feature::Sketch(s.clone()));
        crate::sketch_model::rebase(&mut self.d.model);
        let _ = self.d.rebuild_upto(&self.cancel, id);
        let ops = links
            .iter()
            .map(|e| SketchOp::AddExternal {
                object: from.clone(),
                element: cad_core::ids::ElementName(e.clone()),
            })
            .collect();
        crate::sketch_model::apply_ops(self.d, id, &mut s, ops, &Default::default())
            .map_err(Why::refused)?;
        if s.state.external.len() != at.len() {
            return Err(Why::reference("the places of the holes"));
        }
        let whole = |curve: usize| GeoRef {
            geo: GeoId(curve as i32),
            pos: PointPos::None,
        };
        let mut relations = vec![Constraint {
            kind: K::Diameter,
            value: Some(wide),
            ..fixed(0)
        }];
        for i in 0..at.len() {
            let there = GeoId(-3 - i as i32);
            let point = matches!(s.state.external[i].geometry, Geometry::Point { .. });
            relations.push(if point {
                Constraint {
                    kind: K::Coincident,
                    first: GeoRef {
                        pos: PointPos::Mid,
                        ..whole(i)
                    },
                    second: Some(GeoRef {
                        geo: there,
                        pos: PointPos::Start,
                    }),
                    ..fixed(i)
                }
            } else {
                Constraint {
                    kind: K::Concentric,
                    second: Some(GeoRef {
                        geo: there,
                        pos: PointPos::None,
                    }),
                    ..fixed(i)
                }
            });
            if i > 0 {
                relations.push(Constraint {
                    kind: K::Equal,
                    second: Some(whole(0)),
                    ..fixed(i)
                });
            }
        }
        let tags = s.tags.clone();
        hold(&mut s.state, &tags, relations);
        self.d
            .model
            .set(id, |x| x.data = Feature::Sketch(s))
            .map_err(|e| Why::not_built(e.text()))?;
        crate::sketch_model::rebase(&mut self.d.model);
        self.build(id)?;
        Ok(id)
    }

    /// Sketch `o` made, once: its object here.
    pub(super) fn sketch(&mut self, o: &Object) -> Result<ObjectId, Why> {
        if let Some(id) = self.sketches.get(&o.name) {
            return id.clone();
        }
        let made = self.all_or_nothing(|run| run.sketch_anew(o));
        self.sketches.insert(o.name.clone(), made.clone());
        made
    }

    fn sketch_anew(&mut self, o: &Object) -> Result<ObjectId, Why> {
        let curves: &[Curve] = o.curves("Geometry");
        let drawn = curves
            .iter()
            .enumerate()
            .map(|(i, c)| {
                Some(GeometryItem {
                    id: GeoId(i as i32),
                    geometry: geometry(&c.shape)?,
                    construction: c.construction,
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| Why::setting("a curve of a kind there is none of"))?;
        let support = self.support(o);
        let (plane, on, on_plane) =
            crate::sketch_model::support(self.d, &support, None).map_err(Why::refused)?;
        let mut s = Sketch {
            on,
            on_plane,
            ..Sketch::new(plane, serde_json::to_value(&support).unwrap_or_default())
        };
        s.state.geometry = drawn;
        for _ in 0..s.state.geometry.len() {
            let t = s.mint();
            s.tags.push(t);
        }
        let label = self.label(o);
        let visible = self.shows(o);
        let id = self.put(label.as_deref(), Feature::Sketch(s.clone()));
        self.d.model.set(id, |x| x.visible = visible).ok();
        crate::sketch_model::rebase(&mut self.d.model);
        // on the bodies as they are here, which its links are read on
        let _ = self.d.rebuild_upto(&self.cancel, id);
        let came = self.externals(o, id, &mut s);
        let relations = o.relations("Constraints");
        let relating = Relating {
            curves: &s.state.geometry[..curves.len()],
            came: &came,
            linked: &s.state.external,
        };
        let read: Vec<(usize, Constraint)> = relations
            .iter()
            .enumerate()
            .filter_map(|(i, r)| Some((i, relating.one(r)?)))
            .collect();
        let lost = relations.len() - read.len();
        // those that follow the numbers the file names
        let mut ours = vec![];
        for (i, mut c) in read {
            if c.kind.is_dimensional()
                && let Some(v) = c.value
            {
                c.expression = self.followed(o, i, v);
            }
            ours.push(c);
        }
        for c in &came {
            if let Came::Drawn(i) = c {
                ours.push(fixed(*i));
            }
        }
        for (i, c) in curves.iter().enumerate() {
            let held = |c: &Constraint| c.kind == K::Fix && c.first.geo.0 == i as i32;
            if c.blocked && !ours.iter().any(held) {
                ours.push(fixed(i));
            }
        }
        let tags = s.tags.clone();
        let out = lost + hold(&mut s.state, &tags, ours);
        self.left_out += out;
        self.relations += relations.len();
        if let Some(Feature::Sketch(before)) = self.d.model.doc.get(id).map(|x| &x.data) {
            // what the rebase set of it since
            s.on = before.on.clone();
        }
        self.d
            .model
            .set(id, |x| {
                crate::sketches::bind_dimensions(x, &s.state);
                x.data = Feature::Sketch(s);
            })
            .map_err(|e| Why::not_built(e.text()))?;
        crate::sketch_model::rebase(&mut self.d.model);
        self.build(id)?;
        Ok(id)
    }

    /// What the sketch takes from the model, linked again where the same
    /// element is found and comes in where the file has it.
    fn externals(&mut self, o: &Object, id: ObjectId, s: &mut Sketch) -> Vec<Came> {
        let kept: Vec<Geometry> = o
            .curves("ExternalGeo")
            .iter()
            .skip(2)
            .filter_map(|c| geometry(&c.shape))
            .collect();
        let mut out = vec![];
        let links = o.links("ExternalGeometry");
        let each = links.iter().flat_map(|l| {
            let one = |e: &String| Link {
                elements: vec![e.clone()],
                ..l.clone()
            };
            l.elements.iter().map(one).collect::<Vec<_>>()
        });
        for link in each {
            let was = s.state.external.len();
            let before = s.clone();
            let linked = self.pick(&link).and_then(|p| {
                let op = SketchOp::AddExternal {
                    object: p.object,
                    element: p.element,
                };
                crate::sketch_model::apply_ops(self.d, id, s, vec![op], &Default::default())
                    .map_err(Why::refused)
            });
            let one = linked.is_ok() && s.state.external.len() == was + 1;
            let came = match kept.get(out.len()) {
                Some(theirs) => match s.state.external.get(was).filter(|_| one) {
                    Some(ours) => same_curve(&ours.geometry, theirs)
                        .map(|turned| Came::Linked { at: was, turned }),
                    None => None,
                },
                None => one.then_some(Came::Linked {
                    at: was,
                    turned: false,
                }),
            };
            out.push(came.unwrap_or_else(|| {
                *s = before;
                match kept.get(out.len()) {
                    Some(g) => {
                        let at = s.state.geometry.len();
                        s.state.geometry.push(GeometryItem {
                            id: GeoId(at as i32),
                            geometry: g.clone(),
                            construction: true,
                        });
                        let t = s.mint();
                        s.tags.push(t);
                        Came::Drawn(at)
                    }
                    None => Came::Not,
                }
            }));
        }
        out
    }

    /// What `o` is on: the face, the plane or the standard plane the file has
    /// it on, where that comes to the same place here; else a plane put where
    /// it is.
    pub(super) fn support(&mut self, o: &Object) -> ps::SketchSupport {
        let place = self.own(o);
        let want = plane_of(&place);
        let whole = |object| ps::SketchSupport::Face {
            object,
            element: cad_core::ids::ElementName(String::new()),
        };
        let supports = o.links("AttachmentSupport");
        let supports = if supports.is_empty() {
            o.links("Support")
        } else {
            supports
        };
        // MapMode 0 is not attached at all: it only stands where it was
        let attached = o.whole("MapMode").is_none_or(|m| m != 0);
        let support = supports.first().filter(|_| attached).cloned();
        if let Some(link) = &support
            && let Ok(pick) = self.pick(link)
        {
            let on = ps::SketchSupport::Face {
                object: pick.object.clone(),
                element: pick.element.clone(),
            };
            if let Ok((plane, ..)) = crate::sketch_model::support(self.d, &on, None) {
                if same_plane(&plane, &want) {
                    return on;
                }
                // off the face, square to it: a plane that far from it
                if let Some(at) = self.offset_plane(&plane, &want, pick) {
                    return whole(at);
                }
            }
        }
        self.support_at(&want)
    }

    /// What a drawing where `want` is goes on: a standard plane, a plane off
    /// one, or one put there.
    pub(super) fn support_at(&mut self, want: &Plane) -> ps::SketchSupport {
        let whole = |object| ps::SketchSupport::Face {
            object,
            element: cad_core::ids::ElementName(String::new()),
        };
        for which in [ps::BasePlane::Xy, ps::BasePlane::Xz, ps::BasePlane::Yz] {
            let plane = crate::sketches::base_plane(which);
            if same_plane(&plane, want) {
                return ps::SketchSupport::BasePlane { plane: which };
            }
            let pick = cad_protocol::methods::feature::PickRef::whole(standard(which));
            if let Some(at) = self.offset_plane(&plane, want, pick) {
                return whole(at);
            }
        }
        whole(self.fixed_plane(want))
    }

    /// Whether the file shows it.
    pub(super) fn shows(&self, o: &Object) -> bool {
        o.shown.unwrap_or(false)
    }

    /// Whether `o` is a sketch or a drawing with no thickness.
    pub(super) fn is_flat(o: &Object) -> bool {
        o.kind == Kind::Sketch
    }
}

fn fixed(curve: usize) -> Constraint {
    Constraint {
        id: ConstraintId(0),
        kind: K::Fix,
        first: GeoRef {
            geo: GeoId(curve as i32),
            pos: PointPos::None,
        },
        second: None,
        third: None,
        value: None,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    }
}
