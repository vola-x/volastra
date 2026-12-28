//! A trimmed B-spline face meshed for drawing: the
//! triangles the app shades, every corner the surface's own point and
//! normal. OpenCASCADE's mesher (BRepMesh, behind FreeCAD's
//! `Part.meshFaces`) spends 10 to 25 µs a triangle on a B-spline surface
//! of many spans, against 3 on a sphere or a fillet: a fill of 56 by 56
//! spans took 145 ms and a lofted wing skin half a second, where the same
//! surface evaluated on a grid takes milliseconds.
//!
//! The grid's lines are at the surface's knots inside the trim's box and,
//! between them, as many as the surface asks, probed along every line
//! across: a piece's chord within the tolerance of the surface and its
//! normal turning within the angle. (A bound from the control net asked
//! ten to seventeen times FreeCAD's triangles of a fill.) A cell wholly inside
//! the trim is two triangles. A cell the trim crosses is cut along it:
//! the trim's pieces inside the cell, each entering and leaving by the
//! cell's border with the face on its left, are joined round the border
//! (Weiler and Atherton's walk, for one convex window) and each piece cut
//! into triangles by ear clipping.
//!
//! The trim's loops come either way round, outer and holes alike, and
//! are turned outer anticlockwise, holes clockwise, by how deep each sits
//! in the others. A trim point on a grid line is moved a hair off it, and
//! a loop no line crosses gets lines through it, so no piece is a whole
//! loop inside one cell. The triangles' area in parameters must come to
//! the trim's: a mesh that does not (a trim that crosses itself) is
//! refused, and the kernel meshes that face with BRepMesh as before.
//!
//! A face beside others can be given its loop points' places
//! ([`Face::points`]): the points along an edge the faces
//! beside it are meshed with too. Each is kept as given, and a point the
//! grid puts on the trim between two goes on the straight line between
//! theirs, where the face beside it has its edge; each such point is
//! answered ([`Mesh::boundary`]) for that face to take too, and the two
//! meet at the same points, no gap between.

use std::collections::HashMap;

use glam::{DVec2, DVec3};
use serde::Deserialize;

use crate::bspline::find_span;

/// The highest degree meshed: OpenCASCADE's own limit.
pub const MAX_DEGREE: usize = 25;

/// Two corners this near (mm) are one place: a triangle with two is left
/// out, as FreeCAD's mesher leaves it (`Precision::Confusion`).
pub const ONE_PLACE: f64 = 1e-7;

/// The most pieces one knot span is cut into, and the most grid lines
/// each way: a surface whose control net asks more is meshed coarser than
/// its tolerance rather than without end.
const MOST_A_SPAN: usize = 64;
const MOST_LINES: usize = 4096;

/// A B-spline surface as its control net, any degree, rational or not.
#[derive(Debug, Clone, Deserialize)]
pub struct Patch {
    /// The degree along u and along v.
    pub degree: [usize; 2],
    /// The knots each way, each repeated as often as its multiplicity:
    /// clamped (the kernel makes a periodic surface non-periodic first).
    pub knots_u: Vec<f64>,
    pub knots_v: Vec<f64>,
    /// The control points, v fastest: point (i, j) is `poles[i * nv + j]`.
    pub poles: Vec<DVec3>,
    /// Their weights in the same order; none for a polynomial surface.
    #[serde(default)]
    pub weights: Option<Vec<f64>>,
    /// The surface is this far from the control net's along its unit
    /// normal (an offset surface, OCCT's `Geom_OffsetSurface`: an Offset
    /// Surface's or a Thicken's face), its normals the
    /// net's; 0, the net's own surface.
    #[serde(default)]
    pub offset: f64,
    /// Not a net at all: an elementary surface in OCCT's own parameters
    /// (a fillet's torus, which OCCT's mesher grids some
    /// sixty-three by sixty-three whatever its size). The net's fields are
    /// then not read.
    #[serde(default)]
    pub elementary: Option<Elementary>,
}

/// An elementary surface in OCCT's parameters (`ElSLib`): u turns round its
/// axis from `x` towards `y`; a cylinder's v runs along `z`, a cone's along
/// its side, a sphere's and a torus's v is an angle from its equator.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Elementary {
    /// 1 cylinder, 2 cone, 3 sphere, 4 torus (OCCT's `GeomAbs_SurfaceType`).
    pub kind: u8,
    pub origin: DVec3,
    pub x: DVec3,
    pub y: DVec3,
    pub z: DVec3,
    /// A cylinder's, a sphere's radius, a cone's where v is 0, a torus's
    /// major radius.
    pub r1: f64,
    /// A torus's minor radius, a cone's semi-angle (radians).
    pub r2: f64,
}

impl Elementary {
    /// The point and its first derivatives along u and v.
    fn at(&self, u: f64, v: f64) -> [DVec3; 3] {
        let (su, cu) = u.sin_cos();
        let radial = self.x * cu + self.y * su;
        let turn = self.y * cu - self.x * su;
        match self.kind {
            1 => [
                self.origin + radial * self.r1 + self.z * v,
                turn * self.r1,
                self.z,
            ],
            2 => {
                let (sa, ca) = self.r2.sin_cos();
                let r = self.r1 + v * sa;
                [
                    self.origin + radial * r + self.z * (v * ca),
                    turn * r,
                    radial * sa + self.z * ca,
                ]
            }
            3 => {
                let (sv, cv) = v.sin_cos();
                [
                    self.origin + radial * (self.r1 * cv) + self.z * (self.r1 * sv),
                    turn * (self.r1 * cv),
                    radial * (-self.r1 * sv) + self.z * (self.r1 * cv),
                ]
            }
            _ => {
                let (sv, cv) = v.sin_cos();
                let r = self.r1 + self.r2 * cv;
                [
                    self.origin + radial * r + self.z * (self.r2 * sv),
                    turn * r,
                    radial * (-self.r2 * sv) + self.z * (self.r2 * cv),
                ]
            }
        }
    }

    /// Whether v is an angle (a sphere's, a torus's).
    fn v_turns(&self) -> bool {
        matches!(self.kind, 3 | 4)
    }

    /// The largest circle u turns round (a torus's outer equator).
    fn u_radius(&self) -> f64 {
        match self.kind {
            4 => self.r1 + self.r2,
            _ => self.r1,
        }
    }

    /// The circle v turns round (a torus's tube, a sphere's meridian).
    fn v_radius(&self) -> f64 {
        match self.kind {
            4 => self.r2,
            _ => self.r1,
        }
    }

    fn check(&self) -> Result<(), MeshError> {
        let finite = [self.origin, self.x, self.y, self.z]
            .iter()
            .all(|p| p.is_finite())
            && self.r1.is_finite()
            && self.r2.is_finite();
        let sized = match self.kind {
            1 | 3 => self.r1 > 0.0,
            2 => self.r1 >= 0.0 && self.r2.abs() < std::f64::consts::FRAC_PI_2,
            4 => self.r1 > 0.0 && self.r2 > 0.0,
            _ => false,
        };
        if finite && sized {
            Ok(())
        } else {
            Err(MeshError::Surface("elementary surface"))
        }
    }
}

/// Every `step` of a turn strictly inside (lo, hi), with lo and hi: an
/// angle's cuts, so no interval turns further than it can be cut into
/// pieces ([`MOST_A_SPAN`]).
fn turns(lo: f64, hi: f64, step: f64) -> Vec<f64> {
    let mut out = vec![lo];
    let mut k = (lo / step).floor() + 1.0;
    while k * step < hi {
        out.push(k * step);
        k += 1.0;
    }
    out.push(hi);
    out.dedup();
    out
}

