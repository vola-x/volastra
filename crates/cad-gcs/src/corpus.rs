//! The solver's cases: sketches to solve, most built round a solution known in
//! advance. What the engine makes of each is kept and compared by
//! `cad-baselines` (`sketches`).
//!
//! **A case built round a solution.** Its geometry is made so that every
//! relation holds (lines run on from one another, tangent arcs are placed
//! tangent, dimensions are measured), then moved off by a little noise:
//! what the user drew. Fully defined, the solve comes back to the solution;
//! with a relation left out, what is free is checked; with one added that
//! the others imply, it is redundant; with a dimension changed, it
//! conflicts.
//!
//! **Families** ([`cases`]): rectangles, filleted rectangles, slots,
//! triangles by angles, tangent circles (and an angle on the axis
//! itself), distances of every form, ellipses and elliptical arcs with
//! their axes and foci, B-splines with their control points and knots,
//! joins (tangent and curvature), symmetry and midpoints, Fix, externals,
//! malformed relations, tangent arc chains, regular polygons, a point on
//! every kind of curve, tangency and perpendicularity to a circle, lines
//! at angles (perpendicular, parallel, collinear), partly redundant
//! relations, a B-spline equal to an external one, relations added
//! between two picks of free geometry (relating, compared
//! where the picks decide the geometry), B-splines through points whose
//! weights nothing holds, distances and tangents with a
//! side or a way in or out, whose datum is changed past what would turn
//! it over (`oriented`), every relation against every kind of reference
//! it could be given (`matrix`, a sixth of the product; the
//! whole of it is `matrix_all`, the engine-only exhaustive test's),
//! sketches that start where a solver is weakest (`start`), and the speed
//! gate's sketches of 10 to 5,000 curves. Each family adds variants: drawn
//! (noise), solved already, under-defined, redundant (drawn and solved),
//! conflicting. A new variant takes a random stream of its own: the
//! families share one, so a case added changes every family after it.
//! The test writers add families here, with the hardest cases first
//! (section 5.5); `tests/hard_example.rs` is the standard for a sketch
//! tested on its own.

use crate::geom::{Curve, Curves, Plain};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind as K, GeoId, GeoRef, Geometry, GeometryItem,
    PointPos as Pos, RefSlot, SketchState,
};
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// A sketch to solve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Case {
    /// `family/variant/k`, unique.
    pub name: String,
    pub family: String,
    /// The sketch as drawn (or as solved already), its relations, its
    /// externals.
    pub state: SketchState,
    /// The geometry the case was built round, where the solve must come
    /// back to it (fully defined, in reach).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution: Option<Vec<GeometryItem>>,
    /// Timed for the speed gate (section 5.3).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timed: bool,
    /// Its last relation added by the user between what they picked, the
    /// reference picked first this one: the engine solves it relating
    /// (that one stays put, the rest keeps its shape).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<RefSlot>,
}

/// A small, fixed random source (xorshift64*): the same cases on every
/// machine.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn bits(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// In `[a, b)`.
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * ((self.bits() >> 11) as f64 / (1u64 << 53) as f64)
    }

    pub fn pick(&mut self, n: usize) -> usize {
        (self.bits() % n as u64) as usize
    }
}

/// A sketch being built: geometry and relations, positions as ids.
#[derive(Clone, Debug, Default)]
pub struct Builder {
    pub s: SketchState,
}

pub fn at(geo: i32, pos: Pos) -> GeoRef {
    GeoRef {
        geo: GeoId(geo),
        pos,
    }
}

pub fn edge(geo: i32) -> GeoRef {
    at(geo, Pos::None)
}

/// The origin, as relations name it: the horizontal axis's start.
pub fn origin() -> GeoRef {
    at(-1, Pos::Start)
}

impl Builder {
    pub fn geo(&mut self, g: Geometry, construction: bool) -> i32 {
        let id = self.s.geometry.len() as i32;
        self.s.geometry.push(GeometryItem {
            id: GeoId(id),
            geometry: g,
            construction,
        });
        id
    }

    pub fn external(&mut self, g: Geometry) -> i32 {
        let id = -3 - self.s.external.len() as i32;
        self.s.external.push(GeometryItem {
            id: GeoId(id),
            geometry: g,
            construction: true,
        });
        id
    }

    pub fn point(&mut self, p: [f64; 2]) -> i32 {
        self.geo(Geometry::Point { at: p }, false)
    }

    pub fn line(&mut self, a: [f64; 2], b: [f64; 2]) -> i32 {
        self.geo(Geometry::Line { start: a, end: b }, false)
    }

    pub fn circle(&mut self, c: [f64; 2], r: f64) -> i32 {
        self.geo(
            Geometry::Circle {
                center: c,
                radius: r,
            },
            false,
        )
    }

    pub fn arc(&mut self, c: [f64; 2], r: f64, a0: f64, a1: f64) -> i32 {
        self.geo(
            Geometry::Arc {
                center: c,
                radius: r,
                start_angle: a0,
                end_angle: a1,
            },
            false,
        )
    }

    pub fn rel(
        &mut self,
        kind: K,
        first: GeoRef,
        second: Option<GeoRef>,
        third: Option<GeoRef>,
        value: Option<f64>,
    ) -> u32 {
        let id = self.s.constraints.len() as u32;
        self.s.constraints.push(Constraint {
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
        });
        id
    }

    pub fn r2(&mut self, kind: K, a: GeoRef, b: GeoRef) -> u32 {
        self.rel(kind, a, Some(b), None, None)
    }

    pub fn r1(&mut self, kind: K, a: GeoRef) -> u32 {
        self.rel(kind, a, None, None, None)
    }

    pub fn dim(&mut self, kind: K, a: GeoRef, b: Option<GeoRef>, v: f64) -> u32 {
        self.rel(kind, a, b, None, Some(v))
    }

    /// A dimension of what the geometry measures now (so it holds).
    pub fn measured(&mut self, kind: K, a: GeoRef, b: Option<GeoRef>) -> u32 {
        let id = self.rel(kind, a, b, None, Some(0.0));
        let input = crate::input_of(&self.s, None);
        let curves = crate::build::build(&input).curves;
        let v = crate::measure::measure(&curves, &input.relations[id as usize]).unwrap_or(0.0);
        self.s.constraints[id as usize].value = Some(v);
        id
    }
}

/// `g` moved off by noise of size `n`: what a user draws for it.
pub fn jitter(g: &Geometry, n: f64, rng: &mut Rng) -> Geometry {
    let mut j = |v: f64, k: f64| v + rng.range(-k, k);
    match g {
        Geometry::Point { at } => Geometry::Point {
            at: [j(at[0], n), j(at[1], n)],
        },
        Geometry::Line { start, end } => Geometry::Line {
            start: [j(start[0], n), j(start[1], n)],
            end: [j(end[0], n), j(end[1], n)],
        },
        Geometry::Circle { center, radius } => Geometry::Circle {
            center: [j(center[0], n), j(center[1], n)],
            radius: (j(*radius, n * 0.5)).max(0.2 * radius),
        },
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => Geometry::Arc {
            center: [j(center[0], n), j(center[1], n)],
            radius: (j(*radius, n * 0.5)).max(0.2 * radius),
            start_angle: j(*start_angle, n * 0.02),
            end_angle: j(*end_angle, n * 0.02),
        },
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => {
            let b = j(*minor_radius, n * 0.3).max(0.2 * minor_radius);
            Geometry::Ellipse {
                center: [j(center[0], n), j(center[1], n)],
                major_radius: j(*major_radius, n * 0.3).max(b * 1.05),
                minor_radius: b,
                angle: j(*angle, n * 0.01),
            }
        }
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        } => {
            let b = j(*minor_radius, n * 0.3).max(0.2 * minor_radius);
            Geometry::EllipticalArc {
                center: [j(center[0], n), j(center[1], n)],
                major_radius: j(*major_radius, n * 0.3).max(b * 1.05),
                minor_radius: b,
                angle: j(*angle, n * 0.01),
                start_angle: j(*start_angle, n * 0.02),
                end_angle: j(*end_angle, n * 0.02),
            }
        }
        Geometry::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
        } => Geometry::BSpline {
            poles: poles.iter().map(|p| [j(p[0], n), j(p[1], n)]).collect(),
            weights: weights.clone(),
            knots: knots.clone(),
            multiplicities: multiplicities.clone(),
            degree: *degree,
            periodic: *periodic,
        },
    }
}

/// The clamped B-spline whose control points are `poles`, of `degree`
/// (uniform knots, as the Bezier tool makes it).
pub fn spline(poles: &[[f64; 2]], degree: usize) -> Geometry {
    let n = poles.len();
    let p = degree.min(n - 1);
    let spans = n - p;
    let knots: Vec<f64> = (0..=spans).map(|i| i as f64 / spans as f64).collect();
    let mut multiplicities = vec![1u32; knots.len()];
    multiplicities[0] = (p + 1) as u32;
    *multiplicities.last_mut().unwrap_or(&mut 1) = (p + 1) as u32;
    Geometry::BSpline {
        poles: poles.to_vec(),
        weights: vec![],
        knots,
        multiplicities,
        degree: p as u32,
        periodic: false,
    }
}

/// A B-spline's point at parameter `u`, through the solver's own maths.
pub fn spline_point(g: &Geometry, u: f64) -> [f64; 2] {
    let Some((kind, values)) = crate::build::params_of(g) else {
        return [0.0, 0.0];
    };
    let curves = Curves {
        splines: vec![],
        curves: vec![Curve {
            kind,
            at: 0,
            len: values.len(),
        }],
        values,
        carried: vec![],
    };
    curves.spline_point(0, u, &mut Plain(&curves.values))
}

/// A curve's signed curvature at its start or end, through the solver's
/// own maths.
pub fn end_curvature(g: &Geometry, at_end: bool) -> f64 {
    let Some((kind, values)) = crate::build::params_of(g) else {
        return 0.0;
    };
    let curves = Curves {
        splines: vec![],
        curves: vec![Curve {
            kind,
            at: 0,
            len: values.len(),
        }],
        values,
        carried: vec![],
    };
    crate::eqs::curvature_at_end(&curves, 0, at_end)
}

/// A curve's control points shown, as `SketchOp::ShowControlPoints` makes them: a construction circle on
/// each (the first's radius its weight, held; the others equal), a point
/// on each knot, each held to the curve; the control polygon's legs.
pub fn show_control_points(b: &mut Builder, curve: i32) {
    let Geometry::BSpline {
        poles,
        knots,
        weights,
        ..
    } = b.s.geometry[curve as usize].geometry.clone()
    else {
        return;
    };
    let w = |i: usize| weights.get(i).copied().unwrap_or(1.0);
    let mut circles = vec![];
    for (i, p) in poles.iter().enumerate() {
        let c = b.geo(
            Geometry::Circle {
                center: *p,
                radius: w(i),
            },
            true,
        );
        b.r2(K::InternalAlignment, at(c, Pos::Mid), edge(curve));
        if i == 0 {
            if w(0) == 1.0 {
                b.dim(K::Other, edge(c), None, 1.0);
            }
        } else if w(0) == 1.0 && w(i) == 1.0 {
            b.r2(K::Equal, edge(c), edge(circles[0]));
        }
        circles.push(c);
    }
    let g = b.s.geometry[curve as usize].geometry.clone();
    for k in &knots {
        let p = b.geo(
            Geometry::Point {
                at: spline_point(&g, *k),
            },
            true,
        );
        b.r2(K::InternalAlignment, at(p, Pos::Start), edge(curve));
    }
    for k in 0..poles.len() - 1 {
        let l = b.geo(
            Geometry::Line {
                start: poles[k],
                end: poles[k + 1],
            },
            true,
        );
        b.r2(K::Coincident, at(l, Pos::Start), at(circles[k], Pos::Mid));
        b.r2(K::Coincident, at(l, Pos::End), at(circles[k + 1], Pos::Mid));
    }
}

/// An ellipse's axes and foci, as the Ellipse tool adds them: its major
/// and minor axes (construction lines), its foci (points), each held.
pub fn show_ellipse_axes(b: &mut Builder, e: i32) {
    let (c, a, bb, phi) = match b.s.geometry[e as usize].geometry {
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        }
        | Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            ..
        } => (center, major_radius, minor_radius, angle),
        _ => return,
    };
    let u = [phi.cos(), phi.sin()];
    let v = [-u[1], u[0]];
    let p = |s: f64, d: [f64; 2]| [c[0] + s * d[0], c[1] + s * d[1]];
    let major = b.geo(
        Geometry::Line {
            start: p(-a, u),
            end: p(a, u),
        },
        true,
    );
    b.r2(K::InternalAlignment, edge(major), edge(e));
    let minor = b.geo(
        Geometry::Line {
            start: p(-bb, v),
            end: p(bb, v),
        },
        true,
    );
    b.r2(K::InternalAlignment, edge(minor), edge(e));
    let f = (a * a - bb * bb).sqrt();
    for s in [f, -f] {
        let q = b.geo(Geometry::Point { at: p(s, u) }, true);
        b.r2(K::InternalAlignment, at(q, Pos::Start), edge(e));
    }
}

/// The variants of a case built round a solution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Drawn: the solution moved off by noise.
    Drawn,
    /// Solved already: nothing should move.
    Solved,
}

fn case(name: String, family: &str, b: Builder, rng: &mut Rng, noise: f64, keep: &[i32]) -> Case {
    let solution = b.s.geometry.clone();
    let mut state = b.s;
    for item in &mut state.geometry {
        if !keep.contains(&item.id.0) {
            item.geometry = jitter(&item.geometry, noise, rng);
        }
    }
    // a control point's weight (`other`) is its circle's radius as
    // drawn, not the relation's value: drawn at its value
    for c in &state.constraints {
        let i = c.first.geo.0 as usize;
        if c.kind == K::Other
            && let Some(GeometryItem {
                geometry: Geometry::Circle { radius: r0, .. },
                ..
            }) = solution.get(i)
            && let Some(GeometryItem {
                geometry: Geometry::Circle { radius, .. },
                ..
            }) = state.geometry.get_mut(i)
        {
            *radius = *r0;
        }
    }
    Case {
        name,
        family: family.into(),
        state,
        solution: Some(solution),
        timed: false,
        picked: None,
    }
}

