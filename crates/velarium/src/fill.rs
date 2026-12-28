//! A fill's request, report and entry point ([`fill()`]), and the
//! four-sided fill: one B-spline surface across four sides, each met in
//! position (G0) or, where a face lies beside it, in tangency (G1) or in
//! curvature too (G2). A loop of more sides that turns at four corners
//! only is four-sided too, the sides it runs on through between two
//! corners one edge ([`corner_runs`]). Any other loop, or one whose faces
//! disagree at a corner, is a trimmed fill ([`crate::trim`]).
//!
//! The sides come in loop order, each running on from where the last
//! ended, as points along it and, for tangency, the unit normals of the
//! face beside it at those points. Four become the surface's edges: side
//! 0 its v = 0 edge along u, side 1 its u = 1 edge along v, side 2 its
//! v = 1 edge and side 3 its u = 0 edge, both run backwards.
//!
//! Each edge is a row of control points fitted to its side
//! ([`crate::fit`]), on the side's own parameters where it gives them, so
//! the fill meets its sides to within the fit, whatever the inside does.
//! The inner control points first minimise the thin-plate energy
//! ([`crate::energy`]) of what they add to the Coons patch of the four
//! edges (so the plate alone leaves the Coons patch: between two half
//! circles and two lines, the half cone; on the fill itself it pulled that
//! flat), or, where guides run across from one side to the
//! opposite one, to the Gordon surface of the network they and the sides
//! make, which bulges between them as they do ([`crate::gordon`]), plus, along each tangent side, a penalty on the
//! cross-boundary derivative's component along the neighbour's normal:
//! zero exactly when the fill turns into the neighbour's tangent plane.
//! That is one linear system ([`crate::band`]). Spans are halved, each
//! way, until every edge is within the distance tolerance and every
//! tangent side within the angle tolerance, or the knots reach their
//! limit; the report says how close it came. Then fairing
//! ([`crate::fair`]) moves the inside, edges and tangency untouched,
//! until its mean curvature is harmonic: the plate's shape, measured in
//! the parameters, flattens a dome; the faired one is a sphere where the
//! sides lie on one, a cylinder where they lie on one. Fairing keeps the
//! row beside every side as the first solve left it, a side met in
//! position only too, so the derivative across that is the Coons patch's
//! as the plate kept it. A fill whose sides are all met
//! in position only is not faired: harmonic mean curvature would move a
//! cone the Coons patch gives.
//!
//! A side met in curvature holds the normal part of the
//! second derivative across it too, to what the face beside bends by in
//! that direction: with position and tangent already shared, that is the
//! one more number curvature continuity asks (the curvature along the
//! side, and the twist, come with the shared curve and normals). The
//! derivative across is the surface's own, so the target is aimed again
//! after each solve. Fairing keeps the bend ([`crate::fair::Keep`]) and
//! fairs the inside as ever: by harmonic mean curvature, which came
//! nearer the answer than the least curvature variation (the sixth-order
//! fairing such sides would complete) on seven of nine holes
//! and never broke one.

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::Error;
use crate::bspline::{Surface, count, ders_basis, find_span};
use crate::energy::Plate;
use crate::fair::{Fairness, Held, Keep, fair};
use crate::fit::{chord_params, distances, fit_curve};
use crate::gordon;
use crate::guide::{self, Guide, GuideReport, Placed};
use crate::lay::Layout;
use crate::net::Net;
use crate::trim::CornerReport;

/// One side of the hole: points along it, in the loop's direction, and
/// the normals of the face beside it there for tangency (none: position
/// only).
///
/// A side that is a parametric curve can say so: each point's parameter
/// on it, where it changes polynomial piece (its knots, in the same
/// parameter) and its degree. The fill's edge is then fitted on those
/// parameters, with knots where the curve has them if the fill's degree
/// can follow its pieces (a cubic fill follows a cubic side exactly, on
/// as few spans as it has, where fitting on chord length with even knots
/// takes 64 for a side of five; an intersection approximated at degree 8
/// gains nothing from its knots, which would only crowd the net). A side
/// without a degree has its knots taken as they come. Where the side is
/// less than smooth to its second derivative (a knot there as often as
/// leaves the curve C1 at most, or, without a degree, a knot given twice:
/// a run of curves handing on, tangent where they meet and their
/// curvature apart) the fill's knot is repeated to C1, so its edge can
/// follow the side through it.
///
/// A tangent side can say which way the face beside it lies: at each
/// point, the direction into that face, along it and square to the side
/// (`beside`). The fill leaves the side the other way. Normals alone do
/// not say it: a cap on a tube's rim and one hanging under it meet the
/// same normals, and a cup flaring out takes its fill folded back into
/// it (the trimmed fill's sphere, `lay`).
///
/// A tangent side met in curvature as well (G2) gives the face beside's
/// curvature at each point (`curvature`): its second fundamental form as
/// a symmetric tensor on tangent vectors, `[xx, xy, xz, yy, yz, zz]`,
/// against the side's normal, `II(a, b) = a · W b` (a ball's is -1/r
/// every way with its normal out). Without the normals it is not read.
///
/// A side met in contact only can still give the face beside it (its
/// normals and `beside`) and say so (`contact`): the face then says how
/// the hole lies, which way the fill leaves and how the boundary turns
/// in it, for laying the boundary out, and nothing holds the fill
/// tangent to it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Side {
    pub points: Vec<DVec3>,
    #[serde(default)]
    pub normals: Option<Vec<DVec3>>,
    #[serde(default)]
    pub beside: Option<Vec<DVec3>>,
    #[serde(default)]
    pub curvature: Option<Vec<[f64; 6]>>,
    #[serde(default)]
    pub params: Option<Vec<f64>>,
    #[serde(default)]
    pub knots: Option<Vec<f64>>,
    #[serde(default)]
    pub degree: Option<usize>,
    #[serde(default)]
    pub contact: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Degree both ways, 2 to 7.
    pub degree: usize,
    /// How far an edge may stray from its side, mm.
    pub tolerance: f64,
    /// How far the fill may turn from a tangent side's face, degrees.
    pub angle_tolerance: f64,
    /// How far the fill's curvature across a side met in curvature may
    /// stray from the face beside's: a share of that curvature, and of
    /// one over the hole's size where the face is flatter.
    pub curvature_tolerance: f64,
    /// Knot spans each way to start from, and never to pass: a four-sided
    /// fill's (a trimmed one takes [`Options::across_spans`]).
    pub min_spans: usize,
    pub max_spans: usize,
    /// The most knot spans each way a trimmed fill takes ([`crate::trim`]):
    /// twice the four-sided fill's, its boundary running across its net,
    /// not along its edges. A preview sets it with
    /// `max_spans`.
    pub across_spans: usize,
    /// How hard tangency pulls against bending: the penalty's stiffness
    /// over the plate's.
    pub tangent_weight: f64,
    /// At most this many rounds of fairing after the plate's solve
    /// ([`crate::fair`]); 0 keeps the plate's shape, which flattens a
    /// dome.
    pub fairing_rounds: usize,
    /// What the fairing makes of the inside.
    pub fairness: Fairness,
    /// How much each fairing round's move is damped: the plate energy of
    /// the move against the fairing's mean stiffness. It does not change
    /// the answer, only how fast the rounds reach it and which of several
    /// equally fair surfaces they settle on (the one nearest the
    /// plate's).
    pub damping: f64,
    /// Fills four sides as any other number ([`crate::trim`]), not on the
    /// square's edges: for comparing the two.
    pub trimmed: bool,
    /// The sides need not meet: where one ends away
    /// from the next one's start, the fill carries on free between them,
    /// held to nothing there, as a fill between edges that do not close a
    /// loop should be. Not asked, such sides are refused ([`Error::Open`]).
    pub open: bool,
    /// The solved fill refitted onto the lightest net that keeps its shape
    /// and its sides ([`crate::light`]); false keeps the
    /// solve's own net, for studying the solve.
    pub light: bool,
    /// The guides pull the fill near them rather than hold it to them: as
    /// softly as keeps every guide within this many mm of it
    /// ([`crate::guide::rest_within`]), where it comes to rest the shape kept
    /// from then on, so a guide that cannot be met smoothly (passing near
    /// another but not through it, ending short of a side) bends the fill no
    /// more than that asks. Guides that cannot all come within it are met as
    /// nearly as they allow. The sides are held as ever; no guide is blended
    /// through ([`crate::gordon`]). None, the guides held hard.
    pub relax_within: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            degree: 3,
            tolerance: 1e-4,
            angle_tolerance: 0.05,
            curvature_tolerance: 0.02,
            min_spans: 4,
            max_spans: 64,
            across_spans: 128,
            tangent_weight: 1e5,
            fairing_rounds: 30,
            fairness: Fairness::default(),
            damping: 1e-3,
            trimmed: false,
            open: false,
            light: true,
            relax_within: None,
        }
    }
}

/// How close one side came, in the order the sides were given.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SideReport {
    /// The largest distance from a point of the side to the fill's edge, mm.
    pub gap: f64,
    /// The largest angle between the fill and the face beside, degrees;
    /// none for a side met in position only.
    pub angle: Option<f64>,
    /// The largest difference between the fill's normal curvature across
    /// the side and the face beside's, 1/mm; none for a side not met in
    /// curvature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curvature: Option<f64>,
}

/// The second fundamental form `w` (a side's `curvature`) of `a` and `b`.
pub(crate) fn form(w: &[f64; 6], a: DVec3, b: DVec3) -> f64 {
    let [xx, xy, xz, yy, yz, zz] = *w;
    a.x * (xx * b.x + xy * b.y + xz * b.z)
        + a.y * (xy * b.x + yy * b.y + yz * b.z)
        + a.z * (xz * b.x + yz * b.y + zz * b.z)
}

/// A surface's normal curvature in the direction `d` (unit, tangent) at
/// a point whose derivatives `second` gives (`Surface::second`), against
/// the normal `n`: d written in the derivatives along u and v, and the
/// second fundamental form taken of it.
pub(crate) fn normal_curvature(second: &[DVec3; 6], n: DVec3, d: DVec3) -> f64 {
    let [_, su, sv, suu, suv, svv] = *second;
    let (e, f, g) = (su.dot(su), su.dot(sv), sv.dot(sv));
    let det = e * g - f * f;
    if det.abs() < 1e-300 {
        return 0.0;
    }
    let (du, dv) = (su.dot(d), sv.dot(d));
    let (a, b) = ((g * du - f * dv) / det, (e * dv - f * du) / det);
    a * a * n.dot(suu) + 2.0 * a * b * n.dot(suv) + b * b * n.dot(svv)
}