/// How far apart an angle's cuts are round a circle of `radius`: a quarter
/// turn, or a part of one where a quarter would ask more pieces than
/// [`MOST_A_SPAN`] leaves room for (as [`asks`] works them: the chord's
/// stray within the tolerance, the normal's turning within the angle), a
/// large sphere at a fine tolerance.
fn turn_step(radius: f64, tolerances: &Tolerances) -> f64 {
    let q = std::f64::consts::FRAC_PI_2;
    let stray = radius * (1.0 - std::f64::consts::FRAC_PI_4.cos());
    let asked = (stray / tolerances.tolerance)
        .sqrt()
        .max(q / tolerances.angle);
    let room = (MOST_A_SPAN * 3 / 4) as f64;
    q / (asked / room).ceil().max(1.0)
}

/// A face to mesh: its surface and the loops that trim it.
#[derive(Debug, Clone, Deserialize)]
pub struct Face {
    pub surface: Patch,
    /// Closed polylines in the surface's parameters, the outer loop and
    /// the holes, either way round (the last point is not the first
    /// again).
    pub loops: Vec<Vec<DVec2>>,
    /// The face is the surface turned round: its normals and its
    /// triangles' winding the other way.
    #[serde(default)]
    pub reversed: bool,
    /// Each loop point's place, as `loops` holds them: kept as given, a
    /// point the grid puts on the trim between two on the straight line
    /// between theirs. None: every point the surface's at its parameters.
    #[serde(default)]
    pub points: Option<Vec<Vec<DVec3>>>,
}

/// How close the triangles keep to the surface.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default)]
pub struct Tolerances {
    /// How far a triangle may stray from the surface, mm.
    pub tolerance: f64,
    /// How far the tangent may turn across a triangle, radians.
    pub angle: f64,
}

impl Default for Tolerances {
    fn default() -> Self {
        Self {
            tolerance: 0.1,
            angle: 0.1,
        }
    }
}

/// The triangles, three corners each, wound anticlockwise seen from the
/// face's outside, every corner with the surface's normal there turned to
/// the side its triangle is wound to (its triangle's own where the surface
/// has none), as FreeCAD's `Part.meshFaces` gives a face's.
#[derive(Debug, Default)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// The points the grid put on the trim, where its lines cross it.
    pub boundary: Vec<Crossing>,
}

/// A point the grid put on the trim between loop `ring`'s points `a` and
/// `b` (`Face::loops`' numbering, neighbours along the loop either way
/// round), and its place: on the straight line between theirs where
/// [`Face::points`] gives them, else the surface's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crossing {
    pub ring: usize,
    pub a: usize,
    pub b: usize,
    pub point: DVec3,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum MeshError {
    #[error("the surface's {0} do not make a B-spline")]
    Surface(&'static str),
    #[error("the trim has no area")]
    Empty,
    #[error(
        "the triangles cover {got} of the trim's {want} in parameters (the trim crosses itself?)"
    )]
    Area { got: f64, want: f64 },
    #[error("the offset surface has no normal at a corner (its net pinches there)")]
    Pinched,
}

impl Patch {
    fn counts(&self) -> (usize, usize) {
        let [pu, pv] = self.degree;
        (
            self.knots_u.len().saturating_sub(pu + 1),
            self.knots_v.len().saturating_sub(pv + 1),
        )
    }

    fn check(&self) -> Result<(), MeshError> {
        if let Some(e) = &self.elementary {
            return e.check();
        }
        let [pu, pv] = self.degree;
        if !(1..=MAX_DEGREE).contains(&pu) || !(1..=MAX_DEGREE).contains(&pv) {
            return Err(MeshError::Surface("degrees"));
        }
        let (nu, nv) = self.counts();
        let rising =
            |k: &[f64]| k.iter().all(|t| t.is_finite()) && k.windows(2).all(|w| w[0] <= w[1]);
        if nu <= pu || nv <= pv || !rising(&self.knots_u) || !rising(&self.knots_v) {
            return Err(MeshError::Surface("knots"));
        }
        if self.knots_u[pu] >= self.knots_u[nu] || self.knots_v[pv] >= self.knots_v[nv] {
            return Err(MeshError::Surface("knots"));
        }
        if self.poles.len() != nu * nv || !self.poles.iter().all(|p| p.is_finite()) {
            return Err(MeshError::Surface("control points"));
        }
        if !self.offset.is_finite() {
            return Err(MeshError::Surface("offset"));
        }
        if let Some(w) = &self.weights
            && (w.len() != nu * nv || !w.iter().all(|&x| x.is_finite() && x > 0.0))
        {
            return Err(MeshError::Surface("weights"));
        }
        Ok(())
    }

    /// The point and its first derivatives along u and v, from the basis
    /// functions at each.
    fn at(&self, bu: &Basis, bv: &Basis) -> [DVec3; 3] {
        let [pu, pv] = self.degree;
        let (_, nv) = self.counts();
        let (mut a, mut au, mut av) = (DVec3::ZERO, DVec3::ZERO, DVec3::ZERO);
        let (mut w, mut wu, mut wv) = (0.0, 0.0, 0.0);
        for r in 0..=pu {
            let row = (bu.first + r) * nv + bv.first;
            for s in 0..=pv {
                let weight = self.weights.as_ref().map_or(1.0, |ws| ws[row + s]);
                let (n, dn, m, dm) = (bu.n[r], bu.d[r], bv.n[s], bv.d[s]);
                let p = self.poles[row + s] * weight;
                a += p * (n * m);
                au += p * (dn * m);
                av += p * (n * dm);
                w += weight * n * m;
                wu += weight * dn * m;
                wv += weight * n * dm;
            }
        }
        let s = a / w;
        let (su, sv) = ((au - s * wu) / w, (av - s * wv) / w);
        if self.offset == 0.0 {
            return [s, su, sv];
        }
        // where the net has no normal (a pinched row's pole) there is no
        // offset point: a mesh with a corner there is refused ([`mesh`])
        [s + normal_of(su, sv) * self.offset, su, sv]
    }
}

impl Patch {
    /// The point and its first derivatives at (u, v), the surface's own
    /// way (a net's from its basis functions there).
    fn eval(&self, u: f64, v: f64) -> [DVec3; 3] {
        if let Some(e) = &self.elementary {
            return e.at(u, v);
        }
        let [pu, pv] = self.degree;
        self.at(
            &Basis::at(&self.knots_u, pu, u),
            &Basis::at(&self.knots_v, pv, v),
        )
    }

    /// Where the grid's lines start along u and along v inside the trim's
    /// box: a net's knots, an elementary surface's quarter turns (or parts
    /// of one, [`turn_step`]).
    fn cuts(&self, lo: DVec2, hi: DVec2, tolerances: &Tolerances) -> (Vec<f64>, Vec<f64>) {
        match &self.elementary {
            Some(e) => (
                turns(lo.x, hi.x, turn_step(e.u_radius(), tolerances)),
                if e.v_turns() {
                    turns(lo.y, hi.y, turn_step(e.v_radius(), tolerances))
                } else {
                    vec![lo.y, hi.y]
                },
            ),
            None => (
                breaks(&self.knots_u, lo.x, hi.x),
                breaks(&self.knots_v, lo.y, hi.y),
            ),
        }
    }
}

/// The basis functions non-zero at one parameter and their first
/// derivatives, any degree up to [`MAX_DEGREE`] (The NURBS Book, A2.2,
/// the derivatives from the degree below).
#[derive(Clone)]
struct Basis {
    first: usize,
    n: [f64; MAX_DEGREE + 1],
    d: [f64; MAX_DEGREE + 1],
}