/// A case solved as the engine solves it: relating where its last
/// relation was added between picks ([`Case::picked`]), else as drawn.
pub fn solve(case: &Case) -> SketchState {
    let mut state = case.state.clone();
    match (case.picked, state.constraints.last().map(|c| c.id)) {
        (Some(first), Some(id)) => {
            crate::relate_with(&mut crate::Solver::new(), &mut state, None, &[(id, first)])
        }
        _ => crate::solve(&mut state),
    }
    state
}

/// A fully defined family member, with its variants: drawn, solved, one
/// relation left out (`under`, the relation's index), a relation the
/// others imply added (`redundant`), a dimension changed (`conflict`, the
/// dimension's index).
struct Family<'a> {
    name: &'a str,
    out: &'a mut Vec<Case>,
}

impl Family<'_> {
    fn push(&mut self, variant: &str, k: usize, c: Case) {
        let mut c = c;
        c.name = format!("{}/{variant}/{k}", self.name);
        c.family = self.name.into();
        self.out.push(c);
    }

    /// Every variant of a fully defined `b`: `redundant` the relations
    /// the others imply, `conflict` a dimension and the value it is
    /// changed to.
    #[allow(clippy::too_many_arguments)] // each variant's part, named where called
    fn all(
        &mut self,
        k: usize,
        b: Builder,
        rng: &mut Rng,
        noise: f64,
        redundant: &[(K, GeoRef, Option<GeoRef>, Option<f64>)],
        conflict: Option<(u32, f64)>,
        under: Option<u32>,
    ) {
        let drawn = case(String::new(), self.name, b.clone(), rng, noise, &[]);
        self.push("drawn", k, drawn);
        let solved = case(String::new(), self.name, b.clone(), rng, 0.0, &[]);
        self.push("solved", k, solved);
        for (i, (kind, a, s, v)) in redundant.iter().enumerate() {
            let mut r = b.clone();
            r.rel(*kind, *a, *s, None, *v);
            let c = case(String::new(), self.name, r.clone(), rng, noise, &[]);
            self.push(&format!("redundant{i}"), k, c);
            // and to the sketch solved already
            let c = case(String::new(), self.name, r, rng, 0.0, &[]);
            self.push(&format!("redundant{i}-solved"), k, c);
        }
        if let Some((d, v)) = conflict {
            let mut c = case(String::new(), self.name, b.clone(), rng, noise, &[]);
            // a copy of the dimension, at another value: they contradict
            let mut extra = c.state.constraints[d as usize].clone();
            extra.id = ConstraintId(c.state.constraints.len() as u32);
            extra.value = Some(v);
            c.state.constraints.push(extra);
            c.solution = None;
            self.push("conflict", k, c);
        }
        if let Some(u) = under {
            let mut c = case(String::new(), self.name, b.clone(), rng, noise, &[]);
            c.state.constraints.remove(u as usize);
            for (i, x) in c.state.constraints.iter_mut().enumerate() {
                x.id = ConstraintId(i as u32);
            }
            c.solution = None;
            self.push("under", k, c);
        }
    }
}

/// A closed outline through `pts`: its lines, joined end to end.
fn outline(b: &mut Builder, pts: &[[f64; 2]]) -> Vec<i32> {
    let n = pts.len();
    let lines: Vec<i32> = (0..n).map(|i| b.line(pts[i], pts[(i + 1) % n])).collect();
    for i in 0..n {
        b.r2(
            K::Coincident,
            at(lines[i], Pos::End),
            at(lines[(i + 1) % n], Pos::Start),
        );
    }
    lines
}

fn rectangles(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "rectangle",
        out,
    };
    for k in 0..12 {
        let (w, h) = (rng.range(5.0, 120.0), rng.range(3.0, 80.0));
        let (x, y) = (rng.range(-50.0, 50.0), rng.range(-50.0, 50.0));
        let mut b = Builder::default();
        let l = outline(&mut b, &[[x, y], [x + w, y], [x + w, y + h], [x, y + h]]);
        b.r1(K::Horizontal, edge(l[0]));
        b.r1(K::Horizontal, edge(l[2]));
        b.r1(K::Vertical, edge(l[1]));
        b.r1(K::Vertical, edge(l[3]));
        let width = b.dim(K::Distance, edge(l[0]), None, w);
        b.dim(K::Distance, edge(l[1]), None, h);
        b.dim(K::DistanceX, origin(), Some(at(l[0], Pos::Start)), x);
        let anchor = b.dim(K::DistanceY, origin(), Some(at(l[0], Pos::Start)), y);
        let redundant = [
            (K::Horizontal, edge(l[0]), None, None),
            (K::Parallel, edge(l[0]), Some(edge(l[2])), None),
            (
                K::Coincident,
                at(l[1], Pos::End),
                Some(at(l[2], Pos::Start)),
                None,
            ),
            (K::Equal, edge(l[0]), Some(edge(l[2])), None),
        ];
        f.all(
            k,
            b,
            rng,
            0.4,
            &redundant[..(k % 4) + 1],
            Some((width, w + 7.5)),
            Some(anchor),
        );
    }
}

fn filleted(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "filleted",
        out,
    };
    for k in 0..10 {
        let (w, h) = (rng.range(30.0, 120.0), rng.range(20.0, 80.0));
        let r = rng.range(2.0, 0.3 * w.min(h));
        let mut b = Builder::default();
        // lines between the arcs, counter-clockwise from the bottom; the
        // bottom left arc's centre at the origin
        let o = |x: f64, y: f64| [x - r, y - r];
        let bottom = b.line(o(r, 0.0), o(w - r, 0.0));
        let right = b.line(o(w, r), o(w, h - r));
        let top = b.line(o(w - r, h), o(r, h));
        let left = b.line(o(0.0, h - r), o(0.0, r));
        let a0 = b.arc(o(w - r, r), r, -FRAC_PI_2, 0.0);
        let a1 = b.arc(o(w - r, h - r), r, 0.0, FRAC_PI_2);
        let a2 = b.arc(o(r, h - r), r, FRAC_PI_2, PI);
        let a3 = b.arc(o(r, r), r, PI, 1.5 * PI);
        // each arc joins the lines either side, tangent end to end
        for (line_end, arc_start) in [(bottom, a0), (right, a1), (top, a2), (left, a3)] {
            b.r2(
                K::Tangent,
                at(line_end, Pos::End),
                at(arc_start, Pos::Start),
            );
        }
        for (arc_end, line_start) in [(a0, right), (a1, top), (a2, left), (a3, bottom)] {
            b.r2(
                K::Tangent,
                at(arc_end, Pos::End),
                at(line_start, Pos::Start),
            );
        }
        b.r1(K::Horizontal, edge(bottom));
        b.r1(K::Vertical, edge(left));
        b.r1(K::Vertical, edge(right));
        // a quarter turn at the top right: the top then horizontal
        b.dim(K::Angle, edge(a1), None, 90.0);
        for a in [a1, a2, a3] {
            b.r2(K::Equal, edge(a0), edge(a));
        }
        let radius = b.dim(K::Radius, edge(a0), None, r);
        b.dim(
            K::DistanceX,
            at(left, Pos::Start),
            Some(at(right, Pos::Start)),
            w,
        );
        let height = b.dim(
            K::DistanceY,
            at(bottom, Pos::Start),
            Some(at(top, Pos::Start)),
            h,
        );
        b.r2(K::Coincident, at(a3, Pos::Mid), at(-1, Pos::Start));
        let _ = height;
        f.all(
            k,
            b,
            rng,
            0.3,
            &[(K::Horizontal, edge(top), None, None)],
            Some((radius, r * 1.3)),
            Some(radius),
        );
    }
}

fn slots(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family { name: "slot", out };
    for k in 0..10 {
        let (len, r) = (rng.range(10.0, 80.0), rng.range(2.0, 15.0));
        let turn = if k % 2 == 0 {
            0.0
        } else {
            rng.range(-1.2, 1.2)
        };
        let (cx, cy) = (rng.range(-30.0, 30.0), rng.range(-30.0, 30.0));
        let u = [turn.cos(), turn.sin()];
        let n = [-u[1], u[0]];
        let c0 = [cx, cy];
        let c1 = [cx + len * u[0], cy + len * u[1]];
        let p = |c: [f64; 2], s: f64| [c[0] + s * n[0], c[1] + s * n[1]];
        let mut b = Builder::default();
        // the right arc, its top line, the left arc, its bottom line
        let a1 = b.arc(c1, r, turn - FRAC_PI_2, turn + FRAC_PI_2);
        let top = b.line(p(c1, r), p(c0, r));
        let a0 = b.arc(c0, r, turn + FRAC_PI_2, turn + 1.5 * PI);
        let bottom = b.line(p(c0, -r), p(c1, -r));
        b.r2(K::Tangent, at(a1, Pos::End), at(top, Pos::Start));
        b.r2(K::Tangent, at(top, Pos::End), at(a0, Pos::Start));
        b.r2(K::Tangent, at(a0, Pos::End), at(bottom, Pos::Start));
        b.r2(K::Tangent, at(bottom, Pos::End), at(a1, Pos::Start));
        b.r2(K::Equal, edge(a0), edge(a1));
        let radius = b.dim(K::Radius, edge(a0), None, r);
        b.dim(K::Distance, at(a0, Pos::Mid), Some(at(a1, Pos::Mid)), len);
        if k % 2 == 0 {
            b.r2(K::Horizontal, at(a0, Pos::Mid), at(a1, Pos::Mid));
        } else {
            b.dim(K::Angle, edge(bottom), None, turn.to_degrees());
        }
        b.dim(K::DistanceX, origin(), Some(at(a0, Pos::Mid)), cx);
        b.dim(K::DistanceY, origin(), Some(at(a0, Pos::Mid)), cy);
        f.all(
            k,
            b,
            rng,
            0.25,
            &[(K::Parallel, edge(top), Some(edge(bottom)), None)],
            Some((radius, r + 1.0)),
            Some(radius),
        );
    }
}

fn triangles(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "triangle",
        out,
    };
    for k in 0..10 {
        let base = rng.range(10.0, 90.0);
        let (alpha, beta): (f64, f64) = (rng.range(0.4, 1.3), rng.range(0.4, 1.3));
        // the third corner where the two angles meet
        let gamma = PI - alpha - beta;
        let side = base * beta.sin() / gamma.sin();
        let c = [side * alpha.cos(), side * alpha.sin()];
        let mut b = Builder::default();
        let l = outline(&mut b, &[[0.0, 0.0], [base, 0.0], c]);
        b.r1(K::Horizontal, edge(l[0]));
        b.r2(K::Coincident, at(l[0], Pos::Start), origin());
        let len = b.dim(K::Distance, edge(l[0]), None, base);
        // the angles at the first two corners, each from its corner
        b.measured(K::Angle, at(l[0], Pos::Start), Some(at(l[2], Pos::End)));
        b.measured(K::Angle, at(l[1], Pos::Start), Some(at(l[0], Pos::End)));
        f.all(k, b, rng, 0.2, &[], Some((len, base * 1.2)), Some(len));
    }
}

fn circles(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "circles",
        out,
    };
    for k in 0..12 {
        let (r1, r2) = (rng.range(3.0, 20.0), rng.range(3.0, 20.0));
        let inside = k % 3 == 2;
        let r2 = if inside { r1 * rng.range(0.2, 0.7) } else { r2 };
        let turn = rng.range(-PI, PI);
        let d = if inside { r1 - r2 } else { r1 + r2 };
        let c1 = [0.0, 0.0];
        let c2 = [d * turn.cos(), d * turn.sin()];
        let mut b = Builder::default();
        let a = b.circle(c1, r1);
        let c = b.circle(c2, r2);
        // a line tangent to the first, below it
        let line = b.line([-2.0 * r1, -r1], [2.0 * r1, -r1]);
        b.r2(K::Coincident, at(a, Pos::Mid), origin());
        b.r2(K::Tangent, edge(a), edge(c));
        b.r2(K::Tangent, edge(line), edge(a));
        b.r1(K::Horizontal, edge(line));
        b.dim(K::Distance, edge(line), None, 4.0 * r1);
        b.dim(
            K::DistanceX,
            origin(),
            Some(at(line, Pos::Start)),
            -2.0 * r1,
        );
        let rad = b.dim(K::Radius, edge(a), None, r1);
        b.dim(K::Diameter, edge(c), None, 2.0 * r2);
        // the second's centre held by an angle from the origin: on a
        // construction line through both centres
        let ray = b.line(c1, c2);
        b.s.geometry[ray as usize].construction = true;
        b.r2(K::Coincident, at(ray, Pos::Start), at(a, Pos::Mid));
        b.r2(K::Coincident, at(ray, Pos::End), at(c, Pos::Mid));
        b.measured(K::Angle, edge(ray), None);
        let mut axis = b.clone();
        f.all(k, b, rng, 0.2, &[], Some((rad, r1 + 2.0)), None);
        // an angle on the horizontal axis itself: a row with nothing to move
        axis.dim(
            K::Angle,
            edge(-1),
            None,
            if k % 2 == 0 { 0.0 } else { 15.0 },
        );
        let mut c = case(String::new(), "circles", axis, rng, 0.2, &[]);
        if k % 2 == 1 {
            // 15 degrees the axis is not: no solution holds it
            c.solution = None;
        }
        f.push("axis", k, c);
    }
}

