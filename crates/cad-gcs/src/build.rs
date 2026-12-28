//! A sketch made into rows: each relation mapped to planegcs's equations as
//! FreeCAD's `Sketch::addConstraint` maps a Sketcher constraint
//! (`Sketch.cpp`), each row owned by its relation. A relation the mapping
//! refuses (geometry of the wrong kind, a point a curve does not have) is
//! malformed and adds nothing, as FreeCAD's `addConstraint` returning -1.
//!
//! What FreeCAD decides once, when it builds a constraint, is decided here
//! when the system is built, from the geometry as it is: which side of a
//! line a tangent circle or a dimensioned point keeps to, whether two
//! tangent circles touch inside or out, a tangency's way (its angle 0 or
//! π), a point's parameter on a B-spline (the nearest). A Fix is FreeCAD's
//! block: geometry only it holds is constant; geometry it holds along with
//! other relations keeps whatever freedom those leave it, held where it is
//! (`Sketch::analyseBlockedGeometry` and its post-analysis), and a Fix is
//! never blamed for a redundancy.

use crate::eqs::{self, Align, Eq, Rims, Scalar, Step};
use crate::geom::{Carried, Curve, CurveRef, Curves, Kind, Point, Spline, spline_closest};
use cad_protocol::sketch::{ConstraintKind, Geometry, PointPos};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// What a relation refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A curve of the sketch, by its place in [`Input::curves`].
    Curve(usize),
    /// The horizontal axis (`false`) or the vertical one.
    Axis(bool),
    /// Nothing that is there: the relation is malformed.
    Missing,
}

/// A point or curve a relation refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ref {
    pub target: Target,
    pub pos: PointPos,
}

/// How near two curves' ends that meet are (mm), solved ends being far nearer.
const MEETS: f64 = 1e-5;
/// How far from straight on two curves that meet smoothly run on (radians),
/// solved ones being far nearer.
const SMOOTH: f64 = 1e-3;

/// The curve `t` is, as drawn.
fn shape(input: &Input, t: Target) -> Option<&Geometry> {
    match t {
        Target::Curve(c) => input.curves.get(c).map(|c| &c.geometry),
        _ => None,
    }
}

/// The way the curve `g` leaves its start or its end, into itself, a unit
/// long. `None` for one whose ends it is not read from.
fn out_of(g: &Geometry, start: bool) -> Option<[f64; 2]> {
    let unit = |a: [f64; 2], b: [f64; 2]| {
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        (l > 0.0).then(|| [(b[0] - a[0]) / l, (b[1] - a[1]) / l])
    };
    match g {
        Geometry::Line { start: a, end: b } => {
            if start {
                unit(*a, *b)
            } else {
                unit(*b, *a)
            }
        }
        Geometry::Arc {
            start_angle,
            end_angle,
            ..
        } => Some(if start {
            [-start_angle.sin(), start_angle.cos()]
        } else {
            [end_angle.sin(), -end_angle.cos()]
        }),
        Geometry::BSpline { poles, .. } => {
            let from = if start { poles.first() } else { poles.last() }?;
            let next = |p: &&[f64; 2]| *p != from;
            unit(
                *from,
                *if start {
                    poles.iter().find(next)
                } else {
                    poles.iter().rev().find(next)
                }?,
            )
        }
        _ => None,
    }
}

/// A curve, as the solver takes it. `key` names it across edits (a stable
/// id; positions until the sketch model has ids).
#[derive(Clone, Debug, PartialEq)]
pub struct CurveIn {
    pub key: u64,
    pub geometry: Geometry,
    /// An external: read, never moved.
    pub external: bool,
}

/// A relation, as the solver takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct RelationIn {
    pub key: u64,
    pub kind: ConstraintKind,
    pub first: Ref,
    pub second: Option<Ref>,
    pub third: Option<Ref>,
    /// mm, or degrees for an angle.
    pub value: Option<f64>,
    pub driving: bool,
    pub active: bool,
    /// The engine's own tie (a sketch entity's box point to its base point): rows first in the order of blame, so never blamed,
    /// and in no report.
    pub internal: bool,
    /// An offset's tie whose round has no radius left (`absorb`): its curve a dot, at the corner the curves either side of it
    /// meet at. Or the engine's own coincident that puts one at the end of
    /// the one curve beside it, which holds nothing of that curve.
    pub absorbed: bool,
}

/// A sketch, as the solver takes it: its curves (its own, then externals)
/// and its relations, each in its order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    pub curves: Vec<CurveIn>,
    pub relations: Vec<RelationIn>,
    /// Unknowns that are no curve's, each where it starts: a free sketch
    /// entity's scale, which its curves and points follow.
    pub scales: Vec<f64>,
    /// The curves and points that move with a sketch entity's base point.
    pub carried: Vec<CarriedIn>,
}

/// A curve that is no unknown of its own but moves with a point: one of a sketch entity's, with its base point.
#[derive(Clone, Debug, PartialEq)]
pub struct CarriedIn {
    /// Its place in [`Input::curves`], external there.
    pub curve: usize,
    /// The point it moves with, by its place there.
    pub base: usize,
    /// It as it is with that point at 0, 0, and where `scale` is some at
    /// scale 1.
    pub at: Geometry,
    /// Its scale, an unknown: its place in [`Input::scales`].
    pub scale: Option<usize>,
}

/// How a row takes part in the diagnosis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Role {
    /// The engine's own (an ellipse's or a B-spline's internal geometry):
    /// first in the order, never blamed.
    Internal,
    /// A user's relation.
    User,
    /// What a Fix holds: last in the order, a dependent one dropped
    /// silently.
    Hold,
}

#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub eq: Eq,
    /// The relation it comes from.
    pub rel: usize,
    pub role: Role,
}

/// The rows of a sketch, over its curves' parameters.
#[derive(Clone, Debug, Default)]
pub(crate) struct System {
    pub curves: Curves,
    /// Per parameter: a constant (an external's, geometry only a Fix holds).
    pub fixed: Vec<bool>,
    /// Per parameter: its curve (`usize::MAX` for a point's parameter on a
    /// B-spline, which no curve owns).
    pub owner: Vec<usize>,
    pub rows: Vec<Row>,
    /// Relations refused (indices).
    pub malformed: Vec<usize>,
    /// Curves a Fix holds.
    pub blocked: Vec<bool>,
    /// Each point's parameter on a B-spline, and the B-spline.
    pub on_spline: Vec<(usize, usize)>,
    /// Each of the input's scales' parameter ([`Input::scales`]).
    pub scales: Vec<usize>,
    /// Each curve that moves with another's point, the parameter that point
    /// starts at and its scale's ([`Input::carried`]), by the curve.
    pub follows: std::collections::BTreeMap<usize, (usize, Option<usize>)>,
    /// Parameters of a pattern's copies and steps, as
    /// long as `fixed` once there is one (else empty): a solve moves them
    /// before anything else, so a change to a pattern's spacing moves its
    /// copies and not its original (`solve::Problem`'s weights).
    pub copied: Vec<bool>,
    /// The relations that tie an offset to its curve, and a pattern's copy to
    /// its original, in order (`solve::Problem::follows`).
    pub offsets: Vec<usize>,
    pub patterns: Vec<usize>,
}

impl System {
    /// Whether parameter `p` is a constant: held, and following nothing that
    /// is not.
    pub fn constant(&self, p: usize) -> bool {
        self.fixed[p]
            && self
                .curves
                .carried(p)
                .is_none_or(|c| c.of().all(|q| self.fixed[q]))
    }
}

/// The parameters of a curve, in the arena's order; none for one the
/// solver cannot read (a number that is not one among them, a B-spline
/// whose knots do not fit its control points).
pub(crate) fn params_of(g: &Geometry) -> Option<(Kind, Vec<f64>)> {
    let read = read(g)?;
    // a number that is not one is no curve: never
    // solved, nor written back
    if read.1.iter().any(|v| !v.is_finite())
        || matches!(g, Geometry::BSpline { knots, .. } if knots.iter().any(|k| !k.is_finite()))
    {
        return None;
    }
    Some(read)
}

fn read(g: &Geometry) -> Option<(Kind, Vec<f64>)> {
    Some(match g {
        Geometry::Point { at } => (Kind::Point, vec![at[0], at[1]]),
        Geometry::Line { start, end } => (Kind::Line, vec![start[0], start[1], end[0], end[1]]),
        Geometry::Circle { center, radius } => (Kind::Circle, vec![center[0], center[1], *radius]),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => (
            Kind::Arc,
            vec![center[0], center[1], *radius, *start_angle, *end_angle],
        ),
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => {
            let f = focus(*center, *major_radius, *minor_radius, *angle);
            (
                Kind::Ellipse,
                vec![center[0], center[1], f[0], f[1], *minor_radius],
            )
        }
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        } => {
            let f = focus(*center, *major_radius, *minor_radius, *angle);
            (
                Kind::EllipticalArc,
                vec![
                    center[0],
                    center[1],
                    f[0],
                    f[1],
                    *minor_radius,
                    *start_angle,
                    *end_angle,
                ],
            )
        }
        Geometry::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
        } => {
            let n = poles.len();
            let degree = *degree as usize;
            if n < 2
                || degree == 0
                || knots.len() < 2
                || knots.len() != multiplicities.len()
                || (!weights.is_empty() && weights.len() != n)
                || weights.iter().any(|w| *w <= 0.0 || !w.is_finite())
            {
                return None;
            }
            let mults: Vec<usize> = multiplicities.iter().map(|m| *m as usize).collect();
            let total: usize = mults.iter().sum();
            let ok = if *periodic {
                total - mults[0] == n
            } else {
                total == n + degree + 1
            };
            if !ok {
                return None;
            }
            let mut v = Vec::with_capacity(3 * n);
            for p in poles {
                v.extend(p);
            }
            for i in 0..n {
                v.push(weights.get(i).copied().unwrap_or(1.0).ln());
            }
            (
                Kind::BSpline(Box::new(Spline::new(
                    n,
                    degree,
                    *periodic,
                    knots.clone(),
                    mults,
                ))),
                v,
            )
        }
    })
}

/// Whether a B-spline is rational: a weight other than 1 (the user
/// changed one; FreeCAD's tools draw every weight 1).
pub(crate) fn rational(g: &Geometry) -> bool {
    matches!(g, Geometry::BSpline { weights, .. } if weights.iter().any(|w| *w != 1.0))
}

/// Per curve: whether a relation holds its weights, so they are unknowns
/// it holds whatever they are: a control point's circle, whose radius is
/// its weight (`internal_alignment`, `pos` mid), or a B-spline's Equal to
/// another, weight for weight. A B-spline neither holds nor rational keeps
/// its weights where they are, not counted as freedoms (FreeCAD's
/// `Sketch::addBSpline` makes every weight an unknown, so a curve through
/// points never reads fully defined).
fn weights_held(input: &Input) -> Vec<bool> {
    let n = input.curves.len();
    let mut held = vec![false; n];
    let spline = |t: Target| match t {
        Target::Curve(c) if c < n => {
            matches!(input.curves[c].geometry, Geometry::BSpline { .. }).then_some(c)
        }
        _ => None,
    };
    for r in input.relations.iter().filter(|r| r.active) {
        let second = r.second.map(|x| x.target);
        match r.kind {
            ConstraintKind::InternalAlignment if r.first.pos == PointPos::Mid => {
                if let Some(c) = second.and_then(spline) {
                    held[c] = true;
                }
            }
            ConstraintKind::Equal => {
                if let (Some(a), Some(b)) = (spline(r.first.target), second.and_then(spline)) {
                    held[a] = true;
                    held[b] = true;
                }
            }
            _ => {}
        }
    }
    held
}

/// An ellipse's first focus, on its major axis (planegcs's parameter).
fn focus(c: [f64; 2], a: f64, b: f64, angle: f64) -> [f64; 2] {
    let d = (a * a - b * b).max(0.0).sqrt();
    [c[0] + d * angle.cos(), c[1] + d * angle.sin()]
}