/// Whether a curvature difference `off` at a side whose face bends by
/// `wanted` is within tolerance, on a hole `size` across.
pub(crate) fn curvature_met(off: f64, wanted: f64, size: f64, opts: &Options) -> bool {
    off <= opts.curvature_tolerance * wanted.abs().max(1.0 / size.max(1e-9))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub spans_u: usize,
    pub spans_v: usize,
    /// Solves it took, knots doubled between them.
    pub rounds: usize,
    /// Rounds of fairing, and the last one's largest move, mm.
    pub fairing: usize,
    pub step: f64,
    /// Whether the fairing settled. A trimmed fill whose fairing did not,
    /// and left its sides out of tolerance, is the first solve's surface,
    /// unfaired (`fairing` 0).
    pub settled: bool,
    /// How the boundary sits in the parameter square: on its edges, or
    /// laid into it and trimmed.
    pub layout: Layout,
    /// Corners whose faces disagree, where the fill is tangent to
    /// neither exactly.
    pub corners: Vec<CornerReport>,
    pub sides: Vec<SideReport>,
    /// Where the fill carries on free between sides that do not meet
    /// ([`Options::open`]), for trimming it there by its own curves.
    pub free: Vec<FreeReport>,
    /// How close it came to each guide, in the order they were given
    /// (stage 3).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<GuideReport>,
}

/// A stretch of the boundary held to nothing: from where side `after`
/// ends to where the next starts, straight across the parameter square.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FreeReport {
    pub after: usize,
    pub from: [f64; 2],
    pub to: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fill {
    pub surface: Surface,
    pub report: Report,
}

/// A side placed on the surface: which edge, its points running the way
/// the edge's parameter does, and where on [0, 1] its curve changes
/// polynomial piece (none known: none).
struct Edge {
    /// Which side given each point comes from: one, or several the loop
    /// runs straight on through ([`corner_runs`]).
    from: Vec<usize>,
    params: Vec<f64>,
    points: Vec<DVec3>,
    normals: Option<Vec<DVec3>>,
    /// The face beside's curvature, a side met in curvature.
    forms: Option<Vec<[f64; 6]>>,
    length: f64,
    breaks: Vec<Break>,
}

/// Where a side changes polynomial piece, along its edge's parameter, and
/// whether it is less than smooth to its second derivative there: the fill
/// is then only C1 there too.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Break {
    at: f64,
    rough: bool,
}

/// How much faster one stretch of a side may run in its own parameter
/// than another for the fill to take that parameter: past it the fill's
/// parameter lines would bunch, and chord length serves better.
const SPREAD: f64 = 4.0;

/// A side's own parameters `raw`, running along its points, scaled to
/// [0, 1], with the scaling's ends (the raw parameter at 0 and at 1); none
/// when they do not increase strictly or spread too far ([`SPREAD`]) for
/// the side's `chord` parameters.
fn own_params(raw: &[f64], chord: &[f64]) -> Option<(Vec<f64>, f64, f64)> {
    let (s0, s1) = (raw[0], raw[raw.len() - 1]);
    let range = s1 - s0;
    if !range.is_finite() || range == 0.0 {
        return None;
    }
    let t: Vec<f64> = raw.iter().map(|s| (s - s0) / range).collect();
    let (mut slow, mut fast) = (f64::INFINITY, 0.0_f64);
    for k in 1..t.len() {
        let dt = t[k] - t[k - 1];
        if dt <= 0.0 || !dt.is_finite() {
            return None;
        }
        let speed = (chord[k] - chord[k - 1]) / dt;
        slow = slow.min(speed);
        fast = fast.max(speed);
    }
    (fast <= SPREAD * slow).then_some((t, s0, s1))
}

/// The spans of clamped knots of degree `p`.
fn spans(p: usize, knots: &[f64]) -> usize {
    knots.len() - 2 * p - 1
}

/// Clamped knots of degree `p` on [0, 1] with `inner` inside.
fn clamped(p: usize, inner: &[f64]) -> Vec<f64> {
    let mut knots = vec![0.0; p + 1];
    knots.extend_from_slice(inner);
    knots.extend(std::iter::repeat_n(1.0, p + 1));
    knots
}

/// How many points of each of its rows a span must hold to be halved: each
/// half keeps about two, so nothing between them is left to the fit alone.
/// A side sampled every ten millimetres along a line was fitted on spans of
/// five, and its edge bulged 0.04 mm between its points, which the fill's
/// gaps, read at the points, never saw.
const HALVED_HOLDS: usize = 4;

/// `knots` with every span halved, or as many of the widest as keep
/// within `max` spans; none when there are `max` already. A knot repeated
/// stays as often as it was: its spans of no width are not halved. With
/// `rows` (the parameters of the points each row is fitted to), a span is
/// halved only where every row has [`HALVED_HOLDS`] of its points.
fn refined(p: usize, knots: &[f64], max: usize, rows: &[&[f64]]) -> Option<Vec<f64>> {
    let n = spans(p, knots);
    if n >= max {
        return None;
    }
    let bounds = &knots[p..knots.len() - p];
    let holds = |s: usize| {
        rows.iter().all(|row| {
            let (a, b) = (bounds[s], bounds[s + 1]);
            row.iter().filter(|t| **t >= a && **t <= b).count() >= HALVED_HOLDS
        })
    };
    let mut widest: Vec<usize> = (0..n)
        .filter(|&s| bounds[s + 1] > bounds[s] && holds(s))
        .collect();
    if widest.is_empty() {
        return None;
    }
    widest.sort_by(|&a, &b| (bounds[b + 1] - bounds[b]).total_cmp(&(bounds[a + 1] - bounds[a])));
    let mut inner = knots[p + 1..knots.len() - p - 1].to_vec();
    inner.extend(
        widest[..widest.len().min(max - n)]
            .iter()
            .map(|&s| (bounds[s] + bounds[s + 1]) / 2.0),
    );
    inner.sort_by(f64::total_cmp);
    Some(clamped(p, &inner))
}

/// The knots along one direction of the fill, whose two sides break at
/// `a` and `b`: knots at all of those (one for breaks closer than a
/// thousandth, rough where either is), repeated to C1 where rough, spans
/// halved until there are `min`; even knots if the breaks alone pass `max`.
fn knots_along(p: usize, a: &[Break], b: &[Break], min: usize, max: usize) -> Vec<f64> {
    let mut all: Vec<Break> = a.iter().chain(b).copied().collect();
    all.sort_by(|x, y| x.at.total_cmp(&y.at));
    let mut kept: Vec<Break> = vec![];
    for x in all {
        match kept.last_mut() {
            Some(k) if x.at - k.at < 1e-3 => k.rough |= x.rough,
            _ => kept.push(x),
        }
    }
    if kept.len() >= max {
        kept.clear();
    }
    let inner: Vec<f64> = kept
        .iter()
        .flat_map(|k| {
            std::iter::repeat_n(
                k.at,
                if k.rough {
                    p.saturating_sub(1).max(1)
                } else {
                    1
                },
            )
        })
        .collect();
    let mut knots = clamped(p, &inner);
    while spans(p, &knots) < min {
        match refined(p, &knots, max, &[]) {
            Some(k) => knots = k,
            None => break,
        }
    }
    knots
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Bottom,
    Right,
    Top,
    Left,
}

impl Place {
    /// The surface parameter (u, v) at the edge's own parameter `t`.
    fn uv(self, t: f64) -> (f64, f64) {
        match self {
            Place::Bottom => (t, 0.0),
            Place::Top => (t, 1.0),
            Place::Left => (0.0, t),
            Place::Right => (1.0, t),
        }
    }
}

/// Fills the hole `sides` bound, any number of them in loop order: four
/// on the square's edges (exactly, on light nets) unless asked otherwise,
/// any other number laid into the square and trimmed ([`crate::trim`]).
pub fn fill(sides: &[Side], opts: &Options) -> Result<Fill, Error> {
    fill_through(sides, &[], opts)
}

/// [`fill()`], passing through `guides` too, curves and points inside the
/// hole (stage 3; [`crate::guide`]).
pub fn fill_through(sides: &[Side], guides: &[Guide], opts: &Options) -> Result<Fill, Error> {
    if sides.is_empty() {
        return Err(Error::Sides);
    }
    if let Some(k) = guides.iter().position(|g| g.points.is_empty()) {
        return Err(Error::GuidePoints(k));
    }
    let p = opts.degree;
    if !(2..=7).contains(&p) {
        return Err(Error::Degree(p));
    }
    for (k, side) in sides.iter().enumerate() {
        if side.points.len() < 2 {
            return Err(Error::FewPoints(k));
        }
        if let Some(n) = &side.normals
            && n.len() != side.points.len()
        {
            return Err(Error::Normals(k, n.len(), side.points.len()));
        }
        if let Some(b) = &side.beside
            && b.len() != side.points.len()
        {
            return Err(Error::Beside(k, b.len(), side.points.len()));
        }
        if let Some(c) = &side.curvature
            && c.len() != side.points.len()
        {
            return Err(Error::Curvature(k, c.len(), side.points.len()));
        }
        if let Some(s) = &side.params
            && s.len() != side.points.len()
        {
            return Err(Error::Params(k, s.len(), side.points.len()));
        }
    }
    let n = sides.len();
    let mut open = false;
    for k in 0..n {
        let next = (k + 1) % n;
        if gap_after(sides, k) {
            if !opts.open {
                let gap = sides[k]
                    .points
                    .last()
                    .map_or(0.0, |a| a.distance(sides[next].points[0]));
                return Err(Error::Open(k, next, gap));
            }
            open = true;
        }
        if chord_params(&sides[k].points).1 <= 1e-9 {
            return Err(Error::Degenerate(k));
        }
    }
    // the square holds its edges exactly, but cannot relax a corner whose
    // faces disagree (it would hold both tangent planes at one point), nor
    // carry on free between sides that do not meet
    let runs = (!opts.trimmed && !open && !crate::trim::disagreeing(sides, opts))
        .then(|| corner_runs(sides))
        .flatten();
    match runs {
        Some((edges, from)) => square(&edges, &from, n, guides, opts),
        None => crate::trim::fill(sides, guides, opts),
    }
}