fn distances(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "distances",
        out,
    };
    for k in 0..16 {
        let mut b = Builder::default();
        let (cx, cy) = (rng.range(-20.0, 20.0), rng.range(-20.0, 20.0));
        let r = rng.range(3.0, 15.0);
        let c = b.circle([cx, cy], r);
        b.dim(K::DistanceX, origin(), Some(at(c, Pos::Mid)), cx);
        b.dim(K::DistanceY, origin(), Some(at(c, Pos::Mid)), cy);
        b.dim(K::Radius, edge(c), None, r);
        // a line at a measured distance from the circle's rim
        let gap = rng.range(1.0, 10.0);
        let turn = rng.range(-PI, PI);
        let n = [turn.cos(), turn.sin()];
        let t = [-n[1], n[0]];
        let foot = [cx + (r + gap) * n[0], cy + (r + gap) * n[1]];
        // the line's middle off the foot of the perpendicular (where the
        // distance from the centre is not its least)
        let shift = rng.range(3.0, 8.0);
        let mid = [foot[0] + shift * t[0], foot[1] + shift * t[1]];
        let l = b.line(
            [mid[0] - 10.0 * t[0], mid[1] - 10.0 * t[1]],
            [mid[0] + 10.0 * t[0], mid[1] + 10.0 * t[1]],
        );
        let g = b.dim(K::Distance, edge(c), Some(edge(l)), gap);
        b.dim(K::Distance, edge(l), None, 20.0);
        b.dim(K::Angle, edge(l), None, (turn + FRAC_PI_2).to_degrees());
        // a point at its middle, at a measured distance from the centre
        let m = b.point(mid);
        b.rel(K::Midpoint, at(m, Pos::Start), Some(edge(l)), None, None);
        b.measured(K::Distance, at(c, Pos::Mid), Some(at(m, Pos::Start)));
        // a point at a distance from the line and from the rim, off the
        // ray (where the two distances cross, not touch)
        let side = 3.0 + k as f64 * 0.5;
        let along = rng.range(4.0, 9.0);
        let q = [
            foot[0] + side * n[0] + along * t[0],
            foot[1] + side * n[1] + along * t[1],
        ];
        let pq = b.point(q);
        b.measured(K::Distance, at(pq, Pos::Start), Some(edge(l)));
        b.measured(K::Distance, at(pq, Pos::Start), Some(edge(c)));
        // a second circle at a rim distance from the first
        let r2 = rng.range(2.0, 8.0);
        let gap2 = rng.range(1.0, 6.0);
        let c2c = [cx - (r + gap2 + r2), cy];
        let c2 = b.circle(c2c, r2);
        b.dim(K::Radius, edge(c2), None, r2);
        b.r2(K::Horizontal, at(c2, Pos::Mid), at(c, Pos::Mid));
        b.dim(K::Distance, edge(c), Some(edge(c2)), gap2);
        let _ = (g, pq);
        f.all(k, b, rng, 0.15, &[], Some((g, gap + 3.0)), Some(g));
    }
}

fn ellipses(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "ellipse",
        out,
    };
    for k in 0..12 {
        let (a, bb) = (rng.range(8.0, 40.0), 0.0);
        let bb = if bb == 0.0 {
            a * rng.range(0.3, 0.9)
        } else {
            bb
        };
        let phi = if k % 3 == 0 {
            0.0
        } else {
            rng.range(-1.4, 1.4)
        };
        let c = [rng.range(-20.0, 20.0), rng.range(-20.0, 20.0)];
        let mut b = Builder::default();
        let arc = k % 2 == 1;
        let e = if arc {
            let (t0, t1) = (rng.range(0.0, 2.0), rng.range(3.0, 5.5));
            b.geo(
                Geometry::EllipticalArc {
                    center: c,
                    major_radius: a,
                    minor_radius: bb,
                    angle: phi,
                    start_angle: t0,
                    end_angle: t1,
                },
                false,
            )
        } else {
            b.geo(
                Geometry::Ellipse {
                    center: c,
                    major_radius: a,
                    minor_radius: bb,
                    angle: phi,
                },
                false,
            )
        };
        show_ellipse_axes(&mut b, e);
        let major = e + 1;
        let minor = e + 2;
        b.dim(K::DistanceX, origin(), Some(at(e, Pos::Mid)), c[0]);
        b.dim(K::DistanceY, origin(), Some(at(e, Pos::Mid)), c[1]);
        let len = b.dim(K::Distance, edge(major), None, 2.0 * a);
        b.dim(K::Distance, edge(minor), None, 2.0 * bb);
        if phi == 0.0 {
            b.r1(K::Horizontal, edge(major));
        } else {
            b.dim(K::Angle, edge(major), None, phi.to_degrees());
        }
        // a line tangent to it at the end of its minor axis, and a point on
        // it at its major axis's end
        let u = [phi.cos(), phi.sin()];
        let v = [-u[1], u[0]];
        let top = [c[0] + bb * v[0], c[1] + bb * v[1]];
        let tl = b.line(
            [top[0] - 5.0 * u[0], top[1] - 5.0 * u[1]],
            [top[0] + 5.0 * u[0], top[1] + 5.0 * u[1]],
        );
        b.r2(K::Tangent, edge(tl), edge(e));
        b.dim(K::Distance, edge(tl), None, 10.0);
        b.rel(
            K::Symmetric,
            at(tl, Pos::Start),
            Some(at(tl, Pos::End)),
            Some(edge(minor)),
            None,
        );
        if arc {
            // its ends on lines from the centre
            for (pos, t) in [(Pos::Start, 0usize), (Pos::End, 1)] {
                let Geometry::EllipticalArc {
                    start_angle,
                    end_angle,
                    ..
                } = b.s.geometry[e as usize].geometry
                else {
                    unreachable!()
                };
                let tt = if t == 0 { start_angle } else { end_angle };
                let p = [
                    c[0] + a * tt.cos() * u[0] + bb * tt.sin() * v[0],
                    c[1] + a * tt.cos() * u[1] + bb * tt.sin() * v[1],
                ];
                let l = b.line(c, p);
                b.s.geometry[l as usize].construction = true;
                b.r2(K::Coincident, at(l, Pos::Start), at(e, Pos::Mid));
                b.r2(K::Coincident, at(l, Pos::End), at(e, pos));
                let d = (p[1] - c[1]).atan2(p[0] - c[0]);
                b.dim(K::Angle, edge(l), None, d.to_degrees());
            }
        } else {
            let pt = b.point([c[0] + a * u[0], c[1] + a * u[1]]);
            b.r2(K::PointOnCurve, at(pt, Pos::Start), edge(e));
            b.r2(K::PointOnCurve, at(pt, Pos::Start), edge(major));
        }
        let red = [(K::Parallel, edge(tl), Some(edge(major)), None)];
        f.all(k, b, rng, 0.2, &red, Some((len, 2.0 * a + 4.0)), Some(len));
    }
}

fn splines(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "spline",
        out,
    };
    for k in 0..12 {
        let n = 4 + k % 4;
        let degree = if k % 5 == 4 { 2 } else { 3 };
        let poles: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                [
                    i as f64 * rng.range(8.0, 15.0),
                    rng.range(-15.0, 15.0) + if i % 2 == 0 { 0.0 } else { 10.0 },
                ]
            })
            .collect();
        let mut b = Builder::default();
        let s = b.geo(spline(&poles, degree), false);
        show_control_points(&mut b, s);
        // every control point placed by its coordinates from the origin
        let circles: Vec<i32> = (0..n).map(|i| s + 1 + i as i32).collect();
        let mut first = 0;
        for (i, c) in circles.iter().enumerate() {
            let d = b.dim(K::DistanceX, origin(), Some(at(*c, Pos::Mid)), poles[i][0]);
            if i == 1 {
                first = d;
            }
            b.dim(K::DistanceY, origin(), Some(at(*c, Pos::Mid)), poles[i][1]);
        }
        // a line from its start, tangent there
        let g = b.s.geometry[s as usize].geometry.clone();
        let p0 = poles[0];
        let dir = [poles[1][0] - p0[0], poles[1][1] - p0[1]];
        let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
        let back = [p0[0] - 10.0 * dir[0] / len, p0[1] - 10.0 * dir[1] / len];
        let lead = b.line(back, p0);
        b.r2(K::Tangent, at(lead, Pos::End), at(s, Pos::Start));
        b.dim(K::Distance, edge(lead), None, 10.0);
        // a point on it, half way along, held at its x
        let mid = spline_point(&g, 0.5);
        let on = b.point(mid);
        b.r2(K::PointOnCurve, at(on, Pos::Start), edge(s));
        b.dim(K::DistanceX, origin(), Some(at(on, Pos::Start)), mid[0]);
        f.all(
            k,
            b,
            rng,
            0.15,
            &[],
            Some((first, poles[1][0] + 3.0)),
            Some(first),
        );
    }
}

fn joins(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family { name: "join", out };
    for k in 0..10 {
        // a spline from the origin, an arc or a line or another spline on
        // from its end, G1 or G2
        let poles = [
            [0.0, 0.0],
            [10.0, rng.range(10.0, 25.0)],
            [30.0, rng.range(15.0, 30.0)],
            [40.0, rng.range(5.0, 15.0)],
        ];
        let mut b = Builder::default();
        let s = b.geo(spline(&poles, 3), false);
        show_control_points(&mut b, s);
        let circles: Vec<i32> = (0..4).map(|i| s + 1 + i).collect();
        for (i, c) in circles.iter().enumerate() {
            b.dim(K::DistanceX, origin(), Some(at(*c, Pos::Mid)), poles[i][0]);
            b.dim(K::DistanceY, origin(), Some(at(*c, Pos::Mid)), poles[i][1]);
        }
        let end = poles[3];
        let t = {
            let d = [end[0] - poles[2][0], end[1] - poles[2][1]];
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
            [d[0] / l, d[1] / l]
        };
        let g2 = k % 2 == 1;
        let kind = if g2 { K::Curvature } else { K::Tangent };
        match k % 3 {
            0 => {
                let l = b.line(end, [end[0] + 15.0 * t[0], end[1] + 15.0 * t[1]]);
                if g2 {
                    b.r2(K::Tangent, at(s, Pos::End), at(l, Pos::Start));
                } else {
                    b.r2(kind, at(s, Pos::End), at(l, Pos::Start));
                }
                b.dim(K::Distance, edge(l), None, 15.0);
            }
            1 => {
                // an arc leaving tangent: its centre to the left of the way;
                // G2, its radius the spline's end curvature's, where that
                // turns left
                let g = b.s.geometry[s as usize].geometry.clone();
                let kappa = end_curvature(&g, true);
                let g2 = g2 && kappa > 1.0 / 400.0 && kappa < 1.0 / 2.0;
                let kind = if g2 { K::Curvature } else { K::Tangent };
                let r = if g2 {
                    1.0 / kappa
                } else {
                    rng.range(8.0, 20.0)
                };
                let n = [-t[1], t[0]];
                let c = [end[0] + r * n[0], end[1] + r * n[1]];
                let a0 = (end[1] - c[1]).atan2(end[0] - c[0]);
                let arc = b.arc(c, r, a0, a0 + 1.0);
                b.r2(kind, at(s, Pos::End), at(arc, Pos::Start));
                if !g2 {
                    b.dim(K::Radius, edge(arc), None, r);
                }
                b.measured(K::Angle, edge(arc), None);
            }
            _ => {
                let more = [
                    end,
                    [end[0] + 15.0 * t[0], end[1] + 15.0 * t[1]],
                    [end[0] + 25.0, end[1] - 10.0],
                    [end[0] + 40.0, end[1]],
                ];
                let s2 = b.geo(spline(&more, 3), false);
                show_control_points(&mut b, s2);
                let c2: Vec<i32> = (0..4).map(|i| s2 + 1 + i).collect();
                // G2 holds the second's start to the first's end curvature:
                // not the curve built, so drawn only
                b.r2(kind, at(s, Pos::End), at(s2, Pos::Start));
                for (i, c) in c2.iter().enumerate().skip(2) {
                    b.dim(K::DistanceX, origin(), Some(at(*c, Pos::Mid)), more[i][0]);
                    b.dim(K::DistanceY, origin(), Some(at(*c, Pos::Mid)), more[i][1]);
                }
                b.dim(
                    K::Distance,
                    at(c2[0], Pos::Mid),
                    Some(at(c2[1], Pos::Mid)),
                    15.0,
                );
            }
        }
        let mut c = case(String::new(), "join", b, rng, 0.1, &[]);
        if g2 && k % 3 == 2 {
            c.solution = None;
        }
        f.push("drawn", k, c);
    }
}

fn symmetry(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "symmetric",
        out,
    };
    for k in 0..10 {
        let mut b = Builder::default();
        let axis_turn = if k % 2 == 0 {
            FRAC_PI_2
        } else {
            rng.range(0.3, 1.3)
        };
        let u = [axis_turn.cos(), axis_turn.sin()];
        let axis = b.line([0.0, 0.0], [30.0 * u[0], 30.0 * u[1]]);
        b.s.geometry[axis as usize].construction = true;
        b.r2(K::Coincident, at(axis, Pos::Start), origin());
        b.dim(K::Angle, edge(axis), None, axis_turn.to_degrees());
        b.dim(K::Distance, edge(axis), None, 30.0);
        let p = [rng.range(5.0, 25.0), rng.range(5.0, 25.0)];
        // its mirror in the axis
        let d = p[0] * u[0] + p[1] * u[1];
        let q = [2.0 * d * u[0] - p[0], 2.0 * d * u[1] - p[1]];
        let l = b.line(p, q);
        let sym = b.rel(
            K::Symmetric,
            at(l, Pos::Start),
            Some(at(l, Pos::End)),
            Some(edge(axis)),
            None,
        );
        b.dim(K::DistanceX, origin(), Some(at(l, Pos::Start)), p[0]);
        b.dim(K::DistanceY, origin(), Some(at(l, Pos::Start)), p[1]);
        // a point at its middle, two more symmetric about it
        let m = b.point([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]);
        b.rel(K::Midpoint, at(m, Pos::Start), Some(edge(l)), None, None);
        let off = [rng.range(-8.0, 8.0), rng.range(-8.0, 8.0)];
        let mm = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
        let a = b.point([mm[0] + off[0], mm[1] + off[1]]);
        let c = b.point([mm[0] - off[0], mm[1] - off[1]]);
        b.rel(
            K::Symmetric,
            at(a, Pos::Start),
            Some(at(c, Pos::Start)),
            Some(at(m, Pos::Start)),
            None,
        );
        b.dim(
            K::DistanceX,
            at(m, Pos::Start),
            Some(at(a, Pos::Start)),
            off[0],
        );
        b.dim(
            K::DistanceY,
            at(m, Pos::Start),
            Some(at(a, Pos::Start)),
            off[1],
        );
        f.all(
            k,
            b,
            rng,
            0.3,
            &[(K::Perpendicular, edge(l), Some(edge(axis)), None)],
            None,
            Some(sym),
        );
    }
}