impl Basis {
    fn at(knots: &[f64], p: usize, t: f64) -> Self {
        let count = knots.len() - p - 1;
        let t = t.clamp(knots[p], knots[count]);
        let span = find_span(knots, p, t);
        let mut n = [0.0; MAX_DEGREE + 1];
        let mut d = [0.0; MAX_DEGREE + 1];
        let mut left = [0.0; MAX_DEGREE + 1];
        let mut right = [0.0; MAX_DEGREE + 1];
        n[0] = 1.0;
        for j in 1..=p {
            if j == p {
                // n[..p] holds degree p - 1: N'_i = p (N_i,p-1 / (U_i+p - U_i)
                // - N_i+1,p-1 / (U_i+p+1 - U_i+1))
                for r in 0..=p {
                    let i = span - p + r;
                    let mut x = 0.0;
                    if r >= 1 && knots[i + p] > knots[i] {
                        x += n[r - 1] / (knots[i + p] - knots[i]);
                    }
                    if r < p && knots[i + p + 1] > knots[i + 1] {
                        x -= n[r] / (knots[i + p + 1] - knots[i + 1]);
                    }
                    d[r] = p as f64 * x;
                }
            }
            left[j] = t - knots[span + 1 - j];
            right[j] = knots[span + j] - t;
            let mut saved = 0.0;
            for r in 0..j {
                let temp = n[r] / (right[r + 1] + left[j - r]);
                n[r] = saved + right[r + 1] * temp;
                saved = left[j - r] * temp;
            }
            n[j] = saved;
        }
        Self {
            first: span - p,
            n,
            d,
        }
    }
}

/// The knots strictly inside (lo, hi), with lo and hi: where the grid's
/// lines start, each interval between to be cut as it asks.
fn breaks(knots: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    let mut out = vec![lo];
    out.extend(knots.iter().copied().filter(|&t| t > lo && t < hi));
    out.push(hi);
    out.dedup();
    out
}

/// Points spread over each interval between `cuts`, the same number in
/// each (more where there are few, at least two), the cuts among them;
/// and that number.
fn probes(cuts: &[f64]) -> (Vec<f64>, usize) {
    let per = (64 / (cuts.len() - 1)).clamp(2, 8);
    let mut out: Vec<f64> = cuts
        .windows(2)
        .flat_map(|w| (0..per).map(move |m| w[0] + (w[1] - w[0]) * m as f64 / per as f64))
        .collect();
    out.push(cuts[cuts.len() - 1]);
    (out, per)
}

/// How many pieces a run of the surface's points and normals asks to be
/// cut into: the farthest a point strays from the run's chord within the
/// tolerance (a piece's stray falls with the square of the pieces), and
/// the normal's turning along it within the angle.
fn asks(run: &[(DVec3, DVec3)], tolerances: &Tolerances) -> usize {
    let (a, b) = (run[0].0, run[run.len() - 1].0);
    let chord = b - a;
    let stray = run[1..run.len() - 1]
        .iter()
        .map(|&(p, _)| {
            if chord.length() > 0.0 {
                (p - a).cross(chord).length() / chord.length()
            } else {
                (p - a).length()
            }
        })
        .fold(0.0, f64::max);
    let turn: f64 = run
        .windows(2)
        .filter(|w| w[0].1 != DVec3::ZERO && w[1].1 != DVec3::ZERO)
        .map(|w| w[0].1.angle_between(w[1].1))
        .sum();
    let pieces = (stray / tolerances.tolerance)
        .sqrt()
        .max(turn / tolerances.angle)
        .ceil();
    (pieces as usize).clamp(1, MOST_A_SPAN)
}

/// The surface's unit normal from its derivatives, none where it pinches:
/// where one derivative is a billionth of the other or less, a row of
/// poles collapsed to one point, whose derivative along it is zero but for
/// rounding. That rounding, normalised, was a normal in any direction: the
/// same pole moved far from the origin asked its spans the most pieces
/// there are, 1,538 triangles where 231 kept to the tolerance unmoved.
fn normal_of(su: DVec3, sv: DVec3) -> DVec3 {
    let (lu, lv) = (su.length(), sv.length());
    let n = su.cross(sv);
    if lu <= 1e-9 * lv || lv <= 1e-9 * lu || n.length() <= 1e-12 * lu * lv {
        DVec3::ZERO
    } else {
        n.normalize()
    }
}

/// How many pieces each interval between `cuts_u`, and between
/// `cuts_v`, asks: the most any line of probes across it asks.
fn pieces(
    patch: &Patch,
    cuts_u: &[f64],
    cuts_v: &[f64],
    tolerances: &Tolerances,
) -> (Vec<usize>, Vec<usize>) {
    let [pu, pv] = patch.degree;
    let ((along_u, per_u), (along_v, per_v)) = (probes(cuts_u), probes(cuts_v));
    let (ni, nj) = (along_u.len(), along_v.len());
    let mut at = Vec::with_capacity(ni * nj);
    if patch.elementary.is_some() {
        for &u in &along_u {
            for &v in &along_v {
                let [s, su, sv] = patch.eval(u, v);
                at.push((s, normal_of(su, sv)));
            }
        }
    } else {
        let basis_v: Vec<Basis> = along_v
            .iter()
            .map(|&v| Basis::at(&patch.knots_v, pv, v))
            .collect();
        for &u in &along_u {
            let bu = Basis::at(&patch.knots_u, pu, u);
            for bv in &basis_v {
                let [s, su, sv] = patch.at(&bu, bv);
                at.push((s, normal_of(su, sv)));
            }
        }
    }
    let mut run = Vec::with_capacity(per_u.max(per_v) + 1);
    let mut need_u = vec![1; cuts_u.len() - 1];
    for (k, need) in need_u.iter_mut().enumerate() {
        for j in 0..nj {
            run.clear();
            run.extend((k * per_u..=(k + 1) * per_u).map(|i| at[i * nj + j]));
            *need = (*need).max(asks(&run, tolerances));
        }
    }
    let mut need_v = vec![1; cuts_v.len() - 1];
    for (k, need) in need_v.iter_mut().enumerate() {
        for i in 0..ni {
            run.clear();
            run.extend((k * per_v..=(k + 1) * per_v).map(|j| at[i * nj + j]));
            *need = (*need).max(asks(&run, tolerances));
        }
    }
    // a cell's twist, (S00 + S11 - S10 - S01) / 4, is how far a pair of
    // triangles across it strays at its middle beyond what its sides show
    // (a variable fillet's long cells came out 1.4 % over its area): it
    // falls with the pieces both ways, the longer ones cut again
    let corner = |ku: usize, kv: usize| at[ku * per_u * nj + kv * per_v].0;
    // by place: both counts grow inside, the cell's corners by its place
    #[allow(clippy::needless_range_loop)]
    for ku in 0..need_u.len() {
        for kv in 0..need_v.len() {
            let (s00, s10, s01, s11) = (
                corner(ku, kv),
                corner(ku + 1, kv),
                corner(ku, kv + 1),
                corner(ku + 1, kv + 1),
            );
            let twist = (s00 + s11 - s10 - s01).length() / 4.0;
            let (long_u, long_v) = ((s10 - s00).length(), (s01 - s00).length());
            while ((need_u[ku] * need_v[kv]) as f64) < twist / tolerances.tolerance
                && (need_u[ku] < MOST_A_SPAN || need_v[kv] < MOST_A_SPAN)
            {
                if long_u / need_u[ku] as f64 >= long_v / need_v[kv] as f64
                    && need_u[ku] < MOST_A_SPAN
                    || need_v[kv] >= MOST_A_SPAN
                {
                    need_u[ku] += 1;
                } else {
                    need_v[kv] += 1;
                }
            }
        }
    }
    (need_u, need_v)
}