/// Builds the rows of `input`.
pub(crate) fn build(input: &Input) -> System {
    let mut s = System::default();
    // geometry only a Fix holds is constant; geometry it holds with other
    // relations is held by rows (Sketch::analyseBlockedGeometry)
    let n = input.curves.len();
    let mut blocked = vec![false; n];
    let mut others = vec![false; n];
    // what holds a curve that moves with a point holds that point
    let mut moves: Vec<usize> = (0..n).collect();
    for c in &input.carried {
        moves[c.curve] = c.base;
    }
    for r in &input.relations {
        let refs = [Some(r.first), r.second, r.third];
        if r.kind == ConstraintKind::Fix {
            if r.active
                && let Target::Curve(c) = r.first.target
                && c < n
                && !input.curves[moves[c]].external
            {
                blocked[moves[c]] = true;
            }
        } else if r.driving {
            for t in refs.iter().flatten() {
                if let Target::Curve(c) = t.target
                    && c < n
                {
                    others[moves[c]] = true;
                }
            }
        }
    }
    let weighed = weights_held(input);
    for (i, c) in input.curves.iter().enumerate() {
        let at = s.curves.values.len();
        let (kind, values) = match params_of(&c.geometry) {
            Some(x) => x,
            // a curve the solver cannot read is held where it is: a point
            // where it starts, and relations on it are malformed
            None => (Kind::Point, vec![0.0, 0.0]),
        };
        let held = c.external || (blocked[i] && !others[i]);
        s.fixed.extend(std::iter::repeat_n(held, values.len()));
        // a plain B-spline's weights are no freedoms: held at 1 until the
        // user makes it rational or something holds them
        if let Kind::BSpline(spline) = &kind
            && !weighed[i]
            && !rational(&c.geometry)
        {
            let w = at + 2 * spline.poles;
            s.fixed[w..w + spline.poles].fill(true);
        }
        s.owner.extend(std::iter::repeat_n(i, values.len()));
        s.curves.curves.push(Curve {
            kind,
            at,
            len: values.len(),
        });
        s.curves.values.extend(values);
    }
    s.blocked = blocked.clone();
    // a free sketch entity's scale: no curve's, only what follows it reads it
    for &v in &input.scales {
        let p = s.curves.values.len();
        s.curves.values.push(v);
        s.fixed.push(false);
        s.owner.push(usize::MAX);
        s.scales.push(p);
    }
    for c in &input.carried {
        carry(&mut s, c);
    }
    s.curves.carry();
    let unreadable: Vec<bool> = input
        .curves
        .iter()
        .map(|c| params_of(&c.geometry).is_none())
        .collect();
    for (ri, rel) in input.relations.iter().enumerate() {
        if !rel.active || rel.kind == ConstraintKind::Fix {
            continue;
        }
        let refs = [Some(rel.first), rel.second, rel.third];
        let touches_unreadable = refs
            .iter()
            .flatten()
            .any(|r| matches!(r.target, Target::Curve(c) if c < n && unreadable[c]));
        // a datum that is not a number holds nothing
        let not_a_number = rel.driving && rel.value.is_some_and(|v| !v.is_finite());
        if touches_unreadable || not_a_number {
            s.malformed.push(ri);
            continue;
        }
        if !rel.driving {
            // a reference dimension measures, it holds nothing; one of a
            // kind or on geometry no dimension takes is malformed
            if rel.kind.is_dimensional()
                && crate::measure::measure(&s.curves, &normal_form(&s.curves, rel)).is_none()
            {
                s.malformed.push(ri);
            }
            continue;
        }
        let mut b = Builder {
            s: &mut s,
            rel: ri,
            rows: vec![],
            role: if rel.internal {
                Role::Internal
            } else {
                Role::User
            },
        };
        if b.relation(rel, input).is_some() && !b.rows.is_empty() {
            let rows = std::mem::take(&mut b.rows);
            s.rows.extend(rows);
        } else {
            s.malformed.push(ri);
        }
    }
    // what a Fix holds alongside other relations: every parameter, held
    // where it is, the last rows of all
    for (ri, rel) in input.relations.iter().enumerate() {
        if rel.kind != ConstraintKind::Fix || !rel.active {
            continue;
        }
        let on = match rel.first.target {
            Target::Curve(c) if c < n => Target::Curve(moves[c]),
            other => other,
        };
        match on {
            Target::Curve(c) if c < n && blocked[c] && others[c] && !input.curves[c].external => {
                let curve = &s.curves.curves[c];
                // the last first: of parameters the other relations tie
                // together, the last is held and the others follow, as
                // FreeCAD's Block picks (Sketch.cpp,
                // analyseBlockedConstraintDependentParameters)
                for p in (curve.at..curve.at + curve.len).rev() {
                    let value = s.curves.values[p];
                    s.rows.push(Row {
                        eq: Eq::Hold { param: p, value },
                        rel: ri,
                        role: Role::Hold,
                    });
                }
            }
            Target::Curve(c) if c < n => {}
            _ => s.malformed.push(ri),
        }
    }
    s.malformed.sort_unstable();
    s.malformed.dedup();
    s
}

/// Curve `c` made to follow its point ([`Carried`]): its places by the
/// point's x and y, its lengths by its scale; an angle or a weight is its
/// own, which neither changes.
fn carry(s: &mut System, c: &CarriedIn) {
    let (Some(curve), Some(base)) = (s.curves.curves.get(c.curve), s.curves.curves.get(c.base))
    else {
        return;
    };
    let Some((kind, values)) = params_of(&c.at) else {
        return;
    };
    // one the solver could not read is held as a point where it is
    if values.len() != curve.len || kind != curve.kind {
        return;
    }
    let (at, from) = (curve.at, base.at);
    let scale = c.scale.and_then(|k| s.scales.get(k).copied());
    // how many of its parameters are places, then which one is a length
    let (places, length) = match &kind {
        Kind::Point => (2, None),
        Kind::Line => (4, None),
        Kind::Circle | Kind::Arc => (2, Some(2)),
        Kind::Ellipse | Kind::EllipticalArc => (4, Some(4)),
        Kind::BSpline(b) => (2 * b.poles, None),
    };
    let count = s.curves.values.len();
    s.curves.carried.resize(count, None);
    for (i, &k) in values.iter().enumerate() {
        let from = (i < places).then_some(from + i % 2);
        if from.is_some() || length == Some(i) {
            s.curves.carried[at + i] = Some(Carried { from, k, scale });
        }
    }
    s.follows.insert(c.curve, (from, scale));
}

/// Whether a reference is a curve's edge (not one of its points; a point
/// referenced whole is neither, and malformed wherever it is).
fn is_edge(curves: &Curves, r: &Ref) -> bool {
    let point = match r.target {
        Target::Curve(c) => matches!(curves.curves.get(c).map(|k| &k.kind), Some(Kind::Point)),
        _ => false,
    };
    r.pos == PointPos::None && !point
}

/// The relation with its references in the order the protocol gives them
/// where another order reads the same: a point and
/// the curve it is on, or tangent or square to there, the point first; a
/// symmetry's two points first and the line they are about last. (A
/// distance keeps the order it is given in: an edge first is a rim's.)
pub(crate) fn normal_form(curves: &Curves, rel: &RelationIn) -> RelationIn {
    use ConstraintKind as K;
    let mut out = rel.clone();
    match (rel.kind, rel.second, rel.third) {
        (
            K::Perpendicular | K::Tangent | K::Curvature | K::Flow | K::PointOnCurve,
            Some(s),
            None,
        ) if is_edge(curves, &rel.first) && !is_edge(curves, &s) => {
            out.first = s;
            out.second = Some(rel.first);
        }
        (K::Symmetric, Some(b), Some(c)) => {
            let refs = [rel.first, b, c];
            let edges: Vec<usize> = (0..3).filter(|&i| is_edge(curves, &refs[i])).collect();
            if let [axis] = edges[..] {
                let mut pair = (0..3).filter(|&i| i != axis).map(|i| refs[i]);
                out.first = pair.next().unwrap_or(rel.first);
                out.second = pair.next();
                out.third = Some(refs[axis]);
            }
        }
        _ => {}
    }
    out
}

struct Builder<'a> {
    s: &'a mut System,
    rel: usize,
    rows: Vec<Row>,
    role: Role,
}