fn fixed(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family { name: "fix", out };
    for k in 0..8 {
        let mut b = Builder::default();
        let w = rng.range(10.0, 40.0);
        let l0 = b.line([0.0, 0.0], [w, 0.0]);
        let l1 = b.line([w, 0.0], [w, w * 0.6]);
        b.r1(K::Fix, edge(l0));
        b.r2(K::Coincident, at(l0, Pos::End), at(l1, Pos::Start));
        b.r1(K::Vertical, edge(l1));
        b.dim(K::Distance, edge(l1), None, w * 0.6);
        if k % 2 == 1 {
            // the fixed line held more: a horizontal it already is
            b.r1(K::Horizontal, edge(l0));
        }
        let c = case(String::new(), "fix", b.clone(), rng, 0.0, &[]);
        f.push("solved", k, c);
        let c = case(String::new(), "fix", b.clone(), rng, 0.2, &[l0]);
        f.push("drawn", k, c);
        // the fixed line drawn off too: held where it is now, the rest
        // follows; held off horizontal, its Horizontal conflicts with it
        // (its noise of its own, the families after it as they were)
        let mut c = case(
            String::new(),
            "fix",
            b,
            &mut Rng::new(100 + k as u64),
            0.2,
            &[],
        );
        c.solution = None;
        f.push("moved", k, c);
    }
}

fn externals(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "external",
        out,
    };
    for k in 0..8 {
        let mut b = Builder::default();
        let y = rng.range(-10.0, 10.0);
        let ext = b.external(Geometry::Line {
            start: [-30.0, y],
            end: [30.0, y + 5.0],
        });
        let ec = b.external(Geometry::Circle {
            center: [0.0, 20.0],
            radius: 5.0,
        });
        let on = |x: f64| [x, y + 5.0 * (x + 30.0) / 60.0];
        let l = b.line(on(-10.0), on(10.0));
        b.r2(K::Collinear, edge(l), edge(ext));
        b.measured(K::Distance, edge(l), None);
        b.dim(K::DistanceX, origin(), Some(at(l, Pos::Start)), -10.0);
        let c = b.circle([0.0, 20.0], 5.0);
        b.r2(K::Concentric, edge(c), edge(ec));
        b.r2(K::Equal, edge(c), edge(ec));
        let s = case(String::new(), "external", b, rng, 0.2, &[]);
        f.push("drawn", k, s);
    }
}

fn malformed(out: &mut Vec<Case>, _rng: &mut Rng) {
    let mut f = Family {
        name: "malformed",
        out,
    };
    let base = || {
        let mut b = Builder::default();
        let l = b.line([0.0, 0.0], [10.0, 0.0]);
        let c = b.circle([5.0, 5.0], 2.0);
        let p = b.point([1.0, 1.0]);
        (b, l, c, p)
    };
    let bad: Vec<(K, GeoRef, Option<GeoRef>, Option<f64>)> = {
        let (_, l, c, p) = base();
        vec![
            (K::Parallel, edge(l), Some(edge(c)), None),
            (K::Radius, edge(l), None, Some(3.0)),
            (K::Horizontal, edge(c), None, None),
            (K::Distance, edge(c), None, Some(3.0)),
            (K::Equal, edge(l), Some(edge(c)), None),
            (K::Midpoint, at(p, Pos::Start), Some(edge(c)), None),
        ]
    };
    for (k, (kind, a, s, v)) in bad.into_iter().enumerate() {
        let (mut b, l, _, p) = base();
        b.r2(K::Coincident, at(l, Pos::Start), origin());
        b.rel(kind, a, s, None, v);
        b.r1(K::Horizontal, edge(l));
        let _ = p;
        let c = Case {
            name: String::new(),
            family: "malformed".into(),
            state: b.s,
            solution: None,
            timed: false,
            picked: None,
        };
        f.push("relation", k, c);
    }
}

/// A chain of a line, two arcs and a line, each leaving the one before
/// tangent, end to end: a left turn, then a right one (an S).
fn arcs(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family { name: "arcs", out };
    for k in 0..14 {
        let mut b = Builder::default();
        let p0 = [rng.range(-30.0, 30.0), rng.range(-30.0, 30.0)];
        let th0 = rng.range(-PI, PI);
        let (l0, l3) = (rng.range(8.0, 30.0), rng.range(8.0, 30.0));
        let (r1, r2) = (rng.range(4.0, 20.0), rng.range(4.0, 20.0));
        let (s1, s2) = (rng.range(0.4, 2.4), rng.range(0.4, 2.4));
        let d0 = [th0.cos(), th0.sin()];
        let e0 = [p0[0] + l0 * d0[0], p0[1] + l0 * d0[1]];
        let line0 = b.line(p0, e0);
        // the left turn: its centre on the left, counter-clockwise from e0
        let c1 = [e0[0] - r1 * d0[1], e0[1] + r1 * d0[0]];
        let a0 = th0 - FRAC_PI_2;
        let arc1 = b.arc(c1, r1, a0, a0 + s1);
        let e1 = [c1[0] + r1 * (a0 + s1).cos(), c1[1] + r1 * (a0 + s1).sin()];
        let th1 = th0 + s1;
        // the right turn: its centre on the right; counter-clockwise, the
        // arc runs from where the way leaves it back to e1
        let c2 = [e1[0] + r2 * th1.sin(), e1[1] - r2 * th1.cos()];
        let b1 = th1 + FRAC_PI_2;
        let arc2 = b.arc(c2, r2, b1 - s2, b1);
        let e2 = [c2[0] + r2 * (b1 - s2).cos(), c2[1] + r2 * (b1 - s2).sin()];
        let th2 = th1 - s2;
        let line3 = b.line(e2, [e2[0] + l3 * th2.cos(), e2[1] + l3 * th2.sin()]);
        b.r2(K::Tangent, at(line0, Pos::End), at(arc1, Pos::Start));
        b.r2(K::Tangent, at(arc1, Pos::End), at(arc2, Pos::End));
        b.r2(K::Tangent, at(arc2, Pos::Start), at(line3, Pos::Start));
        b.dim(K::DistanceX, origin(), Some(at(line0, Pos::Start)), p0[0]);
        b.dim(K::DistanceY, origin(), Some(at(line0, Pos::Start)), p0[1]);
        b.measured(K::Angle, edge(line0), None);
        b.dim(K::Distance, edge(line0), None, l0);
        let rad = b.dim(K::Radius, edge(arc1), None, r1);
        b.dim(K::Diameter, edge(arc2), None, 2.0 * r2);
        b.measured(K::Angle, edge(arc1), None);
        let span2 = b.measured(K::Angle, edge(arc2), None);
        b.dim(K::Distance, edge(line3), None, l3);
        // the first line tangent to the first arc's circle: implied
        let red = [(K::Tangent, edge(line0), Some(edge(arc1)), None)];
        f.all(k, b, rng, 0.15, &red, Some((rad, r1 + 2.0)), Some(span2));
    }
}

/// Regular polygons round a construction circle: corners on it, sides
/// equal, the circle placed and sized, one side's direction held.
fn polygons(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "polygon",
        out,
    };
    for k in 0..10 {
        let n = 5 + k % 4;
        let c = [rng.range(-30.0, 30.0), rng.range(-30.0, 30.0)];
        let r = rng.range(8.0, 40.0);
        let turn = rng.range(-PI, PI);
        let pts: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                let a = turn + i as f64 * TAU / n as f64;
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            })
            .collect();
        let mut b = Builder::default();
        let ring = b.circle(c, r);
        b.s.geometry[ring as usize].construction = true;
        let sides = outline(&mut b, &pts);
        for side in &sides {
            b.r2(K::PointOnCurve, at(*side, Pos::Start), edge(ring));
        }
        for side in &sides[1..] {
            b.r2(K::Equal, edge(*side), edge(sides[0]));
        }
        b.dim(K::DistanceX, origin(), Some(at(ring, Pos::Mid)), c[0]);
        b.dim(K::DistanceY, origin(), Some(at(ring, Pos::Mid)), c[1]);
        let rad = b.dim(K::Radius, edge(ring), None, r);
        let dir = b.measured(K::Angle, edge(sides[0]), None);
        // the last side equal to the second: the chain of equals implies it
        let red = [(K::Equal, edge(sides[n - 1]), Some(edge(sides[1])), None)];
        f.all(k, b, rng, 0.3, &red, Some((rad, r + 3.0)), Some(dir));
    }
}

/// A point on each kind of curve, the curve fully defined and the point
/// held at its x: on a line (and one past its end, on the line but not
/// the segment), a circle, an arc, an ellipse, an arc of one, a B-spline.
fn points_on(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family { name: "on", out };
    for k in 0..24 {
        let mut b = Builder::default();
        let side = if (k / 6) % 2 == 0 { 0.0 } else { PI };
        let (curve, p) = match k % 6 {
            0 => {
                let s = [rng.range(-20.0, 20.0), rng.range(-20.0, 20.0)];
                let th = rng.range(0.3, 1.2) + side;
                let len = rng.range(10.0, 40.0);
                let d = [th.cos(), th.sin()];
                let l = b.line(s, [s[0] + len * d[0], s[1] + len * d[1]]);
                b.dim(K::DistanceX, origin(), Some(at(l, Pos::Start)), s[0]);
                b.dim(K::DistanceY, origin(), Some(at(l, Pos::Start)), s[1]);
                b.measured(K::Angle, edge(l), None);
                b.dim(K::Distance, edge(l), None, len);
                let past = b.point([s[0] + 1.3 * len * d[0], s[1] + 1.3 * len * d[1]]);
                b.r2(K::PointOnCurve, at(past, Pos::Start), edge(l));
                b.measured(K::DistanceX, origin(), Some(at(past, Pos::Start)));
                let t = rng.range(0.2, 0.8);
                (l, [s[0] + t * len * d[0], s[1] + t * len * d[1]])
            }
            1 | 2 => {
                let c = [rng.range(-20.0, 20.0), rng.range(-20.0, 20.0)];
                let r = rng.range(5.0, 25.0);
                let g = if k % 6 == 1 {
                    b.circle(c, r)
                } else {
                    // its start away from where x turns, held at its x
                    let a0 = rng.range(0.3, 1.0) + side;
                    let arc = b.arc(c, r, a0, a0 + rng.range(1.5, 2.2));
                    b.measured(K::Angle, edge(arc), None);
                    b.measured(K::DistanceX, origin(), Some(at(arc, Pos::Start)));
                    arc
                };
                b.dim(K::DistanceX, origin(), Some(at(g, Pos::Mid)), c[0]);
                b.dim(K::DistanceY, origin(), Some(at(g, Pos::Mid)), c[1]);
                b.dim(K::Radius, edge(g), None, r);
                let a = match b.s.geometry[g as usize].geometry {
                    Geometry::Arc {
                        start_angle,
                        end_angle,
                        ..
                    } => start_angle + 0.25 * (end_angle - start_angle),
                    _ => rng.range(0.4, 1.2) + side,
                };
                (g, [c[0] + r * a.cos(), c[1] + r * a.sin()])
            }
            3 | 4 => {
                let c = [rng.range(-20.0, 20.0), rng.range(-20.0, 20.0)];
                let a = rng.range(10.0, 30.0);
                let bb = a * rng.range(0.3, 0.8);
                let phi = rng.range(-0.4, 0.4);
                let t0 = rng.range(0.8, 1.4) + side;
                let e = if k % 6 == 3 {
                    b.geo(
                        Geometry::Ellipse {
                            center: c,
                            major_radius: a,
                            minor_radius: bb,
                            angle: phi,
                        },
                        false,
                    )
                } else {
                    b.geo(
                        Geometry::EllipticalArc {
                            center: c,
                            major_radius: a,
                            minor_radius: bb,
                            angle: phi,
                            start_angle: t0,
                            end_angle: t0 + 1.2,
                        },
                        false,
                    )
                };
                show_ellipse_axes(&mut b, e);
                let (major, minor) = (e + 1, e + 2);
                b.dim(K::DistanceX, origin(), Some(at(e, Pos::Mid)), c[0]);
                b.dim(K::DistanceY, origin(), Some(at(e, Pos::Mid)), c[1]);
                b.dim(K::Distance, edge(major), None, 2.0 * a);
                b.dim(K::Distance, edge(minor), None, 2.0 * bb);
                b.measured(K::Angle, edge(major), None);
                if k % 6 == 4 {
                    b.measured(K::DistanceX, origin(), Some(at(e, Pos::Start)));
                    b.measured(K::DistanceX, origin(), Some(at(e, Pos::End)));
                }
                let t = t0 + 0.6;
                let (u, v) = ([phi.cos(), phi.sin()], [-phi.sin(), phi.cos()]);
                (
                    e,
                    [
                        c[0] + a * t.cos() * u[0] + bb * t.sin() * v[0],
                        c[1] + a * t.cos() * u[1] + bb * t.sin() * v[1],
                    ],
                )
            }
            _ => {
                let n = 4 + k % 3;
                let poles: Vec<[f64; 2]> = (0..n)
                    .map(|i| [i as f64 * rng.range(8.0, 15.0), rng.range(-15.0, 15.0)])
                    .collect();
                let s = b.geo(spline(&poles, 3), false);
                show_control_points(&mut b, s);
                for (i, p) in poles.iter().enumerate() {
                    let c = s + 1 + i as i32;
                    b.dim(K::DistanceX, origin(), Some(at(c, Pos::Mid)), p[0]);
                    b.dim(K::DistanceY, origin(), Some(at(c, Pos::Mid)), p[1]);
                }
                let g = b.s.geometry[s as usize].geometry.clone();
                (s, spline_point(&g, rng.range(0.3, 0.7)))
            }
        };
        let on = b.point(p);
        b.r2(K::PointOnCurve, at(on, Pos::Start), edge(curve));
        let x = b.dim(K::DistanceX, origin(), Some(at(on, Pos::Start)), p[0]);
        // its y: implied
        let red = [(K::DistanceY, origin(), Some(at(on, Pos::Start)), Some(p[1]))];
        f.all(k, b, rng, 0.15, &red, Some((x, p[0] + 3.0)), Some(x));
    }
}