/// The grid's lines one way: the cuts, and between each two as many as
/// that interval asks, every ask halved until there are at most
/// [`MOST_LINES`].
fn lines(cuts: &[f64], mut need: Vec<usize>) -> Vec<f64> {
    loop {
        let mut out: Vec<f64> = cuts
            .windows(2)
            .zip(&need)
            .flat_map(|(w, &n)| (0..n).map(move |m| w[0] + (w[1] - w[0]) * m as f64 / n as f64))
            .collect();
        out.push(cuts[cuts.len() - 1]);
        if out.len() <= MOST_LINES || need.iter().all(|&n| n <= 1) {
            return out;
        }
        need.iter_mut().for_each(|n| *n = (*n / 2).max(1));
    }
}

/// Leaves out each line but the first and the last that a loop runs
/// along: its pieces within `near` of it (the trim's curve on an iso-line
/// of the surface, as near as the face's own curves come) spanning a
/// thousandth of the trim's `across` at least, so that a line the trim
/// only crosses stays. With the trim's places given, a row of nodes there
/// would lie on the curve beside the trim's straight pieces, a strip of
/// slivers between them along the edge; the cell beyond
/// is outside the face, so the cell within loses nothing.
fn off_trim(
    lines: &mut Vec<f64>,
    loops: &[Ring],
    at: fn(&DVec2) -> f64,
    other: fn(&DVec2) -> f64,
    near: f64,
    across: f64,
) {
    if lines.len() <= 2 {
        return;
    }
    let last = lines.len() - 1;
    // how far along each line the trim runs on it
    let mut span = vec![(f64::INFINITY, f64::NEG_INFINITY); lines.len()];
    for ring in loops {
        let n = ring.points.len();
        for k in 0..n {
            let (p, q) = (&ring.points[k], &ring.points[(k + 1) % n]);
            let (a, b) = (at(p), at(q));
            let i = lines.partition_point(|&l| l < a - near);
            if i > 0 && i < last && (lines[i] - a).abs() <= near && (lines[i] - b).abs() <= near {
                let (lo, hi) = &mut span[i];
                *lo = lo.min(other(p)).min(other(q));
                *hi = hi.max(other(p)).max(other(q));
            }
        }
    }
    let mut i = 0;
    lines.retain(|_| {
        i += 1;
        let (lo, hi) = span[i - 1];
        hi - lo < 1e-3 * across
    });
}

/// A line through every loop that none crosses yet.
fn crossing_each(lines: &mut Vec<f64>, ranges: impl Iterator<Item = (f64, f64)>) {
    for (lo, hi) in ranges {
        let k = lines.partition_point(|&x| x <= lo);
        if k >= lines.len() || lines[k] >= hi {
            lines.insert(k, 0.5 * (lo + hi));
        }
    }
}

/// `x` a hair off any of `lines`.
fn off_lines(lines: &[f64], x: f64, hair: f64) -> f64 {
    let k = lines.partition_point(|&l| l < x);
    let near = [k.checked_sub(1), Some(k)]
        .into_iter()
        .flatten()
        .filter_map(|i| lines.get(i))
        .any(|&l| (x - l).abs() <= hair);
    if near { x + 2.0 * hair } else { x }
}

fn signed_area(ring: &[DVec2]) -> f64 {
    let n = ring.len();
    0.5 * (0..n)
        .map(|k| ring[k].perp_dot(ring[(k + 1) % n]))
        .sum::<f64>()
}