/// Whether side `k` ends away from where the next one starts: further
/// than a thousandth of the longest side (of a millimetre at least).
pub(crate) fn gap_after(sides: &[Side], k: usize) -> bool {
    let size = sides
        .iter()
        .map(|s| chord_params(&s.points).1)
        .fold(0.0, f64::max);
    let next = (k + 1) % sides.len();
    sides[k]
        .points
        .last()
        .is_some_and(|a| a.distance(sides[next].points[0]) > 1e-3 * size.max(1.0))
}

/// The four sides of the square a loop makes: the runs
/// between the four corners where it turns, from [`CORNER`] to 170
/// degrees, each the sides along it end to end, and for each run's points
/// the side given they come from. Where the loop runs on through a joint
/// (a side cut in two, an edge a body split), the two sides are one edge
/// of the square, a knot where they join; as two, the joint is no corner
/// the square can have (its edges would meet in a line and its normal be
/// lost there). None where the loop has other than four corners, doubles
/// back at one, or a run joins sides one of which holds a face and one
/// not, which no one edge can: the trimmed fill's.
fn corner_runs(sides: &[Side]) -> Option<(Vec<Side>, Vec<Vec<usize>>)> {
    let n = sides.len();
    let turn = |k: usize| {
        let before = &sides[(k + n - 1) % n].points;
        let after = &sides[k].points;
        let arriving = (before[before.len() - 1] - before[before.len() - 2]).normalize_or_zero();
        let leaving = (after[1] - after[0]).normalize_or_zero();
        arriving.angle_between(leaving).to_degrees()
    };
    let mut corners = Vec::new();
    for k in 0..n {
        let t = turn(k);
        if t.is_nan() || t > 170.0 {
            return None;
        }
        if t >= CORNER {
            corners.push(k);
        }
    }
    if corners.len() != 4 {
        return None;
    }
    // a face held: a contact side's is a hint the square needs none of
    let held = |s: &Side| s.normals.is_some() && !s.contact;
    let curved = |s: &Side| held(s) && s.curvature.is_some();
    let mut edges = Vec::with_capacity(4);
    let mut from = Vec::with_capacity(4);
    for c in 0..4 {
        let (a, b) = (corners[c], corners[(c + 1) % 4]);
        let run: Vec<usize> = (0..(b + n - a) % n).map(|i| (a + i) % n).collect();
        let first = &sides[run[0]];
        if run.len() == 1 {
            edges.push(first.clone());
            from.push(vec![run[0]; first.points.len()]);
            continue;
        }
        if run
            .iter()
            .any(|&k| held(&sides[k]) != held(first) || curved(&sides[k]) != curved(first))
        {
            return None;
        }
        // end to end, each side after the first from its second point (its
        // first is where the last ended)
        let mut points: Vec<DVec3> = Vec::new();
        let mut normals: Vec<DVec3> = Vec::new();
        let mut forms: Vec<[f64; 6]> = Vec::new();
        let mut origin = Vec::new();
        let mut joints = Vec::new();
        for (r, &k) in run.iter().enumerate() {
            let skip = usize::from(r > 0);
            if r > 0 {
                joints.push(points.len() - 1);
            }
            let side = &sides[k];
            points.extend(&side.points[skip..]);
            if let Some(nm) = side.normals.as_ref().filter(|_| held(first)) {
                normals.extend(&nm[skip..]);
            }
            if let Some(w) = side.curvature.as_ref().filter(|_| curved(first)) {
                forms.extend(&w[skip..]);
            }
            origin.extend(std::iter::repeat_n(k, side.points.len() - skip));
        }
        // its own parameter its length along it, a knot at each joint
        let mut along = vec![0.0];
        for w in points.windows(2) {
            along.push(along[along.len() - 1] + w[0].distance(w[1]));
        }
        edges.push(Side {
            knots: Some(joints.iter().map(|&j| along[j]).collect()),
            params: Some(along),
            points,
            normals: held(first).then_some(normals),
            beside: None,
            curvature: curved(first).then_some(forms),
            degree: None,
            contact: false,
        });
        from.push(origin);
    }
    Some((edges, from))
}

/// How far the loop turns at a corner of the square, at the least,
/// degrees: less, and it runs on through it.
const CORNER: f64 = 20.0;

/// Spans each way a four-sided fill met in curvature is tried on in its
/// own degree, below [`crate::light::DEGREE`], before it is solved in that.
const CUBIC_SPANS: usize = 16;

/// The four-sided fill: each side a row of the square's edge, fitted;
/// `from` says which of the `count` sides given each point is, for the
/// report.
fn square(
    sides: &[Side],
    from: &[Vec<usize>],
    count: usize,
    guides: &[Guide],
    opts: &Options,
) -> Result<Fill, Error> {
    // met in curvature: in its own degree on few spans, the lightest where
    // the sides are met so (a wavy patch, 6 spans each way, 81 control
    // points where quintics took 121); else of degree 5 at the least:
    // cubics took 64 spans each way to bend a box corner's three fillets'
    // curvature across, quintics 32, 4489 control points to 1369. Those from 8 spans: met on 4, a hole in a ball
    // was still too stiff inside to come round, 0.020 mm off it, on 8
    // 0.0045, as cubics on 16 by 32 had it (0.0037)
    let curved = sides
        .iter()
        .any(|s| s.curvature.is_some() && s.normals.is_some());
    if curved && opts.degree < crate::light::DEGREE {
        let few = Options {
            max_spans: opts.max_spans.min(CUBIC_SPANS),
            ..opts.clone()
        };
        let fill = square_at(sides, from, count, guides, &few)?;
        if fill.report.spans_u < CUBIC_SPANS && fill.report.spans_v < CUBIC_SPANS {
            return Ok(fill);
        }
        let quintic = Options {
            degree: crate::light::DEGREE,
            min_spans: opts.min_spans.max(8),
            ..opts.clone()
        };
        return square_at(sides, from, count, guides, &quintic);
    }
    square_at(sides, from, count, guides, opts)
}