impl Builder<'_> {
    fn push(&mut self, eq: Eq) {
        self.rows.push(Row {
            eq,
            rel: self.rel,
            role: self.role,
        });
    }

    fn kind(&self, t: Target) -> Option<&Kind> {
        match t {
            Target::Curve(c) => self.s.curves.curves.get(c).map(|x| &x.kind),
            _ => None,
        }
    }

    fn curve(&self, t: Target) -> Option<usize> {
        match t {
            Target::Curve(c) if c < self.s.curves.curves.len() => Some(c),
            _ => None,
        }
    }

    /// A point of a curve, as FreeCAD's `getPointId` finds one.
    fn point(&self, r: Ref) -> Option<Point> {
        match r.target {
            Target::Axis(v) => match r.pos {
                PointPos::Start => Some(Point::Fixed([0.0, 0.0])),
                PointPos::End => Some(Point::Fixed(if v { [0.0, 1.0] } else { [1.0, 0.0] })),
                _ => None,
            },
            Target::Missing => None,
            Target::Curve(c) => {
                let curve = self.s.curves.curves.get(c)?;
                let at = curve.at;
                match (&curve.kind, r.pos) {
                    (_, PointPos::None) => None,
                    (Kind::Point, _) => Some(Point::Params(at)),
                    (Kind::Line, PointPos::Start) => Some(Point::Params(at)),
                    (Kind::Line, PointPos::End) => Some(Point::Params(at + 2)),
                    // the protocol's midpoint of a line (FreeCAD has none)
                    (Kind::Line, PointPos::Mid) => Some(Point::LineMid(c)),
                    (
                        Kind::Circle | Kind::Arc | Kind::Ellipse | Kind::EllipticalArc,
                        PointPos::Mid,
                    ) => Some(Point::Params(at)),
                    (Kind::Arc, PointPos::Start) => Some(Point::ArcEnd(c, false)),
                    (Kind::Arc, PointPos::End) => Some(Point::ArcEnd(c, true)),
                    (Kind::EllipticalArc, PointPos::Start) => Some(Point::EllipseEnd(c, false)),
                    (Kind::EllipticalArc, PointPos::End) => Some(Point::EllipseEnd(c, true)),
                    (Kind::BSpline(s), PointPos::Start) => Some(if s.clamped_start() {
                        Point::Params(at)
                    } else {
                        Point::SplineEnd(c, false)
                    }),
                    (Kind::BSpline(s), PointPos::End) => Some(if s.clamped_end() {
                        Point::Params(at + 2 * (s.poles - 1))
                    } else {
                        Point::SplineEnd(c, true)
                    }),
                    _ => None,
                }
            }
        }
    }

    /// A line (or an axis) as its two points.
    fn line(&self, t: Target) -> Option<(Point, Point)> {
        match t {
            Target::Axis(v) => Some((
                Point::Fixed([0.0, 0.0]),
                Point::Fixed(if v { [0.0, 1.0] } else { [1.0, 0.0] }),
            )),
            Target::Curve(c) => {
                let curve = self.s.curves.curves.get(c)?;
                matches!(curve.kind, Kind::Line)
                    .then_some((Point::Params(curve.at), Point::Params(curve.at + 2)))
            }
            Target::Missing => None,
        }
    }

    /// An ellipse's major axis by its centre and its focus. A projected
    /// ellipse's copy faces the way the model's does by Parallel of the two; no tool makes one.
    fn major(&self, t: Target) -> Option<(Point, Point)> {
        let c = self.curve(t)?;
        matches!(self.s.curves.kind(c), Kind::Ellipse | Kind::EllipticalArc).then(|| {
            let at = self.s.curves.at(c);
            (Point::Params(at), Point::Params(at + 2))
        })
    }

    fn line_ref(&self, t: Target) -> Option<CurveRef> {
        match t {
            Target::Axis(v) => Some(CurveRef::Axis(v)),
            Target::Curve(c) => matches!(self.kind(t)?, Kind::Line).then_some(CurveRef::Curve(c)),
            Target::Missing => None,
        }
    }

    /// A circle or arc: its centre and its radius parameter.
    fn round(&self, t: Target) -> Option<(usize, Point, Scalar)> {
        let c = self.curve(t)?;
        let curve = &self.s.curves.curves[c];
        curve
            .kind
            .is_round()
            .then_some((c, Point::Params(curve.at), Scalar::Param(curve.at + 2)))
    }

    fn elliptic(&self, t: Target) -> Option<usize> {
        let c = self.curve(t)?;
        self.s.curves.curves[c].kind.is_elliptic().then_some(c)
    }

    fn spline(&self, t: Target) -> Option<usize> {
        let c = self.curve(t)?;
        matches!(self.s.curves.curves[c].kind, Kind::BSpline(_)).then_some(c)
    }

    fn place(&self, p: Point) -> [f64; 2] {
        eqs::place(&self.s.curves, p)
    }

    /// A new parameter: a point's parameter on B-spline `c`.
    fn param(&mut self, c: usize, v: f64) -> usize {
        let p = self.s.curves.values.len();
        self.s.curves.values.push(v);
        self.s.fixed.push(false);
        self.s.owner.push(usize::MAX);
        self.s.on_spline.push((p, c));
        p
    }

    fn coincident(&mut self, a: Point, b: Point) {
        for axis in 0..2 {
            self.push(Eq::Equal {
                a: Scalar::coord(a, axis),
                b: Scalar::coord(b, axis),
                ratio: 1.0,
            });
        }
    }

    /// A relation's rows, or none where it is malformed. A relation of
    /// edges takes edges only, one of a point a point (FreeCAD's forms;
    /// a line's middle is the protocol's), so no
    /// reference's point is read as something it does not say.
    fn relation(&mut self, rel: &crate::build::RelationIn, input: &Input) -> Option<()> {
        use ConstraintKind as K;
        let rel = &normal_form(&self.s.curves, rel);
        let first = rel.first;
        let none = |r: &Ref| r.pos == PointPos::None;
        let value = rel.value;
        match rel.kind {
            K::Coincident => {
                let (a, b) = (self.point(first)?, self.point(rel.second?)?);
                self.coincident(a, b);
            }
            // Sketcher's concentric is its centres coincident: of two arcs,
            // circles or ellipses, each by its edge or its centre
            K::Concentric => {
                let second = rel.second?;
                if [first, second]
                    .iter()
                    .any(|r| !matches!(r.pos, PointPos::None | PointPos::Mid))
                {
                    return None;
                }
                let (_, a, _) = self.round_or_elliptic(first.target)?;
                let (_, b, _) = self.round_or_elliptic(second.target)?;
                self.coincident(a, b);
            }
            K::Horizontal | K::Vertical => {
                let axis = usize::from(rel.kind == K::Horizontal);
                let (a, b) = match rel.second {
                    None => {
                        if !none(&first) || !matches!(self.kind(first.target)?, Kind::Line) {
                            return None;
                        }
                        self.line(first.target)?
                    }
                    Some(s) => (self.point(first)?, self.point(s)?),
                };
                self.push(Eq::Equal {
                    a: Scalar::coord(a, axis),
                    b: Scalar::coord(b, axis),
                    ratio: 1.0,
                });
            }
            K::Parallel => {
                let second = rel.second?;
                if !none(&first) || !none(&second) {
                    return None;
                }
                let ((a1, a2), (b1, b2)) = match (self.line(first.target), self.line(second.target))
                {
                    (Some(a), Some(b)) => (a, b),
                    // two ellipses' major axes, a projection's hold
                    (None, None) => (self.major(first.target)?, self.major(second.target)?),
                    _ => return None,
                };
                let angle = self.nearer(a1, a2, b1, b2, [0.0, PI]);
                self.push(Eq::L2LAngle {
                    a1,
                    a2,
                    b1,
                    b2,
                    angle,
                });
            }
            K::Perpendicular => {
                let second = rel.second?;
                if none(&first) && none(&second) && rel.third.is_none() {
                    // two lines; a line and a circle or arc: its centre on
                    // the line
                    let (t1, t2) = if self.line(second.target).is_some() {
                        (first.target, second.target)
                    } else {
                        (second.target, first.target)
                    };
                    let (b1, b2) = self.line(t2)?;
                    if let Some((a1, a2)) = self.line(t1) {
                        let angle = self.nearer(a1, a2, b1, b2, [FRAC_PI_2, -FRAC_PI_2]);
                        self.push(Eq::L2LAngle {
                            a1,
                            a2,
                            b1,
                            b2,
                            angle,
                        });
                    } else {
                        let (_, centre, _) = self.round(t1)?;
                        self.push(Eq::PointOnLine {
                            p: centre,
                            l1: b1,
                            l2: b2,
                        });
                    }
                } else {
                    self.angle_at_point(rel, ConstraintKind::Perpendicular, None)?;
                }
            }
            K::Tangent => {
                let second = rel.second?;
                if none(&first) && none(&second) && rel.third.is_none() {
                    self.edge_tangent(first.target, second.target)?;
                } else if first.pos == PointPos::Start
                    && rel.third.is_none()
                    && let Some((c, k)) = self.knot_of(first.target, input)
                {
                    self.tangent_at_knot(first, second, c, k)?;
                } else {
                    self.angle_at_point(rel, ConstraintKind::Tangent, None)?;
                }
            }
            // Sketcher's tangent between two lines: the second's ends on
            // the first
            K::Collinear => {
                let second = rel.second?;
                if !none(&first) || !none(&second) {
                    return None;
                }
                let (l1, l2) = self.line(first.target)?;
                let (a, b) = self.line(second.target)?;
                self.line_ref(first.target)?;
                self.push(Eq::PointOnLine { p: a, l1, l2 });
                self.push(Eq::PointOnLine { p: b, l1, l2 });
            }
            K::Curvature => self.curvature(rel)?,
            K::Flow => self.flow(rel)?,
            // a 3D sketch's alone: on a plane, malformed
            K::OnPlane => return None,
            K::Equal => {
                let second = rel.second?;
                if !none(&first) || !none(&second) {
                    return None;
                }
                self.equal(first.target, second.target, input)?
            }
            // Sketcher's symmetric about the line's own ends
            K::Midpoint => {
                let p = self.point(first)?;
                let second = rel.second?;
                if !none(&second) {
                    return None;
                }
                let (l1, l2) = self.line(second.target)?;
                self.push(Eq::PointOnPerpBisector { p, l1, l2 });
                self.push(Eq::PointOnLine { p, l1, l2 });
            }
            K::Symmetric => {
                let (p1, p2) = (self.point(first)?, self.point(rel.second?)?);
                let third = rel.third?;
                if none(&third) {
                    let (l1, l2) = self.line(third.target)?;
                    // an arc's own ends about a line through its centre as
                    // drawn: the half across it is redundant once the centre
                    // is held there (Sketch.cpp leaves it out), but nothing
                    // may hold the centre there, and the arc then tips. So it is held as a Fix's rows are:
                    // where nothing else says it, and dropped without a word
                    // where something does.
                    if let (Point::ArcEnd(c1, _), Point::ArcEnd(c2, _)) = (p1, p2)
                        && c1 == c2
                    {
                        let centre = self.place(Point::Params(self.s.curves.at(c1)));
                        let (a, b) = (self.place(l1), self.place(l2));
                        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                        let len2 = dx * dx + dy * dy;
                        if len2 > 1e-14 {
                            let area = (centre[0] - a[0]) * dy - (centre[1] - a[1]) * dx;
                            if area.abs() / len2.sqrt() < 1e-7 {
                                self.push(Eq::MidpointOnLine {
                                    a1: p1,
                                    a2: p2,
                                    b1: l1,
                                    b2: l2,
                                });
                                let role = std::mem::replace(&mut self.role, Role::Hold);
                                self.push(Eq::Along {
                                    a1: p1,
                                    a2: p2,
                                    b1: l1,
                                    b2: l2,
                                });
                                self.role = role;
                                return Some(());
                            }
                        }
                    }
                    // planegcs's half across the axis is its Perpendicular of
                    // the points' join and the axis, scaled by their lengths
                    // as built: met by shrinking the axis too; here the points at one place along it.
                    self.push(Eq::Along {
                        a1: p1,
                        a2: p2,
                        b1: l1,
                        b2: l2,
                    });
                    self.push(Eq::MidpointOnLine {
                        a1: p1,
                        a2: p2,
                        b1: l1,
                        b2: l2,
                    });
                } else {
                    let p = self.point(third)?;
                    self.push(Eq::PointOnPerpBisector { p, l1: p1, l2: p2 });
                    self.push(Eq::PointOnLine { p, l1: p1, l2: p2 });
                }
            }
            K::PointOnCurve => {
                let p = self.point(first)?;
                let second = rel.second?;
                if !none(&second) {
                    return None;
                }
                let t = second.target;
                if let Some((l1, l2)) = self.line(t) {
                    self.push(Eq::PointOnLine { p, l1, l2 });
                } else if let Some((_, centre, r)) = self.round(t) {
                    self.push(Eq::P2PDistance {
                        p1: p,
                        p2: centre,
                        d: r,
                    });
                } else if let Some(e) = self.elliptic(t) {
                    self.push(Eq::PointOnEllipse { p, e });
                } else {
                    let c = self.spline(t)?;
                    let near = self.place(p);
                    let u0 = spline_closest(&self.s.curves, c, near);
                    let u = Scalar::Param(self.param(c, u0));
                    for axis in 0..2 {
                        self.push(Eq::PointOnSpline { p, axis, u, c });
                    }
                }
            }
            K::Distance => self.distance(rel, value?)?,
            K::DistanceX | K::DistanceY => {
                let axis = usize::from(rel.kind == K::DistanceY);
                let v = value?;
                match rel.second {
                    None if none(&first) => {
                        if !matches!(self.kind(first.target)?, Kind::Line) {
                            return None;
                        }
                        let (a, b) = self.line(first.target)?;
                        self.push(Eq::Difference {
                            a: Scalar::coord(a, axis),
                            b: Scalar::coord(b, axis),
                            d: v,
                        });
                    }
                    None => {
                        let p = self.point(first)?;
                        self.push(Eq::Equal {
                            a: Scalar::coord(p, axis),
                            b: Scalar::Fixed(v),
                            ratio: 1.0,
                        });
                    }
                    Some(s) if !none(&s) => {
                        let (a, b) = (self.point(first)?, self.point(s)?);
                        self.push(Eq::Difference {
                            a: Scalar::coord(a, axis),
                            b: Scalar::coord(b, axis),
                            d: v,
                        });
                    }
                    Some(_) => return None,
                }
            }
            // twice a point's distance from a centreline: the whole width
            // about it (`first` a point, `second` the centreline, an edge)
            K::Diameter if rel.second.is_some() => {
                let second = rel.second?;
                if none(&first) || !none(&second) {
                    return None;
                }
                self.line(second.target)?;
                self.distance(rel, value? / 2.0)?;
            }
            K::Radius | K::Diameter | K::Other => {
                if !none(&first) {
                    return None;
                }
                let (_, _, r) = self.round(first.target)?;
                let v = value?;
                if rel.kind == K::Other && rel.second.is_some() {
                    return None;
                }
                let ratio = if rel.kind == K::Diameter { 0.5 } else { 1.0 };
                self.push(Eq::Equal {
                    a: r,
                    b: Scalar::Fixed(v),
                    ratio,
                });
            }
            K::Angle => self.angle(rel, value?)?,
            K::InternalAlignment => {
                self.role = Role::Internal;
                self.internal(rel, input)?;
            }
            K::Pattern => self.pattern(rel, value?)?,
            K::Offset => self.offset(rel, input, value?)?,
            K::Fix => {}
        }
        Some(())
    }

    /// A pattern's copy held to its original: each of the
    /// copy's parameters the original's `k` steps on (a point's place
    /// moved or turned, an arc's angles turned with it), a size the same
    /// (a radius, a minor radius, a spline's weights where they are
    /// unknowns), an elliptical arc's angles (along its own axis) the
    /// same. Exactly as many rows as the copy has parameters, so it has
    /// no freedom of its own and adds nothing redundant.
    fn pattern(&mut self, rel: &RelationIn, k: f64) -> Option<()> {
        let (a, b) = (
            self.curve(rel.first.target)?,
            self.curve(rel.second?.target)?,
        );
        let third = rel.third?;
        let s = self.curve(third.target)?;
        if a == b || s == a || s == b || !k.is_finite() {
            return None;
        }
        let step = match self.s.curves.kind(s) {
            Kind::Line => {
                let (s1, s2) = self.line(third.target)?;
                Step::Line(s1, s2)
            }
            Kind::Arc => Step::Arc(s),
            _ => return None,
        };
        let kind = self.s.curves.kind(a).clone();
        let same = match (&kind, self.s.curves.kind(b)) {
            (Kind::BSpline(x), Kind::BSpline(y)) => {
                x.poles == y.poles && x.degree == y.degree && x.periodic == y.periodic
            }
            (x, y) => std::mem::discriminant(x) == std::mem::discriminant(y),
        };
        if !same {
            return None;
        }
        // the curve's parameters by what they are: points' (x, y), sizes,
        // angles (`geom`'s table)
        let (points, sizes, angles): (Vec<usize>, Vec<usize>, Vec<usize>) = match &kind {
            Kind::Point => (vec![0], vec![], vec![]),
            Kind::Line => (vec![0, 2], vec![], vec![]),
            Kind::Circle => (vec![0], vec![2], vec![]),
            Kind::Arc => (vec![0], vec![2], vec![3, 4]),
            Kind::Ellipse => (vec![0, 2], vec![4], vec![]),
            Kind::EllipticalArc => (vec![0, 2], vec![4], vec![5, 6]),
            Kind::BSpline(sp) => (
                (0..sp.poles).map(|i| 2 * i).collect(),
                (0..sp.poles).map(|i| 2 * sp.poles + i).collect(),
                vec![],
            ),
        };
        let (pa, pb) = (self.s.curves.at(a), self.s.curves.at(b));
        // the copy and the step move before the original
        self.s.patterns.push(self.rel);
        self.copied(b);
        self.copied(s);
        for off in points {
            for axis in 0..2 {
                self.push(Eq::Patterned {
                    from: Point::Params(pa + off),
                    to: Point::Params(pb + off),
                    step,
                    k,
                    axis,
                });
            }
        }
        for off in sizes {
            // a plain spline's weights, held on both, are no unknowns
            if self.s.constant(pa + off) && self.s.constant(pb + off) {
                continue;
            }
            self.push(Eq::Equal {
                a: Scalar::Param(pb + off),
                b: Scalar::Param(pa + off),
                ratio: 1.0,
            });
        }
        // an arc's angles turn with a turned copy; an elliptical arc's
        // are along its own axis, which turns with it
        let turn = match (step, &kind) {
            (Step::Arc(c), Kind::Arc) => Some((c, k)),
            _ => None,
        };
        for off in angles {
            self.push(Eq::PatternedAngle {
                from: Scalar::Param(pa + off),
                to: Scalar::Param(pb + off),
                turn,
            });
        }
        Some(())
    }

    /// An offset's tie: the curve `second` held `|d|` from
    /// the curve `first`, to the left of the way `first` runs where `d` is
    /// more than 0 (into an arc, a circle or an ellipse), to its right
    /// where less: as many rows as it has parameters the offset decides,
    /// or, `first` a curve's end, the round an outside corner takes
    /// (`offset_round`). The side is the relation's, not decided from
    /// where the curves are, so an offset follows a source moved past it
    /// (a model's edge). Each end of `second` stays abreast of `first`'s; one
    /// another relation puts somewhere (the coincident at a corner where
    /// offsets cross) is that relation's, so nothing is held twice
    /// ([`Self::lets_go`]).
    fn offset(&mut self, rel: &RelationIn, input: &Input, d: f64) -> Option<()> {
        let second = rel.second?;
        if second.pos != PointPos::None || !d.is_finite() || d.abs() < 1e-12 {
            return None;
        }
        // the offset moves before the curve it follows (a new distance moves
        // it, not its source, free as that may be)
        let off = self.curve(second.target)?;
        self.s.offsets.push(self.rel);
        if rel.first.pos != PointPos::None {
            self.copied(off);
            return self.offset_round(rel, d.abs());
        }
        let src = self.curve(rel.first.target)?;
        if src == off {
            return None;
        }
        self.copied(off);
        if rel.absorbed {
            return self.offset_dot(src, off);
        }
        let held_start = !self.lets_go(rel, second.target, PointPos::Start, input);
        let held_end = !self.lets_go(rel, second.target, PointPos::End, input);
        match (
            self.s.curves.kind(src).clone(),
            self.s.curves.kind(off).clone(),
        ) {
            (Kind::Line, Kind::Line) => {
                let (a1, a2) = self.line(rel.first.target)?;
                let (b1, b2) = self.line(second.target)?;
                let angle = self.nearer(a1, a2, b1, b2, [0.0, PI]);
                self.push(Eq::L2LAngle {
                    a1,
                    a2,
                    b1,
                    b2,
                    angle,
                });
                self.push(Eq::P2LDistance {
                    p: b1,
                    l1: a1,
                    l2: a2,
                    d: Scalar::Fixed(d.abs()),
                    ccw: d > 0.0,
                });
                // abreast: each end as far along the source as the source's
                // end it is by
                let (by_start, by_end) = if angle == 0.0 { (a1, a2) } else { (a2, a1) };
                for (held, end, by) in [(held_start, b1, by_start), (held_end, b2, by_end)] {
                    if held {
                        self.push(Eq::Along {
                            a1: by,
                            a2: end,
                            b1: a1,
                            b2: a2,
                        });
                    }
                }
            }
            (Kind::Arc | Kind::Circle, Kind::Arc | Kind::Circle) => {
                let (_, ca, ra) = self.round(rel.first.target)?;
                let (_, cb, rb) = self.round(second.target)?;
                self.coincident(ca, cb);
                // left of a counter-clockwise arc is into it
                self.push(Eq::Difference {
                    a: ra,
                    b: rb,
                    d: -d,
                });
                if let (Kind::Arc, Kind::Arc) = (self.s.curves.kind(src), self.s.curves.kind(off)) {
                    let (pa, pb) = (self.s.curves.at(src), self.s.curves.at(off));
                    for (held, k) in [(held_start, 3), (held_end, 4)] {
                        if held {
                            self.push(Eq::PatternedAngle {
                                from: Scalar::Param(pa + k),
                                to: Scalar::Param(pb + k),
                                turn: None,
                            });
                        }
                    }
                }
            }
            (Kind::BSpline(_), Kind::Arc) => return self.offset_knot_round(src, off, d.abs()),
            (Kind::BSpline(_) | Kind::Ellipse | Kind::EllipticalArc, Kind::BSpline(o)) => {
                if o.periodic || o.degree == 0 || o.flat.len() < o.poles + o.degree + 1 {
                    return None;
                }
                // its control points' Greville places, on the source's
                // parameter as on its own
                let p = o.degree;
                let sites: Vec<f64> = (0..o.poles)
                    .map(|i| o.flat[i + 1..=i + p].iter().sum::<f64>() / p as f64)
                    .collect();
                // an offset of a spline's piece ending at a sharp knot takes
                // the way into it there, not the way out (which a knot's
                // parameter reads: the span it starts)
                let into = match self.s.curves.kind(src) {
                    Kind::BSpline(sp) => {
                        let (a, b) = sp.domain();
                        Some((b, 1e-9 * (b - a)))
                    }
                    _ => None,
                };
                for (i, &t) in sites.iter().enumerate() {
                    let last = i + 1 == sites.len();
                    let cut = (i == 0 && !held_start) || (last && !held_end);
                    // a cut end: where it meets another offset, on its
                    // source's offset at a parameter of its own
                    let u = if cut {
                        Scalar::Param(self.param(src, t))
                    } else {
                        match into {
                            Some((b, nudge)) if last && t < b - nudge => Scalar::Fixed(t - nudge),
                            _ => Scalar::Fixed(t),
                        }
                    };
                    for axis in 0..2 {
                        self.push(Eq::OffsetPoint {
                            off,
                            at: t,
                            src,
                            u,
                            d,
                            axis,
                        });
                    }
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// Whether the offset `off` of the tie `rel` lets go of its end `pos`, for
    /// another relation to say where along its curve that is.
    ///
    /// Where `off` runs on into the next curve of the offset
    /// ([`Self::runs_on`]), only a relation that joins the two does. A size
    /// given from such an end moves the source, and what the user puts on it
    /// follows it: let go, the offset came apart there.
    /// Anywhere else (an open end, one trimmed) it goes where a relation puts
    /// it; a size square to the line puts it nowhere.
    fn lets_go(&self, rel: &RelationIn, off: Target, pos: PointPos, input: &Input) -> bool {
        use ConstraintKind as K;
        let refs = |r: &RelationIn| [Some(r.first), r.second, r.third].into_iter().flatten();
        let others = || {
            input
                .relations
                .iter()
                .enumerate()
                .filter(|(k, r)| *k != self.rel && r.active)
                .map(|(_, r)| r)
        };
        let naming: Vec<&RelationIn> = others()
            .filter(|r| {
                // (an absorbed round put at the end of the one curve beside it
                // goes where that end is)
                r.driving && !r.absorbed && refs(r).any(|x| x.target == off && x.pos == pos)
            })
            .collect();
        if naming.is_empty() {
            return false;
        }
        let Some(by) = self.source_end(rel, off, pos, input) else {
            return true;
        };
        // this offset's other curves, and the round about the source's corner
        let lead = |r: &RelationIn| r.third.map(|x| x.target);
        let ties: Vec<&RelationIn> = others()
            .filter(|r| {
                r.kind == K::Offset
                    && if r.first.pos == PointPos::None {
                        lead(r) == lead(rel)
                    } else {
                        r.first == by || r.third == Some(by)
                    }
            })
            .collect();
        let joins = |r: &RelationIn| {
            matches!(
                r.kind,
                K::Coincident | K::Tangent | K::Perpendicular | K::Curvature | K::Flow
            ) && refs(r).any(|x| {
                x.target != off
                    && x.pos != PointPos::None
                    && ties
                        .iter()
                        .any(|t| t.second.is_some_and(|s| s.target == x.target))
            })
        };
        naming.iter().any(|r| joins(r))
            || naming.iter().any(|r| !self.square(r, off, pos))
                && !self.runs_on(by, off, pos, input, &ties)
    }

    /// The end of the source of the tie `rel` that the end `pos` of its offset
    /// `off` is by: a line's offset may run the other way, any other curve's
    /// runs as it does.
    fn source_end(
        &self,
        rel: &RelationIn,
        off: Target,
        pos: PointPos,
        input: &Input,
    ) -> Option<Ref> {
        let ((s0, s1), (o0, o1)) = (
            shape(input, rel.first.target)?.ends()?,
            shape(input, off)?.ends()?,
        );
        let along = (s1[0] - s0[0]) * (o1[0] - o0[0]) + (s1[1] - s0[1]) * (o1[1] - o0[1]);
        let turned = self.line(off).is_some() && along < 0.0;
        Some(Ref {
            target: rel.first.target,
            pos: if (pos == PointPos::Start) != turned {
                PointPos::Start
            } else {
                PointPos::End
            },
        })
    }

    /// Whether the offset `off` runs on at its end `pos`, by its source's end
    /// `by`, into another curve of its offset, `ties` theirs, as drawn: the
    /// end is at that curve's, which is the round about the corner there, or
    /// offsets a curve the source meets there smoothly. One trimmed away from
    /// the next, or come apart from it, does not.
    fn runs_on(
        &self,
        by: Ref,
        off: Target,
        pos: PointPos,
        input: &Input,
        ties: &[&RelationIn],
    ) -> bool {
        let ends = |t: Target| shape(input, t).and_then(Geometry::ends);
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) <= MEETS;
        let at = |r: Ref| ends(r.target).map(|(a, b)| if r.pos == PointPos::Start { a } else { b });
        let (Some(here), Some(corner)) = (at(Ref { target: off, pos }), at(by)) else {
            return false;
        };
        let mut beside = ties
            .iter()
            .filter(|t| {
                t.second
                    .and_then(|s| ends(s.target))
                    .is_some_and(|(a, b)| near(a, here) || near(b, here))
            })
            .peekable();
        if beside.peek().is_none() {
            return false;
        }
        // a round about a corner: of two curves, or of one, a spline's knot
        let round = |t: &RelationIn| {
            t.first.pos != PointPos::None
                || t.first.target == by.target
                    && matches!(
                        t.second.and_then(|s| shape(input, s.target)),
                        Some(Geometry::Arc { .. })
                    )
        };
        if beside.any(|t| round(t)) {
            return true;
        }
        let mine = shape(input, by.target).and_then(|g| out_of(g, by.pos == PointPos::Start));
        ties.iter().any(|t| {
            let (Some(g), Some((a, b))) = (shape(input, t.first.target), ends(t.first.target))
            else {
                return false;
            };
            [(a, true), (b, false)].into_iter().any(|(p, start)| {
                // smoothly: one leaves the place the way the other comes to it
                near(p, corner)
                    && mine
                        .zip(out_of(g, start))
                        .is_none_or(|(u, v)| (u[0] + v[0]).hypot(u[1] + v[1]) <= SMOOTH)
            })
        })
    }

    /// Whether `r` says nothing of where along the line `off` its end `pos`
    /// is: a size measured square to the line, or the end put on a line that
    /// runs as it does.
    fn square(&self, r: &RelationIn, off: Target, pos: PointPos) -> bool {
        use ConstraintKind as K;
        let way = |t: Target| {
            let (a, b) = self.line(t)?;
            let (a, b) = (self.place(a), self.place(b));
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            (l > 0.0).then(|| [(b[0] - a[0]) / l, (b[1] - a[1]) / l])
        };
        let Some(w) = way(off) else {
            return false;
        };
        let moves = match r.kind {
            K::DistanceX | K::Vertical => w[0],
            K::DistanceY | K::Horizontal => w[1],
            K::Distance | K::PointOnCurve => {
                let is_end = |x: &Ref| x.target == off && x.pos == pos;
                let other = [Some(r.first), r.second]
                    .into_iter()
                    .flatten()
                    .find(|x| !is_end(x) && x.pos == PointPos::None);
                match other.and_then(|o| way(o.target)) {
                    Some(v) => w[0] * v[1] - w[1] * v[0],
                    None => return false,
                }
            }
            _ => return false,
        };
        moves.abs() <= 1e-6
    }

    /// An offset's round that the distance has used up (`absorb`): no radius, its ends still abreast of its source's, so an
    /// offset of this one has its angles; its centre is the corner's.
    fn offset_dot(&mut self, src: usize, off: usize) -> Option<()> {
        let (Kind::Arc, Kind::Arc) = (self.s.curves.kind(src), self.s.curves.kind(off)) else {
            return None;
        };
        let (pa, pb) = (self.s.curves.at(src), self.s.curves.at(off));
        self.push(Eq::Equal {
            a: Scalar::Param(pb + 2),
            b: Scalar::Fixed(0.0),
            ratio: 1.0,
        });
        for k in [3, 4] {
            self.push(Eq::PatternedAngle {
                from: Scalar::Param(pa + k),
                to: Scalar::Param(pb + k),
                turn: None,
            });
        }
        Some(())
    }

    /// An offset's round at a sharp knot of the B-spline `src` (cad-
    /// 6vzf): the arc `off` about the curve's point at the C0 knot nearest
    /// its centre as drawn, `d` round, its ends square to the curve's way
    /// into the knot and out of it, each by the one it is nearer squaring
    /// to as drawn.
    fn offset_knot_round(&mut self, src: usize, off: usize, d: f64) -> Option<()> {
        let Kind::BSpline(sp) = self.s.curves.kind(src).clone() else {
            return None;
        };
        let (_, centre, r) = self.round(Target::Curve(off))?;
        let now = self.place(centre);
        let u = {
            let c = &self.s.curves;
            let mut read = crate::geom::Plain(&c.values);
            let mut best: Option<(f64, f64)> = None;
            for k in 1..sp.knots.len().saturating_sub(1) {
                if sp.mults[k] < sp.degree {
                    continue;
                }
                let q = c.spline_point(src, sp.knots[k], &mut read);
                let far = (q[0] - now[0]).hypot(q[1] - now[1]);
                if best.is_none_or(|(f, _)| far < f) {
                    best = Some((far, sp.knots[k]));
                }
            }
            best?.1
        };
        for axis in 0..2 {
            self.push(Eq::PointOnSpline {
                p: centre,
                axis,
                u: Scalar::Fixed(u),
                c: src,
            });
        }
        self.push(Eq::Equal {
            a: r,
            b: Scalar::Fixed(d),
            ratio: 1.0,
        });
        let (a, b) = sp.domain();
        let into = u - 1e-9 * (b - a);
        let square = |end: bool, at: f64| Eq::SquareTo {
            arc: off,
            end,
            c: src,
            c_end: false,
            at: Some(at),
        };
        let miss = |eqs: &[Eq]| -> f64 {
            eqs.iter()
                .map(|e| eqs::value_of(e, &self.s.curves).abs())
                .sum()
        };
        let one = [square(false, into), square(true, u)];
        let other_way = [square(false, u), square(true, into)];
        let rows = if miss(&other_way) < miss(&one) {
            other_way
        } else {
            one
        };
        for row in rows {
            self.push(row);
        }
        Some(())
    }

    /// An offset's round: the arc `second` about `first`,
    /// a curve's end (a corner), `d` round, its ends square to that curve
    /// and to the curve `third` ends at there, each end by the curve it is
    /// nearer squaring to as drawn. The curves' offsets end abreast of the
    /// corner by their own ties, where the round's ends are.
    fn offset_round(&mut self, rel: &RelationIn, d: f64) -> Option<()> {
        let (arc, centre, r) = self.round(rel.second?.target)?;
        let other = rel.third?;
        if !matches!(self.s.curves.kind(arc), Kind::Arc) || other.pos == PointPos::None {
            return None;
        }
        let corner = self.point(rel.first)?;
        let (a, b) = (self.curve(rel.first.target)?, self.curve(other.target)?);
        if a == arc || b == arc {
            return None;
        }
        self.coincident(centre, corner);
        self.push(Eq::Equal {
            a: r,
            b: Scalar::Fixed(d),
            ratio: 1.0,
        });
        let (a_end, b_end) = (rel.first.pos == PointPos::End, other.pos == PointPos::End);
        let square = |end: bool, c: usize, c_end: bool| Eq::SquareTo {
            arc,
            end,
            c,
            c_end,
            at: None,
        };
        let miss = |eqs: &[Eq]| -> f64 {
            eqs.iter()
                .map(|e| eqs::value_of(e, &self.s.curves).abs())
                .sum()
        };
        let one = [square(false, a, a_end), square(true, b, b_end)];
        let other_way = [square(false, b, b_end), square(true, a, a_end)];
        let rows = if miss(&other_way) < miss(&one) {
            other_way
        } else {
            one
        };
        for row in rows {
            self.push(row);
        }
        Some(())
    }

    /// Curve `c`'s parameters moved before anything else in a solve
    /// (`System::copied`): a pattern's copy and its step, an offset's curve, so a new spacing or distance moves them and not the
    /// curve they follow, free as it may be.
    fn copied(&mut self, c: usize) {
        if self.s.copied.len() < self.s.fixed.len() {
            self.s.copied.resize(self.s.fixed.len(), false);
        }
        let (at, len) = (self.s.curves.at(c), self.s.curves.curves[c].len);
        self.s.copied[at..at + len].fill(true);
    }

    fn round_or_elliptic(&self, t: Target) -> Option<(usize, Point, ())> {
        let c = self.curve(t)?;
        let curve = &self.s.curves.curves[c];
        (curve.kind.is_round() || curve.kind.is_elliptic()).then_some((
            c,
            Point::Params(curve.at),
            (),
        ))
    }

    /// `Sketch::addTangentConstraint`: two edges.
    fn edge_tangent(&mut self, t1: Target, t2: Target) -> Option<()> {
        // a line first
        let (t1, t2) = if self.line_ref(t2).is_some() && self.line_ref(t1).is_none() {
            (t2, t1)
        } else {
            (t1, t2)
        };
        if let Some((l1, l2)) = self.line(t1) {
            if let Some((b1, b2)) = self.line(t2) {
                // two lines: collinear
                self.push(Eq::PointOnLine { p: b1, l1, l2 });
                self.push(Eq::PointOnLine { p: b2, l1, l2 });
                return Some(());
            }
            if let Some((_, centre, r)) = self.round(t2) {
                let ccw = self.side(centre, l1, l2) > 0.0;
                self.push(Eq::P2LDistance {
                    p: centre,
                    l1,
                    l2,
                    d: r,
                    ccw,
                });
                return Some(());
            }
            if let Some(e) = self.elliptic(t2) {
                self.push(Eq::EllipseTangentLine { l1, l2, e });
                return Some(());
            }
            return self.touching(t1, t2);
        }
        if self.round(t1).is_none() || self.round(t2).is_none() {
            return self.touching(t1, t2);
        }
        let (_, c1, r1) = self.round(t1)?;
        let (_, c2, r2) = self.round(t2)?;
        let (a, b) = (self.place(c1), self.place(c2));
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        let (rv1, rv2) = (self.scalar(r1), self.scalar(r2));
        self.push(Eq::TangentCircumf {
            c1,
            c2,
            r1,
            r2,
            internal: d < rv1 || d < rv2,
        });
        Some(())
    }

    /// Two curves tangent where no one equation says it (a B-spline or an
    /// ellipse with anything but a line): a place they touch, an unknown no
    /// curve owns, on both of them, the curves running the same way there.
    /// Where a B-spline is one, the place's parameter on it is an unknown
    /// too. Each row of the contact takes a freedom and each unknown gives
    /// one, so the relation takes one in all.
    fn touching(&mut self, t1: Target, t2: Target) -> Option<()> {
        // an axis touches as the line it is (a spline tangent
        // to an axis was malformed)
        let of = |b: &Self, t: Target| match t {
            Target::Axis(v) => Some(CurveRef::Axis(v)),
            _ => b.curve(t).map(CurveRef::Curve),
        };
        let (a, b) = (of(self, t1)?, of(self, t2)?);
        let seeds = match (a, b) {
            (CurveRef::Curve(a), CurveRef::Curve(b)) => eqs::contact_seeds(&self.s.curves, a, b),
            (CurveRef::Axis(v), CurveRef::Curve(c)) | (CurveRef::Curve(c), CurveRef::Axis(v)) => {
                eqs::axis_contact_seeds(&self.s.curves, v, c)
            }
            _ => return None,
        };
        let near = *seeds.first()?;
        let q = self.unowned_point(near);
        let mut rows = vec![];
        let (spline1, spline2) = (self.spline(t1), self.spline(t2));
        let mut held = |b: &mut Self, t: Target, spline: Option<usize>| -> Option<Option<Scalar>> {
            match spline {
                Some(c) => {
                    let seed = spline_closest(&b.s.curves, c, near);
                    let u = Scalar::Param(b.param(c, seed));
                    for axis in 0..2 {
                        rows.push(Eq::PointOnSpline { p: q, axis, u, c });
                    }
                    Some(Some(u))
                }
                None => b.on_curve_rows(q, t, &mut rows).then_some(None),
            }
        };
        let u1 = held(self, t1, spline1)?;
        let u2 = held(self, t2, spline2)?;
        let main = Eq::Angle {
            c1: a,
            c2: b,
            p1: q,
            p2: q,
            u1,
            u2,
            end1: None,
            end2: None,
            angle: 0.0,
        };
        let before = self.rows.len();
        self.lock_angle(main, rows, ConstraintKind::Tangent, None)?;
        let Point::Params(at) = q else {
            return Some(());
        };
        // where they touch already, if they do, whatever looks likeliest: the
        // rows met there, a solve moves nothing
        let on_spline = |u: Option<Scalar>, c: Option<usize>| match (u, c) {
            (Some(Scalar::Param(p)), Some(c)) => Some((p, c)),
            _ => None,
        };
        let params: Vec<(usize, usize)> = [on_spline(u1, spline1), on_spline(u2, spline2)]
            .into_iter()
            .flatten()
            .collect();
        let mut own = vec![at, at + 1];
        own.extend(params.iter().map(|(p, _)| *p));
        // each place with the way they run there, the same way or against
        let place = |b: &mut Self, s: [f64; 2]| {
            b.s.curves.values[at] = s[0];
            b.s.curves.values[at + 1] = s[1];
            for &(p, c) in &params {
                b.s.curves.values[p] = spline_closest(&b.s.curves, c, s);
            }
            let last = b.rows.len() - 1;
            if let Eq::Angle { angle, .. } = &mut b.rows[last].eq {
                *angle = 0.0;
            }
            let off = eqs::value_of(&b.rows[last].eq, &b.s.curves);
            if let Eq::Angle { angle, .. } = &mut b.rows[last].eq {
                *angle = if off.abs() > FRAC_PI_2 { PI } else { 0.0 };
            }
        };
        for &seed in &seeds {
            place(self, seed);
            self.settle_contact(&own, before);
            // on the curves, not a B-spline's polynomial carried on past its end
            let on_it = params.iter().all(|&(p, c)| match self.s.curves.kind(c) {
                Kind::BSpline(s) if !s.periodic => {
                    let (lo, hi) = s.domain();
                    let u = self.s.curves.values[p];
                    let slack = 1e-7 * (hi - lo);
                    u >= lo - slack && u <= hi + slack
                }
                _ => true,
            });
            let met = on_it
                && self.rows[before..]
                    .iter()
                    .all(|r| eqs::value_of(&r.eq, &self.s.curves).abs() < 1e-7);
            if met {
                return Some(());
            }
        }
        // they do not touch yet: from the likeliest place, for the solve
        place(self, near);
        Some(())
    }

    /// The place two curves touch, from where it was looked for to where the
    /// rows from `from` on are met as far as it alone can meet them: on two
    /// curves already tangent, exactly, so solving them again moves nothing.
    /// Gauss-Newton over those few unknowns, by small steps.
    fn settle_contact(&mut self, own: &[usize], from: usize) {
        let rows: Vec<Eq> = self.rows[from..].iter().map(|r| r.eq.clone()).collect();
        let residuals = |curves: &Curves| -> Vec<f64> {
            rows.iter().map(|e| eqs::value_of(e, curves)).collect()
        };
        let cost = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>();
        let n = own.len();
        for _ in 0..16 {
            let r = residuals(&self.s.curves);
            let c0 = cost(&r);
            if c0.sqrt() < 1e-13 {
                return;
            }
            let mut j = vec![vec![0.0; n]; r.len()];
            for (k, &p) in own.iter().enumerate() {
                let was = self.s.curves.values[p];
                let h = 1e-7 * (1.0 + was.abs());
                self.s.curves.values[p] = was + h;
                let up = residuals(&self.s.curves);
                self.s.curves.values[p] = was;
                for (row, (a, b)) in j.iter_mut().zip(up.iter().zip(&r)) {
                    row[k] = (a - b) / h;
                }
            }
            // the normal equations, a little damped: the two curves' rows are
            // nearly one where they touch
            let mut a = vec![vec![0.0; n]; n];
            let mut b = vec![0.0; n];
            for (row, v) in j.iter().zip(&r) {
                for x in 0..n {
                    b[x] -= row[x] * v;
                    for y in 0..n {
                        a[x][y] += row[x] * row[y];
                    }
                }
            }
            for (x, line) in a.iter_mut().enumerate() {
                line[x] += 1e-12 * (1.0 + line[x]);
            }
            let Some(d) = crate::relate::solve_dense(&mut a, &mut b) else {
                return;
            };
            let was: Vec<f64> = own.iter().map(|&p| self.s.curves.values[p]).collect();
            for (&p, step) in own.iter().zip(&d) {
                self.s.curves.values[p] += step;
            }
            // not lower, or not a number: the step is undone
            if cost(&residuals(&self.s.curves)).partial_cmp(&c0) != Some(std::cmp::Ordering::Less) {
                for (&p, v) in own.iter().zip(&was) {
                    self.s.curves.values[p] = *v;
                }
                return;
            }
        }
    }

    /// A point that is no curve's: two parameters only the rows that read
    /// it hold.
    fn unowned_point(&mut self, at: [f64; 2]) -> Point {
        let p = self.s.curves.values.len();
        for v in at {
            self.s.curves.values.push(v);
            self.s.fixed.push(false);
            self.s.owner.push(usize::MAX);
        }
        Point::Params(p)
    }

    fn scalar(&self, s: Scalar) -> f64 {
        match s {
            Scalar::Param(p) => self.s.curves.values[p],
            Scalar::Fixed(v) => v,
            Scalar::Coord(p, axis) => self.place(p)[axis],
        }
    }

    /// The signed distance of `p` from the line (planegcs's
    /// `signedDistanceToLine`): above 0 to its left.
    fn side(&self, p: Point, l1: Point, l2: Point) -> f64 {
        let (q, a, b) = (self.place(p), self.place(l1), self.place(l2));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len < 1e-7 {
            return 0.0;
        }
        (dx * (q[1] - a[1]) - dy * (q[0] - a[0])) / len
    }

    /// Of the two angles a relation of two lines can hold them at (0 or π
    /// for Parallel, ±π/2 for Perpendicular), the one they are nearer as
    /// drawn, the first of equals: planegcs's "decide" for an angle via a
    /// point, here for lines too, so the relation is the angle between
    /// them, met by turning.
    fn nearer(&self, a1: Point, a2: Point, b1: Point, b2: Point, angles: [f64; 2]) -> f64 {
        let now = eqs::angle_between(&self.s.curves, a1, a2, b1, b2);
        let off = |a: f64| (now - a + PI).rem_euclid(TAU) - PI;
        if off(angles[1]).abs() < off(angles[0]).abs() {
            angles[1]
        } else {
            angles[0]
        }
    }

    /// The curve a relation's end is of, for a normal: and which end of a
    /// B-spline it is.
    fn end_of(&self, r: Ref) -> (Option<CurveRef>, Option<bool>) {
        let c = match r.target {
            Target::Curve(c) => CurveRef::Curve(c),
            Target::Axis(v) => CurveRef::Axis(v),
            Target::Missing => return (None, None),
        };
        let end = match r.pos {
            PointPos::Start => Some(false),
            PointPos::End => Some(true),
            _ => None,
        };
        (Some(c), end)
    }

    /// `Sketch::addAngleAtPointConstraint` for a tangency or a
    /// perpendicularity at a point: end to end, end to curve, or via a
    /// third point. Gives back the angle it locked (0 or π for a tangency,
    /// ±π/2 for a perpendicularity): planegcs's "decide" (a value of 0),
    /// the way the geometry is nearer now.
    fn angle_at_point(
        &mut self,
        rel: &RelationIn,
        kind: ConstraintKind,
        lock: Option<f64>,
    ) -> Option<f64> {
        let first = rel.first;
        let second = rel.second?;
        let avp = rel.third.is_some();
        let e2c = second.pos == PointPos::None && first.pos != PointPos::None;
        let e2e = second.pos != PointPos::None && first.pos != PointPos::None;
        if !(avp || e2c || e2e) {
            return None;
        }
        for r in [first, second] {
            match self.kind(r.target) {
                Some(Kind::Point) => return None,
                None if !matches!(r.target, Target::Axis(_)) => return None,
                // a round or elliptic curve has no direction at its centre:
                // a tangency or a squareness there names nothing
                Some(k) if r.pos == PointPos::Mid && (k.is_round() || k.is_elliptic()) => {
                    return None;
                }
                _ => {}
            }
        }
        let (Some(c1), end1) = self.end_of(first) else {
            return None;
        };
        let (Some(c2), end2) = self.end_of(second) else {
            return None;
        };
        let spline1 = self.spline(first.target);
        let spline2 = self.spline(second.target);
        let mut rows: Vec<Eq> = vec![];
        let main = if avp {
            // via a point on both curves
            let third = rel.third?;
            let q = self.point(third)?;
            let near = self.place(q);
            // the point a B-spline's own end: the curve's
            // direction there is its end leg's, and the point is on it, so
            // nothing puts it there; the other curve's direction is where
            // the point is, a B-spline's at the parameter of its point
            // nearest (a foot, one row). The point is the other relations'
            // to put on the other curve: a spline's end held to a vertex
            // on it is tangent there with no row too many.
            let own_end = |r: &Ref| {
                (r.target == third.target && matches!(third.pos, PointPos::Start | PointPos::End))
                    .then_some(third.pos == PointPos::End)
            };
            let end_of_curve = own_end(&first)
                .map(|end| (c1, end, c2, spline2, spline1))
                .or_else(|| own_end(&second).map(|end| (c2, end, c1, spline1, spline2)));
            if let Some((own, end, other, other_spline, own_spline)) = end_of_curve {
                // a spline's direction is known at its ends only where
                // they are its end control points
                if let Some(s) = own_spline {
                    let Kind::BSpline(k) = self.s.curves.kind(s) else {
                        return None;
                    };
                    if !(k.clamped_start() && k.clamped_end()) {
                        return None;
                    }
                }
                // at the other B-spline's end, its end leg's direction: a
                // vertex there is on its curve only to the model's
                // tolerance, and a foot past the end would be held at it
                // and miss the point
                let (u, end2) = match other_spline {
                    None => (None, None),
                    Some(b) => {
                        let u0 = spline_closest(&self.s.curves, b, near);
                        let Kind::BSpline(kb) = self.s.curves.kind(b) else {
                            return None;
                        };
                        let (a0, a1) = kb.domain();
                        let slack = 1e-9 * (a1 - a0);
                        if !kb.periodic && kb.clamped_start() && u0 <= a0 + slack {
                            (None, Some(false))
                        } else if !kb.periodic && kb.clamped_end() && u0 >= a1 - slack {
                            (None, Some(true))
                        } else {
                            let u = Scalar::Param(self.param(b, u0));
                            rows.push(Eq::SplineFoot { p: q, u, c: b });
                            (Some(u), None)
                        }
                    }
                };
                let main = Eq::Angle {
                    c1: own,
                    c2: other,
                    p1: q,
                    p2: q,
                    u1: None,
                    u2: u,
                    end1: Some(end),
                    end2,
                    angle: 0.0,
                };
                return self.lock_angle(main, rows, kind, lock);
            }
            let mut on = |b: &mut Self, c: usize| -> Scalar {
                let u = Scalar::Param(b.param(c, spline_closest(&b.s.curves, c, near)));
                for axis in 0..2 {
                    rows.push(Eq::PointOnSpline { p: q, axis, u, c });
                }
                u
            };
            match (spline1, spline2) {
                (Some(a), Some(b)) => {
                    let ua = on(self, a);
                    let ub = on(self, b);
                    Eq::Angle {
                        c1,
                        c2,
                        p1: q,
                        p2: q,
                        u1: Some(ua),
                        u2: Some(ub),
                        end1: None,
                        end2: None,
                        angle: 0.0,
                    }
                }
                (Some(a), None) | (None, Some(a)) => {
                    let u = on(self, a);
                    let other = if spline1.is_some() { c2 } else { c1 };
                    Eq::Angle {
                        c1: CurveRef::Curve(a),
                        c2: other,
                        p1: q,
                        p2: q,
                        u1: Some(u),
                        u2: None,
                        end1: None,
                        end2: None,
                        angle: 0.0,
                    }
                }
                // the point is the other relations' to put on the curves
                (None, None) => Eq::Angle {
                    c1,
                    c2,
                    p1: q,
                    p2: q,
                    u1: None,
                    u2: None,
                    end1: None,
                    end2: None,
                    angle: 0.0,
                },
            }
        } else {
            let p = self.point(first)?;
            if e2e {
                let p2 = self.point(second)?;
                for axis in 0..2 {
                    rows.push(Eq::Equal {
                        a: Scalar::coord(p, axis),
                        b: Scalar::coord(p2, axis),
                        ratio: 1.0,
                    });
                }
                Eq::Angle {
                    c1,
                    c2,
                    p1: p,
                    p2: if spline1.is_some() && spline2.is_some() {
                        p2
                    } else {
                        p
                    },
                    u1: None,
                    u2: None,
                    end1,
                    end2,
                    angle: 0.0,
                }
            } else if let Some(c) = spline2 {
                // onto a B-spline's edge: the point on it at a parameter,
                // the normal there
                let near = self.place(p);
                let u = Scalar::Param(self.param(c, spline_closest(&self.s.curves, c, near)));
                for axis in 0..2 {
                    rows.push(Eq::PointOnSpline { p, axis, u, c });
                }
                Eq::Angle {
                    c1: c2,
                    c2: c1,
                    p1: p,
                    p2: p,
                    u1: Some(u),
                    u2: None,
                    end1: None,
                    end2: end1,
                    angle: 0.0,
                }
            } else {
                if !self.on_curve_rows(p, second.target, &mut rows) {
                    return None;
                }
                Eq::Angle {
                    c1,
                    c2,
                    p1: p,
                    p2: p,
                    u1: None,
                    u2: None,
                    end1,
                    end2: None,
                    angle: 0.0,
                }
            }
        };
        self.lock_angle(main, rows, kind, lock)
    }

    /// Pushes `rows` and the angle row `main` at the angle a tangency (0
    /// or π) or a squareness (±π/2) holds it at: `lock`, else the way the
    /// geometry is nearer now. Gives that angle back.
    fn lock_angle(
        &mut self,
        main: Eq,
        rows: Vec<Eq>,
        kind: ConstraintKind,
        lock: Option<f64>,
    ) -> Option<f64> {
        let desire = if kind == ConstraintKind::Tangent {
            0.0
        } else {
            std::f64::consts::FRAC_PI_2
        };
        let with = |a: f64| match &main {
            Eq::Angle {
                c1,
                c2,
                p1,
                p2,
                u1,
                u2,
                end1,
                end2,
                ..
            } => Eq::Angle {
                c1: *c1,
                c2: *c2,
                p1: *p1,
                p2: *p2,
                u1: *u1,
                u2: *u2,
                end1: *end1,
                end2: *end2,
                angle: a,
            },
            other => other.clone(),
        };
        let angle = lock.unwrap_or_else(|| {
            let err = eqs::value_of(&with(desire), &self.s.curves);
            if err.abs() > std::f64::consts::FRAC_PI_2 {
                desire + std::f64::consts::PI
            } else {
                desire
            }
        });
        for eq in rows {
            self.push(eq);
        }
        self.push(with(angle));
        Some(angle)
    }

    /// The B-spline and knot a point is held to as a knot (its
    /// `internal_alignment`, the knot by its order among the curve's).
    fn knot_of(&self, t: Target, input: &Input) -> Option<(usize, usize)> {
        if !matches!(self.kind(t)?, Kind::Point) {
            return None;
        }
        let rel = input.relations.iter().position(|r| {
            r.kind == ConstraintKind::InternalAlignment
                && r.active
                && r.first.target == t
                && r.first.pos != PointPos::Mid
        })?;
        let curve_t = input.relations[rel].second?.target;
        let c = self.spline(curve_t)?;
        let k = input.relations[..rel]
            .iter()
            .filter(|o| {
                o.kind == ConstraintKind::InternalAlignment
                    && o.active
                    && o.second.map(|s| s.target) == Some(curve_t)
                    && o.first.pos != PointPos::Mid
            })
            .count();
        Some((c, k))
    }

    /// A line tangent to a B-spline at a knot, by its edge or its end
    /// (`Sketch::addTangentLineAtBSplineKnotConstraint`, `...Endpoint...`):
    /// the knot on the line, or the line's end on the knot, and the line
    /// along the curve's slope there. Refused where the slope breaks at
    /// the knot, or at an end knot (FreeCAD's).
    fn tangent_at_knot(&mut self, knot: Ref, line: Ref, c: usize, k: usize) -> Option<()> {
        let Kind::BSpline(s) = self.s.curves.kind(c).clone() else {
            return None;
        };
        if k >= s.knots.len() || s.mults[k] >= s.degree {
            return None;
        }
        let l = self.line_ref(line.target)?;
        let (l1, l2) = self.line(line.target)?;
        let p = self.point(Ref {
            target: knot.target,
            pos: PointPos::Start,
        })?;
        match line.pos {
            PointPos::None => self.push(Eq::PointOnLine { p, l1, l2 }),
            PointPos::Start | PointPos::End => {
                let q = self.point(line)?;
                self.coincident(q, p);
            }
            PointPos::Mid => return None,
        }
        let (start, factors, slopes) = eqs::slope_factors(&self.s.curves, c, k)?;
        let scale = eqs::slope_scale(&self.s.curves, c, start, &slopes);
        self.push(Eq::SlopeAtKnot {
            c,
            l,
            start,
            factors,
            slopes,
            scale,
        });
        Some(())
    }

    /// The rows of a point on a curve that is not a B-spline, into `rows`;
    /// false where the curve takes no point.
    fn on_curve_rows(&self, p: Point, t: Target, rows: &mut Vec<Eq>) -> bool {
        if let Some((l1, l2)) = self.line(t) {
            rows.push(Eq::PointOnLine { p, l1, l2 });
        } else if let Some((_, centre, r)) = self.round(t) {
            rows.push(Eq::P2PDistance {
                p1: p,
                p2: centre,
                d: r,
            });
        } else if let Some(e) = self.elliptic(t) {
            rows.push(Eq::PointOnEllipse { p, e });
        } else {
            return false;
        }
        true
    }

    /// Equal Curvature (patch 0007's `addCurvatureConstraint`): an
    /// end-to-end tangency, the curves' curvatures equal where they meet;
    /// or an end on another curve's edge, tangent there and as bent as the
    /// curve is there. A line has no curvature, so it takes a B-spline, whose
    /// curvature can come to none.
    fn curvature(&mut self, rel: &RelationIn) -> Option<()> {
        let first = rel.first;
        let second = rel.second?;
        let end = |p: PointPos| matches!(p, PointPos::Start | PointPos::End);
        if !end(first.pos) {
            return None;
        }
        let c1 = self.curve(first.target)?;
        let c2 = self.curve(second.target)?;
        let k1 = self.s.curves.kind(c1).clone();
        let k2 = self.s.curves.kind(c2).clone();
        let is_spline = |k: &Kind| matches!(k, Kind::BSpline(_));
        // what bends at a place
        let takes = |k: &Kind, is_end: bool| match k {
            Kind::BSpline(s) => !is_end || !s.periodic,
            Kind::Arc | Kind::EllipticalArc | Kind::Line => true,
            Kind::Circle | Kind::Ellipse => !is_end,
            Kind::Point => false,
        };
        if !takes(&k1, true) || !takes(&k2, end(second.pos)) {
            return None;
        }
        if (matches!(k1, Kind::Line) && !is_spline(&k2))
            || (matches!(k2, Kind::Line) && !is_spline(&k1))
        {
            return None;
        }
        // two that always bend as they run (an arc, an ellipse) can only be
        // alike running the same way, however they are drawn
        let bends = |k: &Kind| k.is_round() || k.is_elliptic();
        let lock = (bends(&k1) && bends(&k2)).then_some(0.0);
        if end(second.pos) {
            // a B-spline's normal is known at its own ends only: it goes first
            let swap = !is_spline(&k1) && is_spline(&k2);
            let tangent = RelationIn {
                first: if swap { second } else { first },
                second: Some(if swap { first } else { second }),
                third: None,
                ..rel.clone()
            };
            let angle = self.angle_at_point(&tangent, ConstraintKind::Tangent, lock)?;
            self.push(Eq::EqualCurvature {
                c1,
                end1: first.pos == PointPos::End,
                c2,
                end2: second.pos == PointPos::End,
                same: angle.cos() >= 0.0,
            });
            return Some(());
        }
        if second.pos != PointPos::None {
            return None;
        }
        // on its edge: the tangency's own rows put the end on it, its
        // parameter there the one they made
        let tangent = RelationIn {
            third: None,
            ..rel.clone()
        };
        let before = self.rows.len();
        let angle = self.angle_at_point(&tangent, ConstraintKind::Tangent, lock)?;
        let p = self.point(first)?;
        let on = match &k2 {
            Kind::Line => eqs::Bend::Straight,
            Kind::Circle | Kind::Arc => eqs::Bend::Round(c2),
            Kind::Ellipse | Kind::EllipticalArc => eqs::Bend::Ellipse(c2, p),
            Kind::BSpline(_) => {
                let u = self.rows[before..].iter().find_map(|r| match &r.eq {
                    Eq::PointOnSpline { u, c, .. } if *c == c2 => Some(*u),
                    _ => None,
                })?;
                eqs::Bend::Spline(c2, u)
            }
            Kind::Point => return None,
        };
        self.push(Eq::CurvatureOn {
            c1,
            end1: first.pos == PointPos::End,
            on,
            same: angle.cos() >= 0.0,
        });
        Some(())
    }

    /// Flow on a plane (G3): Equal Curvature's rows,
    /// and one more, the two curves' curvatures changing alike along them
    /// where they meet. Only a B-spline can shape how fast it bends: between
    /// two curves of which neither is one, the row would say nothing (a line's
    /// and an arc's rate is none) and it is left out. Its scale is the
    /// spline's reach end to end now, squared.
    fn flow(&mut self, rel: &RelationIn) -> Option<()> {
        let before = self.rows.len();
        self.curvature(rel)?;
        let bent = self.rows[before..].iter().rev().find_map(|r| match &r.eq {
            Eq::EqualCurvature {
                c1, end1, c2, end2, ..
            } => Some((*c1, *end1, Some((*c2, *end2)), None)),
            Eq::CurvatureOn { c1, end1, on, .. } => Some((*c1, *end1, None, Some(*on))),
            _ => None,
        })?;
        let (c1, end1, other, on) = bent;
        let shapes = |c: usize| matches!(self.s.curves.kind(c), Kind::BSpline(_));
        let on_spline = matches!(on, Some(eqs::Bend::Spline(..)));
        if !shapes(c1) && !other.is_some_and(|(c2, _)| shapes(c2)) && !on_spline {
            return Some(());
        }
        let scale = {
            let reach = |c: usize| -> f64 {
                let Kind::BSpline(s) = self.s.curves.kind(c) else {
                    return 0.0;
                };
                let mut r = crate::geom::Plain(&self.s.curves.values);
                let (a, _) = self.s.curves.pole(c, 0, &mut r);
                let (b, _) = self.s.curves.pole(c, s.poles - 1, &mut r);
                (a[0] - b[0]).hypot(a[1] - b[1])
            };
            let l = reach(c1).max(other.map_or(0.0, |(c2, _)| reach(c2)));
            if l > 1e-6 { l * l } else { 1.0 }
        };
        self.push(match (other, on) {
            (Some((c2, end2)), _) => Eq::EqualRate {
                c1,
                end1,
                c2,
                end2,
                scale,
            },
            (None, Some(on)) => Eq::RateOn {
                c1,
                end1,
                on,
                scale,
            },
            (None, None) => return None,
        });
        Some(())
    }

    /// `Sketch::addEqualConstraint`.
    fn equal(&mut self, t1: Target, t2: Target, input: &Input) -> Option<()> {
        if let (Some((a1, a2)), Some((b1, b2))) = (self.line(t1), self.line(t2))
            && matches!(t1, Target::Curve(_))
            && matches!(t2, Target::Curve(_))
        {
            self.push(Eq::EqualLineLength { a1, a2, b1, b2 });
            return Some(());
        }
        if let (Some((_, _, r1)), Some((_, _, r2))) = (self.round(t1), self.round(t2)) {
            self.push(Eq::Equal {
                a: r1,
                b: r2,
                ratio: 1.0,
            });
            return Some(());
        }
        if let (Some(e1), Some(e2)) = (self.elliptic(t1), self.elliptic(t2)) {
            let b1 = Scalar::Param(self.s.curves.at(e1) + 4);
            let b2 = Scalar::Param(self.s.curves.at(e2) + 4);
            self.push(Eq::Equal {
                a: b1,
                b: b2,
                ratio: 1.0,
            });
            self.push(Eq::EqualMajor { e1, e2 });
            return Some(());
        }
        // a B-spline and an external one of one make: the same poles and
        // weights (the app's patch 0009)
        if let (Some(c1), Some(c2)) = (self.spline(t1), self.spline(t2)) {
            let (Kind::BSpline(s1), Kind::BSpline(s2)) = (
                self.s.curves.kind(c1).clone(),
                self.s.curves.kind(c2).clone(),
            ) else {
                return None;
            };
            if input.curves[c1].external == input.curves[c2].external {
                return None;
            }
            let alike = s1.degree == s2.degree
                && s1.periodic == s2.periodic
                && s1.poles == s2.poles
                && s1.mults == s2.mults
                && s1.knots.len() == s2.knots.len()
                && s1
                    .knots
                    .iter()
                    .zip(&s2.knots)
                    .all(|(a, b)| (a - b).abs() <= 1e-7);
            if !alike {
                return None;
            }
            let (at1, at2) = (self.s.curves.at(c1), self.s.curves.at(c2));
            for i in 0..s1.poles {
                self.coincident(Point::Params(at1 + 2 * i), Point::Params(at2 + 2 * i));
                self.push(Eq::Equal {
                    a: Scalar::Param(at1 + 2 * s1.poles + i),
                    b: Scalar::Param(at2 + 2 * s1.poles + i),
                    ratio: 1.0,
                });
            }
            return Some(());
        }
        None
    }

    /// `Sketch::addDistanceConstraint`'s four forms.
    fn distance(&mut self, rel: &RelationIn, v: f64) -> Option<()> {
        let first = rel.first;
        match rel.second {
            // a line's length or an arc's: by its edge; a point alone, or
            // an axis, measures nothing
            None => {
                if first.pos != PointPos::None {
                    return None;
                }
                let c = self.curve(first.target)?;
                match self.s.curves.kind(c) {
                    Kind::Line => {
                        let (a, b) = self.line(first.target)?;
                        self.push(Eq::P2PDistance {
                            p1: a,
                            p2: b,
                            d: Scalar::Fixed(v),
                        });
                    }
                    Kind::Arc => self.push(Eq::ArcLength { c, d: v }),
                    _ => return None,
                }
            }
            Some(s) if s.pos != PointPos::None => {
                let (a, b) = (self.point(first)?, self.point(s)?);
                self.push(Eq::P2PDistance {
                    p1: a,
                    p2: b,
                    d: Scalar::Fixed(v),
                });
            }
            Some(s) if first.pos == PointPos::None => {
                // a rim to a line or to another rim
                let (c, centre, r) = self.round(first.target)?;
                if let Some(l) = self.line_ref(s.target) {
                    let (l1, l2) = self.line(s.target)?;
                    let signed = self.side(centre, l1, l2);
                    let ccw = signed > 0.0;
                    let internal = signed.abs() < self.scalar(r);
                    self.push(Eq::C2LDistance {
                        c,
                        l,
                        d: v,
                        ccw,
                        internal,
                    });
                } else {
                    // apart or one inside the other as drawn, and kept
                    let (c2, centre2, r2) = self.round(s.target)?;
                    let (a, b) = (self.place(centre), self.place(centre2));
                    let l = (b[0] - a[0]).hypot(b[1] - a[1]);
                    let (v1, v2) = (self.scalar(r), self.scalar(r2));
                    let rims = if l >= v1 && l >= v2 {
                        Rims::Apart
                    } else {
                        Rims::Inside {
                            first_bigger: v1 >= v2,
                        }
                    };
                    self.push(Eq::C2CDistance {
                        c1: c,
                        c2,
                        d: v,
                        rims,
                    });
                }
            }
            Some(s) => {
                let p = self.point(first)?;
                if let Some((l1, l2)) = self.line(s.target) {
                    let ccw = self.side(p, l1, l2) > 0.0;
                    self.push(Eq::P2LDistance {
                        p,
                        l1,
                        l2,
                        d: Scalar::Fixed(v),
                        ccw,
                    });
                } else {
                    let (c, _, _) = self.round(s.target)?;
                    self.push(Eq::P2CDistance { p, c, d: v });
                }
            }
        }
        Some(())
    }

    /// `Sketch::addAngleConstraint`'s forms; the value in degrees.
    fn angle(&mut self, rel: &RelationIn, degrees: f64) -> Option<()> {
        let v = degrees.to_radians();
        let first = rel.first;
        if rel.third.is_some() {
            // an angle via a point: the curves' normals there
            let second = rel.second?;
            let (Some(c1), _) = self.end_of(first) else {
                return None;
            };
            let (Some(c2), _) = self.end_of(second) else {
                return None;
            };
            let q = self.point(rel.third?)?;
            if self.spline(first.target).is_some() || self.spline(second.target).is_some() {
                return None;
            }
            self.push(Eq::Angle {
                c1,
                c2,
                p1: q,
                p2: q,
                u1: None,
                u2: None,
                end1: None,
                end2: None,
                angle: v,
            });
            return Some(());
        }
        match rel.second {
            Some(s) if s.pos != PointPos::None => {
                // two lines, each from the end given
                let (a1, a2) = self.directed(first)?;
                let (b1, b2) = self.directed(s)?;
                self.push(Eq::L2LAngle {
                    a1,
                    a2,
                    b1,
                    b2,
                    angle: v,
                });
            }
            Some(s) => {
                let (a1, a2) = self.line(first.target)?;
                let (b1, b2) = self.line(s.target)?;
                self.push(Eq::L2LAngle {
                    a1,
                    a2,
                    b1,
                    b2,
                    angle: v,
                });
            }
            None => {
                // a line's or an arc's, by its edge (a point alone measures
                // nothing)
                if first.pos != PointPos::None {
                    return None;
                }
                if let Target::Axis(_) = first.target {
                    let (a, b) = self.line(first.target)?;
                    self.push(Eq::P2PAngle {
                        p1: a,
                        p2: b,
                        angle: v,
                        da: 0.0,
                    });
                    return Some(());
                }
                let c = self.curve(first.target)?;
                match self.s.curves.kind(c) {
                    Kind::Line => {
                        let (a, b) = self.line(first.target)?;
                        self.push(Eq::P2PAngle {
                            p1: a,
                            p2: b,
                            angle: v,
                            da: 0.0,
                        });
                    }
                    Kind::Arc => {
                        let centre = Point::Params(self.s.curves.at(c));
                        self.push(Eq::L2LAngle {
                            a1: centre,
                            a2: Point::ArcEnd(c, false),
                            b1: centre,
                            b2: Point::ArcEnd(c, true),
                            angle: v,
                        });
                    }
                    _ => return None,
                }
            }
        }
        Some(())
    }

    /// A line from the end `r` names (its start or its end).
    fn directed(&self, r: Ref) -> Option<(Point, Point)> {
        let (a, b) = self.line(r.target)?;
        if matches!(r.target, Target::Axis(_)) && r.pos == PointPos::End {
            return Some((b, a));
        }
        match r.pos {
            PointPos::Start => Some((a, b)),
            PointPos::End => Some((b, a)),
            _ => None,
        }
    }

    /// The engine's own geometry held to its curve: a B-spline's control
    /// point (a circle, `mid`) or knot (a point), which one by its order
    /// among the curve's; an ellipse's axes and foci.
    fn internal(&mut self, rel: &RelationIn, input: &Input) -> Option<()> {
        let first = rel.first;
        let curve_t = rel.second?.target;
        let curve = self.curve(curve_t)?;
        let this = self.rel;
        let order = input.relations[..this]
            .iter()
            .filter(|o| {
                o.kind == ConstraintKind::InternalAlignment
                    && o.active
                    && o.second.map(|s| s.target) == Some(curve_t)
            })
            .collect::<Vec<_>>();
        match self.s.curves.kind(curve).clone() {
            Kind::BSpline(s) => {
                if first.pos == PointPos::Mid {
                    let k = order
                        .iter()
                        .filter(|o| o.first.pos == PointPos::Mid)
                        .count();
                    if k >= s.poles {
                        return None;
                    }
                    let (_, centre, r) = self.round(first.target)?;
                    let at = self.s.curves.at(curve);
                    self.coincident(Point::Params(at + 2 * k), centre);
                    self.push(Eq::WeightRadius {
                        r,
                        c: curve,
                        pole: k,
                    });
                } else {
                    let k = order
                        .iter()
                        .filter(|o| o.first.pos != PointPos::Mid)
                        .count();
                    if !matches!(self.kind(first.target)?, Kind::Point) {
                        return None;
                    }
                    let p = self.point(Ref {
                        target: first.target,
                        pos: PointPos::Start,
                    })?;
                    let (start, factors) = eqs::knot_factors(&self.s.curves, curve, k)?;
                    if s.periodic && k == 0 {
                        // the knot point is the start and the end
                        self.coincident(p, Point::SplineEnd(curve, false));
                        self.coincident(p, Point::SplineEnd(curve, true));
                    }
                    for axis in 0..2 {
                        self.push(Eq::KnotPoint {
                            p,
                            axis,
                            c: curve,
                            start,
                            factors: factors.clone(),
                        });
                    }
                }
            }
            Kind::Ellipse | Kind::EllipticalArc => {
                let e = curve;
                let at = self.s.curves.at(e);
                match self.kind(first.target)? {
                    Kind::Line => {
                        let (p1, p2) = self.line(first.target)?;
                        // along the major axis or across it
                        let g = self.place(p1);
                        let h = self.place(p2);
                        let c = self.place(Point::Params(at));
                        let f = self.place(Point::Params(at + 2));
                        let (ux, uy) = {
                            let (dx, dy) = (f[0] - c[0], f[1] - c[1]);
                            let l = dx.hypot(dy);
                            if l > 0.0 {
                                (dx / l, dy / l)
                            } else {
                                (1.0, 0.0)
                            }
                        };
                        let (dx, dy) = (h[0] - g[0], h[1] - g[1]);
                        let along = (dx * ux + dy * uy).abs();
                        let across = (dx * uy - dy * ux).abs();
                        let major = along >= across;
                        self.diameter(e, p1, p2, major);
                    }
                    Kind::Point => {
                        let p = Point::Params(self.s.curves.at(self.curve(first.target)?));
                        let q = self.place(p);
                        let c = self.place(Point::Params(at));
                        let f = self.place(Point::Params(at + 2));
                        let side = (q[0] - c[0]) * (f[0] - c[0]) + (q[1] - c[1]) * (f[1] - c[1]);
                        if side >= 0.0 {
                            // focus 1: the focus parameters themselves
                            self.coincident(Point::Params(at + 2), p);
                        } else {
                            for axis in 0..2 {
                                self.push(Eq::Point2Ellipse {
                                    e,
                                    p,
                                    align: Align::Focus2,
                                    axis,
                                });
                            }
                        }
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// An ellipse's major or minor axis held to a line: each end to the
    /// axis end it is nearer, as planegcs assigns them.
    fn diameter(&mut self, e: usize, p1: Point, p2: Point, major: bool) {
        let mut r = crate::geom::Plain(&self.s.curves.values);
        let (c, f1, b) = self.s.curves.ellipse(e, &mut r);
        let (x1, x2) = (self.place(p1), self.place(p2));
        let cf = ((f1[0] - c[0]).powi(2) + (f1[1] - c[1]).powi(2)).sqrt();
        let closer = if major {
            let a = (b * b + cf * cf).sqrt();
            let (ux, uy) = if cf > 0.0 {
                ((f1[0] - c[0]) / cf, (f1[1] - c[1]) / cf)
            } else {
                (1.0, 0.0)
            };
            (x1[0] - c[0] - ux * a).powi(2) - (x2[0] - c[0] - ux * a).powi(2)
                + (x1[1] - c[1] - uy * a).powi(2)
                - (x2[1] - c[1] - uy * a).powi(2)
        } else {
            let (ux, uy) = if cf > 0.0 {
                ((f1[0] - c[0]) / cf, (f1[1] - c[1]) / cf)
            } else {
                (1.0, 0.0)
            };
            (x1[0] - c[0] + b * uy).powi(2) - (x2[0] - c[0] + b * uy).powi(2)
                + (-x1[1] + c[1] + b * ux).powi(2)
                - (-x2[1] + c[1] + b * ux).powi(2)
        };
        let (pos, neg) = if closer > 0.0 { (p2, p1) } else { (p1, p2) };
        let (pa, na) = if major {
            (Align::PositiveMajor, Align::NegativeMajor)
        } else {
            (Align::PositiveMinor, Align::NegativeMinor)
        };
        for (p, align) in [(pos, pa), (neg, na)] {
            for axis in 0..2 {
                self.push(Eq::Point2Ellipse { e, p, align, axis });
            }
        }
    }
}