/// Tangency and perpendicularity to a held circle: a line from a held
/// point ending on it tangent (end to curve), a line through its centre
/// (perpendicular to it), an arc touching it inside or outside.
fn tangents(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "tangent",
        out,
    };
    for k in 0..14 {
        let mut b = Builder::default();
        let c = [rng.range(-20.0, 20.0), rng.range(-20.0, 20.0)];
        let r = rng.range(8.0, 25.0);
        let circle = b.circle(c, r);
        b.dim(K::DistanceX, origin(), Some(at(circle, Pos::Mid)), c[0]);
        b.dim(K::DistanceY, origin(), Some(at(circle, Pos::Mid)), c[1]);
        let rad = b.dim(K::Radius, edge(circle), None, r);
        let a = rng.range(-PI, PI);
        let touch = [c[0] + r * a.cos(), c[1] + r * a.sin()];
        let along = rng.range(8.0, 30.0) * if k % 2 == 0 { 1.0 } else { -1.0 };
        let from = [touch[0] + along * a.sin(), touch[1] - along * a.cos()];
        let t = b.line(from, touch);
        b.r2(K::Tangent, at(t, Pos::End), edge(circle));
        b.dim(K::DistanceX, origin(), Some(at(t, Pos::Start)), from[0]);
        let fy = b.dim(K::DistanceY, origin(), Some(at(t, Pos::Start)), from[1]);
        let a2 = rng.range(-PI, PI);
        let near = rng.range(1.2, 2.0) * r;
        let s = [c[0] + near * a2.cos(), c[1] + near * a2.sin()];
        let e = [
            c[0] + (near + 15.0) * a2.cos(),
            c[1] + (near + 15.0) * a2.sin(),
        ];
        let through = b.line(s, e);
        b.r2(K::Perpendicular, edge(through), edge(circle));
        b.dim(K::DistanceX, origin(), Some(at(through, Pos::Start)), s[0]);
        b.dim(K::DistanceY, origin(), Some(at(through, Pos::Start)), s[1]);
        b.dim(K::Distance, edge(through), None, 15.0);
        // the arc's centre held at its x, away from where that is
        // tangential; its start held at its x, away from where x turns
        let inside = k % 3 == 0;
        let ra = if inside {
            r * rng.range(0.2, 0.5)
        } else {
            rng.range(3.0, 12.0)
        };
        let side = if k % 4 < 2 { 0.0 } else { PI };
        let a3 = rng.range(0.4, 1.2) + side;
        let d = if inside { r - ra } else { r + ra };
        let ca = [c[0] + d * a3.cos(), c[1] + d * a3.sin()];
        let s0 = rng.range(0.4, 1.2) + PI - side;
        let arc = b.arc(ca, ra, s0, s0 + rng.range(1.0, 1.8));
        b.r2(K::Tangent, edge(arc), edge(circle));
        b.dim(K::Radius, edge(arc), None, ra);
        b.dim(K::DistanceX, origin(), Some(at(arc, Pos::Mid)), ca[0]);
        b.measured(K::Angle, edge(arc), None);
        b.measured(K::DistanceX, origin(), Some(at(arc, Pos::Start)));
        // the circle's centre on the line through it: implied
        let red = [(
            K::PointOnCurve,
            at(circle, Pos::Mid),
            Some(edge(through)),
            None,
        )];
        f.all(k, b, rng, 0.15, &red, Some((rad, r + 2.0)), Some(fy));
    }
}

/// Lines held to each other: an angle between two, perpendicular,
/// parallel, collinear.
fn angles(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "angles",
        out,
    };
    for k in 0..10 {
        let mut b = Builder::default();
        let p0 = [rng.range(-20.0, 20.0), rng.range(-20.0, 20.0)];
        let th = rng.range(-PI, PI);
        let turn = rng.range(0.3, 2.6) * if k % 2 == 0 { 1.0 } else { -1.0 };
        let lens: Vec<f64> = (0..5).map(|_| rng.range(8.0, 25.0)).collect();
        let dirs = [th, th + turn, th + turn + FRAC_PI_2, th];
        let mut pts = vec![p0];
        for i in 0..4 {
            let p = pts[i];
            pts.push([
                p[0] + lens[i] * dirs[i].cos(),
                p[1] + lens[i] * dirs[i].sin(),
            ]);
        }
        let lines: Vec<i32> = (0..4).map(|i| b.line(pts[i], pts[i + 1])).collect();
        for i in 0..3 {
            b.r2(
                K::Coincident,
                at(lines[i], Pos::End),
                at(lines[i + 1], Pos::Start),
            );
        }
        b.dim(
            K::DistanceX,
            origin(),
            Some(at(lines[0], Pos::Start)),
            p0[0],
        );
        b.dim(
            K::DistanceY,
            origin(),
            Some(at(lines[0], Pos::Start)),
            p0[1],
        );
        b.measured(K::Angle, edge(lines[0]), None);
        let between = b.measured(K::Angle, edge(lines[0]), Some(edge(lines[1])));
        b.r2(K::Perpendicular, edge(lines[2]), edge(lines[1]));
        b.r2(K::Parallel, edge(lines[3]), edge(lines[0]));
        let len = b.dim(K::Distance, edge(lines[0]), None, lens[0]);
        for i in 1..4 {
            b.dim(K::Distance, edge(lines[i]), None, lens[i]);
        }
        // one more on the first's line, behind its start
        let back = -lens[4] - 5.0;
        let s = [p0[0] + back * th.cos(), p0[1] + back * th.sin()];
        let col = b.line(s, [s[0] + lens[4] * th.cos(), s[1] + lens[4] * th.sin()]);
        b.r2(K::Collinear, edge(col), edge(lines[0]));
        b.dim(
            K::Distance,
            at(col, Pos::End),
            Some(at(lines[0], Pos::Start)),
            5.0,
        );
        b.dim(K::Distance, edge(col), None, lens[4]);
        // parallel to the line it is collinear with: implied
        let red = [(K::Parallel, edge(col), Some(edge(lines[0])), None)];
        f.all(
            k,
            b,
            rng,
            0.15,
            &red,
            Some((len, lens[0] + 3.0)),
            Some(between),
        );
    }
}

/// Relations of more than one row, some of them implied by the others:
/// a coincidence whose x is held already, circles made concentric whose
/// centres share an x already. Fully defined, each partly redundant.
fn partial(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family {
        name: "partial",
        out,
    };
    for k in 0..8 {
        let mut b = Builder::default();
        let p = [rng.range(-20.0, 20.0), rng.range(-20.0, 20.0)];
        let q = [p[0] + rng.range(8.0, 30.0), p[1] + rng.range(-15.0, 15.0)];
        let l = b.line(p, q);
        b.dim(K::DistanceX, origin(), Some(at(l, Pos::Start)), p[0]);
        b.dim(K::DistanceY, origin(), Some(at(l, Pos::Start)), p[1]);
        b.dim(K::DistanceX, origin(), Some(at(l, Pos::End)), q[0]);
        b.dim(K::DistanceY, origin(), Some(at(l, Pos::End)), q[1]);
        let m = b.point(q);
        b.dim(K::DistanceX, origin(), Some(at(m, Pos::Start)), q[0]);
        b.r2(K::Coincident, at(m, Pos::Start), at(l, Pos::End));
        let c = [p[0] - rng.range(5.0, 15.0), p[1] + rng.range(5.0, 15.0)];
        let (r1, r2) = (rng.range(3.0, 8.0), rng.range(9.0, 14.0));
        let c1 = b.circle(c, r1);
        let c2 = b.circle(c, r2);
        b.dim(K::DistanceX, origin(), Some(at(c1, Pos::Mid)), c[0]);
        b.dim(K::DistanceY, origin(), Some(at(c1, Pos::Mid)), c[1]);
        b.dim(K::Radius, edge(c1), None, r1);
        b.dim(K::Radius, edge(c2), None, r2);
        b.dim(K::DistanceX, origin(), Some(at(c2, Pos::Mid)), c[0]);
        b.r2(K::Concentric, edge(c2), edge(c1));
        let drawn = case(String::new(), "partial", b.clone(), rng, 0.2, &[]);
        f.push("drawn", k, drawn);
        let solved = case(String::new(), "partial", b, rng, 0.0, &[]);
        f.push("solved", k, solved);
    }
}

/// A B-spline held equal to an external one (the app's patch 0009): its
/// poles and weights the external's; a point on it held at its x.
fn copies(out: &mut Vec<Case>, rng: &mut Rng) {
    let mut f = Family { name: "copy", out };
    for k in 0..6 {
        let n = 4 + k % 3;
        let poles: Vec<[f64; 2]> = (0..n)
            .map(|i| [i as f64 * rng.range(8.0, 15.0), rng.range(-15.0, 15.0)])
            .collect();
        let g = spline(&poles, 3);
        let mut b = Builder::default();
        let ext = b.external(g.clone());
        let s = b.geo(g.clone(), false);
        b.r2(K::Equal, edge(s), edge(ext));
        let p = spline_point(&g, rng.range(0.3, 0.7));
        let on = b.point(p);
        b.r2(K::PointOnCurve, at(on, Pos::Start), edge(s));
        let x = b.dim(K::DistanceX, origin(), Some(at(on, Pos::Start)), p[0]);
        let red = [(K::DistanceY, origin(), Some(at(on, Pos::Start)), Some(p[1]))];
        f.all(k, b, rng, 0.2, &red, Some((x, p[0] + 2.0)), Some(x));
    }
}

/// A relation added between two picks of free geometry, picked in each
/// order: two lines made perpendicular,
/// parallel, collinear or equal, a line and an arc tangent apart and where
/// they meet, two ends coincident, a line's end at another's middle or on
/// it, a circle and an arc concentric, two arcs equal and tangent. Drawn
/// as a user draws them, the relation not holding; its last, `picked`
/// saying which reference was picked first. The engine keeps that one put
/// and turns or slides the other, its shape kept where it can. A stream of its own (a family added
/// after the others changes none of theirs).
fn relating(out: &mut Vec<Case>) {
    let mut rng = Rng::new(41);
    let mut f = Family {
        name: "relate",
        out,
    };
    let variants = [
        "perpendicular",
        "parallel",
        "collinear",
        "equal",
        "tangent",
        "joint",
        "coincident",
        "midpoint",
        "on",
        "concentric",
        "arcs",
        "circles",
    ];
    for variant in variants {
        for drawing in 0..2 {
            let mut b = Builder::default();
            let mut r = |a: f64, b: f64| rng.range(a, b);
            // a line about `c`, `len` long, at angle `t`
            let line_at = |b: &mut Builder, c: [f64; 2], len: f64, t: f64| {
                let (dx, dy) = (0.5 * len * t.cos(), 0.5 * len * t.sin());
                b.line([c[0] - dx, c[1] - dy], [c[0] + dx, c[1] + dy])
            };
            let (kind, refs): (K, Vec<GeoRef>) = match variant {
                "perpendicular" | "parallel" | "collinear" | "equal" => {
                    let t = r(-0.6, 0.6);
                    let turn = r(0.2, 0.5) * if drawing == 0 { 1.0 } else { -1.0 };
                    let a = line_at(&mut b, [r(-40.0, -20.0), r(5.0, 20.0)], r(25.0, 40.0), t);
                    let c = line_at(
                        &mut b,
                        [r(5.0, 25.0), r(-15.0, 5.0)],
                        r(15.0, 30.0),
                        t + turn,
                    );
                    let kind = match variant {
                        "perpendicular" => K::Perpendicular,
                        "parallel" => K::Parallel,
                        "collinear" => K::Collinear,
                        _ => K::Equal,
                    };
                    (kind, vec![edge(a), edge(c)])
                }
                "tangent" => {
                    let t = r(-0.4, 0.4);
                    let a = line_at(&mut b, [0.0, 0.0], r(30.0, 45.0), t);
                    let rad = r(5.0, 10.0);
                    let gap = r(3.0, 8.0) * if drawing == 0 { 1.0 } else { -1.0 };
                    let n = [-t.sin(), t.cos()];
                    let side = rad + gap.abs();
                    let s = gap.signum();
                    let c = [r(-6.0, 6.0) + s * side * n[0], s * side * n[1]];
                    let a0 = r(0.0, 6.0);
                    let arc = b.arc(c, rad, a0, a0 + r(1.0, 2.5));
                    (K::Tangent, vec![edge(a), edge(arc)])
                }
                "joint" => {
                    let len = r(15.0, 30.0);
                    let a = b.line([-len, 0.0], [0.0, 0.0]);
                    // an arc from the line's end, turned off its tangent
                    let off = r(0.3, 0.6) * if drawing == 0 { 1.0 } else { -1.0 };
                    let rad = r(8.0, 15.0);
                    let c = [rad * off.sin(), rad * off.cos()];
                    let a0 = -std::f64::consts::FRAC_PI_2 - off;
                    let arc = b.arc(c, rad, a0, a0 + r(0.8, 1.6));
                    (K::Tangent, vec![at(a, Pos::End), at(arc, Pos::Start)])
                }
                "coincident" => {
                    let a = line_at(
                        &mut b,
                        [r(-30.0, -15.0), r(-5.0, 5.0)],
                        r(20.0, 30.0),
                        r(-0.5, 0.5),
                    );
                    let c = line_at(
                        &mut b,
                        [r(15.0, 30.0), r(5.0, 20.0)],
                        r(15.0, 25.0),
                        r(1.0, 2.0),
                    );
                    (K::Coincident, vec![at(a, Pos::End), at(c, Pos::Start)])
                }
                "midpoint" | "on" => {
                    let a = line_at(
                        &mut b,
                        [r(-10.0, 10.0), r(10.0, 20.0)],
                        r(40.0, 60.0),
                        r(-0.3, 0.3),
                    );
                    let c = line_at(
                        &mut b,
                        [r(-5.0, 5.0), r(-20.0, -10.0)],
                        r(15.0, 25.0),
                        r(0.6, 1.2),
                    );
                    let kind = if variant == "midpoint" {
                        K::Midpoint
                    } else {
                        K::PointOnCurve
                    };
                    (kind, vec![at(c, Pos::End), edge(a)])
                }
                "concentric" => {
                    let c1 = b.circle([r(-10.0, 0.0), r(-5.0, 5.0)], r(4.0, 8.0));
                    let a0 = r(0.0, 3.0);
                    let c2 = b.arc(
                        [r(5.0, 15.0), r(0.0, 10.0)],
                        r(9.0, 14.0),
                        a0,
                        a0 + r(1.0, 2.0),
                    );
                    (K::Concentric, vec![edge(c1), edge(c2)])
                }
                _ => {
                    let a0 = r(-0.5, 0.5);
                    let c1 = b.arc([0.0, 0.0], r(8.0, 12.0), a0, a0 + r(1.0, 2.0));
                    let a1 = r(2.0, 4.0);
                    let c2 = b.arc(
                        [r(25.0, 35.0), r(-5.0, 5.0)],
                        r(4.0, 7.0),
                        a1,
                        a1 + r(1.0, 2.0),
                    );
                    let kind = if variant == "arcs" {
                        K::Equal
                    } else {
                        K::Tangent
                    };
                    (kind, vec![edge(c1), edge(c2)])
                }
            };
            b.r2(kind, refs[0], refs[1]);
            for (k, picked) in [RefSlot::First, RefSlot::Second].into_iter().enumerate() {
                let mut c = case(String::new(), "relate", b.clone(), &mut rng, 0.0, &[]);
                c.solution = None;
                c.picked = Some(picked);
                f.push(variant, 2 * drawing + k, c);
            }
        }
    }
}