/// [`square`] in `opts`' degree, from its spans.
fn square_at(
    sides: &[Side],
    from: &[Vec<usize>],
    count: usize,
    guides: &[Guide],
    opts: &Options,
) -> Result<Fill, Error> {
    let p = opts.degree;
    let edge = |k: usize, reverse: bool| -> Result<Edge, Error> {
        let mut points = sides[k].points.clone();
        // a side met in contact gives its face for laying a trimmed fill's
        // boundary out, which the square needs none of: nothing holds the
        // fill tangent to it
        let mut normals = sides[k].normals.clone().filter(|_| !sides[k].contact);
        let mut forms = (sides[k].curvature.clone()).filter(|_| normals.is_some());
        let mut raw = sides[k].params.clone();
        let mut origin = from[k].clone();
        if reverse {
            points.reverse();
            origin.reverse();
            if let Some(n) = &mut normals {
                n.reverse();
            }
            if let Some(c) = &mut forms {
                c.reverse();
            }
            if let Some(s) = &mut raw {
                s.reverse();
            }
        }
        let normals = normals.map(|n| n.into_iter().map(DVec3::normalize_or_zero).collect());
        let (chord, length) = chord_params(&points);
        if length <= 1e-9 {
            return Err(Error::Degenerate(k));
        }
        let (params, breaks) = match raw.as_deref().and_then(|s| own_params(s, &chord)) {
            Some((t, s0, s1)) => {
                let followed = sides[k].degree.is_none_or(|d| d <= p);
                let mut knots: Vec<f64> = (sides[k].knots.iter().flatten())
                    .filter(|_| followed)
                    .map(|s| (s - s0) / (s1 - s0))
                    .collect();
                knots.sort_by(f64::total_cmp);
                // each inside once, with how often the side has it
                let mut breaks: Vec<Break> = vec![];
                let mut i = 0;
                while i < knots.len() {
                    let times = knots[i..]
                        .iter()
                        .take_while(|x| **x - knots[i] < 1e-9)
                        .count();
                    if (1e-6..1.0 - 1e-6).contains(&knots[i]) {
                        let rough = match sides[k].degree {
                            Some(d) => d.saturating_sub(times) < 2,
                            None => times > 1,
                        };
                        breaks.push(Break {
                            at: knots[i],
                            rough,
                        });
                    }
                    i += times;
                }
                (t, breaks)
            }
            None => (chord, Vec::new()),
        };
        Ok(Edge {
            from: origin,
            params,
            points,
            normals,
            forms,
            length,
            breaks,
        })
    };
    let bottom = edge(0, false)?;
    let right = edge(1, false)?;
    let top = edge(2, true)?;
    let left = edge(3, true)?;
    let mid = |a: DVec3, b: DVec3| (a + b) / 2.0;
    let c00 = mid(bottom.points[0], left.points[0]);
    let c10 = mid(*bottom.points.last().unwrap_or(&c00), right.points[0]);
    let c11 = mid(
        *right.points.last().unwrap_or(&c10),
        *top.points.last().unwrap_or(&c10),
    );
    let c01 = mid(top.points[0], *left.points.last().unwrap_or(&c00));
    let lu = (bottom.length + top.length) / 2.0;
    let lv = (left.length + right.length) / 2.0;

    let max = opts.max_spans.max(1);
    let min = opts.min_spans.clamp(1, max);
    let mut ku = knots_along(p, &bottom.breaks, &top.breaks, min, max);
    let mut kv = knots_along(p, &left.breaks, &right.breaks, min, max);
    // halves the spans along u, v or both as asked, those that can be:
    // whether any were
    let (along_u, along_v) = (
        [&bottom.params[..], &top.params[..]],
        [&left.params[..], &right.params[..]],
    );
    let refine = |ku: &mut Vec<f64>, kv: &mut Vec<f64>, u: bool, v: bool| {
        let mut any = false;
        for (knots, asked, rows) in [(ku, u, &along_u), (kv, v, &along_v)] {
            if let Some(k) = refined(p, knots, max, &rows[..]).filter(|_| asked) {
                *knots = k;
                any = true;
            }
        }
        any
    };
    // the guides' points, placed once on the fill made without them
    // ([`crate::guide`]); the four sides hold every point of theirs
    let edges = [&bottom, &right, &top, &left];
    let held: Vec<DVec3> = edges
        .iter()
        .flat_map(|e| e.points.iter().copied())
        .collect();
    let step = edges.iter().map(|e| e.length).sum::<f64>() / held.len().max(1) as f64;
    // the guides that run from one side to the opposite one, which the
    // reference passes through ([`crate::gordon`]), as many each way as a
    // polynomial of the degree runs through
    fn line(e: &Edge) -> gordon::Line<'_> {
        gordon::Line {
            params: &e.params,
            points: &e.points,
        }
    }
    // relaxed guides are blended through by none: the Gordon surface passes
    // through every one of its curves, which is what Relax lets go
    let mut network = match opts.relax_within {
        Some(_) => gordon::Network::default(),
        None => gordon::network(
            guides,
            line(&bottom),
            line(&top),
            line(&left),
            line(&right),
            2.0 * step,
            p.saturating_sub(1),
        ),
    };
    let mut on: Option<Vec<Placed>> = guides.is_empty().then(Vec::new);
    let mut rounds = 0;
    loop {
        rounds += 1;
        let rows = [
            fit_curve(&ku, p, &bottom.params, &bottom.points, c00, c10)?,
            fit_curve(&ku, p, &top.params, &top.points, c01, c11)?,
        ];
        let cols = [
            fit_curve(&kv, p, &left.params, &left.points, c00, c01)?,
            fit_curve(&kv, p, &right.params, &right.points, c10, c11)?,
        ];
        // each point's distance from its edge, with the edge
        let gaps = [
            (
                &bottom,
                distances(&ku, p, &rows[0], &bottom.params, &bottom.points),
            ),
            (&top, distances(&ku, p, &rows[1], &top.params, &top.points)),
            (
                &left,
                distances(&kv, p, &cols[0], &left.params, &left.points),
            ),
            (
                &right,
                distances(&kv, p, &cols[1], &right.params, &right.points),
            ),
        ];
        let worst = |d: &[f64]| d.iter().copied().fold(0.0, f64::max);
        let u_short = worst(&gaps[0].1).max(worst(&gaps[1].1)) > opts.tolerance;
        let v_short = worst(&gaps[2].1).max(worst(&gaps[3].1)) > opts.tolerance;
        if refine(&mut ku, &mut kv, u_short, v_short) {
            continue;
        }
        let placed = [
            (Place::Bottom, &bottom),
            (Place::Top, &top),
            (Place::Left, &left),
            (Place::Right, &right),
        ];
        let none: [Option<Vec<f64>>; 4] = Default::default();
        let sides_of = [&bottom, &top, &left, &right];
        if on.is_none() {
            // the fill without the guides, on the Coons patch of its sides,
            // where the guides are placed
            let none_across = gordon::Network::default();
            let coons = reference(p, &ku, &kv, &rows, &cols, &none_across, sides_of)?;
            let bare = solve(
                p,
                &ku,
                &kv,
                &rows,
                &cols,
                &coons,
                &placed,
                &none,
                &[],
                lu,
                lv,
                opts,
            )?;
            network = gordon::settle(network, &bare);
            let mut at = place_guides(&bare, guides, &network, &held, 2.0 * step, lu.max(lv));
            // relaxed: where the fill comes to rest with the guides as springs
            // on it is held from here on ([`guide::relaxed`])
            if let Some(within) = opts.relax_within.filter(|_| !at.is_empty()) {
                let mut rest = |springs: &[Placed]| {
                    solve(
                        p, &ku, &kv, &rows, &cols, &coons, &placed, &none, springs, lu, lv, opts,
                    )
                };
                let size = (lu * lv).sqrt();
                at = guide::rest_within(&at, guides.len(), within, size, &mut rest)?;
            }
            on = Some(at);
        }
        let reference = reference(p, &ku, &kv, &rows, &cols, &network, sides_of)?;
        let at = on.as_deref().unwrap_or(&[]);
        // a network's guide held where the reference passes it, which is
        // within the fit of the guide: held to the guide's own point, the
        // plate moved the net's poles a hundredth of a millimetre to close
        // the last thousandths of one, in ways it hardly resists, and a long
        // cylinder through an arc came 0.007 mm off itself
        let holds = held_on(p, &ku, &kv, &reference, at, &network);
        let mut surface = solve(
            p, &ku, &kv, &rows, &cols, &reference, &placed, &none, &holds, lu, lv, opts,
        )?;
        let curving = placed.iter().any(|(_, e)| e.forms.is_some());
        if curving {
            // each solve's derivative across says what the next's second
            // derivative across must bend by
            for _ in 0..CURVING_AIMS {
                let wanted = placed.map(|(place, e)| bend_across(&surface, place, e));
                surface = solve(
                    p, &ku, &kv, &rows, &cols, &reference, &placed, &wanted, &holds, lu, lv, opts,
                )?;
            }
        }
        let mut sides = vec![
            SideReport {
                gap: 0.0,
                angle: None,
                curvature: None,
            };
            count
        ];
        for (e, d) in &gaps {
            for (&k, &d) in e.from.iter().zip(d) {
                sides[k].gap = sides[k].gap.max(d);
            }
        }
        // each edge's worst turn from its faces, and each side's
        let mut turns = [0.0_f64; 4];
        for (q, (place, e)) in placed.iter().enumerate() {
            if let Some(normals) = &e.normals {
                for ((&t, n), &k) in e.params.iter().zip(normals).zip(&e.from) {
                    let (u, v) = place.uv(t);
                    let a = surface
                        .normal(u, v)
                        .dot(*n)
                        .abs()
                        .min(1.0)
                        .acos()
                        .to_degrees();
                    turns[q] = turns[q].max(a);
                    sides[k].angle = Some(sides[k].angle.map_or(a, |x| x.max(a)));
                }
            }
        }
        let mut bent = [false; 4];
        for (q, (place, e)) in placed.iter().enumerate() {
            if let Some((offs, met)) = bent_across(&surface, *place, e, lu.max(lv), opts) {
                for (&k, off) in e.from.iter().zip(offs) {
                    let worst = sides[k].curvature.unwrap_or(0.0);
                    sides[k].curvature = Some(worst.max(off.unwrap_or(0.0)));
                }
                bent[q] = !met;
            }
        }
        // a side along u turns true with more spans along u, and so on
        let turned = |q: usize| turns[q] > opts.angle_tolerance;
        let u_turned = turned(0) || turned(1) || bent[0] || bent[1];
        let v_turned = turned(2) || turned(3) || bent[2] || bent[3];
        if refine(&mut ku, &mut kv, u_turned, v_turned) {
            continue;
        }
        // finer where a guide is missed, only there
        let (guided, guide_misses) = guide::measured(&surface, guides.len(), at, opts.tolerance);
        if !guide::met(&guided, opts.tolerance) {
            let finer_u = crate::trim::refined_at(p, &ku, guide_misses.iter().map(|m| m.x), max);
            let finer_v = crate::trim::refined_at(p, &kv, guide_misses.iter().map(|m| m.y), max);
            if finer_u.is_some() || finer_v.is_some() {
                ku = finer_u.unwrap_or(ku);
                kv = finer_v.unwrap_or(kv);
                continue;
            }
        }
        // fairing moves neither the edges nor the row beside each, so what
        // was measured above still holds; the row after, beside a side met
        // in curvature, moves along the normal held to its bend ([`Keep`]),
        // its lean where the solve put it. Beside a side met in position
        // only the row is the first solve's too, the derivative across it
        // the Coons patch's as far as the plate kept it: free there, the
        // fairing asked no curvature across the side and flattened a half
        // pipe across its lines when its arcs were tangent, 10 mm under. Holding it was tried before and put a
        // deleted fillet 0.11 mm off its cylinder, when the first solve
        // was drawn to arcs' derivatives across
        let rows_held = |_: &Edge| 1;
        let held = Held {
            v0: rows_held(&bottom),
            v1: rows_held(&top),
            u0: rows_held(&left),
            u1: rows_held(&right),
        };
        let moving = held.moving(surface.nu, surface.nv);
        let keep: Vec<Keep> = placed
            .iter()
            .flat_map(|(place, e)| bends(*place, e))
            .chain(holds.iter().map(guide::kept))
            .collect();
        let unfaired = surface.clone();
        // every side met in position only: the solve is the Coons patch of
        // the edges, bent only where a guide asks, and fairing would move
        // it off a cone, whose mean curvature is not harmonic (cylinders it
        // keeps, the rows beside every side held). Before
        // they were, it asked no curvature across any side, a soap film
        // that pulled a half pipe's loop flat to its chord
        let in_contact = placed.iter().all(|(_, e)| e.normals.is_none());
        let mut fairing = if in_contact {
            crate::fair::Fairing {
                rounds: 0,
                step: 0.0,
                settled: true,
            }
        } else {
            fair(&mut surface, &moving, &|_, _| 1.0, &keep, lu, lv, opts)
        };
        let (mut guided_now, _) = guide::measured(&surface, guides.len(), at, opts.tolerance);
        let let_go = !at.is_empty()
            && !guide::met(&guided_now, opts.tolerance)
            && guide::further(&guided_now, &guided, opts.tolerance);
        // fairing that left it less fair keeps the first solve, as the
        // trimmed fill does ([`crate::fair::unfairness`])
        let rippled = fairing.rounds > 0
            && !guide::further(&guided, &guided_now, opts.tolerance)
            && !crate::fair::fairer(&surface, &unfaired, &|_, _| true);
        if let_go || rippled {
            // fairing let a guide go, or left it less fair: the surface it
            // was faired from
            surface = unfaired;
            guided_now = guided;
            fairing.rounds = 0;
            // the first solve kept, nothing left unsettled (a fairing given up
            // early stops unsettled, `fair::fair`)
            fairing.settled = true;
        }
        // the lightest net that keeps it, meeting its sides and guides as
        // well as it did, unless a side is met in curvature
        // ([`crate::light`])
        if opts.light && !curving {
            let mut accept = |light: &Surface| {
                let (m, g, misses) = measured(light, &placed, count, guides.len(), at, opts);
                if crate::trim::no_worse(&m, &sides, false, opts)
                    && guide::no_worse(&g, &guided_now, opts.tolerance)
                {
                    Ok(())
                } else {
                    Err(misses)
                }
            };
            let anchors: Vec<(DVec2, DVec3)> = placed
                .iter()
                .flat_map(|(place, e)| {
                    e.params.iter().zip(&e.points).map(|(&t, &q)| {
                        let (u, v) = place.uv(t);
                        (DVec2::new(u, v), q)
                    })
                })
                .chain(at.iter().map(|g| (g.uv, g.point)))
                .collect();
            if let Some(light) =
                crate::light::lightest(&surface, &|_, _| true, &anchors, opts, &mut accept)
            {
                (sides, guided_now, _) = measured(&light, &placed, count, guides.len(), at, opts);
                surface = light;
            }
        }
        let q = surface.degree;
        return Ok(Fill {
            report: Report {
                spans_u: spans(q, &surface.knots_u),
                spans_v: spans(q, &surface.knots_v),
                rounds,
                fairing: fairing.rounds,
                step: fairing.step,
                settled: fairing.settled,
                layout: Layout::Square,
                corners: Vec::new(),
                sides,
                free: Vec::new(),
                guides: match opts.relax_within {
                    Some(_) => guide::reported(&surface, guides.len(), at),
                    None => guided_now,
                },
            },
            surface,
        });
    }
}