fn contains(ring: &[DVec2], p: DVec2) -> bool {
    let n = ring.len();
    let mut inside = false;
    for k in 0..n {
        let (a, b) = (ring[k], ring[(k + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

/// A loop as the mesh follows it: its points, and each one's number in
/// the loop given (`Face::loops[ring]`), however it was cleaned or turned.
struct Ring {
    ring: usize,
    points: Vec<DVec2>,
    given: Vec<usize>,
}

/// Turns each loop so the face is on its left (outer anticlockwise,
/// holes clockwise, by how many others hold it); the trim's area.
fn orient(loops: &mut [Ring]) -> f64 {
    let depths: Vec<usize> = (0..loops.len())
        .map(|k| {
            (0..loops.len())
                .filter(|&o| o != k && contains(&loops[o].points, loops[k].points[0]))
                .count()
        })
        .collect();
    let mut area = 0.0;
    for (ring, depth) in loops.iter_mut().zip(depths) {
        let a = signed_area(&ring.points);
        let outer = depth % 2 == 0;
        if (a > 0.0) != outer {
            ring.points.reverse();
            ring.given.reverse();
        }
        area += if outer { a.abs() } else { -a.abs() };
    }
    area
}

/// Where a vertex of the mesh is: a grid node, or on the trim.
#[derive(Clone, Copy)]
enum Place {
    Node(usize, usize),
    Trim,
}

/// A piece of the trim inside one cell: its vertices from where it comes
/// in to where it goes out, and those two places on the cell's border
/// (0 to 4 anticlockwise from the bottom left corner).
struct Chord {
    points: Vec<usize>,
    entry: f64,
    exit: f64,
}

/// A grid line crossed: along u (`U`, a line of constant u) or v.
#[derive(Clone, Copy)]
enum Line {
    U(usize),
    V(usize),
}

/// The grid and the trim cut along it.
struct Cut<'a> {
    us: &'a [f64],
    vs: &'a [f64],
    uv: Vec<DVec2>,
    places: Vec<Place>,
    /// Each vertex's place where it is given (`Face::points`), not the
    /// surface's.
    given: Vec<Option<DVec3>>,
    /// Each point put where a line crosses the trim: its vertex, its loop
    /// and the loop's points either side (`Face::loops`' numbering).
    crossed: Vec<(usize, usize, usize, usize)>,
    /// The trim's places given: cells cut as [`clip`] cuts them then.
    strict: bool,
    nodes: Vec<usize>,
    chords: HashMap<(usize, usize), Vec<Chord>>,
    /// Where the trim crosses each line of constant v, for which nodes
    /// are inside.
    rows: Vec<Vec<f64>>,
}

const NONE: usize = usize::MAX;

impl<'a> Cut<'a> {
    fn new(us: &'a [f64], vs: &'a [f64], strict: bool) -> Self {
        Self {
            us,
            vs,
            uv: Vec::new(),
            places: Vec::new(),
            given: Vec::new(),
            crossed: Vec::new(),
            strict,
            nodes: vec![NONE; us.len() * vs.len()],
            chords: HashMap::new(),
            rows: vec![Vec::new(); vs.len()],
        }
    }

    fn vertex(&mut self, at: DVec2, place: Place, given: Option<DVec3>) -> usize {
        self.uv.push(at);
        self.places.push(place);
        self.given.push(given);
        self.uv.len() - 1
    }

    fn node(&mut self, i: usize, j: usize) -> usize {
        let k = i * self.vs.len() + j;
        if self.nodes[k] == NONE {
            self.nodes[k] =
                self.vertex(DVec2::new(self.us[i], self.vs[j]), Place::Node(i, j), None);
        }
        self.nodes[k]
    }

    fn cell_of(&self, p: DVec2) -> (usize, usize) {
        (
            self.us.partition_point(|&x| x < p.x) - 1,
            self.vs.partition_point(|&y| y < p.y) - 1,
        )
    }

    /// The lines a segment crosses, in order along it, each with where.
    fn crossings(&self, a: DVec2, b: DVec2) -> Vec<(f64, Line, DVec2)> {
        let mut out = Vec::new();
        let (ulo, uhi) = (a.x.min(b.x), a.x.max(b.x));
        let first = self.us.partition_point(|&x| x <= ulo);
        for l in first..self.us.len() {
            if self.us[l] >= uhi {
                break;
            }
            let t = (self.us[l] - a.x) / (b.x - a.x);
            out.push((t, Line::U(l), DVec2::new(self.us[l], a.y + (b.y - a.y) * t)));
        }
        let (vlo, vhi) = (a.y.min(b.y), a.y.max(b.y));
        let first = self.vs.partition_point(|&y| y <= vlo);
        for l in first..self.vs.len() {
            if self.vs[l] >= vhi {
                break;
            }
            let t = (self.vs[l] - a.y) / (b.y - a.y);
            out.push((t, Line::V(l), DVec2::new(a.x + (b.x - a.x) * t, self.vs[l])));
        }
        out.sort_by(|x, y| x.0.total_cmp(&y.0));
        out
    }

    /// Crossing `line` at `x` out of `cell`: the cell beyond, where on
    /// the old cell's border it leaves and on the new one's it comes in.
    fn step(&self, (i, j): (usize, usize), line: Line, x: DVec2) -> ((usize, usize), f64, f64) {
        let (w, h) = (self.us[i + 1] - self.us[i], self.vs[j + 1] - self.vs[j]);
        match line {
            Line::U(l) if l == i + 1 => {
                let up = (x.y - self.vs[j]) / h;
                ((i + 1, j), 1.0 + up, 4.0 - up)
            }
            Line::U(_) => {
                let up = (x.y - self.vs[j]) / h;
                ((i - 1, j), 4.0 - up, 1.0 + up)
            }
            Line::V(l) if l == j + 1 => {
                let across = (x.x - self.us[i]) / w;
                ((i, j + 1), 3.0 - across, across)
            }
            Line::V(_) => {
                let across = (x.x - self.us[i]) / w;
                ((i, j - 1), across, 3.0 - across)
            }
        }
    }

    /// Follows one loop (the face on its left) round the grid, leaving a
    /// chord in every cell it passes through; `places`, its points' as
    /// given (`Face::points`).
    fn trace(&mut self, loop_: &Ring, places: Option<&Vec<DVec3>>) {
        let ring = &loop_.points;
        let place = |k: usize| places.and_then(|p| p.get(loop_.given[k]).copied());
        let ids: Vec<usize> = (0..ring.len())
            .map(|k| self.vertex(ring[k], Place::Trim, place(k)))
            .collect();
        let mut cell = self.cell_of(ring[0]);
        let mut head: Option<Chord> = None;
        let mut open = Chord {
            points: vec![ids[0]],
            entry: f64::NAN,
            exit: f64::NAN,
        };
        let m = ring.len();
        for k in 0..m {
            let (a, b) = (ring[k], ring[(k + 1) % m]);
            for (t, line, x) in self.crossings(a, b) {
                // on the straight line between the points either side, as
                // the face beside it has its edge there; one of them where
                // it is as near as a triangle's two corners on one place
                // (below), so that both faces leave out the same sliver
                let at = match (place(k), place((k + 1) % m)) {
                    (Some(p), Some(q)) => {
                        let x = p.lerp(q, t);
                        Some(if x.distance(p) <= ONE_PLACE {
                            p
                        } else if x.distance(q) <= ONE_PLACE {
                            q
                        } else {
                            x
                        })
                    }
                    _ => None,
                };
                let id = self.vertex(x, Place::Trim, at);
                self.crossed
                    .push((id, loop_.ring, loop_.given[k], loop_.given[(k + 1) % m]));
                let (next, exit, entry) = self.step(cell, line, x);
                if let Line::V(l) = line {
                    self.rows[l].push(x.x);
                }
                open.points.push(id);
                open.exit = exit;
                let done = std::mem::replace(
                    &mut open,
                    Chord {
                        points: vec![id],
                        entry,
                        exit: f64::NAN,
                    },
                );
                if done.entry.is_nan() {
                    head = Some(done);
                } else {
                    self.chords.entry(cell).or_default().push(done);
                }
                cell = next;
            }
            if k + 1 < m {
                open.points.push(ids[k + 1]);
            }
        }
        // back in the first cell: the last chord carries on into the first
        // (every loop crosses a line, `crossing_each`)
        if let Some(head) = head {
            open.points.extend(head.points);
            open.exit = head.exit;
            self.chords.entry(cell).or_default().push(open);
        }
    }

    /// Every cell's triangles, as vertex ids, and the whole cells as
    /// quads (split once the surface is known); false where a piece
    /// would not cut.
    fn triangles(&mut self) -> (Vec<[usize; 3]>, Vec<[usize; 4]>, bool) {
        let (ni, nj) = (self.us.len(), self.vs.len());
        // which nodes are inside: an odd count of crossings before each
        // along its line of constant v
        let mut inside = vec![false; ni * nj];
        for (j, row) in self.rows.iter_mut().enumerate() {
            row.sort_by(f64::total_cmp);
            let mut k = 0;
            for i in 0..ni {
                while k < row.len() && row[k] < self.us[i] {
                    k += 1;
                }
                inside[i * nj + j] = k % 2 == 1;
            }
        }
        let (mut out, mut quads) = (Vec::new(), Vec::new());
        let mut whole = true;
        let chords = std::mem::take(&mut self.chords);
        for i in 0..ni - 1 {
            for j in 0..nj - 1 {
                match chords.get(&(i, j)) {
                    Some(pieces) => whole &= self.cut_cell(i, j, pieces, &mut out),
                    None if inside[i * nj + j] => {
                        quads.push([
                            self.node(i, j),
                            self.node(i + 1, j),
                            self.node(i + 1, j + 1),
                            self.node(i, j + 1),
                        ]);
                    }
                    None => {}
                }
            }
        }
        (out, quads, whole)
    }

    /// One cell the trim crosses: its pieces, each a walk from a chord's
    /// exit anticlockwise round the border to the next chord's entry
    /// (the border between is the face's), cut into triangles.
    fn cut_cell(
        &mut self,
        i: usize,
        j: usize,
        chords: &[Chord],
        out: &mut Vec<[usize; 3]>,
    ) -> bool {
        let mut entries: Vec<(f64, usize)> = chords
            .iter()
            .enumerate()
            .map(|(c, ch)| (ch.entry, c))
            .collect();
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        let corner = |k: usize| match k {
            1 => (i + 1, j),
            2 => (i + 1, j + 1),
            3 => (i, j + 1),
            _ => (i, j),
        };
        let mut used = vec![false; chords.len()];
        let mut whole = true;
        for start in 0..chords.len() {
            if used[start] {
                continue;
            }
            let mut poly = Vec::new();
            let mut c = start;
            loop {
                used[c] = true;
                poly.extend_from_slice(&chords[c].points);
                let s = chords[c].exit;
                let k = entries.partition_point(|e| e.0 <= s);
                let (e, next) = entries.get(k).copied().unwrap_or(entries[0]);
                let passed: Vec<usize> = if e > s {
                    (1..=3)
                        .filter(|&k| s < k as f64 && (k as f64) < e)
                        .collect()
                } else {
                    (1..=4)
                        .filter(|&k| k as f64 > s)
                        .chain((1..=3).filter(|&k| (k as f64) < e))
                        .collect()
                };
                for k in passed {
                    let (ci, cj) = corner(k);
                    poly.push(self.node(ci, cj));
                }
                if next == start {
                    break;
                }
                if used[next] {
                    return false;
                }
                c = next;
            }
            whole &= clip(&poly, &self.uv, self.strict.then_some(&self.given[..]), out);
        }
        whole
    }
}

/// Cuts a simple polygon wound anticlockwise into triangles by ear
/// clipping (a fan when it is convex); false where it could not (one
/// that crosses itself). With `given` (the trim's places given, each
/// vertex's where it is), a fan only where no three corners are in a line,
/// for a fan from a corner in line with others (the trim straight along an
/// edge on an iso-line of the surface, a seam) is triangles with no area
/// in parameters along it, which ear clipping does not make; and an ear of
/// three trim points nearly in a line in parameters (such a trim a hair off
/// straight) is clipped only where no other ear is. Either is a triangle
/// across the edge's curve in space, off the surface and over the face
/// beside.
fn clip(
    poly: &[usize],
    uv: &[DVec2],
    given: Option<&[Option<DVec3>]>,
    out: &mut Vec<[usize; 3]>,
) -> bool {
    let strict = given.is_some();
    let mut ring: Vec<usize> = Vec::with_capacity(poly.len());
    for &p in poly {
        if ring.last().is_none_or(|&q| uv[q] != uv[p]) {
            ring.push(p);
        }
    }
    while ring.len() > 1 && uv[ring[0]] == uv[ring[ring.len() - 1]] {
        ring.pop();
    }
    if ring.len() < 3 {
        return true;
    }
    let turn = |a: usize, b: usize, c: usize| (uv[b] - uv[a]).perp_dot(uv[c] - uv[a]);
    let flat = |a: usize, b: usize, c: usize| {
        given.is_some_and(|g| g[a].is_some() && g[b].is_some() && g[c].is_some())
            && turn(a, b, c) <= 1e-6 * (uv[b] - uv[a]).length() * (uv[c] - uv[b]).length()
    };
    let n = ring.len();
    let convex = |a: usize, b: usize, c: usize| {
        if strict {
            turn(a, b, c) > 0.0 && !flat(a, b, c)
        } else {
            turn(a, b, c) >= 0.0
        }
    };
    if (0..n).all(|k| convex(ring[k], ring[(k + 1) % n], ring[(k + 2) % n])) {
        out.extend((1..n - 1).map(|k| [ring[0], ring[k], ring[k + 1]]));
        return true;
    }
    let within = |p: DVec2, a: DVec2, b: DVec2, c: DVec2| {
        (b - a).perp_dot(p - a) >= 0.0
            && (c - b).perp_dot(p - b) >= 0.0
            && (a - c).perp_dot(p - c) >= 0.0
    };
    while ring.len() > 3 {
        let n = ring.len();
        let ear_at = |k: usize, flat_too: bool| {
            let (a, b, c) = (ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]);
            turn(a, b, c) > 0.0
                && (flat_too || !flat(a, b, c))
                && !ring
                    .iter()
                    .any(|&o| o != a && o != b && o != c && within(uv[o], uv[a], uv[b], uv[c]))
        };
        let ear = (0..n)
            .find(|&k| ear_at(k, false))
            .or_else(|| (0..n).find(|&k| ear_at(k, true)));
        if let Some(k) = ear {
            out.push([ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]]);
            ring.remove(k);
        } else if let Some(k) =
            (0..n).find(|&k| turn(ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]) == 0.0)
        {
            // in line with its neighbours: it adds nothing
            ring.remove(k);
        } else {
            return false;
        }
    }
    if turn(ring[0], ring[1], ring[2]) > 0.0 {
        out.push([ring[0], ring[1], ring[2]]);
    }
    true
}

/// The loops without repeated points, each of three points at least.
fn cleaned(loops: Vec<Ring>) -> Vec<Ring> {
    loops
        .into_iter()
        .map(|ring| {
            let mut out = Ring {
                ring: ring.ring,
                points: Vec::with_capacity(ring.points.len()),
                given: Vec::with_capacity(ring.points.len()),
            };
            for (&p, &k) in ring.points.iter().zip(&ring.given) {
                if p.is_finite() && out.points.last().is_none_or(|&q| q != p) {
                    out.points.push(p);
                    out.given.push(k);
                }
            }
            while out.points.len() > 1 && out.points[0] == out.points[out.points.len() - 1] {
                out.points.pop();
                out.given.pop();
            }
            out
        })
        .filter(|ring| ring.points.len() >= 3)
        .collect()
}

/// Meshes a trimmed B-spline face for drawing (see the module).
pub fn mesh(face: &Face, tolerances: &Tolerances) -> Result<Mesh, MeshError> {
    let patch = &face.surface;
    patch.check()?;
    let [pu, pv] = patch.degree;
    let mut loops = cleaned(
        face.loops
            .iter()
            .enumerate()
            .map(|(ring, points)| Ring {
                ring,
                points: points.clone(),
                given: (0..points.len()).collect(),
            })
            .collect(),
    );
    if loops.is_empty() {
        return Err(MeshError::Empty);
    }
    let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    for p in loops.iter().flat_map(|r| &r.points) {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let extent = hi - lo;
    if !(extent.x > 0.0 && extent.y > 0.0) {
        return Err(MeshError::Empty);
    }
    // the grid's first and last lines clear of the trim
    let margin = extent * 1e-6;
    let (lo, hi) = (lo - margin, hi + margin);
    // half the tolerance each way, for the twist between them
    let each = Tolerances {
        tolerance: 0.5 * tolerances.tolerance,
        angle: tolerances.angle,
    };
    let (cuts_u, cuts_v) = patch.cuts(lo, hi, &each);
    let (need_u, need_v) = pieces(patch, &cuts_u, &cuts_v, &each);
    let mut us = lines(&cuts_u, need_u);
    let mut vs = lines(&cuts_v, need_v);
    if face.points.is_some() {
        let near = (hi - lo) * 1e-6;
        off_trim(&mut us, &loops, |p| p.x, |p| p.y, near.x, (hi - lo).y);
        off_trim(&mut vs, &loops, |p| p.y, |p| p.x, near.y, (hi - lo).x);
    }
    let range = |ring: &Vec<DVec2>, f: fn(&DVec2) -> f64| {
        ring.iter()
            .map(f)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
                (a.min(x), b.max(x))
            })
    };
    crossing_each(&mut us, loops.iter().map(|r| range(&r.points, |p| p.x)));
    crossing_each(&mut vs, loops.iter().map(|r| range(&r.points, |p| p.y)));
    let hair = (hi - lo) * 1e-9;
    for p in loops.iter_mut().flat_map(|r| r.points.iter_mut()) {
        p.x = off_lines(&us, p.x, hair.x);
        p.y = off_lines(&vs, p.y, hair.y);
    }
    let mut loops = cleaned(loops);
    let want = orient(&mut loops);
    if want <= 0.0 {
        return Err(MeshError::Empty);
    }
    let mut cut = Cut::new(&us, &vs, face.points.is_some());
    for ring in &loops {
        cut.trace(ring, face.points.as_ref().and_then(|p| p.get(ring.ring)));
    }
    let (mut triangles, quads, whole) = cut.triangles();
    let area = |a: DVec2, b: DVec2, c: DVec2| 0.5 * (b - a).perp_dot(c - a);
    let got: f64 = triangles
        .iter()
        .map(|t| area(cut.uv[t[0]], cut.uv[t[1]], cut.uv[t[2]]))
        .chain(quads.iter().map(|q| {
            area(cut.uv[q[0]], cut.uv[q[1]], cut.uv[q[2]])
                + area(cut.uv[q[0]], cut.uv[q[2]], cut.uv[q[3]])
        }))
        .sum();
    if !whole || (got - want).abs() > 1e-6 * want {
        return Err(MeshError::Area { got, want });
    }
    // the surface at every vertex, a net's grid line's basis functions once
    let spline = patch.elementary.is_none();
    let basis_u: Vec<Basis> = if spline {
        us.iter()
            .map(|&u| Basis::at(&patch.knots_u, pu, u))
            .collect()
    } else {
        vec![]
    };
    let basis_v: Vec<Basis> = if spline {
        vs.iter()
            .map(|&v| Basis::at(&patch.knots_v, pv, v))
            .collect()
    } else {
        vec![]
    };
    let mut points = Vec::with_capacity(cut.uv.len());
    let mut normals = Vec::with_capacity(cut.uv.len());
    for (k, place) in cut.places.iter().enumerate() {
        let [s, su, sv] = match *place {
            Place::Node(i, j) if spline => patch.at(&basis_u[i], &basis_v[j]),
            Place::Node(i, j) => patch.eval(us[i], vs[j]),
            Place::Trim => {
                let at = cut.uv[k];
                patch.eval(at.x, at.y)
            }
        };
        // none where the surface pinches to a point (a cap's pole): the
        // triangles' own there, below; an offset surface has no point there
        let normal = normal_of(su, sv);
        if patch.offset != 0.0 && normal == DVec3::ZERO {
            return Err(MeshError::Pinched);
        }
        normals.push(normal);
        points.push(cut.given[k].unwrap_or(s));
    }
    // a node on one place with a trim point given (the trim through where
    // two lines cross): the trim point's place, so that the sliver between
    // them is left out and the face beside meets the same corners
    if face.points.is_some() {
        let nv = vs.len();
        for k in 0..cut.uv.len() {
            let Some(at) = cut.given[k] else {
                continue;
            };
            let i = us.partition_point(|&x| x < cut.uv[k].x);
            let j = vs.partition_point(|&y| y < cut.uv[k].y);
            for a in i.saturating_sub(1)..(i + 1).min(us.len()) {
                for b in j.saturating_sub(1)..(j + 1).min(nv) {
                    let node = cut.nodes[a * nv + b];
                    if node != NONE && points[node].distance(at) <= ONE_PLACE {
                        points[node] = at;
                    }
                }
            }
        }
    }
    // a whole cell across its shorter diagonal, the nearer the surface
    // where it bends or twists
    for q in &quads {
        if points[q[0]].distance_squared(points[q[2]])
            <= points[q[1]].distance_squared(points[q[3]])
        {
            triangles.push([q[0], q[1], q[2]]);
            triangles.push([q[0], q[2], q[3]]);
        } else {
            triangles.push([q[0], q[1], q[3]]);
            triangles.push([q[1], q[2], q[3]]);
        }
    }
    let mut pinched: Vec<DVec3> = vec![DVec3::ZERO; points.len()];
    for t in &triangles {
        let flat = (points[t[1]] - points[t[0]]).cross(points[t[2]] - points[t[0]]);
        for &k in t {
            if normals[k] == DVec3::ZERO {
                pinched[k] += flat;
            }
        }
    }
    for (n, p) in normals.iter_mut().zip(&pinched) {
        if *n == DVec3::ZERO {
            *n = p.normalize_or_zero();
        }
    }
    let flip = if face.reversed { -1.0 } else { 1.0 };
    let mut out = Mesh {
        positions: Vec::with_capacity(3 * triangles.len()),
        normals: Vec::with_capacity(3 * triangles.len()),
        boundary: cut
            .crossed
            .iter()
            .map(|&(id, ring, a, b)| Crossing {
                ring,
                a,
                b,
                point: points[id],
            })
            .collect(),
    };
    // as FreeCAD's mesher leaves out a triangle with two corners on one
    // place (a pole's)
    let apart = |a: usize, b: usize| points[a].distance(points[b]) > ONE_PLACE;
    // three corners all given on the trim in a line: a piece of a straight
    // line between two points the face beside has, which the trim bends
    // from in parameters only. It has no area to draw, and the triangle
    // beside it then has that piece for its edge, as the face beside has
    // it (cut there to the face beside's points).
    let in_line = |t: &[usize; 3]| {
        t.iter().all(|&k| cut.given[k].is_some()) && {
            let (u, v) = (points[t[1]] - points[t[0]], points[t[2]] - points[t[0]]);
            u.cross(v).length() <= 1e-9 * u.length() * v.length()
        }
    };
    for t in triangles
        .iter()
        .filter(|t| apart(t[0], t[1]) && apart(t[1], t[2]) && apart(t[2], t[0]) && !in_line(t))
    {
        let corners = if face.reversed {
            [t[0], t[2], t[1]]
        } else {
            *t
        };
        // each corner's normal on the side its triangle is wound to, the
        // triangle's own where the surface gives none, as FreeCAD's
        // `Part.meshFaces` takes them (patch 0006's drawnFace): where a
        // surface folds or pinches (a lens of collapsed rows, a pinched
        // row) its normal at a corner can face away from the triangle,
        // which then shades dark. The triangle is
        // judged as it is drawn, its corners float32: a sliver along a cut
        // is wound one way in doubles and the other in floats. Where it has
        // no area there, the surface's normal stands.
        let drawn = corners.map(|k| points[k].as_vec3());
        // two corners apart in doubles can be one place in floats: nothing
        // to draw
        if drawn[0] == drawn[1] || drawn[1] == drawn[2] || drawn[2] == drawn[0] {
            continue;
        }
        let [a, b, c] = drawn.map(|p| p.as_dvec3());
        let across = (b - a).cross(c - a);
        let length = across.length();
        for (k, p) in corners.into_iter().zip(drawn) {
            let mut n = normals[k] * flip;
            if length > 0.0 {
                let flat = across / length;
                if n.length_squared() < 0.25 {
                    n = flat;
                } else if n.dot(flat) < 0.0 {
                    n = -n;
                }
            } else if n.length_squared() < 0.25 {
                n = DVec3::Z;
            }
            out.positions.push(p.to_array());
            out.normals.push(n.as_vec3().to_array());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bicubic patch over [0, 1]^2 with `spans` spans each way, lifted
    /// by `height`(x, y) at its control points.
    fn patch(spans: usize, height: impl Fn(f64, f64) -> f64) -> Patch {
        let knots = crate::bspline::clamped_uniform(3, spans);
        let n = spans + 3;
        let mut poles = Vec::new();
        for i in 0..n {
            for j in 0..n {
                let (x, y) = (
                    crate::bspline::greville(&knots, 3, i),
                    crate::bspline::greville(&knots, 3, j),
                );
                poles.push(DVec3::new(10.0 * x, 10.0 * y, height(x, y)));
            }
        }
        Patch {
            degree: [3, 3],
            knots_u: knots.clone(),
            knots_v: knots,
            poles,
            weights: None,
            offset: 0.0,
            elementary: None,
        }
    }

    fn square(lo: f64, hi: f64) -> Vec<DVec2> {
        vec![
            DVec2::new(lo, lo),
            DVec2::new(hi, lo),
            DVec2::new(hi, hi),
            DVec2::new(lo, hi),
        ]
    }

    fn circle(c: DVec2, r: f64, n: usize) -> Vec<DVec2> {
        (0..n)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                c + r * DVec2::new(a.cos(), a.sin())
            })
            .collect()
    }

    fn area(mesh: &Mesh) -> f64 {
        mesh.positions
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|p| DVec3::from_array(p.map(f64::from)));
                0.5 * (b - a).cross(c - a).length()
            })
            .sum()
    }

    #[test]
    fn a_flat_square_holed_by_a_circle_has_its_area() {
        let face = Face {
            surface: patch(4, |_, _| 0.0),
            // the hole wound the same way as the outside: the depth decides
            loops: vec![square(0.0, 1.0), circle(DVec2::splat(0.5), 0.25, 400)],
            reversed: false,
            points: None,
        };
        let mesh = mesh(&face, &Tolerances::default()).unwrap();
        let want = 100.0 - std::f64::consts::PI * 2.5 * 2.5;
        assert!(
            (area(&mesh) - want).abs() < 0.01,
            "{} against {want}",
            area(&mesh)
        );
        // seen from +z, every triangle anticlockwise and every normal up
        for t in mesh.positions.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|p| DVec3::from_array(p.map(f64::from)));
            assert!((b - a).cross(c - a).z >= 0.0);
        }
        assert!(mesh.normals.iter().all(|n| (n[2] - 1.0).abs() < 1e-6));
    }

    /// An offset surface is meshed on its own points: each
    /// corner its distance from the net's surface along the normal there,
    /// the normal the net's.
    #[test]
    fn an_offset_surface_is_meshed_its_distance_off_the_net() {
        let dome = |x: f64, y: f64| {
            3.0 * (std::f64::consts::PI * x).sin() * (std::f64::consts::PI * y).sin()
        };
        let mut surface = patch(6, dome);
        let base = surface.clone();
        surface.offset = 2.0;
        let face = Face {
            surface,
            loops: vec![square(0.0, 1.0)],
            reversed: false,
            points: None,
        };
        let off = mesh(&face, &Tolerances::default()).unwrap();
        assert!(!off.positions.is_empty());
        for (p, n) in off.positions.iter().zip(&off.normals) {
            let (p, n) = (
                DVec3::from_array(p.map(f64::from)),
                DVec3::from_array(n.map(f64::from)),
            );
            // back along the normal onto the net's surface: x and y are 10 u
            // and 10 v there (a B-spline holds a straight line)
            let q = p - 2.0 * n;
            let [s, _, _] = base.at(
                &Basis::at(&base.knots_u, 3, q.x / 10.0),
                &Basis::at(&base.knots_v, 3, q.y / 10.0),
            );
            assert!((s - q).length() < 1e-4, "{p} is {} off", (s - q).length());
        }
        // a flat one is lifted as a whole
        let mut flat = patch(4, |_, _| 0.0);
        flat.offset = -1.5;
        let face = Face {
            surface: flat,
            loops: vec![square(0.0, 1.0)],
            reversed: false,
            points: None,
        };
        let lifted = mesh(&face, &Tolerances::default()).unwrap();
        assert!(lifted.positions.iter().all(|p| (p[2] + 1.5).abs() < 1e-6));
        assert!((area(&lifted) - 100.0).abs() < 1e-3);
    }

    /// Where the net has no normal (a pole's, rounded off a hair from a pinched
    /// row it has one) there is no offset point: refused, for BRepMesh to
    /// mesh. A net flattened to a curve has none anywhere.
    #[test]
    fn an_offset_with_no_normal_is_refused() {
        let mut flat = patch(4, |_, _| 0.0);
        for p in &mut flat.poles {
            p.y = 0.0;
        }
        flat.offset = 1.0;
        let face = Face {
            surface: flat,
            loops: vec![square(0.0, 1.0)],
            reversed: false,
            points: None,
        };
        assert_eq!(
            mesh(&face, &Tolerances::default()).err(),
            Some(MeshError::Pinched)
        );
    }

    #[test]
    fn turned_round_it_winds_and_faces_the_other_way() {
        let face = Face {
            surface: patch(4, |_, _| 0.0),
            loops: vec![circle(DVec2::splat(0.5), 0.4, 64)],
            reversed: true,
            points: None,
        };
        let mesh = mesh(&face, &Tolerances::default()).unwrap();
        for t in mesh.positions.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|p| DVec3::from_array(p.map(f64::from)));
            assert!((b - a).cross(c - a).z <= 1e-9);
        }
        assert!(mesh.normals.iter().all(|n| (n[2] + 1.0).abs() < 1e-6));
    }

    #[test]
    fn a_curved_patch_is_cut_finer_where_it_bends() {
        // a bump: the grid finer than its eight spans, and every corner on
        // the surface with the surface's normal
        let face = Face {
            surface: patch(8, |x, y| {
                4.0 * (-((x - 0.5).powi(2) + (y - 0.5).powi(2)) * 20.0).exp()
            }),
            loops: vec![square(0.05, 0.95)],
            reversed: false,
            points: None,
        };
        let tolerances = Tolerances {
            tolerance: 0.01,
            angle: 0.1,
        };
        let mesh = mesh(&face, &tolerances).unwrap();
        assert!(mesh.positions.len() / 3 > 2 * 64 * 2);
        for (p, n) in mesh.positions.iter().zip(&mesh.normals) {
            assert!((DVec3::from_array(n.map(f64::from)).length() - 1.0).abs() < 1e-5);
            assert!(p[2] >= -1e-6);
        }
    }

    #[test]
    fn a_trim_that_crosses_itself_is_refused() {
        let bow = vec![
            DVec2::new(0.1, 0.1),
            DVec2::new(0.9, 0.9),
            DVec2::new(0.9, 0.1),
            DVec2::new(0.1, 0.9),
        ];
        let face = Face {
            surface: patch(2, |_, _| 0.0),
            loops: vec![bow],
            reversed: false,
            points: None,
        };
        assert!(matches!(
            mesh(&face, &Tolerances::default()),
            Err(MeshError::Area { .. }) | Err(MeshError::Empty)
        ));
    }

    #[test]
    fn a_loop_inside_one_cell_still_meshes() {
        // smaller than a span: lines are put through it
        let face = Face {
            surface: patch(2, |_, _| 0.0),
            loops: vec![circle(DVec2::new(0.3, 0.3), 0.01, 32)],
            reversed: false,
            points: None,
        };
        let mesh = mesh(&face, &Tolerances::default()).unwrap();
        let want = std::f64::consts::PI * 0.1 * 0.1;
        assert!((area(&mesh) - want).abs() < 0.01 * want);
    }

    #[test]
    fn points_given_are_kept_and_the_grids_go_between_them() {
        // a bump trimmed by a square whose corners are given flat, below
        // it: the face beside it meets it on the straight lines between
        let corners = square(0.1, 0.9);
        let flat: Vec<DVec3> = corners
            .iter()
            .map(|p| DVec3::new(10.0 * p.x, 10.0 * p.y, -1.0))
            .collect();
        let face = Face {
            surface: patch(8, |x, y| {
                (-((x - 0.5).powi(2) + (y - 0.5).powi(2)) * 8.0).exp()
            }),
            loops: vec![corners],
            reversed: false,
            points: Some(vec![flat.clone()]),
        };
        let mesh = mesh(&face, &Tolerances::default()).unwrap();
        let drawn: std::collections::HashSet<[u32; 3]> =
            mesh.positions.iter().map(|p| p.map(f32::to_bits)).collect();
        let bits = |p: DVec3| p.as_vec3().to_array().map(f32::to_bits);
        for p in &flat {
            assert!(drawn.contains(&bits(*p)), "{p} kept");
        }
        // the grid crosses each side, each crossing on its side's line
        assert!(mesh.boundary.len() >= 4);
        for c in &mesh.boundary {
            assert_eq!(c.ring, 0);
            assert!((c.a + 1) % 4 == c.b || (c.b + 1) % 4 == c.a, "{c:?}");
            let (a, b) = (flat[c.a], flat[c.b]);
            let along = (c.point - a).dot(b - a) / (b - a).length_squared();
            assert!(along > 0.0 && along < 1.0, "{c:?}");
            assert!((a.lerp(b, along) - c.point).length() < 1e-9, "{c:?}");
            assert!(drawn.contains(&bits(c.point)), "{c:?} drawn");
        }
        // inside, the surface's own points
        assert!(mesh.positions.iter().any(|p| p[2] > 0.5));
    }

    #[test]
    fn the_basis_derivatives_are_the_slopes() {
        let knots = vec![0.0, 0.0, 0.0, 0.3, 0.3, 0.7, 1.0, 1.0, 1.0];
        let (t, h) = (0.45, 1e-6);
        let (a, b, c) = (
            Basis::at(&knots, 2, t),
            Basis::at(&knots, 2, t - h),
            Basis::at(&knots, 2, t + h),
        );
        assert_eq!(a.first, b.first);
        for r in 0..=2 {
            assert!((a.d[r] - (c.n[r] - b.n[r]) / (2.0 * h)).abs() < 1e-6);
        }
        assert!((a.n[..3].iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }
}