/// A B-spline through points as the Spline tool draws it, its control
/// points not shown, so nothing holds its weights (they are no freedoms
/// while it is plain). Alone (`free`); then held, its start on the origin, its
/// end and a point on it for each control point's freedom left placed by
/// their coordinates: fully defined. A stream of its
/// own.
fn through(out: &mut Vec<Case>) {
    let mut rng = Rng::new(43);
    let mut f = Family {
        name: "through",
        out,
    };
    for k in 0..6 {
        let n = 4 + k % 3;
        let poles: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                if i == 0 {
                    [0.0, 0.0]
                } else {
                    [
                        i as f64 * rng.range(8.0, 14.0),
                        rng.range(-12.0, 12.0) + if i % 2 == 0 { 0.0 } else { 8.0 },
                    ]
                }
            })
            .collect();
        let g = spline(&poles, 3);
        let mut alone = Builder::default();
        alone.geo(g.clone(), false);
        let free = case(String::new(), "through", alone, &mut rng, 0.0, &[]);
        f.push("free", k, free);
        let mut b = Builder::default();
        let s = b.geo(g.clone(), false);
        b.r2(K::Coincident, at(s, Pos::Start), origin());
        let place = |b: &mut Builder, p: [f64; 2]| {
            let q = b.point(p);
            b.dim(K::DistanceX, origin(), Some(at(q, Pos::Start)), p[0]);
            b.dim(K::DistanceY, origin(), Some(at(q, Pos::Start)), p[1]);
            q
        };
        let end = place(&mut b, poles[n - 1]);
        b.r2(K::Coincident, at(s, Pos::End), at(end, Pos::Start));
        let inner = 2 * n - 4;
        for i in 0..inner {
            let u = (i + 1) as f64 / (inner + 1) as f64;
            let q = place(&mut b, spline_point(&g, u));
            b.r2(K::PointOnCurve, at(q, Pos::Start), edge(s));
        }
        f.all(k, b, &mut rng, 0.1, &[], None, None);
    }
}

/// A case with no solution known: the sketch as it stands, its relations
/// carrying the datum that was changed after it was drawn.
fn plain_case(b: Builder, family: &str) -> Case {
    Case {
        name: String::new(),
        family: family.into(),
        state: b.s,
        solution: None,
        timed: false,
        picked: None,
    }
}

/// Distances and tangents with a side or a way in or out: drawn on
/// one side, then a datum changed past the value that would turn the side
/// over, the geometry left as it was drawn. The side is kept: a line just
/// inside a circle stays inside when the circle grows, a point left of a
/// line stays left when the line turns, a small circle stays the smaller.
/// A stream of its own (the families before are not changed by it).
fn oriented(out: &mut Vec<Case>) {
    let mut f = Family {
        name: "oriented",
        out,
    };
    let factors = [0.3, 0.6, 1.0, 2.0, 5.0, 10.0];
    // a vertical line a gap from a circle's rim, outside or inside; the
    // circle's radius made `x` times what it was drawn at
    for (k, &x) in factors.iter().enumerate() {
        for (variant, inside) in [("line-out", false), ("line-in", true)] {
            for left in [false, true] {
                let (r0, gap) = (20.0, 4.0);
                let side = if left { -1.0 } else { 1.0 };
                let xl = side * if inside { r0 - gap } else { r0 + gap };
                let mut b = Builder::default();
                let c = b.circle([0.0, 0.0], r0);
                b.r2(K::Coincident, at(c, Pos::Mid), origin());
                let l = b.line([xl, -15.0], [xl, 15.0]);
                b.r1(K::Vertical, edge(l));
                b.dim(K::DistanceY, origin(), Some(at(l, Pos::Start)), -15.0);
                b.dim(K::DistanceY, origin(), Some(at(l, Pos::End)), 15.0);
                b.dim(K::Distance, edge(c), Some(edge(l)), gap);
                b.dim(K::Radius, edge(c), None, r0 * x);
                let name = format!("{variant}{}", if left { "-left" } else { "" });
                f.push(&name, k, plain_case(b, "oriented"));
            }
        }
    }
    // a point a distance from a line on one side of it; the line turned
    // by its angle datum to `turn` degrees, the point held at its x
    for (k, turn) in [30.0, 100.0, 170.0, 200.0, 280.0, 350.0]
        .into_iter()
        .enumerate()
    {
        for (variant, below) in [("point-right", true), ("point-left", false)] {
            let (len, d) = (30.0, 6.0);
            let side = if below { -1.0 } else { 1.0 };
            let a0 = 20.0f64.to_radians();
            let (u, n) = ([a0.cos(), a0.sin()], [-a0.sin(), a0.cos()]);
            let mid = 0.5 * len;
            let p = [mid * u[0] + side * d * n[0], mid * u[1] + side * d * n[1]];
            let mut b = Builder::default();
            let l = b.line([0.0, 0.0], [len * u[0], len * u[1]]);
            let q = b.point(p);
            b.r2(K::Coincident, at(l, Pos::Start), origin());
            b.dim(K::Distance, edge(l), None, len);
            b.dim(K::Angle, edge(l), None, turn);
            b.dim(K::DistanceX, origin(), Some(at(q, Pos::Start)), p[0]);
            b.dim(K::Distance, at(q, Pos::Start), Some(edge(l)), d);
            f.push(variant, k, plain_case(b, "oriented"));
        }
    }
    // two circles a rim distance apart: one inside the other (concentric
    // or not) or apart; the small one's radius made `x` times
    for (k, &x) in factors.iter().enumerate() {
        for (variant, concentric, inside) in [
            ("circles-concentric", true, true),
            ("circles-inside", false, true),
            ("circles-apart", false, false),
        ] {
            let (big, small, gap) = (22.0, 10.0, 3.0);
            // inside, a small circle made as big as the big one has no
            // inside left to be in
            if inside && small * x + gap >= big {
                continue;
            }
            let mut b = Builder::default();
            // concentric, the big one's radius is the distance's to find
            let big = if concentric { small + gap } else { big };
            let bg = b.circle([0.0, 0.0], big);
            b.r2(K::Coincident, at(bg, Pos::Mid), origin());
            if !concentric {
                b.dim(K::Radius, edge(bg), None, big);
            }
            let off = if concentric {
                0.0
            } else if inside {
                big - small - gap
            } else {
                big + small + gap
            };
            let sm = b.circle([off, 0.0], small);
            if concentric {
                b.r2(K::Coincident, at(sm, Pos::Mid), at(bg, Pos::Mid));
            } else {
                b.dim(K::DistanceY, origin(), Some(at(sm, Pos::Mid)), 0.0);
            }
            b.dim(K::Distance, edge(sm), Some(edge(bg)), gap);
            b.dim(K::Radius, edge(sm), None, small * x);
            f.push(variant, k, plain_case(b, "oriented"));
        }
    }
    // tangent circles, touching inside or outside; the second's radius
    // made `x` times, the first's centre and radius and the second's
    // centre's direction held
    for (k, &x) in factors.iter().enumerate() {
        for (variant, inside) in [("tangent-out", false), ("tangent-in", true)] {
            let (r1, r2) = (18.0, if inside { 7.0 } else { 9.0 });
            let d = if inside { r1 - r2 } else { r1 + r2 };
            let a = 0.5f64;
            let mut b = Builder::default();
            let c1 = b.circle([0.0, 0.0], r1);
            b.r2(K::Coincident, at(c1, Pos::Mid), origin());
            b.dim(K::Radius, edge(c1), None, r1);
            let c2 = b.circle([d * a.cos(), d * a.sin()], r2);
            b.r2(K::Tangent, edge(c1), edge(c2));
            let ray = b.line([0.0, 0.0], [d * a.cos(), d * a.sin()]);
            b.s.geometry[ray as usize].construction = true;
            b.r2(K::Coincident, at(ray, Pos::Start), at(c1, Pos::Mid));
            b.r2(K::Coincident, at(ray, Pos::End), at(c2, Pos::Mid));
            b.dim(K::Angle, edge(ray), None, a.to_degrees());
            b.dim(K::Radius, edge(c2), None, r2 * x);
            f.push(variant, k, plain_case(b, "oriented"));
        }
    }
    // a line tangent to a circle on one side; the circle's radius made
    // `x` times, the line's direction and its place held
    for (k, &x) in factors.iter().enumerate() {
        for (variant, left) in [("tangent-line-right", false), ("tangent-line-left", true)] {
            let r0 = 12.0;
            let side = if left { -1.0 } else { 1.0 };
            let mut b = Builder::default();
            let c = b.circle([0.0, 0.0], r0);
            b.r2(K::Coincident, at(c, Pos::Mid), origin());
            let l = b.line([side * r0, -20.0], [side * r0, 20.0]);
            b.r1(K::Vertical, edge(l));
            b.r2(K::Tangent, edge(l), edge(c));
            b.dim(K::DistanceY, origin(), Some(at(l, Pos::Start)), -20.0);
            b.dim(K::DistanceY, origin(), Some(at(l, Pos::End)), 20.0);
            b.dim(K::Radius, edge(c), None, r0 * x);
            f.push(variant, k, plain_case(b, "oriented"));
        }
    }
}

/// Sketches that start where a solver is weakest: a line, a circle, a
/// pair of points of no size given one; lines exactly or almost parallel
/// made perpendicular (and the other way round); concentric circles made
/// tangent; dimensions of zero. The engine should solve what it can. A stream of its own.
fn starts(out: &mut Vec<Case>) {
    let mut f = Family { name: "start", out };
    let mut k = 0;
    let mut add = |f: &mut Family, variant: &str, b: Builder| {
        f.push(variant, k, plain_case(b, "start"));
        k += 1;
    };
    for r in [5.0, 0.001, 1000.0] {
        let mut b = Builder::default();
        let c = b.circle([2.0, 3.0], 0.0);
        b.dim(K::Radius, edge(c), None, r);
        add(&mut f, "circle-no-radius", b);
    }
    {
        let mut b = Builder::default();
        let p = b.point([1.0, 1.0]);
        let q = b.point([1.0, 1.0]);
        b.dim(K::Distance, at(p, Pos::Start), Some(at(q, Pos::Start)), 3.0);
        add(&mut f, "points-on-one-place", b);
    }
    {
        let mut b = Builder::default();
        let a = b.arc([0.0, 0.0], 0.0, 0.0, 1.0);
        b.dim(K::Radius, edge(a), None, 4.0);
        add(&mut f, "arc-no-radius", b);
    }
    // lines a hair from parallel, made perpendicular, and the reverse
    for eps in [1e-3, 1e-6, 1e-9, 0.0] {
        for (variant, kind, perp) in [
            ("parallel-made-perpendicular", K::Perpendicular, false),
            ("perpendicular-made-parallel", K::Parallel, true),
        ] {
            let mut b = Builder::default();
            let a = b.line([0.0, 0.0], [10.0, 0.0]);
            let c = if perp {
                b.line([2.0, 4.0], [2.0 + 10.0 * eps, 14.0])
            } else {
                b.line([2.0, 4.0], [12.0, 4.0 + 10.0 * eps])
            };
            b.r2(kind, edge(a), edge(c));
            add(&mut f, variant, b);
        }
    }
    {
        // tangent circles concentric
        let mut b = Builder::default();
        let c1 = b.circle([0.0, 0.0], 10.0);
        let c2 = b.circle([0.0, 0.0], 4.0);
        b.r2(K::Tangent, edge(c1), edge(c2));
        add(&mut f, "concentric-made-tangent", b);
    }
    // dimensions of zero
    for kind in [K::Radius, K::Diameter] {
        let mut b = Builder::default();
        let c = b.circle([0.0, 0.0], 5.0);
        b.dim(kind, edge(c), None, 0.0);
        add(&mut f, "round-dimension-of-zero", b);
    }
    {
        let mut b = Builder::default();
        let l = b.line([0.0, 0.0], [10.0, 2.0]);
        b.dim(K::Distance, edge(l), None, 0.0);
        add(&mut f, "length-of-zero", b);
        let mut b = Builder::default();
        let p = b.point([1.0, 2.0]);
        let q = b.point([4.0, 6.0]);
        b.dim(K::Distance, at(p, Pos::Start), Some(at(q, Pos::Start)), 0.0);
        add(&mut f, "distance-of-zero", b);
    }
}