/// How near `surface` comes to the four sides' points, each from where it
/// lies on the square, and how far it turns from their faces there; and
/// to the guides' placed points (`light`'s nets, measured as the solve's
/// were). And where in the square the points out of the tolerances lie.
fn measured(
    surface: &Surface,
    placed: &[(Place, &Edge); 4],
    given: usize,
    count: usize,
    at: &[Placed],
    opts: &Options,
) -> (Vec<SideReport>, Vec<GuideReport>, Vec<DVec2>) {
    let mut sides = vec![
        SideReport {
            gap: 0.0,
            angle: None,
            curvature: None,
        };
        given
    ];
    let mut misses = Vec::new();
    for (place, e) in placed {
        for (m, (&t, &point)) in e.params.iter().zip(&e.points).enumerate() {
            let side = &mut sides[e.from[m]];
            let (u, v) = place.uv(t);
            let (q, d) = crate::trim::nearest(surface, DVec2::new(u, v), point);
            side.gap = side.gap.max(d);
            let mut missed = d > opts.tolerance;
            if let Some(n) = e.normals.as_ref().map(|n| n[m]) {
                let a = surface
                    .normal(q.x, q.y)
                    .dot(n)
                    .abs()
                    .min(1.0)
                    .acos()
                    .to_degrees();
                side.angle = Some(side.angle.map_or(a, |x| x.max(a)));
                missed |= a > opts.angle_tolerance;
            }
            if missed {
                misses.push(DVec2::new(u, v));
            }
        }
    }
    let (guides, guide_misses) = guide::measured(surface, count, at, opts.tolerance);
    misses.extend(guide_misses);
    (sides, guides, misses)
}

/// What fairing keeps along a side met in curvature: at each of its
/// points away from the ends, the second derivative across bent as the
/// face beside bends the derivative across ([`Keep`]'s `bend`). Its point
/// and tangency are the held rows' already, so only the bend counts.
fn bends(place: Place, e: &Edge) -> Vec<Keep> {
    let (Some(normals), Some(forms)) = (&e.normals, &e.forms) else {
        return Vec::new();
    };
    let across = if matches!(place, Place::Bottom | Place::Top) {
        DVec2::Y
    } else {
        DVec2::X
    };
    e.params
        .iter()
        .zip(normals)
        .zip(forms)
        .zip(&e.points)
        .filter(|(((t, _), _), _)| (0.05..=0.95).contains(*t))
        .map(|(((&t, &normal), &form), &point)| Keep {
            at: place.uv(t),
            point,
            normal: Some(normal),
            tangency: 1.0,
            bend: Some((form, across)),
        })
        .collect()
}

/// Solves aimed again at a side met in curvature, each at the last one's
/// derivative across: two settle it (the derivative barely moves).
const CURVING_AIMS: usize = 2;

/// What the face beside a side met in curvature asks of the normal part
/// of the fill's second derivative across it at each of its points: the
/// face's second fundamental form of the fill's derivative across there,
/// as `surface`, the last solve, has it.
fn bend_across(surface: &Surface, place: Place, e: &Edge) -> Option<Vec<f64>> {
    let forms = e.forms.as_ref()?;
    let across_v = matches!(place, Place::Bottom | Place::Top);
    Some(
        e.params
            .iter()
            .zip(forms)
            .map(|(&t, w)| {
                let (u, v) = place.uv(t);
                let [_, su, sv] = surface.derivs(u, v);
                let across = if across_v { sv } else { su };
                form(w, across, across)
            })
            .collect(),
    )
}

/// How far the fill's normal curvature across a side met in curvature
/// strays from the face beside's at each point (none at its ends, not
/// counted), and whether every point is within tolerance; none for
/// another side. The ends' twentieths are
/// not counted: where two such sides meet, each one's curvature across is
/// the other's along, and the corner cannot have both unless the faces
/// agree there.
fn bent_across(
    surface: &Surface,
    place: Place,
    e: &Edge,
    size: f64,
    opts: &Options,
) -> Option<(Vec<Option<f64>>, bool)> {
    let (normals, forms) = (e.normals.as_ref()?, e.forms.as_ref()?);
    let along_u = matches!(place, Place::Bottom | Place::Top);
    let (mut offs, mut met) = (Vec::with_capacity(forms.len()), true);
    for ((&t, n), w) in e.params.iter().zip(normals).zip(forms) {
        if !(0.05..=0.95).contains(&t) {
            offs.push(None);
            continue;
        }
        let (u, v) = place.uv(t);
        let second = surface.second(u, v);
        let along = if along_u { second[1] } else { second[2] };
        let d = n.cross(along).normalize_or_zero();
        let wanted = form(w, d, d);
        let off = (normal_curvature(&second, *n, d) - wanted).abs();
        offs.push(Some(off));
        met &= curvature_met(off, wanted, size, opts);
    }
    Some((offs, met))
}

/// The control points, on `ku` and `kv` (degree `p`), of what the plate
/// bends the fill from: the Gordon surface of the edges `rows` (v = 0,
/// v = 1) and `cols` (u = 0, u = 1) and of the `network`'s guides, each
/// fitted on the net between the edges where it meets them. With no guide
/// across it is the Coons patch of the edges: the straight join between
/// the rows, and that between the columns, less the corners' bilinear
/// join; between two half circles and two lines, the half cone between
/// them.
fn reference(
    p: usize,
    ku: &[f64],
    kv: &[f64],
    rows: &[Vec<DVec3>; 2],
    cols: &[Vec<DVec3>; 2],
    network: &gordon::Network,
    [bottom, top, left, right]: [&Edge; 4],
) -> Result<Vec<DVec3>, Error> {
    // a guide's curve leaves a side met tangent in its face's plane, as the
    // fill must: fitted to the guide alone its end leaned 0.05 degrees off
    // a cylinder's long side, and the plate, putting that right, bent the
    // whole net, which it hardly resists along a long side, 0.005 mm off
    // the cylinder between the guides
    let leave = |poles: &mut Vec<DVec3>, start: Option<DVec3>, end: Option<DVec3>| {
        let n = poles.len();
        if n < 4 {
            return;
        }
        if let Some(a) = start {
            let d = poles[1] - poles[0];
            poles[1] -= a * a.dot(d);
        }
        if let Some(b) = end {
            let d = poles[n - 2] - poles[n - 1];
            poles[n - 2] -= b * b.dot(d);
        }
    };
    let mut along_u = vec![(0.0, rows[0].clone())];
    for r in &network.along_u {
        let (a, b) = (
            gordon::curve_point(kv, p, &cols[0], r.node),
            gordon::curve_point(kv, p, &cols[1], r.node),
        );
        let (t, q) = gordon::dense(r, 8 * count(ku, p));
        let mut poles = fit_curve(ku, p, &t, &q, a, b)?;
        leave(
            &mut poles,
            normal_along(left, r.node),
            normal_along(right, r.node),
        );
        along_u.push((r.node, poles));
    }
    along_u.push((1.0, rows[1].clone()));
    let mut along_v = vec![(0.0, cols[0].clone())];
    for c in &network.along_v {
        let (a, b) = (
            gordon::curve_point(ku, p, &rows[0], c.node),
            gordon::curve_point(ku, p, &rows[1], c.node),
        );
        let (t, q) = gordon::dense(c, 8 * count(kv, p));
        let mut poles = fit_curve(kv, p, &t, &q, a, b)?;
        leave(
            &mut poles,
            normal_along(bottom, c.node),
            normal_along(top, c.node),
        );
        along_v.push((c.node, poles));
    }
    along_v.push((1.0, cols[1].clone()));
    Ok(gordon::poles(p, ku, kv, &along_u, &along_v))
}

/// The normal of the face beside `e`, where it has one, at `t` along it in
/// the square's parameter, between its points.
fn normal_along(e: &Edge, t: f64) -> Option<DVec3> {
    let normals = e.normals.as_ref()?;
    let n = e.params.len();
    if n < 2 {
        return normals.first().copied();
    }
    let i = e.params.partition_point(|&x| x <= t).clamp(1, n - 1) - 1;
    let span = e.params[i + 1] - e.params[i];
    let f = match span > 0.0 {
        true => ((t - e.params[i]) / span).clamp(0.0, 1.0),
        false => 0.0,
    };
    Some(normals[i].lerp(normals[i + 1], f).normalize_or_zero())
}

/// What the plate holds of the guides' points `at`: a network's where the
/// `reference` (on `ku`, `kv`, degree `p`) passes it, so the plate leaves
/// the reference alone along it unless a side's tangency asks otherwise;
/// any other at the guide's own point.
fn held_on(
    p: usize,
    ku: &[f64],
    kv: &[f64],
    reference: &[DVec3],
    at: &[Placed],
    network: &gordon::Network,
) -> Vec<Placed> {
    let surface = Surface {
        degree: p,
        knots_u: ku.to_vec(),
        knots_v: kv.to_vec(),
        nu: count(ku, p),
        nv: count(kv, p),
        poles: reference.to_vec(),
    };
    at.iter()
        .map(|g| match network.holds(g.guide) {
            true => Placed {
                point: surface.point(g.uv.x, g.uv.y),
                ..*g
            },
            false => *g,
        })
        .collect()
}

/// The guides' points placed in the square: a guide of the `network` at its
/// own place across and parameter along, the reference passing there
/// already; the others where the fill made without them (`bare`) comes
/// nearest ([`crate::guide`]). A point within `reach` of the sides' `held`
/// points is theirs to hold. `size` is the hole's.
fn place_guides(
    bare: &Surface,
    guides: &[Guide],
    network: &gordon::Network,
    held: &[DVec3],
    reach: f64,
    size: f64,
) -> Vec<Placed> {
    let inside = |q: DVec2| q.min_element() > 1e-9 && q.max_element() < 1.0 - 1e-9;
    let others: Vec<usize> = (0..guides.len()).filter(|&g| !network.holds(g)).collect();
    let loose: Vec<Guide> = others.iter().map(|&g| guides[g].clone()).collect();
    let mut out: Vec<Placed> = guide::place(bare, &loose, &inside, held, reach, size)
        .into_iter()
        .map(|q| Placed {
            guide: others[q.guide],
            ..q
        })
        .collect();
    let mut own = |r: &gordon::Run, uv: &dyn Fn(f64) -> DVec2| {
        let stretches = guide::stretches(&r.points);
        for ((&t, &point), &stretch) in r.params.iter().zip(&r.points).zip(&stretches) {
            if !held.iter().any(|h| h.distance(point) < reach) && inside(uv(t)) {
                out.push(Placed {
                    guide: r.guide,
                    uv: uv(t),
                    point,
                    wanted: point,
                    stretch,
                    soft: None,
                });
            }
        }
    };
    for r in &network.along_u {
        own(r, &|t| DVec2::new(t, r.node));
    }
    for c in &network.along_v {
        own(c, &|t| DVec2::new(c.node, t));
    }
    out.sort_by_key(|q| q.guide);
    out
}