/// The families' hard variants: rectangles of
/// every proportion and scale, regular polygons of three sides and twenty
/// of a hair's size and a hall's, ellipses from a needle to nearly round at
/// every turn, circles touching three ways one of them a hundredth of
/// another, slots a hair wide and a hair long, triangles with an angle of
/// three hundredths of a radian. Each fully defined round a solution and
/// drawn off it, with the variants of a family (solved, redundant,
/// conflicting, a relation left out). A stream of its own.
fn hard(out: &mut Vec<Case>) {
    let mut rng = Rng::new(61);
    let mut f = Family { name: "hard", out };
    let mut k = 0usize;
    // rectangles: needles, specks and halls, far from the origin
    for (w, h, x, y) in [
        (1000.0, 1.0, 0.0, 0.0),
        (1.0, 1000.0, -3.0, 2.0),
        (0.01, 0.02, 0.5, 0.25),
        (5000.0, 3000.0, -2000.0, 1000.0),
        (30.0, 30.0, 5.0e4, -5.0e4),
        (0.004, 40.0, 0.0, 0.0),
    ] {
        let mut b = Builder::default();
        let l = outline(&mut b, &[[x, y], [x + w, y], [x + w, y + h], [x, y + h]]);
        b.r1(K::Horizontal, edge(l[0]));
        b.r1(K::Horizontal, edge(l[2]));
        b.r1(K::Vertical, edge(l[1]));
        b.r1(K::Vertical, edge(l[3]));
        let width = b.dim(K::Distance, edge(l[0]), None, w);
        b.dim(K::Distance, edge(l[1]), None, h);
        b.dim(K::DistanceX, origin(), Some(at(l[0], Pos::Start)), x);
        let anchor = b.dim(K::DistanceY, origin(), Some(at(l[0], Pos::Start)), y);
        let noise = 0.05 * w.min(h);
        f.all(
            k,
            b,
            &mut rng,
            noise,
            &[],
            Some((width, w * 1.5)),
            Some(anchor),
        );
        k += 1;
    }
    // regular polygons: three sides and twenty, a hair across and a hall
    for (n, r) in [
        (3usize, 300.0f64),
        (20, 0.01),
        (20, 250.0),
        (12, 7.0),
        (3, 0.01),
    ] {
        let c = [
            rng.range(-30.0, 30.0) * r.min(1.0),
            rng.range(-30.0, 30.0) * r.min(1.0),
        ];
        let turn = rng.range(-PI, PI);
        let pts: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                let a = turn + i as f64 * TAU / n as f64;
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            })
            .collect();
        let mut b = Builder::default();
        let ring = b.circle(c, r);
        b.s.geometry[ring as usize].construction = true;
        let sides = outline(&mut b, &pts);
        for side in &sides {
            b.r2(K::PointOnCurve, at(*side, Pos::Start), edge(ring));
        }
        for side in &sides[1..] {
            b.r2(K::Equal, edge(*side), edge(sides[0]));
        }
        b.dim(K::DistanceX, origin(), Some(at(ring, Pos::Mid)), c[0]);
        b.dim(K::DistanceY, origin(), Some(at(ring, Pos::Mid)), c[1]);
        let rad = b.dim(K::Radius, edge(ring), None, r);
        let dir = b.measured(K::Angle, edge(sides[0]), None);
        f.all(
            k,
            b,
            &mut rng,
            0.05 * r,
            &[],
            Some((rad, r * 1.2)),
            Some(dir),
        );
        k += 1;
    }
    // ellipses with their axes: a needle, nearly round, every turn
    for (a, ratio, phi) in [
        (40.0, 0.02, 0.0),
        (40.0, 0.98, 0.7),
        (40.0, 0.1, -1.4),
        (0.05, 0.5, 1.5),
        (3000.0, 0.3, 0.2),
        (12.0, 0.9, -0.3),
    ] {
        let bb = a * ratio;
        let c = [rng.range(-1.0, 1.0) * a, rng.range(-1.0, 1.0) * a];
        let mut b = Builder::default();
        let e = b.geo(
            Geometry::Ellipse {
                center: c,
                major_radius: a,
                minor_radius: bb,
                angle: phi,
            },
            false,
        );
        show_ellipse_axes(&mut b, e);
        let (major, minor) = (e + 1, e + 2);
        b.dim(K::DistanceX, origin(), Some(at(e, Pos::Mid)), c[0]);
        b.dim(K::DistanceY, origin(), Some(at(e, Pos::Mid)), c[1]);
        let len = b.dim(K::Distance, edge(major), None, 2.0 * a);
        b.dim(K::Distance, edge(minor), None, 2.0 * bb);
        b.dim(K::Angle, edge(major), None, phi.to_degrees());
        f.all(
            k,
            b,
            &mut rng,
            0.02 * bb,
            &[],
            Some((len, a * 1.4)),
            Some(len),
        );
        k += 1;
    }
    // three circles touching each other, and a line along two of them
    for (r1, r2, r3) in [
        (10.0, 10.0, 10.0),
        (20.0, 0.2, 3.0),
        (200.0, 2.0, 40.0),
        (5.0, 25.0, 1.0),
    ] {
        let mut b = Builder::default();
        let c1 = b.circle([0.0, 0.0], r1);
        let c2 = b.circle([r1 + r2, 0.0], r2);
        // the third touches both, above: by the triangle of their centres
        let (d13, d23, d12) = (r1 + r3, r2 + r3, r1 + r2);
        let x = (d13 * d13 - d23 * d23 + d12 * d12) / (2.0 * d12);
        let y = (d13 * d13 - x * x).max(0.0).sqrt();
        let c3 = b.circle([x, y], r3);
        b.r2(K::Coincident, at(c1, Pos::Mid), origin());
        b.r2(K::Horizontal, at(c1, Pos::Mid), at(c2, Pos::Mid));
        b.r2(K::Tangent, edge(c1), edge(c2));
        b.r2(K::Tangent, edge(c2), edge(c3));
        b.r2(K::Tangent, edge(c3), edge(c1));
        let rad = b.dim(K::Radius, edge(c1), None, r1);
        b.dim(K::Radius, edge(c2), None, r2);
        b.dim(K::Radius, edge(c3), None, r3);
        f.all(
            k,
            b,
            &mut rng,
            0.02 * r1.min(r2).min(r3),
            &[],
            Some((rad, r1 * 1.3)),
            Some(rad),
        );
        k += 1;
    }
    // slots a hair wide and a hair long
    for (len, r, turn) in [
        (500.0f64, 0.5f64, 0.3f64),
        (0.01, 4.0, -0.8),
        (60.0, 30.0, 1.1),
        (900.0, 0.05, 0.0),
    ] {
        let u = [turn.cos(), turn.sin()];
        let n = [-u[1], u[0]];
        let (c0, c1) = ([2.0, 3.0], [2.0 + len * u[0], 3.0 + len * u[1]]);
        let p = |c: [f64; 2], s: f64| [c[0] + s * n[0], c[1] + s * n[1]];
        let mut b = Builder::default();
        let a1 = b.arc(c1, r, turn - FRAC_PI_2, turn + FRAC_PI_2);
        let top = b.line(p(c1, r), p(c0, r));
        let a0 = b.arc(c0, r, turn + FRAC_PI_2, turn + 1.5 * PI);
        let bottom = b.line(p(c0, -r), p(c1, -r));
        b.r2(K::Tangent, at(a1, Pos::End), at(top, Pos::Start));
        b.r2(K::Tangent, at(top, Pos::End), at(a0, Pos::Start));
        b.r2(K::Tangent, at(a0, Pos::End), at(bottom, Pos::Start));
        b.r2(K::Tangent, at(bottom, Pos::End), at(a1, Pos::Start));
        b.r2(K::Equal, edge(a0), edge(a1));
        let rad = b.dim(K::Radius, edge(a0), None, r);
        b.dim(K::Distance, at(a0, Pos::Mid), Some(at(a1, Pos::Mid)), len);
        b.dim(K::Angle, edge(bottom), None, turn.to_degrees());
        b.dim(K::DistanceX, origin(), Some(at(a0, Pos::Mid)), 2.0);
        b.dim(K::DistanceY, origin(), Some(at(a0, Pos::Mid)), 3.0);
        f.all(
            k,
            b,
            &mut rng,
            0.02 * r.min(len),
            &[],
            Some((rad, r * 1.5)),
            Some(rad),
        );
        k += 1;
    }
    // triangles by two angles, one of them a needle's
    for (alpha, beta, base) in [
        (0.03f64, 1.5f64, 100.0),
        (1.4, 1.5, 3.0),
        (0.4, 0.05, 40.0),
        (1.0, 1.0, 0.02),
    ] {
        let gamma = PI - alpha - beta;
        let side = base * beta.sin() / gamma.sin();
        let c = [side * alpha.cos(), side * alpha.sin()];
        let mut b = Builder::default();
        let l = outline(&mut b, &[[0.0, 0.0], [base, 0.0], c]);
        b.r1(K::Horizontal, edge(l[0]));
        b.r2(K::Coincident, at(l[0], Pos::Start), origin());
        let len = b.dim(K::Distance, edge(l[0]), None, base);
        b.measured(K::Angle, at(l[0], Pos::Start), Some(at(l[2], Pos::End)));
        b.measured(K::Angle, at(l[1], Pos::Start), Some(at(l[0], Pos::End)));
        f.all(
            k,
            b,
            &mut rng,
            0.01 * base,
            &[],
            Some((len, base * 1.2)),
            Some(len),
        );
        k += 1;
    }
}

/// One curve of a kind, generic and clear of the others, `slot` and
/// `copy` placing it (so a relation between two of one kind has two
/// apart, neither touching, parallel, concentric or equal by chance).
fn generic(b: &mut Builder, kind: &str, slot: usize, copy: usize) -> i32 {
    let o = [40.0 * slot as f64, 40.0 * copy as f64];
    let at2 = |x: f64, y: f64| [o[0] + x, o[1] + y];
    let tilt = 0.31 + 0.23 * (slot * 2 + copy) as f64;
    match kind {
        "point" => b.point(at2(3.0, 2.0)),
        "line" => b.line(
            at2(0.0, 0.0),
            at2(9.0 * tilt.cos() + 3.0, 9.0 * tilt.sin() + 1.0),
        ),
        "circle" => b.circle(at2(5.0, 6.0), 4.0 + 0.7 * copy as f64 + 0.3 * slot as f64),
        "arc" => b.arc(
            at2(5.0, 6.0),
            5.0 + 0.9 * copy as f64 + 0.4 * slot as f64,
            0.4 + 0.2 * tilt,
            2.3 + 0.3 * tilt,
        ),
        "ellipse" => b.geo(
            Geometry::Ellipse {
                center: at2(4.0, 3.0),
                major_radius: 9.0 + 0.5 * copy as f64,
                minor_radius: 5.0 + 0.3 * slot as f64,
                angle: 0.2 + 0.3 * tilt,
            },
            false,
        ),
        "earc" => b.geo(
            Geometry::EllipticalArc {
                center: at2(4.0, 3.0),
                major_radius: 9.0 + 0.5 * copy as f64,
                minor_radius: 5.0 + 0.3 * slot as f64,
                angle: 0.2 + 0.3 * tilt,
                start_angle: 0.5,
                end_angle: 2.6,
            },
            false,
        ),
        _ => {
            let n = 5;
            let poles: Vec<[f64; 2]> = (0..n)
                .map(|i| at2(i as f64 * 4.0, 6.0 * ((i as f64 * 1.3 + tilt).sin())))
                .collect();
            b.geo(spline(&poles, 3), false)
        }
    }
}

/// Every relation against every kind of reference it could be given,
/// valid or not (the points of curves that have none, an edge where a
/// point is wanted): how the engine reads it (malformed or
/// not, its rows, what it leaves free, redundant against the first of the
/// same, the sketch solved), a case for each. Generic, separated curves;
/// a dimension holds what it measures. A stream of its own, none needed.
fn matrix(out: &mut Vec<Case>) {
    matrix_into(out, |name| name_hash(name).is_multiple_of(6), true);
}

/// Every case of the matrix, the whole product (the exhaustive property
/// test's; the corpus keeps a sixth of them).
pub fn matrix_all() -> Vec<Case> {
    let mut out = vec![];
    matrix_into(&mut out, |_| true, false);
    out
}

/// Whether a relation of this kind is one the corpus gives references that have a
/// point (`true`) or are an edge (`false`), in order. The engine reads any of them:
/// the exhaustive test gives it the rest.
pub fn constructible(kind: K, pattern: &[bool]) -> bool {
    match (kind, pattern) {
        (K::Angle, [_]) | (K::Angle, [false, false]) | (K::Angle, [true, true]) => true,
        (K::Coincident | K::Curvature, [true, true]) => true,
        (K::Collinear | K::Concentric | K::Midpoint | K::Perpendicular, _) => true,
        (K::Tangent | K::Distance | K::Other, _) => true,
        (K::Diameter | K::Fix | K::Radius | K::Vertical, [false]) => true,
        (K::DistanceX | K::DistanceY, [a, b]) => a == b,
        (K::Equal | K::Parallel, [false, false]) => true,
        (K::Horizontal, [false]) | (K::Horizontal, [true, true]) => true,
        (K::PointOnCurve, [a, b]) => a != b,
        (K::Symmetric, [a, b, c]) => (*a && *b) || (*c && (*a || *b)),
        _ => false,
    }
}

/// A name's hash, FNV-1a: which cases the corpus keeps.
fn name_hash(name: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h >> 7
}

fn matrix_into(out: &mut Vec<Case>, keep: impl Fn(&str) -> bool, only_constructible: bool) {
    let mut f = Family {
        name: "matrix",
        out,
    };
    let kinds = [
        "point", "line", "circle", "arc", "ellipse", "earc", "spline",
    ];
    // the references each kind can be given: its edge, its points
    let refs = |kind: &str| -> Vec<Pos> {
        match kind {
            "point" => vec![Pos::Start, Pos::None],
            "line" => vec![Pos::None, Pos::Start, Pos::End, Pos::Mid],
            "circle" | "ellipse" => vec![Pos::None, Pos::Mid, Pos::Start],
            "arc" | "earc" => vec![Pos::None, Pos::Start, Pos::End, Pos::Mid],
            _ => vec![Pos::None, Pos::Start, Pos::End],
        }
    };
    let ones: [(K, bool); 8] = [
        (K::Horizontal, false),
        (K::Vertical, false),
        (K::Fix, false),
        (K::Radius, true),
        (K::Diameter, true),
        (K::Distance, true),
        (K::Angle, true),
        (K::Other, true),
    ];
    let twos: [(K, bool); 15] = [
        (K::Coincident, false),
        (K::Concentric, false),
        (K::Parallel, false),
        (K::Perpendicular, false),
        (K::Tangent, false),
        (K::Collinear, false),
        (K::Equal, false),
        (K::Midpoint, false),
        (K::PointOnCurve, false),
        (K::Horizontal, false),
        (K::Distance, true),
        (K::DistanceX, true),
        (K::DistanceY, true),
        (K::Angle, true),
        (K::Curvature, false),
    ];
    let mut n = 0;
    for (kind, value) in ones {
        for k in kinds {
            for pos in refs(k) {
                // `Other` is a B-spline's weight, made by the kernel only
                // with the curve's control points: it has no other form
                if only_constructible
                    && (kind == K::Other || !constructible(kind, &[pos != Pos::None]))
                {
                    n += 1;
                    continue;
                }
                let mut b = Builder::default();
                let c = generic(&mut b, k, 0, 0);
                if value {
                    b.measured(kind, at(c, pos), None);
                } else {
                    b.r1(kind, at(c, pos));
                }
                let name = format!("{kind:?}-{k}-{pos:?}");
                f.push(&name, n, plain_case(b, "matrix"));
                n += 1;
            }
        }
    }
    for (kind, value) in twos {
        for k1 in kinds {
            for k2 in kinds {
                for p1 in refs(k1) {
                    for p2 in refs(k2) {
                        let pattern = [p1 != Pos::None, p2 != Pos::None];
                        if only_constructible && !constructible(kind, &pattern) {
                            n += 1;
                            continue;
                        }
                        let mut b = Builder::default();
                        let c1 = generic(&mut b, k1, 0, 0);
                        let c2 = generic(&mut b, k2, 1, 1);
                        if value {
                            b.measured(kind, at(c1, p1), Some(at(c2, p2)));
                        } else {
                            b.r2(kind, at(c1, p1), at(c2, p2));
                        }
                        let name = format!("{kind:?}-{k1}-{p1:?}-{k2}-{p2:?}");
                        if keep(&name) {
                            f.push(&name, n, plain_case(b, "matrix"));
                        }
                        n += 1;
                    }
                }
            }
        }
    }
    // three references: a point and a point about a line or a point
    for k1 in ["point", "line", "arc"] {
        for k2 in ["point", "line", "arc"] {
            for k3 in ["point", "line", "circle"] {
                for p1 in refs(k1) {
                    for p2 in refs(k2) {
                        for p3 in refs(k3) {
                            let pattern = [p1 != Pos::None, p2 != Pos::None, p3 != Pos::None];
                            if only_constructible && !constructible(K::Symmetric, &pattern) {
                                n += 1;
                                continue;
                            }
                            let mut b = Builder::default();
                            let c1 = generic(&mut b, k1, 0, 0);
                            let c2 = generic(&mut b, k2, 1, 1);
                            let c3 = generic(&mut b, k3, 2, 0);
                            b.rel(
                                K::Symmetric,
                                at(c1, p1),
                                Some(at(c2, p2)),
                                Some(at(c3, p3)),
                                None,
                            );
                            let name = format!("Symmetric-{k1}-{p1:?}-{k2}-{p2:?}-{k3}-{p3:?}");
                            if keep(&name) {
                                f.push(&name, n, plain_case(b, "matrix"));
                            }
                            n += 1;
                        }
                    }
                }
            }
        }
    }
}

/// The speed gate's sketches: `n` curves as rectangles, each fully
/// defined, and as one closed outline held by its lengths (one component
/// of them all).
pub fn speed_cases(sizes: &[usize]) -> Vec<Case> {
    let mut out = vec![];
    let mut rng = Rng::new(5);
    for &n in sizes {
        // rectangles: n / 4 of them
        let mut b = Builder::default();
        for r in 0..n.div_ceil(4) {
            let (x, y) = ((r % 40) as f64 * 30.0, (r / 40) as f64 * 20.0);
            let l = outline(
                &mut b,
                &[[x, y], [x + 20.0, y], [x + 20.0, y + 10.0], [x, y + 10.0]],
            );
            b.r1(K::Horizontal, edge(l[0]));
            b.r1(K::Horizontal, edge(l[2]));
            b.r1(K::Vertical, edge(l[1]));
            b.r1(K::Vertical, edge(l[3]));
            b.dim(K::Distance, edge(l[0]), None, 20.0);
            b.dim(K::Distance, edge(l[1]), None, 10.0);
            b.dim(K::DistanceX, origin(), Some(at(l[0], Pos::Start)), x);
            b.dim(K::DistanceY, origin(), Some(at(l[0], Pos::Start)), y);
        }
        let mut c = case(String::new(), "speed", b, &mut rng, 0.3, &[]);
        c.name = format!("speed/rectangles/{n}");
        c.timed = true;
        out.push(c);
        // one outline: a polygon round a circle, its every side's length
        // and its first corner and direction held where they are (drawn a
        // little off, not folded up to reach somewhere else)
        let mut b = Builder::default();
        let pts: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                let a = i as f64 / n as f64 * TAU;
                [100.0 * a.cos(), 100.0 * a.sin()]
            })
            .collect();
        let l = outline(&mut b, &pts);
        for (i, line) in l.iter().enumerate() {
            let (a, c) = (pts[i], pts[(i + 1) % n]);
            b.dim(
                K::Distance,
                edge(*line),
                None,
                (c[0] - a[0]).hypot(c[1] - a[1]),
            );
        }
        b.dim(
            K::DistanceX,
            origin(),
            Some(at(l[0], Pos::Start)),
            pts[0][0],
        );
        b.dim(
            K::DistanceY,
            origin(),
            Some(at(l[0], Pos::Start)),
            pts[0][1],
        );
        b.measured(K::Angle, edge(l[0]), None);
        let mut c = case(String::new(), "speed", b, &mut rng, 0.05, &[]);
        c.name = format!("speed/outline/{n}");
        c.timed = true;
        c.solution = None;
        out.push(c);
    }
    out
}

/// Every case of the corpus, the speed gate's included.
pub fn cases() -> Vec<Case> {
    let mut out = vec![];
    let mut rng = Rng::new(1);
    rectangles(&mut out, &mut rng);
    filleted(&mut out, &mut rng);
    slots(&mut out, &mut rng);
    triangles(&mut out, &mut rng);
    circles(&mut out, &mut rng);
    distances(&mut out, &mut rng);
    ellipses(&mut out, &mut rng);
    splines(&mut out, &mut rng);
    joins(&mut out, &mut rng);
    symmetry(&mut out, &mut rng);
    fixed(&mut out, &mut rng);
    externals(&mut out, &mut rng);
    malformed(&mut out, &mut rng);
    arcs(&mut out, &mut rng);
    polygons(&mut out, &mut rng);
    points_on(&mut out, &mut rng);
    tangents(&mut out, &mut rng);
    angles(&mut out, &mut rng);
    partial(&mut out, &mut rng);
    copies(&mut out, &mut rng);
    relating(&mut out);
    through(&mut out);
    oriented(&mut out);
    matrix(&mut out);
    starts(&mut out);
    hard(&mut out);
    out.extend(speed_cases(&[10, 100, 1000, 5000]));
    out
}

/// The largest distance between two curves of the same kind, by their
/// defining points (angles compared as the points they put, an ellipse's
/// axis up to its sign); `None` when the kinds differ.
pub fn curve_distance(a: &Geometry, b: &Geometry) -> Option<f64> {
    let d = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
    let on = |c: [f64; 2], r: f64, t: f64| [c[0] + r * t.cos(), c[1] + r * t.sin()];
    Some(match (a, b) {
        (Geometry::Point { at: p }, Geometry::Point { at: q }) => d(*p, *q),
        (Geometry::Line { start: a0, end: a1 }, Geometry::Line { start: b0, end: b1 }) => {
            d(*a0, *b0).max(d(*a1, *b1))
        }
        (
            Geometry::Circle {
                center: c1,
                radius: r1,
            },
            Geometry::Circle {
                center: c2,
                radius: r2,
            },
        ) => d(*c1, *c2).max((r1 - r2).abs()),
        (
            Geometry::Arc {
                center: c1,
                radius: r1,
                start_angle: s1,
                end_angle: e1,
            },
            Geometry::Arc {
                center: c2,
                radius: r2,
                start_angle: s2,
                end_angle: e2,
            },
        ) => d(*c1, *c2)
            .max((r1 - r2).abs())
            .max(d(on(*c1, *r1, *s1), on(*c2, *r2, *s2)))
            .max(d(on(*c1, *r1, *e1), on(*c2, *r2, *e2))),
        (
            Geometry::Ellipse {
                center: c1,
                major_radius: a1,
                minor_radius: b1,
                angle: p1,
            },
            Geometry::Ellipse {
                center: c2,
                major_radius: a2,
                minor_radius: b2,
                angle: p2,
            },
        ) => {
            let turn = (p1 - p2).rem_euclid(PI);
            let turn = turn.min(PI - turn);
            d(*c1, *c2)
                .max((a1 - a2).abs())
                .max((b1 - b2).abs())
                .max(turn * a1.max(*a2))
        }
        (
            Geometry::EllipticalArc {
                center: c1,
                major_radius: a1,
                minor_radius: b1,
                angle: p1,
                start_angle: s1,
                end_angle: e1,
            },
            Geometry::EllipticalArc {
                center: c2,
                major_radius: a2,
                minor_radius: b2,
                angle: p2,
                start_angle: s2,
                end_angle: e2,
            },
        ) => {
            let pt = |c: [f64; 2], a: f64, b: f64, p: f64, t: f64| {
                [
                    c[0] + a * t.cos() * p.cos() - b * t.sin() * p.sin(),
                    c[1] + a * t.cos() * p.sin() + b * t.sin() * p.cos(),
                ]
            };
            d(*c1, *c2)
                .max((a1 - a2).abs())
                .max((b1 - b2).abs())
                .max(d(pt(*c1, *a1, *b1, *p1, *s1), pt(*c2, *a2, *b2, *p2, *s2)))
                .max(d(pt(*c1, *a1, *b1, *p1, *e1), pt(*c2, *a2, *b2, *p2, *e2)))
        }
        (
            Geometry::BSpline {
                poles: p1,
                weights: w1,
                ..
            },
            Geometry::BSpline {
                poles: p2,
                weights: w2,
                ..
            },
        ) => {
            if p1.len() != p2.len() {
                return None;
            }
            let w = |w: &Vec<f64>, i: usize| w.get(i).copied().unwrap_or(1.0);
            p1.iter()
                .zip(p2)
                .enumerate()
                .map(|(i, (a, b))| d(*a, *b).max((w(w1, i) - w(w2, i)).abs()))
                .fold(0.0, f64::max)
        }
        _ => return None,
    })
}

/// The largest residual of `state`'s driving relations at its geometry,
/// as the engine's rows read them (mm, radians; planegcs's scales).
pub fn worst_residual(state: &SketchState) -> f64 {
    let input = crate::input_of(state, None);
    let sys = crate::build::build(&input);
    sys.rows
        .iter()
        .map(|r| crate::eqs::value_of(&r.eq, &sys.curves).abs())
        .fold(0.0, f64::max)
}

/// Each relation's largest residual at the state's geometry, the sketch
/// built whole (a relation's rows can depend on those before it: an
/// internal alignment's pole is its place among them).
pub fn residuals(state: &SketchState) -> Vec<f64> {
    let input = crate::input_of(state, None);
    let sys = crate::build::build(&input);
    let mut out = vec![0.0f64; state.constraints.len()];
    for r in &sys.rows {
        if let Some(x) = out.get_mut(r.rel) {
            *x = x.max(crate::eqs::value_of(&r.eq, &sys.curves).abs());
        }
    }
    out
}

/// The size of a sketch (its geometry's extent), for tolerances.
pub fn extent(state: &SketchState) -> f64 {
    let mut m: f64 = 1.0;
    for g in &state.geometry {
        if let Some((_, v)) = crate::build::params_of(&g.geometry) {
            for x in v {
                m = m.max(x.abs());
            }
        }
    }
    m
}

/// Spline knots' parameters, for generators that place points on knots.
pub fn knots_of(g: &Geometry) -> Vec<f64> {
    match g {
        Geometry::BSpline { knots, .. } => knots.clone(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every case built round a solution has it: each relation holds
    /// there (a generator's mistake reads as the solver's otherwise), and
    /// names are unique.
    #[test]
    fn every_case_holds_at_the_solution_it_was_built_round() {
        let cases = cases();
        let mut names = std::collections::BTreeSet::new();
        let mut bad = vec![];
        for c in &cases {
            assert!(names.insert(c.name.clone()), "{} twice", c.name);
            let Some(sol) = &c.solution else {
                continue;
            };
            let mut s = c.state.clone();
            s.geometry = sol.clone();
            let r = worst_residual(&s);
            if r > 1e-9 * extent(&s) {
                bad.push(format!("{}: {r:e}", c.name));
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
        assert!(cases.iter().filter(|c| !c.timed).count() >= 1000);
    }
}