/// The surface whose edges are `rows` (v = 0, v = 1) and `cols` (u = 0,
/// u = 1) and whose inner control points add least bending, in the thin
/// plate's measure, to the edges' Coons patch, turned into the neighbours'
/// tangent planes along the edges that have them; along a side met in
/// curvature, its second derivative across bent as `wanted` says at each
/// of its points (`bend_across`).
#[allow(clippy::too_many_arguments)]
fn solve(
    p: usize,
    ku: &[f64],
    kv: &[f64],
    rows: &[Vec<DVec3>; 2],
    cols: &[Vec<DVec3>; 2],
    reference: &[DVec3],
    placed: &[(Place, &Edge); 4],
    wanted: &[Option<Vec<f64>>; 4],
    guides: &[Placed],
    lu: f64,
    lv: f64,
    opts: &Options,
) -> Result<Surface, Error> {
    let weight = opts.tangent_weight;
    let (nu, nv) = (count(ku, p), count(kv, p));
    let mut poles = vec![DVec3::ZERO; nu * nv];
    for i in 0..nu {
        poles[i * nv] = rows[0][i];
        poles[i * nv + nv - 1] = rows[1][i];
    }
    for j in 0..nv {
        poles[j] = cols[0][j];
        poles[(nu - 1) * nv + j] = cols[1][j];
    }
    // the inner control points start at the reference's, and the solve
    // finds what the fill adds to them: on its own coordinates a long
    // cylinder's net (600 mm along, 4 spans) came back 0.02 mm off a
    // reference it should have kept, rounding in modes the plate hardly
    // resists, 5 mm with the holds heavier
    for i in 1..nu - 1 {
        for j in 1..nv - 1 {
            poles[i * nv + j] = reference[i * nv + j];
        }
    }
    let (fu, fv) = (nu - 2, nv - 2);
    if fu == 0 || fv == 0 {
        return Ok(Surface {
            degree: p,
            knots_u: ku.to_vec(),
            knots_v: kv.to_vec(),
            nu,
            nv,
            poles,
        });
    }
    // the inner control points, x y z of each together: tangency ties them
    // through the normal, solved by nested dissection ([`crate::net`]; a
    // band holding the three, three times as wide, took 0.5 s a solve on
    // 64 spans)
    let mut a = Net::new(fu, fv, 3, p);
    let index = |i: usize, j: usize| (i - 1) * fv + (j - 1);
    let free = |i: usize, j: usize| (1..nu - 1).contains(&i) && (1..nv - 1).contains(&j);
    let mut rhs = vec![0.0; 3 * fu * fv];

    // the plate bends what the fill adds to its reference, the Coons patch
    // of its four edges or the Gordon surface of its network, never the
    // fill itself
    let plate = Plate::new(ku, kv, p, lu, lv);
    for i in 1..nu - 1 {
        for j in 1..nv - 1 {
            let r = index(i, j);
            for k in i.saturating_sub(p)..=(i + p).min(nu - 1) {
                for l in j.saturating_sub(p)..=(j + p).min(nv - 1) {
                    let e = plate.entry(i, j, k, l);
                    if e == 0.0 {
                        continue;
                    }
                    // the reference's own pole there, which the plate
                    // leaves as it is; on an edge it is the edge's
                    let base = reference[k * nv + l];
                    if free(k, l) {
                        let c = index(k, l);
                        if c <= r {
                            a.add_each(r, c, e);
                        }
                    } else {
                        let q = poles[k * nv + l] - base;
                        for x in 0..3 {
                            rhs[3 * r + x] -= e * q[x];
                        }
                    }
                }
            }
        }
    }

    // along each tangent edge, penalties weighed against the bending's
    // mean stiffness and shared among the edge's points, each row scaled
    // to unit length: tangency, n · (the derivative across) = 0. How long
    // the derivative across is, and where in the tangent plane it points,
    // is the plate's to say: on what the fill adds to the Coons patch it
    // keeps the Coons patch's wherever that is tangent already, so a cone
    // or a cylinder met tangent comes back as itself.
    // Drawn as well to the derivative that would make the section across a
    // circular arc, a cubic's (the chord over cos²(θ/4), towards the
    // opposite side), it moved them: the section across a quarter cylinder
    // runs at its side's speed, the arc's length (1.571 r), not the
    // cubic's (1.657 r), and from half a turn a half cylinder sank 9.4 mm
    // under, cones to 48 mm. That pull came from the first spike, when the
    // plate bent the fill itself and cut arcs short
    let stiffness = a.mean_diagonal();
    // a row of the normal's part of a derivative, `terms` its coefficients
    // on the free points, pulled to `target`
    let along_normal =
        |a: &mut Net, rhs: &mut [f64], terms: &[(usize, f64)], nrm: DVec3, target: f64, w: f64| {
            let row: Vec<(usize, [f64; 3])> = terms
                .iter()
                .map(|&(k, c)| (k, (nrm * c).to_array()))
                .collect();
            let norm2 = terms.iter().map(|(_, c)| c * c).sum::<f64>();
            if norm2 < 1e-24 {
                return;
            }
            a.hold_vectors(&row, w, norm2);
            for (k, q) in row {
                for (x, qx) in q.into_iter().enumerate() {
                    rhs[3 * k + x] += w * qx * target / norm2;
                }
            }
        };
    for ((place, e), wanted) in placed.iter().zip(wanted) {
        let Some(normals) = &e.normals else { continue };
        let across_v = matches!(place, Place::Bottom | Place::Top);
        let spans = if across_v { nu - p } else { nv - p };
        let share = stiffness * spans as f64 / e.params.len() as f64;
        for (m, (&t, nrm)) in e.params.iter().zip(normals).enumerate() {
            let (u, v) = place.uv(t);
            let (su, sv) = (find_span(ku, p, u), find_span(kv, p, v));
            let du = ders_basis(ku, p, su, u, 2);
            let dv = ders_basis(kv, p, sv, v, 2);
            let (bu, bv) = if across_v {
                (&du[0], &dv[1])
            } else {
                (&du[1], &dv[0])
            };
            // the derivative across: Σ coef over what the fill adds to the
            // free control points, plus the net's as it stands
            let mut terms: Vec<(usize, f64)> = Vec::with_capacity((p + 1) * (p + 1));
            let mut fixed = DVec3::ZERO;
            for (ia, &na) in bu.iter().enumerate() {
                for (jb, &mb) in bv.iter().enumerate() {
                    let coef = na * mb;
                    if coef == 0.0 {
                        continue;
                    }
                    let (i, j) = (su - p + ia, sv - p + jb);
                    if free(i, j) {
                        terms.push((index(i, j), coef));
                    }
                    fixed += poles[i * nv + j] * coef;
                }
            }
            along_normal(
                &mut a,
                &mut rhs,
                &terms,
                *nrm,
                -nrm.dot(fixed),
                weight * share,
            );
            // held away from the side's ends, as `bent_across` measures
            // it: where two sides met in curvature meet, each one's
            // curvature across is the other's along, and held to both the
            // corner turned the fill out of its tangent planes (a box
            // corner's three fillets met in curvature, 0.18 degrees off
            // there; 0.002 held so)
            if let Some(bend) = wanted
                .as_ref()
                .map(|w| w[m])
                .filter(|_| (0.05..=0.95).contains(&t))
            {
                // the second derivative across, its part along the normal
                let (bu2, bv2) = if across_v {
                    (&du[0], &dv[2])
                } else {
                    (&du[2], &dv[0])
                };
                let mut bending: Vec<(usize, f64)> = Vec::with_capacity((p + 1) * (p + 1));
                let mut fixed2 = DVec3::ZERO;
                for (ia, &na) in bu2.iter().enumerate() {
                    for (jb, &mb) in bv2.iter().enumerate() {
                        let coef = na * mb;
                        if coef == 0.0 {
                            continue;
                        }
                        let (i, j) = (su - p + ia, sv - p + jb);
                        if free(i, j) {
                            bending.push((index(i, j), coef));
                        }
                        fixed2 += poles[i * nv + j] * coef;
                    }
                }
                along_normal(
                    &mut a,
                    &mut rhs,
                    &bending,
                    *nrm,
                    bend - nrm.dot(fixed2),
                    weight * share,
                );
            }
        }
    }

    // the guides' points, held where they were placed as hard as the
    // trimmed fill holds a side's point held in position alone
    // ([`crate::guide`])
    if !guides.is_empty() {
        let spans = (nu.max(nv) - p) as f64;
        let w = crate::trim::POSITION_ONLY * weight * stiffness * spans / guides.len() as f64;
        for g in guides {
            let (su, sv) = (find_span(ku, p, g.uv.x), find_span(kv, p, g.uv.y));
            let bu = ders_basis(ku, p, su, g.uv.x, 0);
            let bv = ders_basis(kv, p, sv, g.uv.y, 0);
            let mut terms: Vec<(usize, f64)> = Vec::with_capacity((p + 1) * (p + 1));
            let mut fixed = DVec3::ZERO;
            for (ia, &na) in bu[0].iter().enumerate() {
                for (jb, &mb) in bv[0].iter().enumerate() {
                    let coef = na * mb;
                    if coef == 0.0 {
                        continue;
                    }
                    let (i, j) = (su - p + ia, sv - p + jb);
                    if free(i, j) {
                        terms.push((index(i, j), coef));
                    }
                    fixed += poles[i * nv + j] * coef;
                }
            }
            // a spring ([`guide::springs`]) weighs the gap itself, not the
            // gap over its row's length as the holds do
            let w = match g.soft {
                Some(k) => k * terms.iter().map(|(_, c)| c * c).sum::<f64>(),
                None => w,
            };
            if let Some(norm2) = a.hold(&terms, &[w, 0.0, 0.0, 0.0, w, 0.0, 0.0, 0.0, w]) {
                for &(k, c) in &terms {
                    for x in 0..3 {
                        rhs[3 * k + x] += w * c * (g.point[x] - fixed[x]) / norm2;
                    }
                }
            }
        }
    }

    let x = a.factor()?.solve(&a, &rhs);
    for i in 1..nu - 1 {
        for j in 1..nv - 1 {
            let r = 3 * index(i, j);
            poles[i * nv + j] += DVec3::new(x[r], x[r + 1], x[r + 2]);
        }
    }
    Ok(Surface {
        degree: p,
        knots_u: ku.to_vec(),
        knots_v: kv.to_vec(),
        nu,
        nv,
        poles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points along `f` from 0 to 1, and the normals `n` there.
    fn side(f: impl Fn(f64) -> DVec3, n: Option<&dyn Fn(f64) -> DVec3>) -> Side {
        let ts: Vec<f64> = (0..=64).map(|k| k as f64 / 64.0).collect();
        Side {
            points: ts.iter().map(|&t| f(t)).collect(),
            normals: n.map(|n| ts.iter().map(|&t| n(t)).collect()),
            beside: None,
            curvature: None,
            params: None,
            knots: None,
            degree: None,
            contact: false,
        }
    }

    /// The four sides of the square [x0, x1] x [y0, y1] on the surface z(x,
    /// y) with normal nz, in loop order.
    fn square(
        z: &dyn Fn(f64, f64) -> f64,
        nz: Option<&dyn Fn(f64, f64) -> DVec3>,
        x0: f64,
        x1: f64,
        y0: f64,
        y1: f64,
    ) -> Vec<Side> {
        let at = |x: f64, y: f64| DVec3::new(x, y, z(x, y));
        let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
        let corners = [
            (x0, y0, x1, y0),
            (x1, y0, x1, y1),
            (x1, y1, x0, y1),
            (x0, y1, x0, y0),
        ];
        corners
            .iter()
            .map(|&(ax, ay, bx, by)| {
                let pos = |t: f64| at(lerp(ax, bx, t), lerp(ay, by, t));
                match nz {
                    Some(nz) => {
                        let n = |t: f64| nz(lerp(ax, bx, t), lerp(ay, by, t));
                        side(pos, Some(&n))
                    }
                    None => side(pos, None),
                }
            })
            .collect()
    }

    #[test]
    fn a_flat_square_fills_flat() {
        let sides = square(&|_, _| 5.0, None, 0.0, 40.0, 0.0, 30.0);
        let fill = fill(&sides, &Options::default()).unwrap();
        for pole in &fill.surface.poles {
            assert!((pole.z - 5.0).abs() < 1e-9);
        }
        assert!(
            fill.report
                .sides
                .iter()
                .all(|s| s.gap < 1e-9 && s.angle.is_none())
        );
    }

    /// The largest distance from `f`'s surface to `surface`, over a grid
    /// of its parameters, by `off` (the distance of a point from the
    /// shape it should lie on).
    fn worst(surface: &Surface, off: impl Fn(DVec3) -> f64) -> f64 {
        (0..=20)
            .flat_map(|i| (0..=20).map(move |j| (i as f64 / 20.0, j as f64 / 20.0)))
            .map(|(u, v)| off(surface.point(u, v)).abs())
            .fold(0.0, f64::max)
    }

    #[test]
    fn a_hole_in_a_sphere_fills_tangent_and_comes_back_a_sphere() {
        // a hole in a sphere of radius 100, its sides on the sphere, the
        // sphere's normals beside them: the fill meets them, turns into
        // the sphere, and once faired lies on it, nearer the finer its
        // net, where the plate's alone stays a hundredth off whatever the
        // net (4 spans: 0.0034 faired, 8: 0.0006, 16: 0.0001)
        let r = 100.0;
        let z = |x: f64, y: f64| (r * r - x * x - y * y).sqrt();
        let n = |x: f64, y: f64| DVec3::new(x, y, z(x, y)) / r;
        let sides = square(&z, Some(&n), -30.0, 30.0, -20.0, 25.0);
        let usual = fill(&sides, &Options::default()).unwrap();
        for s in &usual.report.sides {
            assert!(s.gap <= 1e-4, "{s:?}");
            assert!(
                s.angle.unwrap() <= Options::default().angle_tolerance,
                "{s:?}"
            );
        }
        assert!(usual.report.fairing > 0);
        let off = |p: DVec3| p.length() - r;
        // the solve's own net: how near it comes as it grows is the point
        let off_at = |min_spans: usize, fairing_rounds: usize| {
            let opts = Options {
                min_spans,
                fairing_rounds,
                light: false,
                ..Options::default()
            };
            worst(&fill(&sides, &opts).unwrap().surface, off)
        };
        let (plate, faired, finer) = (off_at(8, 0), off_at(8, 30), off_at(16, 30));
        assert!(plate > 0.005, "plate {plate}");
        assert!(faired < 1e-3, "faired {faired}");
        assert!(finer < 2e-4, "finer {finer}");
    }

    /// A ball's second fundamental form at its point with outward normal
    /// `n`, against that normal: -1/r every way along it.
    fn ball_form(n: DVec3, r: f64) -> [f64; 6] {
        let w = |a: f64, b: f64, same: bool| -(if same { 1.0 } else { 0.0 } - a * b) / r;
        [
            w(n.x, n.x, true),
            w(n.x, n.y, false),
            w(n.x, n.z, false),
            w(n.y, n.y, true),
            w(n.y, n.z, false),
            w(n.z, n.z, true),
        ]
    }

    #[test]
    fn a_hole_in_a_sphere_met_in_curvature_bends_as_the_sphere() {
        // the hole above, each side given the sphere's curvature too (G2): the fill bends across each side as the sphere
        // does, and still lies on the sphere
        let r = 100.0;
        let z = |x: f64, y: f64| (r * r - x * x - y * y).sqrt();
        let n = |x: f64, y: f64| DVec3::new(x, y, z(x, y)) / r;
        let tangent = square(&z, Some(&n), -30.0, 30.0, -20.0, 25.0);
        let mut curved = tangent.clone();
        for side in &mut curved {
            let forms = side
                .normals
                .as_ref()
                .unwrap()
                .iter()
                .map(|&n| ball_form(n, r))
                .collect();
            side.curvature = Some(forms);
        }
        let opts = Options::default();
        let g1 = fill(&tangent, &opts).unwrap();
        let g2 = fill(&curved, &opts).unwrap();
        for s in &g2.report.sides {
            assert!(s.gap <= opts.tolerance, "{s:?}");
            assert!(s.angle.unwrap() <= opts.angle_tolerance, "{s:?}");
            assert!(
                curvature_met(s.curvature.unwrap(), 1.0 / r, 60.0, &opts),
                "{s:?}"
            );
        }
        assert!(g1.report.sides.iter().all(|s| s.curvature.is_none()));
        // on the sphere, nearer the finer its net, as the tangent fill is:
        // held in curvature too, a cubic of 4 spans lies further off than
        // one held tangent (0.0079 for 0.0034), and 8 spans 0.0025 off, 16
        // under 1e-4
        let off = |p: DVec3| p.length() - r;
        let usual = worst(&g2.surface, off);
        assert!(usual < 0.01, "{usual}");
        let off_at = |min_spans: usize| {
            let opts = Options {
                min_spans,
                light: false,
                ..Options::default()
            };
            worst(&fill(&curved, &opts).unwrap().surface, off)
        };
        let (finer, finest) = (off_at(8), off_at(16));
        assert!(finer < 0.004, "finer {finer}");
        assert!(finest < 1e-4, "finest {finest}");
        // across the bottom side, half way: the ball's -1/r
        let second = g2.surface.second(0.5, 0.0);
        let d = second[2].normalize();
        let bend = normal_curvature(&second, n(0.0, -20.0), d);
        assert!((bend + 1.0 / r).abs() < 1e-4, "{bend}");
    }

    #[test]
    fn a_deleted_fillet_comes_back_a_cylinder() {
        // a fillet of radius 20 along x between the top (z = 60) and the
        // front (y = 0) of a box, deleted: tangent to both along its
        // straight sides, touching the end faces along its arcs
        let (r, len) = (20.0, 120.0);
        let arc = |x: f64, t: f64| {
            let a = std::f64::consts::FRAC_PI_2 * t;
            DVec3::new(x, r - r * a.cos(), 60.0 - r + r * a.sin())
        };
        let line = |a: DVec3, b: DVec3| move |t: f64| a.lerp(b, t);
        let (front, top) = (DVec3::NEG_Y, DVec3::Z);
        let sides = vec![
            side(line(arc(0.0, 0.0), arc(len, 0.0)), Some(&|_| front)),
            side(|t| arc(len, t), None),
            side(line(arc(len, 1.0), arc(0.0, 1.0)), Some(&|_| top)),
            side(|t| arc(0.0, 1.0 - t), None),
        ];
        let fill = fill(&sides, &Options::default()).unwrap();
        let off = |p: DVec3| DVec3::new(0.0, p.y - r, p.z - (60.0 - r)).length() - r;
        let worst = worst(&fill.surface, off);
        assert!(worst < 1e-3, "{worst}");
        // and refitted lighter than its cubic solve's 11 by 7 (measured on
        // the surface, not at the same parameters)
        assert_eq!(fill.surface.degree, crate::light::DEGREE);
        assert!(
            fill.surface.nu * fill.surface.nv < 11 * 7,
            "{} by {}",
            fill.surface.nu,
            fill.surface.nv
        );
    }

    #[test]
    fn a_half_pipes_loop_met_in_contact_fills_as_the_half_cone() {
        // two half circles 180 apart, of radius 10 and 24, and the lines
        // between their ends, each met in position only: the Coons patch of
        // them, the half cone, where the plate and the fairing on the fill
        // itself pulled it flat to its chord, 17 mm under the cone in the
        // middle
        let half = |y: f64, r: f64, back: bool| {
            move |t: f64| {
                let a = std::f64::consts::PI * if back { 1.0 - t } else { t };
                DVec3::new(-r * a.cos(), y, r * a.sin())
            }
        };
        let line = |a: DVec3, b: DVec3| move |t: f64| a.lerp(b, t);
        let (near, far) = (half(0.0, 10.0, false), half(180.0, 24.0, true));
        let sides = vec![
            side(near, None),
            side(line(near(1.0), far(0.0)), None),
            side(far, None),
            side(line(far(1.0), near(0.0)), None),
        ];
        let fill = fill(&sides, &Options::default()).unwrap();
        let cone = |p: DVec3| (p.x * p.x + p.z * p.z).sqrt() - (10.0 + 14.0 * p.y / 180.0);
        let worst = worst(&fill.surface, cone);
        assert!(worst < 1e-3, "{worst}");
        assert_eq!(fill.report.fairing, 0);
    }

    #[test]
    fn a_deleted_fillet_met_in_contact_comes_back_a_cylinder() {
        // the fillet above, every side met in position only: the Coons patch
        // of its two arcs and two lines is the cylinder, where fairing,
        // asking no curvature across any side, made a soap film 5.8 mm off it
        let (r, len) = (20.0, 120.0);
        let arc = |x: f64, t: f64| {
            let a = std::f64::consts::FRAC_PI_2 * t;
            DVec3::new(x, r - r * a.cos(), 60.0 - r + r * a.sin())
        };
        let line = |a: DVec3, b: DVec3| move |t: f64| a.lerp(b, t);
        let sides = vec![
            side(line(arc(0.0, 0.0), arc(len, 0.0)), None),
            side(|t| arc(len, t), None),
            side(line(arc(len, 1.0), arc(0.0, 1.0)), None),
            side(|t| arc(0.0, 1.0 - t), None),
        ];
        let fill = fill(&sides, &Options::default()).unwrap();
        let off = |p: DVec3| DVec3::new(0.0, p.y - r, p.z - (60.0 - r)).length() - r;
        let worst = worst(&fill.surface, off);
        assert!(worst < 1e-3, "{worst}");
    }

    #[test]
    fn a_side_with_its_own_parameters_comes_back_on_its_own_spans() {
        // a planar hole whose long sides are one cubic B-spline curve of
        // five spans and a copy of it, saying their parameters and knots:
        // their edges fit them exactly on those five spans, where chord
        // length and even knots take more and fit them less well
        let p = 3;
        let knots = crate::bspline::clamped_uniform(p, 5);
        let poles: Vec<DVec3> = (0..8)
            .map(|i| {
                let s = i as f64 / 7.0;
                DVec3::new(120.0 * s, 0.0, 10.0 * (3.0 * s).sin())
            })
            .collect();
        let curve = |t: f64| crate::bspline::curve_ders(&knots, p, &poles, t, 0)[0];
        let far = DVec3::new(0.0, 60.0, 5.0);
        let ts: Vec<f64> = (0..=128).map(|k| k as f64 / 128.0).collect();
        let inner = Some(knots[p + 1..knots.len() - p - 1].to_vec());
        let own = |reverse: bool, shift: DVec3| {
            let params: Vec<f64> = if reverse {
                ts.iter().rev().copied().collect()
            } else {
                ts.clone()
            };
            Side {
                points: params.iter().map(|&t| curve(t) + shift).collect(),
                normals: None,
                beside: None,
                curvature: None,
                params: Some(params),
                knots: inner.clone(),
                degree: Some(p),
                contact: false,
            }
        };
        let line = |a: DVec3, b: DVec3| side(move |t| a.lerp(b, t), None);
        let mut sides = vec![
            own(false, DVec3::ZERO),
            line(curve(1.0), curve(1.0) + far),
            own(true, far),
            line(curve(0.0) + far, curve(0.0)),
        ];
        let tight = Options {
            tolerance: 1e-6,
            ..Options::default()
        };
        // exactly, but for the fit's whisper of bending (crate::fit)
        let fill_own = fill(&sides, &tight).unwrap();
        assert_eq!(fill_own.report.spans_u, 5);
        for s in [0, 2] {
            assert!(
                fill_own.report.sides[s].gap < 1e-8,
                "{:?}",
                fill_own.report.sides
            );
        }
        for s in [0, 2] {
            sides[s].params = None;
            sides[s].knots = None;
        }
        let fill_chord = fill(&sides, &tight).unwrap();
        assert!(fill_chord.report.spans_u > 5, "{:?}", fill_chord.report);
    }

    #[test]
    fn uneven_parameters_give_way_to_chord_length() {
        let chord: Vec<f64> = (0..=10).map(|k| k as f64 / 10.0).collect();
        let even: Vec<f64> = chord.iter().map(|t| 3.0 - 2.0 * t).collect();
        let (t, s0, s1) = own_params(&even, &chord).unwrap();
        assert_eq!((s0, s1), (3.0, 1.0));
        assert!(t.iter().zip(&chord).all(|(a, b)| (a - b).abs() < 1e-12));
        // the last tenth of the side takes half its parameter
        let mut bunched: Vec<f64> = chord.iter().map(|t| t * 0.5 / 0.9).collect();
        bunched[10] = 1.0;
        assert!(own_params(&bunched, &chord).is_none());
        let backwards: Vec<f64> = vec![0.0, 0.2, 0.1, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];
        assert!(own_params(&backwards, &chord).is_none());
    }

    #[test]
    fn knots_go_where_the_sides_break_and_halve_from_there() {
        let inner = |k: &[f64]| k[4..k.len() - 4].to_vec();
        let near = |a: Vec<f64>, b: &[f64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-12)
        };
        let smooth = |at: &[f64]| -> Vec<Break> {
            at.iter().map(|&at| Break { at, rough: false }).collect()
        };
        // breaks a hair apart on the two sides are one knot
        let k = knots_along(3, &smooth(&[0.2, 0.4]), &smooth(&[0.4005, 0.7]), 4, 64);
        assert!(near(inner(&k), &[0.2, 0.4, 0.7]), "{k:?}");
        let k = refined(3, &k, 64, &[]).unwrap();
        assert!(
            near(inner(&k), &[0.1, 0.2, 0.3, 0.4, 0.55, 0.7, 0.85]),
            "{k:?}"
        );
        // no breaks: even spans, as many as asked; and no more than `max`
        assert_eq!(
            knots_along(3, &[], &[], 4, 64),
            crate::bspline::clamped_uniform(3, 4)
        );
        let k = refined(3, &crate::bspline::clamped_uniform(3, 4), 6, &[]).unwrap();
        assert_eq!(spans(3, &k), 6);
        assert!(refined(3, &k, 6, &[]).is_none());
    }

    /// A side less than smooth to its second derivative at a break (a run
    /// of curves handing on) is a knot repeated to C1, which halving keeps
    /// as often as it is.
    #[test]
    fn a_rough_break_is_a_knot_to_c1_that_halving_keeps() {
        let inner = |k: &[f64]| k[4..k.len() - 4].to_vec();
        let rough = [Break {
            at: 0.5,
            rough: true,
        }];
        let smooth = [Break {
            at: 0.5004,
            rough: false,
        }];
        let k = knots_along(3, &rough, &smooth, 2, 64);
        assert_eq!(inner(&k), [0.5, 0.5]);
        let k = refined(3, &k, 64, &[]).unwrap();
        assert_eq!(inner(&k), [0.25, 0.5, 0.5, 0.75]);
        assert_eq!(spans(3, &k), 5);
    }

    /// A span is halved only where every row has points enough in it for
    /// both halves: past them the fit alone says what the edge does between
    /// its points.
    #[test]
    fn a_span_is_halved_only_where_its_rows_hold_points() {
        let inner = |k: &[f64]| k[4..k.len() - 4].to_vec();
        let k = crate::bspline::clamped_uniform(3, 2);
        // the first half thick with points, the second with two
        let dense: Vec<f64> = (0..=20)
            .map(|i| i as f64 / 40.0)
            .chain([0.7, 1.0])
            .collect();
        let k = refined(3, &k, 64, &[&dense]).unwrap();
        assert_eq!(inner(&k), [0.25, 0.5]);
        // another row as thin everywhere: nothing is halved
        let thin = [0.0, 0.3, 0.6, 1.0];
        assert!(refined(3, &k, 64, &[&dense, &thin]).is_none());
    }

    #[test]
    fn sides_that_do_not_meet_are_refused() {
        let mut sides = square(&|_, _| 0.0, None, 0.0, 10.0, 0.0, 10.0);
        // three sides of a square leave it open
        assert!(matches!(
            fill(&sides[..3], &Options::default()),
            Err(Error::Open(2, 0, _))
        ));
        sides[2].points[0].x += 1.0;
        assert!(matches!(
            fill(&sides, &Options::default()),
            Err(Error::Open(1, 2, _))
        ));
        assert_eq!(fill(&[], &Options::default()).unwrap_err(), Error::Sides);
    }
}
