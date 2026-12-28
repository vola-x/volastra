//! A surface across chains of curves: a strip between two
//! open chains, a ring between two closed ones, a loft through more, each
//! end met in contact, tangency or curvature.
//!
//! The square ([`crate::fill`]) and the trimmed fill ([`crate::trim`]) stretch
//! one sheet across one loop. A join between two curves is not a loop: laid
//! flat as one, with its ends free, it folds or runs away, and between two
//! closed curves, a fairing round a wing root, it cannot be said at all. Here
//! the parameters are the join's own: u runs along the sections, v from the
//! first to the last. The net is as light as the sections and the turn across
//! allow, with room across for a fair inside between two ends:
//!
//! - **The sections are made to run together.** Each is turned to run as the
//!   one before does, a closed one started where it lies nearest, and corners
//!   are tied to corners ([`match_corners`]), so a leading edge goes to a
//!   leading edge whatever the chains' lengths. Between ties each runs at even
//!   length.
//! - **Each end says how the surface leaves it.** In the plane of the face
//!   beside, towards what lies across, but always away from the face
//!   ([`leave`]): not square to the edge, or two sides of a sharp corner would
//!   cross. How fast comes from the section across being a circular arc
//!   (the chord over cos²(θ/4), θ the turn: the cubic nearest one), times
//!   the end's tension.
//! - **Tangency and curvature hold by construction.** A row of control points
//!   is the point, its derivative across and, in curvature, the second
//!   derivative whose normal part is what the face beside bends by there.
//!   Every row is fitted along u on knots refined only where one misses
//!   ([`fit_rows`]), C1 where a chain's curves hand on so each edge is
//!   followed through a curvature jump; across v they are interpolated
//!   ([`across`]). In curvature an end leaves square where leaning would
//!   cross a tight round on the slant ([`lean_kept`]).
//! - **The inside of a join between two ends is a thin plate.** The rows that
//!   meet the ends stay; the rest, on more spans across, go where the plate
//!   bends least ([`fair_inside`]), so where the ends turn fast the inside
//!   does not ripple with their rows. The plate fairs only what the ends add
//!   to the straight join between the edges, read in a frame that turns with
//!   the join: the sections' own bend and a bulge that follows them round are
//!   theirs, never flattened.
//! - **Where every section has a vertex at a corner the result is split.** Each
//!   patch is smooth inside, and neighbours share the curve between them: at a
//!   corner both sides take the one way out that lies in both faces beside
//!   ([`shared_at_corners`]).

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::Error;
use crate::bspline::{Surface, count, curve_ders, ders_basis, find_span};
use crate::fill::{Side, SideReport, form, normal_curvature};
use crate::fit::{chord_params, fit_curve, fit_curve_held};
use crate::guide::Guide;

/// Degrees a joint turns, or the faces beside it differ, to be a corner.
const CORNER: f64 = 8.0;
/// Degrees a chain turns from one point to the next, inside a curve, to be a
/// corner.
const KINK: f64 = 20.0;
/// Where along the skin each end's [`Pull`] is, as a share of it: apart, or
/// across a narrow join the two would lie over one another.
const PULLS_AT: [f64; 2] = [1.0 / 3.0, 2.0 / 3.0];
/// How near in share of their length two corners must lie to be tied.
const TIE: f64 = 0.15;
/// A chain's share of its length a shared way out at a corner is blended
/// over, each side (at most half the span).
const BLEND: f64 = 0.08;
/// How little a way out leaves the edge, as a share of how far it runs along
/// it: past this the surface would run along its own edge.
const LEAST_LEAVING: f64 = 0.27;
/// How much harder than leaving square the face may bend the way the surface
/// leaves it, times the join's width, before the lean along the edge comes
/// off ([`lean_kept`]). At one the surface would curl round a circle as wide
/// as the join; a leading edge's round asks several times that, a gentle
/// cylinder a tenth of it.
const BEND_KEPT: f64 = 0.5;
/// The join's width over which the lean comes off ahead of where it must.
const EASE: f64 = 1.0;
/// The least the row of control points beside an end runs on along the end,
/// as a share of how far the end itself does ([`run_on`]). At none the row
/// stands still and the surface pinches; below, it runs back and the surface
/// folds over itself. A ball's fillet round a sharp nose, a
/// surface a skin makes exactly, has its row run on 0.45 of the way (the
/// row 0.55 of the ball's radius from an end curling in at that radius), so
/// the least asked is below that.
const RUNS_ON: f64 = 0.4;
/// How fast the distance from an end to the row beside it may change along
/// the end, mm a mm, where [`run_on`] shortens it.
const OFFSET_EASE: f64 = 0.5;
/// The length along an end, as a share of the row's distance from it, over
/// which [`run_on`] rounds off where what it eased starts to change.
const SOFTEN: f64 = 1.0;
/// How far the way out may be made to lean along the end to cross a run of
/// places where the lines leaving it square run together, as a share of the
/// distance the row would be brought to there: what is over, the row is
/// brought nearer for ([`run_on`]). A quarter is 14 degrees, what the flank
/// of a swept leading edge asks, far less than a hole's round nose would.
const LEAN_MADE: f64 = 0.25;

/// One section: a chain of curves running end to end, one [`Side`] a curve
/// (its normals and the rest as a fill's). Closed where its ends meet.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Section {
    pub parts: Vec<Side>,
    /// What was said of each place one curve hands on to the next (its last
    /// the closing one, where it closes): a corner to tie and break at
    /// (`Some(true)`), none (`Some(false)`), or as they turn (`None`, or
    /// nothing said).
    pub joints: Vec<Option<bool>>,
}

#[derive(Debug, Clone)]
pub struct SkinOptions {
    /// How far an edge may stray from its section, mm.
    pub tolerance: f64,
    /// How far the surface may turn from a tangent side's face, degrees.
    pub angle_tolerance: f64,
    /// A share of the curvature a side met in curvature asks, and of one over
    /// the section's length where the face is flatter.
    pub curvature_tolerance: f64,
    /// Knot spans along u between two corners, at most.
    pub max_spans: usize,
    /// How long the surface runs on from its first section, 1 a circular arc.
    pub start_tension: f64,
    /// And into its last.
    pub end_tension: f64,
    /// Whether the inside of a join between two ends is evened by the plate
    /// ([`fair_inside`]); without, it is as the ends build it, which the
    /// scenarios hold the plate against.
    pub even: bool,
}

impl Default for SkinOptions {
    fn default() -> Self {
        Self {
            tolerance: 1e-4,
            angle_tolerance: 0.05,
            curvature_tolerance: 0.02,
            max_spans: 128,
            start_tension: 1.0,
            end_tension: 1.0,
            even: true,
        }
    }
}

/// A stretch of one patch's edge along one curve of a section: the curve's
/// own parameters and where they fall along the patch's u, in the order u
/// runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Run {
    /// The section (first or last: only those bound a patch), and the curve
    /// in it.
    pub section: usize,
    pub part: usize,
    pub t: Vec<f64>,
    pub u: Vec<f64>,
}

/// One smooth face's worth of a skin.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Patch {
    pub surface: Surface,
    /// What its v = 0 edge runs along, in order of u.
    pub first: Vec<Run>,
    /// What its v = 1 edge runs along, in order of u.
    pub last: Vec<Run>,
    /// Closed round u: its u = 0 and u = 1 edges are one seam.
    pub closed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkinReport {
    /// Control points in all.
    pub poles: usize,
    /// How each end section's curves came out: `[section][part]`, none for a
    /// section between the ends.
    pub sections: Vec<Vec<SideReport>>,
    /// Whether a section was turned to run with the one before.
    pub flipped: Vec<bool>,
    /// How near it came to each guide, mm (none where one had to be left).
    pub guides: Vec<Option<f64>>,
    /// Each guide that runs along a side of an open skin: its u = 0 side
    /// (false) or its u = 1 side (true); none inside it, or where the skin
    /// closes round. Such a guide is an edge of the skin, and of whatever is
    /// made the other side of it: the two have one edge only where each is
    /// bounded by the guide's own curve, since each one's row along it runs at
    /// its own pace.
    pub sides: Vec<Option<bool>>,
    /// Where its first and its last section's tensions show:
    /// none for an end met in contact, which its tension does not change.
    pub pulls: [Option<Pull>; 2],
}

/// An end's tension as a handle in space: an arrow from `at` along `way`, as
/// long as `reach` times the tension, its tip about where the control points
/// beside the end lie. None of it depends on the tensions, so a handle stays
/// where it is while one is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Pull {
    /// The curve of the section it leaves ([`Section::parts`]).
    pub part: usize,
    pub at: DVec3,
    /// The way the surface leaves there, unit.
    pub way: DVec3,
    /// Its length at a tension of 1, mm: a third of the speed across, as a
    /// cubic's control point lies.
    pub reach: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Skin {
    pub patches: Vec<Patch>,
    pub closed: bool,
    pub report: SkinReport,
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    p: DVec3,
    x: f64,
    part: usize,
    t: f64,
    n: Option<DVec3>,
    b: Option<DVec3>,
    w: Option<[f64; 6]>,
    /// At a joint: what was said of it.
    said: Option<bool>,
}

#[derive(Clone, Debug)]
struct Track {
    s: Vec<Sample>,
    length: f64,
    closed: bool,
    /// Where one curve hands on to the next, along the chain.
    joints: Vec<f64>,
    /// 0 contact, 1 tangent, 2 curvature, the highest of its curves.
    order: u8,
}

impl Track {
    fn new(section: &Section, k: usize) -> Result<Track, Error> {
        if section.parts.is_empty() {
            return Err(Error::SectionEmpty(k));
        }
        let mut s = vec![];
        let mut x = 0.0;
        let mut joints = vec![];
        let mut order = 0;
        for (pi, side) in section.parts.iter().enumerate() {
            if side.points.len() < 2 {
                return Err(Error::FewPoints(pi));
            }
            let (chord, len) = chord_params(&side.points);
            if len <= 1e-9 {
                return Err(Error::Degenerate(pi));
            }
            let faced = !side.contact && side.normals.is_some();
            if faced {
                let o = if side.curvature.is_some() { 2 } else { 1 };
                order = order.max(o);
            }
            for j in 0..side.points.len() {
                let n = side
                    .normals
                    .as_ref()
                    .filter(|_| faced)
                    .map(|v| v[j].normalize_or_zero())
                    .filter(|v| *v != DVec3::ZERO);
                s.push(Sample {
                    p: side.points[j],
                    x: x + chord[j] * len,
                    part: pi,
                    t: side.params.as_ref().map_or(chord[j] * len, |t| t[j]),
                    n,
                    b: side
                        .beside
                        .as_ref()
                        .filter(|_| faced)
                        .map(|v| v[j].normalize_or_zero()),
                    w: side.curvature.as_ref().filter(|_| faced).map(|v| v[j]),
                    said: None,
                });
            }
            x += len;
            if pi + 1 < section.parts.len() {
                joints.push(x);
            }
        }
        let closed = s[0].p.distance(s[s.len() - 1].p) <= 1e-3 * x.max(1.0);
        // what was said of a joint, on the samples either side of it
        let mut at = 0;
        for (pi, side) in section.parts.iter().enumerate() {
            at += side.points.len();
            let said = section.joints.get(pi).copied().flatten();
            if at < s.len() {
                s[at - 1].said = said;
                s[at].said = said;
            } else if closed {
                let last = s.len() - 1;
                s[last].said = said;
                s[0].said = said;
            }
        }
        Ok(Track {
            s,
            length: x,
            closed,
            joints,
            order,
        })
    }

    /// Whether a closed chain starts where one of its curves hands on to the
    /// next: its first sample and its last are of two curves.
    fn closes_at_a_joint(&self) -> bool {
        self.closed && self.s.first().map(|a| a.part) != self.s.last().map(|b| b.part)
    }

    /// The index of the sample starting the stretch `x` lies in.
    fn stretch(&self, x: f64) -> usize {
        self.s
            .partition_point(|q| q.x <= x)
            .clamp(1, self.s.len() - 1)
            - 1
    }

    /// The place `x` along it, on the curve its samples run along
    /// ([`between`]): on the chord, a guide's station on an arc lay inside
    /// it, and the skin's edge with it.
    fn at(&self, x: f64) -> DVec3 {
        self.weights(x)
            .into_iter()
            .map(|(i, w)| self.s[i].p * w)
            .sum()
    }

    /// The samples [`Track::at`] reads `x` from, each with its weight: what
    /// each sample carries (a way across, a bend) is read there the same way.
    fn weights(&self, x: f64) -> Vec<(usize, f64)> {
        between(
            self.s.len(),
            &|i| self.s[i].x,
            &|i| self.s[i].p,
            self.stretch(x),
            x,
        )
    }

    /// A sample made at `x`, on the stretch it lies in.
    fn sample_at(&self, x: f64) -> Sample {
        let k = self.stretch(x);
        let (a, b) = (self.s[k], self.s[k + 1]);
        let f = if b.x > a.x {
            ((x - a.x) / (b.x - a.x)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let unit = |p: Option<DVec3>, q: Option<DVec3>| match (p, q) {
            (Some(p), Some(q)) => Some(p.lerp(q, f).normalize_or_zero()),
            _ => None,
        };
        Sample {
            p: self.at(x),
            x,
            part: a.part,
            t: if a.part == b.part {
                a.t + (b.t - a.t) * f
            } else {
                a.t
            },
            n: unit(a.n, b.n),
            b: unit(a.b, b.b),
            w: match (a.w, b.w) {
                (Some(p), Some(q)) => {
                    let mut w = [0.0; 6];
                    for i in 0..6 {
                        w[i] = p[i] + (q[i] - p[i]) * f;
                    }
                    Some(w)
                }
                _ => None,
            },
            said: None,
        }
    }

    /// The chain the other way.
    fn reversed(&self) -> Track {
        let l = self.length;
        Track {
            s: self
                .s
                .iter()
                .rev()
                .map(|q| Sample { x: l - q.x, ..*q })
                .collect(),
            length: l,
            closed: self.closed,
            joints: self.joints.iter().rev().map(|x| l - x).collect(),
            order: self.order,
        }
    }

    /// A closed chain started at `x`.
    fn rooted(&self, x: f64) -> Track {
        let l = self.length;
        let x = x.rem_euclid(l);
        if x < 1e-9 * l || l - x < 1e-9 * l {
            return self.clone();
        }
        let mut s = vec![Sample {
            x: 0.0,
            ..self.sample_at(x)
        }];
        s.extend(
            self.s
                .iter()
                .filter(|q| q.x > x)
                .map(|q| Sample { x: q.x - x, ..*q }),
        );
        s.extend(self.s.iter().filter(|q| q.x <= x).map(|q| Sample {
            x: q.x + l - x,
            ..*q
        }));
        // started at a vertex, the curve arriving there ends it, and the next
        // curve's first point (which it starts with) goes
        let n = s.len();
        if n >= 2 && (s[n - 1].x - s[n - 2].x).abs() <= 1e-9 * l && l - s[n - 1].x <= 1e-9 * l {
            s.pop();
        }
        if s.last().is_none_or(|q| l - q.x > 1e-9 * l) {
            s.push(Sample {
                x: l,
                ..self.sample_at(x)
            });
        }
        let mut joints: Vec<f64> = self
            .joints
            .iter()
            .map(|j| (j - x).rem_euclid(l))
            .filter(|j| *j > 1e-9 * l && l - *j > 1e-9 * l)
            .collect();
        // where it started is a vertex too, once it starts elsewhere
        joints.push(l - x);
        joints.sort_by(f64::total_cmp);
        Track {
            s,
            length: l,
            closed: true,
            joints,
            order: self.order,
        }
    }

    /// Whether a curve hands on to the next at `x` (or a chain starts or ends
    /// there).
    fn vertex_at(&self, x: f64) -> bool {
        let near = 1e-6 * self.length.max(1.0);
        x <= near || self.length - x <= near || self.joints.iter().any(|j| (j - x).abs() <= near)
    }
}

/// Where a chain has a corner, the sharpest first among equals by place.
#[derive(Clone, Copy, Debug)]
struct Corner {
    x: f64,
    turn: f64,
    /// Said to be a corner, not only found turning.
    said: bool,
}

/// How a place `x` along points sampled from a curve (`n` of them, the i-th
/// `at(i)`, `x_of(i)` along) is read from them, as (point, weight): on a
/// cubic in length through the two either side of it (`k` and `k + 1`) and
/// the next beyond each where the points run on smoothly through them, less
/// where they turn at one (a corner) or stand still (a joint), which nothing
/// reads across. On the chord between two points, a place
/// between them lay inside an arc by their sagitta (1.5e-4 of its radius,
/// 2 degrees apart).
fn between(
    n: usize,
    x_of: &dyn Fn(usize) -> f64,
    at: &dyn Fn(usize) -> DVec3,
    k: usize,
    x: f64,
) -> Vec<(usize, f64)> {
    let (a, b) = (x_of(k), x_of(k + 1));
    if b <= a {
        return vec![(k, 1.0)];
    }
    let x = x.clamp(a, b);
    // the point beyond `i`, from `j`, where they run on smoothly through `j`
    let beyond = |i: usize, j: usize| -> Option<usize> {
        if i >= n {
            return None;
        }
        let m = 2 * j - i;
        let smooth = x_of(j) != x_of(i)
            && x_of(m) != x_of(j)
            && turn_at(at(j) - at(i), at(m) - at(j)) < CORNER;
        smooth.then_some(i)
    };
    let before = k.checked_sub(1).and_then(|i| beyond(i, k));
    let after = beyond(k + 2, k + 1);
    let nodes: Vec<usize> = before.into_iter().chain([k, k + 1]).chain(after).collect();
    // Lagrange's through them, in length along
    nodes
        .iter()
        .map(|&i| {
            let w: f64 = nodes
                .iter()
                .filter(|&&j| j != i)
                .map(|&j| (x - x_of(j)) / (x_of(i) - x_of(j)))
                .product();
            (i, w)
        })
        .collect()
}

fn turn_at(before: DVec3, after: DVec3) -> f64 {
    let (a, b) = (before.normalize_or_zero(), after.normalize_or_zero());
    if a == DVec3::ZERO || b == DVec3::ZERO {
        return 0.0;
    }
    a.angle_between(b).to_degrees()
}

fn faces_differ(a: &Sample, b: &Sample) -> f64 {
    match (a.n, b.n) {
        (Some(p), Some(q)) => {
            let d = p.angle_between(q).to_degrees();
            d.min(180.0 - d)
        }
        _ => 0.0,
    }
}

fn corners_of(t: &Track) -> Vec<Corner> {
    let s = &t.s;
    let n = s.len();
    let mut out: Vec<Corner> = vec![];
    for i in 1..n.saturating_sub(1) {
        let same = (s[i].x - s[i - 1].x).abs() < 1e-12;
        if same {
            continue;
        }
        let next = (s[i + 1].x - s[i].x).abs() < 1e-12;
        if next && i + 2 < n {
            // a joint: i and i + 1 lie at one place
            let turn = turn_at(s[i].p - s[i - 1].p, s[i + 2].p - s[i + 1].p);
            let turn = turn.max(faces_differ(&s[i], &s[i + 1]));
            let said = s[i].said.or(s[i + 1].said);
            if said.unwrap_or(turn > CORNER) {
                out.push(Corner {
                    x: s[i].x,
                    turn,
                    said: said == Some(true),
                });
            }
        } else if !next {
            let turn = turn_at(s[i].p - s[i - 1].p, s[i + 1].p - s[i].p);
            if turn > KINK {
                out.push(Corner {
                    x: s[i].x,
                    turn,
                    said: false,
                });
            }
        }
    }
    if t.closed && n > 3 {
        let turn = turn_at(s[n - 1].p - s[n - 2].p, s[1].p - s[0].p);
        let turn = turn.max(faces_differ(&s[n - 1], &s[0]));
        let said = s[n - 1].said.or(s[0].said);
        if said.unwrap_or(turn > CORNER) {
            out.push(Corner {
                x: 0.0,
                turn,
                said: said == Some(true),
            });
        }
    }
    out.sort_by(|a, b| a.x.total_cmp(&b.x));
    out
}

/// How far apart two chains lie, run together from `start` along `b` (a share
/// of it), the way `b` runs: the sum over points at even shares.
fn apart(a: &Track, b: &Track, start: f64, cyclic: bool) -> f64 {
    const N: usize = 96;
    (0..N)
        .map(|i| {
            let f = (i as f64 + 0.5) / N as f64;
            let fb = if cyclic { (start + f).fract() } else { f };
            a.at(f * a.length).distance_squared(b.at(fb * b.length))
        })
        .sum()
}

/// `b` turned and started to run as `a` does: whether it was turned.
fn run_with(a: &Track, b: &Track) -> (Track, bool) {
    let turned = b.reversed();
    if !a.closed {
        return if apart(a, &turned, 0.0, false) < apart(a, b, 0.0, false) {
            (turned, true)
        } else {
            (b.clone(), false)
        };
    }
    let mut any: Option<(f64, bool, f64)> = None;
    let mut at_corner: Option<(f64, bool, f64)> = None;
    let keep = |slot: &mut Option<(f64, bool, f64)>, cost: f64, flip: bool, s: f64| {
        if slot.is_none_or(|b| cost < b.0) {
            *slot = Some((cost, flip, s));
        }
    };
    let a_corner = corners_of(a).iter().any(|c| c.x <= 1e-9 * a.length);
    for (flip, c) in [(false, b), (true, &turned)] {
        for i in 0..128 {
            let s = i as f64 / 128.0;
            keep(&mut any, apart(a, c, s, true), flip, s);
        }
        // where the first starts at a corner, this one at a corner of its own
        if a_corner {
            for q in corners_of(c) {
                let s = q.x / c.length;
                keep(&mut at_corner, apart(a, c, s, true), flip, s);
            }
        }
    }
    // a corner on a corner, unless that leaves it three times as far apart
    // as it need lie (the sum is of squares)
    let chosen = match (at_corner, any) {
        (Some(c), Some(u)) if c.0 <= 9.0 * u.0 + 1e-9 => Some(c),
        (_, u) => u,
    };
    let (_, flip, s) = chosen.unwrap_or((0.0, false, 0.0));
    let c = if flip { turned } else { b.clone() };
    (c.rooted(s * c.length), flip)
}

/// Which corners of two chains go together, each given by its share of its
/// chain's length and whether it was said: the most that keep their order,
/// each pair within [`TIE`] of a share apart, nearer pairs preferred. Where
/// both chains have as many corners said, each said one ties to the one
/// said in its place on the other, however far apart their shares, and to
/// no other: what was said of both is what goes
/// together, and the shares of a wall's and a wing's flats beside one nose
/// differ as their lengths do.
fn match_corners(a: &[(f64, bool)], b: &[(f64, bool)]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let rank = |c: &[(f64, bool)]| -> Vec<Option<usize>> {
        let mut k = 0;
        c.iter()
            .map(|&(_, said)| {
                said.then(|| {
                    k += 1;
                    k - 1
                })
            })
            .collect()
    };
    let (ra, rb) = (rank(a), rank(b));
    let paired = ra.iter().flatten().count() == rb.iter().flatten().count();
    // what tying i to j scores, none where they may not tie: a said pair
    // more than every pair by shares could together (each at most 2)
    let said = 2.0 * (n.min(m) + 1) as f64;
    let score = |i: usize, j: usize| -> Option<f64> {
        match (ra[i].filter(|_| paired), rb[j].filter(|_| paired)) {
            (Some(x), Some(y)) => (x == y).then_some(said),
            (None, None) => {
                let d = (a[i].0 - b[j].0).abs();
                (d < TIE).then(|| 1.0 + (1.0 - d / TIE))
            }
            _ => None,
        }
    };
    let mut best = vec![vec![0.0f64; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let take = score(i, j).map_or(f64::NEG_INFINITY, |s| s + best[i + 1][j + 1]);
            best[i][j] = take.max(best[i + 1][j]).max(best[i][j + 1]);
        }
    }
    let mut out = vec![];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if let Some(s) = score(i, j)
            && (best[i][j] - (s + best[i + 1][j + 1])).abs() < 1e-12 * best[i][j].abs().max(1.0)
        {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if (best[i][j] - best[i + 1][j]).abs() < 1e-12 {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// A place every section passes together: how far along each, and whether it
/// is a corner to break at, and a vertex of every section.
#[derive(Clone, Debug)]
struct Station {
    x: Vec<f64>,
    u: f64,
    split: bool,
    /// The guide that runs through it.
    guide: Option<usize>,
}

fn lerp_on(table: &[(f64, f64)], x: f64) -> f64 {
    let k = table
        .partition_point(|p| p.0 <= x)
        .clamp(1, table.len() - 1)
        - 1;
    let (a, b) = (table[k], table[k + 1]);
    if b.0 > a.0 {
        a.1 + (b.1 - a.1) * ((x - a.0) / (b.0 - a.0))
    } else {
        a.1
    }
}

/// The places the sections pass together: their ends, every corner, each
/// section's between its ties at even lengths.
fn stations_of(tracks: &[Track]) -> Vec<Station> {
    let k = tracks.len();
    let inner = |t: &Track| -> Vec<(f64, bool)> {
        corners_of(t)
            .into_iter()
            .filter(|c| c.x > 1e-9 * t.length && t.length - c.x > 1e-9 * t.length)
            .map(|c| (c.x, c.said))
            .collect()
    };
    let mut rows: Vec<Vec<f64>> = vec![vec![0.0]];
    rows.extend(inner(&tracks[0]).into_iter().map(|c| vec![c.0]));
    rows.push(vec![tracks[0].length]);
    for q in 1..k {
        let (a, b) = (&tracks[q - 1], &tracks[q]);
        let (ia, ib) = (inner(a), inner(b));
        let ca: Vec<f64> = ia.iter().map(|c| c.0).collect();
        let cb: Vec<f64> = ib.iter().map(|c| c.0).collect();
        let fa: Vec<(f64, bool)> = ia.iter().map(|&(x, s)| (x / a.length, s)).collect();
        let fb: Vec<(f64, bool)> = ib.iter().map(|&(x, s)| (x / b.length, s)).collect();
        let tied = match_corners(&fa, &fb);
        let mut table = vec![(0.0, 0.0)];
        table.extend(tied.iter().map(|&(i, j)| (ca[i], cb[j])));
        table.push((a.length, b.length));
        for r in &mut rows {
            let x = lerp_on(&table, r[q - 1]);
            r.push(x);
        }
        // a corner of this one alone: a place of its own, the others run on
        for (j, &c) in cb.iter().enumerate() {
            if tied.iter().any(|t| t.1 == j) {
                continue;
            }
            let row = rows.partition_point(|r| r[q] <= c).clamp(1, rows.len() - 1);
            let (lo, hi) = (rows[row - 1].clone(), rows[row].clone());
            let f = if hi[q] > lo[q] {
                (c - lo[q]) / (hi[q] - lo[q])
            } else {
                0.0
            };
            let mut new: Vec<f64> = lo.iter().zip(&hi).map(|(l, h)| l + (h - l) * f).collect();
            new[q] = c;
            rows.insert(row, new);
        }
    }
    let mut stations: Vec<Station> = rows
        .into_iter()
        .map(|x| {
            let split = x
                .iter()
                .zip(tracks)
                .all(|(x, t)| t.vertex_at(*x) && *x > 0.0 && *x < t.length);
            Station {
                x,
                u: 0.0,
                split,
                guide: None,
            }
        })
        .collect();
    spread(&mut stations, tracks);
    stations
}

/// Where each station lies along u: each stretch takes the mean of the shares
/// it has of each section.
fn spread(stations: &mut [Station], tracks: &[Track]) {
    let mut u = 0.0;
    stations[0].u = 0.0;
    for i in 1..stations.len() {
        let width: f64 = tracks
            .iter()
            .enumerate()
            .map(|(q, t)| (stations[i].x[q] - stations[i - 1].x[q]) / t.length)
            .sum::<f64>()
            / tracks.len() as f64;
        u += width.max(1e-9);
        stations[i].u = u;
    }
    for s in stations.iter_mut() {
        s.u /= u;
    }
}

/// A guide as it runs across the sections: from the first to the last, each
/// point with its v, and where it leaves the first and arrives at the last.
#[derive(Clone, Debug)]
struct Rail {
    /// Its length along itself at each crossing.
    s: Vec<f64>,
    points: Vec<DVec3>,
    along: Vec<f64>,
}

impl Rail {
    /// The guide's point at length `s` along it, read between its points on
    /// the curve they run along as a track's are ([`between`]: on the chord,
    /// a guide down a ball's side was held 0.019 mm inside it).
    fn at(&self, s: f64) -> DVec3 {
        let k = self
            .along
            .partition_point(|a| *a <= s)
            .clamp(1, self.points.len() - 1)
            - 1;
        between(
            self.points.len(),
            &|i| self.along[i],
            &|i| self.points[i],
            k,
            s,
        )
        .into_iter()
        .map(|(i, w)| self.points[i] * w)
        .sum()
    }

    /// Its way out of section `end` (0 the first, else the last), towards
    /// the other sections.
    fn leaving(&self, first: bool) -> DVec3 {
        let (from, towards) = if first {
            (self.s[0], self.s[1])
        } else {
            (self.s[self.s.len() - 1], self.s[self.s.len() - 2])
        };
        let step = (towards - from) * 0.02;
        (self.at(from + step) - self.at(from)).normalize_or_zero()
    }
}

/// Where guide `points` crosses `t`: along the track and along the guide, and
/// how far apart they come. Each pair of short segments, one of each, at
/// their nearest points: read at the segments' ends and middles only, a
/// guide's crossing fell up to a quarter of a sample's stretch from where it
/// is, its station with it, and the skin was held to the guide by a line
/// of a cone beside it.
fn crossing(t: &Track, points: &[DVec3], along: &[f64]) -> (f64, f64, f64) {
    let mut best = (0.0, 0.0, f64::INFINITY);
    for w in t.s.windows(2) {
        if w[1].x <= w[0].x {
            continue;
        }
        for k in 0..points.len() - 1 {
            let (fa, fb) = nearest_of_segments(w[0].p, w[1].p, points[k], points[k + 1]);
            let d = w[0]
                .p
                .lerp(w[1].p, fa)
                .distance(points[k].lerp(points[k + 1], fb));
            if d < best.2 {
                best = (
                    w[0].x + (w[1].x - w[0].x) * fa,
                    along[k] + (along[k + 1] - along[k]) * fb,
                    d,
                );
            }
        }
    }
    best
}

/// Where segments `a0 a1` and `b0 b1` come nearest each other, as shares of
/// each (Ericson's, Real-Time Collision Detection 5.1.9).
fn nearest_of_segments(a0: DVec3, a1: DVec3, b0: DVec3, b1: DVec3) -> (f64, f64) {
    let (d1, d2, r) = (a1 - a0, b1 - b0, a0 - b0);
    let (a, e, f) = (d1.length_squared(), d2.length_squared(), d2.dot(r));
    let tiny = 1e-24;
    if a <= tiny && e <= tiny {
        return (0.0, 0.0);
    }
    if a <= tiny {
        return (0.0, (f / e).clamp(0.0, 1.0));
    }
    let c = d1.dot(r);
    if e <= tiny {
        return ((-c / a).clamp(0.0, 1.0), 0.0);
    }
    let b = d1.dot(d2);
    let denom = a * e - b * b;
    let mut s = if denom > tiny {
        ((b * f - c * e) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut t = (b * s + f) / e;
    if t < 0.0 {
        t = 0.0;
        s = (-c / a).clamp(0.0, 1.0);
    } else if t > 1.0 {
        t = 1.0;
        s = ((b - c) / a).clamp(0.0, 1.0);
    }
    (s, t)
}

/// Each guide placed: where it crosses every section, a station of its own
/// there (or the one it meets). A guide that misses a section is refused.
fn place_guides(
    guides: &[Guide],
    tracks: &[Track],
    stations: &mut Vec<Station>,
    size: f64,
) -> Result<Vec<Rail>, Error> {
    let mut rails = vec![];
    let reach = 1e-2 * size.max(1.0);
    for (g, guide) in guides.iter().enumerate() {
        if guide.points.len() < 2 {
            // a point is for a fill; a skin's guides are curves
            return Err(Error::GuidePoints(g));
        }
        let (_, length) = chord_params(&guide.points);
        let mut along = vec![0.0];
        let mut total = 0.0;
        for w in guide.points.windows(2) {
            total += w[0].distance(w[1]);
            along.push(total);
        }
        let _ = length;
        let mut x = vec![];
        let mut s = vec![];
        for (q, t) in tracks.iter().enumerate() {
            let (xq, sq, d) = crossing(t, &guide.points, &along);
            if d > reach {
                return Err(Error::GuideOff(g, q, d));
            }
            x.push(xq);
            s.push(sq);
        }
        // it runs the way the sections go
        let (points, along, s) = if s[0] > s[s.len() - 1] {
            let mut p = guide.points.clone();
            p.reverse();
            let a: Vec<f64> = along.iter().rev().map(|v| total - v).collect();
            let r: Vec<f64> = s.iter().map(|v| total - v).collect();
            (p, a, r)
        } else {
            (guide.points.clone(), along, s)
        };
        if s.windows(2).any(|w| w[1] <= w[0]) {
            return Err(Error::GuideOrder(g));
        }
        // its station: an end or a corner it meets, or one of its own
        let near = |a: &Station| {
            a.x.iter()
                .zip(&x)
                .zip(tracks)
                .all(|((p, q), t)| (p - q).abs() <= 2e-3 * t.length)
        };
        if let Some(st) = stations.iter_mut().find(|a| near(a)) {
            st.guide = Some(g);
        } else if tracks[0].closed
            && x.iter()
                .zip(tracks)
                .all(|(q, t)| t.length - q <= 2e-3 * t.length)
        {
            stations[0].guide = Some(g);
        } else {
            let at = stations.partition_point(|a| a.x[0] <= x[0]);
            if at == 0
                || at >= stations.len()
                || x.iter()
                    .enumerate()
                    .any(|(q, v)| *v <= stations[at - 1].x[q] || *v >= stations[at].x[q])
            {
                return Err(Error::GuideOrder(g));
            }
            stations.insert(
                at,
                Station {
                    x: x.clone(),
                    u: 0.0,
                    split: false,
                    guide: Some(g),
                },
            );
        }
        rails.push(Rail { s, points, along });
    }
    spread(stations, tracks);
    Ok(rails)
}

fn u_table(stations: &[Station], q: usize) -> Vec<(f64, f64)> {
    stations.iter().map(|s| (s.x[q], s.u)).collect()
}

fn x_table(stations: &[Station], q: usize) -> Vec<(f64, f64)> {
    stations.iter().map(|s| (s.u, s.x[q])).collect()
}

/// The way a surface leaves a point of its end towards `across`: in the plane
/// of the face beside, away from the face (`b`, unit, the way into it), never
/// running along its own edge. `keep` is how much of its lean along the edge
/// it keeps ([`lean_kept`]).
fn leave(sample: &Sample, across: DVec3, keep: f64) -> DVec3 {
    let c = across - sample.p;
    let chord = c.length();
    let (Some(n), Some(b)) = (sample.n, sample.b) else {
        return c.normalize_or_zero();
    };
    let flat = c - n * n.dot(c);
    let out = -b;
    let leaving = flat.dot(out);
    let along = (flat - out * leaving) * keep;
    // smoothly positive: `leaving` where it is well out, a little where it
    // would go back into the face
    let soft = 0.5 * (leaving + (leaving * leaving + (0.35 * chord).powi(2)).sqrt());
    let soft = (soft * soft + (LEAST_LEAVING * along.length()).powi(2)).sqrt();
    (along + out * soft).normalize_or_zero()
}

/// How much of its lean along the edge each point of an end met in curvature
/// keeps. Leaning towards what lies across, the surface crosses the face
/// beside on the slant, and in curvature it must bend as the face does that
/// way: across a tight round, a leading edge's, that is the round's own bend,
/// which a surface as wide as the join cannot take (it folds over itself).
/// Leaving square it bends as little as the face asks of anything leaving
/// it. So a point keeps its lean only where the slant bends the face no
/// harder than square does, over the join's width; the least kept nearby
/// holds for [`EASE`] of the join's width each way, eased in, so the lean
/// comes off ahead of a round rather than at once on it.
fn lean_kept(t: &Track, across: &dyn Fn(usize) -> DVec3) -> Vec<f64> {
    let raw: Vec<f64> =
        t.s.iter()
            .enumerate()
            .map(|(j, s)| {
                let (Some(n), Some(b), Some(w)) = (s.n, s.b, s.w) else {
                    return 1.0;
                };
                let c = across(j) - s.p;
                let chord = c.length();
                let flat = c - n * n.dot(c);
                let out = -b;
                let slant = flat.normalize_or_zero();
                if slant == DVec3::ZERO {
                    return 1.0;
                }
                let harder = (form(&w, slant, slant).abs() - form(&w, out, out).abs()).max(0.0);
                let over = harder * chord / BEND_KEPT;
                1.0 / (1.0 + over * over)
            })
            .collect();
    if raw.iter().all(|k| *k >= 1.0) {
        return raw;
    }
    let width: f64 = (0..t.s.len())
        .map(|j| across(j).distance(t.s[j].p))
        .sum::<f64>()
        / t.s.len() as f64;
    let reach = EASE * width;
    let apart = |a: f64, b: f64| {
        let d = (a - b).abs();
        if t.closed { d.min(t.length - d) } else { d }
    };
    t.s.iter()
        .map(|q| {
            t.s.iter()
                .zip(&raw)
                .map(|(o, k)| {
                    let w = smooth(apart(q.x, o.x) / reach);
                    k + (1.0 - k) * w
                })
                .fold(1.0, f64::min)
        })
        .collect()
}

/// Keeps the row of control points beside an end running on with the end. The row is the end moved by `h` times its derivative
/// across (`d`, each sample's); the surface between is as regular as the two
/// are, so where the row runs back along the end the surface folds. It does
/// where the ways out of neighbouring points run together faster than the end
/// moves on:
///
/// - where the lines that leave the end square within the face converge: the
///   end curls towards the join in the face (a hole's round nose, the flank of
///   a swept leading edge). They cross at the face's own focal distance, and
///   no surface tangent to the face runs straight on past it, so the row is
///   brought nearer the end there (the surface turns sooner);
/// - where the lean along the end comes off faster than the end moves on:
///   within a tight round the face no longer lies along the way across, so
///   [`leave`] leans not at all there and fully just before it. The lean
///   comes off ahead of it instead, no faster than the end can take.
///
/// Neither is ever made larger, so an end whose row already runs on is left as
/// it was. An end with no face beside it has no row of its own to ease (its
/// derivative is the chord's).
///
/// What is eased turns no corner of its own. The row leaves a place it is
/// brought nearest as a parabola, then rises no faster than [`OFFSET_EASE`];
/// a lean made to carry the row across a run goes off again over the row's
/// own distance from the end. (Rising at its steepest from the place itself,
/// and the made lean taken off as fast as the end could take, each put a
/// ripple across the whole join where the surface had been smooth.)
///
/// Corners and guides' stations (`fixed`, their lengths along) stand. How
/// near the row is brought is worked out along the whole of the end between
/// its corners, so the row runs through a station inside it as one, and level
/// beside an end of it that stands: the surface past that end is another's (a
/// join made the other side of a guide along it), and the two have one row
/// there only if it arrives level from both. How it leans is worked out a
/// stretch at a time between stations, each from the row as it came and none
/// changing the lean at a station itself, so both have the way out the guide
/// asks there. (Eased one stretch after the other, each from what the one
/// before left, a join guided along its nose had its row step at the guide
/// and a rough band along it.)
fn run_on(t: &Track, d: &mut [DVec3], h: f64, fixed: &[f64]) -> bool {
    let n = t.s.len();
    if n < 3 || h == 0.0 {
        return false;
    }
    let near = 1e-9 * t.length.max(1.0);
    let seam = t.closed && t.s[0].p.distance(t.s[n - 1].p) <= 1e-6 * t.length.max(1.0);
    // the places along the end, each its samples (two at a joint)
    let mut places: Vec<(usize, usize)> = vec![];
    let mut i = 0;
    while i < n {
        if i + 1 < n && (t.s[i + 1].x - t.s[i].x).abs() <= near {
            places.push((i, i + 1));
            i += 2;
        } else {
            places.push((i, i));
            i += 1;
        }
    }
    if seam && places.len() > 2 {
        // a closed end's last sample is its first again
        let (first, last) = (places[0], places[places.len() - 1]);
        places.pop();
        places[0] = (last.0, first.1);
    }
    let count = places.len();
    if count < 3 {
        return false;
    }
    let corners = corners_of(t);
    let at = |k: usize, y: f64| (y - t.s[places[k].1].x).abs() <= 1e-6 * t.length.max(1.0);
    let cornered = |k: usize| corners.iter().any(|c| at(k, c.x));
    // a guide's station stands at the place nearest it: it need be no sample
    // of the end (one that happened to be was eased round, one between two
    // was not)
    let mut guided = vec![false; count];
    for f in fixed {
        let nearest = (0..count).min_by(|a, b| {
            let away = |k: usize| {
                let d = (t.s[places[k].1].x - f).abs();
                if seam { d.min(t.length - d) } else { d }
            };
            away(*a).total_cmp(&away(*b))
        });
        if let Some(k) = nearest {
            guided[k] = true;
        }
    }
    let stands = |k: usize| cornered(k) || guided[k];
    let room = 1.0 - RUNS_ON;
    // the row as it came: every stretch works from it
    let was = d.to_vec();

    // how near the row is brought, each sample's share of its distance kept:
    // along the whole of the end between its corners
    let mut kept_of = vec![1.0f64; n];
    let (pieces, cyclic) = stretches_between(count, seam, &cornered);
    for run in pieces {
        let Some(l) = Laid::of(t, &places, &run, cyclic, &was, h) else {
            continue;
        };
        let m = run.len();
        let stand = if cyclic {
            (false, false)
        } else {
            (stands(run[0]), stands(run[m - 1]))
        };
        // a run of places the lines run together over harder than the row
        // may take. The way out leans through it (below), which costs the
        // row no distance, as far as LEAN_MADE allows: the flank of a tight
        // round, which the face's own lines cross side by side. What no such
        // lean crosses (a hole's round nose) the row is brought nearer the
        // end for, by the share of the way the lean leaves over
        let mut out_new = l.sigma.clone();
        // a closed end's places from one outside such a run, so none is cut
        // in two by where the places happen to start
        let start = if cyclic {
            (0..m).find(|r| l.over(&l.sigma, *r) <= 0.0).unwrap_or(0)
        } else {
            0
        };
        let mut k = 0;
        while k < m {
            if l.over(&l.sigma, (start + k) % m) <= 0.0 {
                k += 1;
                continue;
            }
            let from = k;
            while k < m && l.over(&l.sigma, (start + k) % m) > 0.0 {
                k += 1;
            }
            let together: Vec<usize> = (from..k).map(|q| (start + q) % m).collect();
            let length: f64 = together.iter().map(|q| l.width[*q]).sum();
            if length <= 0.0 {
                continue;
            }
            let rise: f64 = together
                .iter()
                .map(|q| l.over(&l.sigma, *q) * l.width[*q])
                .sum();
            let nearer: f64 = together
                .iter()
                .map(|q| room / l.closing[*q] * l.width[*q])
                .sum::<f64>()
                / length;
            let leant = LEAN_MADE * nearer;
            if rise > leant {
                let share = 1.0 - leant / rise;
                for q in together {
                    out_new[q] = l.sigma[q] - share * (l.sigma[q] - room / l.closing[q]);
                }
            }
        }
        let shortened: Vec<bool> = (0..m).map(|r| out_new[r] < l.sigma[r] - 1e-12).collect();
        if !shortened.iter().any(|s| *s) {
            continue;
        }
        let half = 0.5 * SOFTEN * l.sigma.iter().sum::<f64>() / m as f64;
        // level beside an end that stands: the surface past it is another's
        // (a join made the other side of a guide along the end of this one),
        // which cannot be seen from here, and the two have one row there
        // only if it arrives level from both. A guide's station inside the
        // end needs none: the row runs through it
        for (stands_here, r0) in [(stand.0, 0), (stand.1, m - 1)] {
            if !stands_here {
                continue;
            }
            let beside = |r: usize| (l.xs[r] - l.xs[r0]).abs() <= half;
            let least = (0..m)
                .filter(|r| beside(*r) && shortened[*r])
                .map(|r| out_new[r])
                .fold(f64::INFINITY, f64::min);
            if least.is_finite() {
                #[allow(clippy::needless_range_loop)] // the row, by its place, as the maths has it
                for r in 0..m {
                    if beside(r) {
                        out_new[r] = out_new[r].min(least);
                    }
                }
            }
        }
        // changing along the end no faster than OFFSET_EASE, and leaving
        // each place it is brought nearest level: no nearer than the nearest
        // of them and a cup round it, which rises as a parabola over the
        // rounding's width and at OFFSET_EASE beyond. (Rising at OFFSET_EASE
        // from the place itself, the row turned a corner where it left a
        // level stretch, and the surface with it)
        {
            let cup = |d: f64| {
                if d <= half {
                    OFFSET_EASE * d * d / (2.0 * half)
                } else {
                    OFFSET_EASE * (d - 0.5 * half)
                }
            };
            let least = out_new.iter().copied().fold(f64::INFINITY, f64::min);
            let most = out_new.iter().copied().fold(0.0, f64::max);
            // no place further than this brings another nearer
            let reach = (most - least) / OFFSET_EASE + 0.5 * half;
            let level = out_new.clone();
            #[allow(clippy::needless_range_loop)] // the row, by its place, as the maths has it
            for r in 0..m {
                for way in [1usize, m - 1] {
                    let mut q = r;
                    let mut d = 0.0;
                    for _ in 1..m {
                        let next = if cyclic {
                            (q + way) % m
                        } else if way == 1 {
                            if q + 1 == m {
                                break;
                            }
                            q + 1
                        } else {
                            if q == 0 {
                                break;
                            }
                            q - 1
                        };
                        d += if way == 1 {
                            l.step(q, next)
                        } else {
                            l.step(next, q)
                        };
                        if d > reach {
                            break;
                        }
                        q = next;
                        out_new[r] = out_new[r].min(level[q] + cup(d));
                    }
                }
            }
        }
        soften(
            &l.xs,
            &mut out_new,
            &l.sigma,
            Eased::Distance,
            half,
            cyclic.then_some(t.length),
            stand,
        );
        for r in 0..m {
            let kept = out_new[r] / l.sigma[r];
            let (first, second) = places[run[r]];
            if !cyclic && (r == 0 || r + 1 == m) {
                kept_of[l.samples[r]] = kept;
            } else {
                // a joint the end runs straight on through: both its samples
                kept_of[first] = kept;
                kept_of[second] = kept;
            }
        }
    }

    // how the row leans, a stretch at a time between the places that stand
    let mut changed = false;
    let (stretches, cyclic) = stretches_between(count, seam, &stands);
    for run in stretches {
        let Some(l) = Laid::of(t, &places, &run, cyclic, &was, h) else {
            continue;
        };
        let m = run.len();
        let laps = if cyclic { 2 } else { 1 };
        // a stretch's end that stands (a corner, a guide's station): its own
        // lean is left as it came and no lean is made at it, so the surface
        // on the other side of it, which cannot see this side, meets this
        // one as the construction has them meet
        let stand = if cyclic {
            (false, false)
        } else {
            (stands(run[0]), stands(run[m - 1]))
        };
        let out_new: Vec<f64> = (0..m).map(|r| l.sigma[r] * kept_of[l.samples[r]]).collect();
        let half = 0.5 * SOFTEN * l.sigma.iter().sum::<f64>() / m as f64;
        // along the end: leaning no more than it did, and coming off no
        // faster than what the lines' running together leaves of the room
        let slope: Vec<f64> = (0..m).map(|r| (-l.over(&out_new, r)).max(0.0)).collect();
        let kept: Vec<f64> = (0..m)
            .map(|r| l.lean[r] * out_new[r] / l.sigma[r])
            .collect();
        let fore_was: Vec<f64> = kept.iter().map(|v| v.max(0.0)).collect();
        let back_was: Vec<f64> = kept.iter().map(|v| (-v).max(0.0)).collect();
        let (mut fore, mut back) = (fore_was.clone(), back_was.clone());
        for _ in 0..laps {
            for r in (0..m).rev() {
                if r == 0 && stand.0 {
                    continue;
                }
                if let Some(b) = l.after(r) {
                    let k = slope[r].min(slope[b]);
                    fore[r] = fore[r].min(fore[b] + k * l.step(r, b));
                }
            }
            for r in 0..m {
                if r + 1 == m && stand.1 {
                    continue;
                }
                if let Some(a) = l.before(r) {
                    let k = slope[r].min(slope[a]);
                    back[r] = back[r].min(back[a] + k * l.step(a, r));
                }
            }
        }
        // rounded a side at a time: where the lean changes sides (a leading
        // edge's tip) it runs straight on through, as at an end that stands.
        // Rounded across such a place each side was cut off short of it, the
        // row stood still over a few samples there, and a lean made
        // to carry it on zigzagged beside it
        let side = |r: usize| {
            kept[r]
                .partial_cmp(&0.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        };
        let first = if cyclic {
            (0..m)
                .find(|r| side(*r) != side((*r + m - 1) % m))
                .unwrap_or(0)
        } else {
            0
        };
        let mut k = 0;
        while k < m {
            let from = k;
            let of = side((first + from) % m);
            while k < m && side((first + k) % m) == of {
                k += 1;
            }
            if of == std::cmp::Ordering::Equal {
                continue;
            }
            let places: Vec<usize> = (from..k).map(|q| (first + q) % m).collect();
            let whole = cyclic && places.len() == m;
            // lengths along, rising through a closed stretch's seam
            let xs: Vec<f64> = places
                .iter()
                .map(|q| {
                    if *q < places[0] {
                        l.xs[*q] + t.length
                    } else {
                        l.xs[*q]
                    }
                })
                .collect();
            // an end of it the lean changes sides at, or the stretch's own
            let turns = |q: usize| side(q) != std::cmp::Ordering::Equal;
            let ends = (
                match l.before(places[0]) {
                    Some(a) if !whole => turns(a),
                    _ => stand.0,
                },
                match l.after(places[places.len() - 1]) {
                    Some(b) if !whole => turns(b),
                    _ => stand.1,
                },
            );
            let (eased, was) = if of == std::cmp::Ordering::Greater {
                (&mut fore, &fore_was)
            } else {
                (&mut back, &back_was)
            };
            let mut values: Vec<f64> = places.iter().map(|q| eased[*q]).collect();
            let before: Vec<f64> = places.iter().map(|q| was[*q]).collect();
            soften(
                &xs,
                &mut values,
                &before,
                Eased::Lean,
                half,
                whole.then_some(t.length),
                ends,
            );
            for (q, v) in places.iter().zip(values) {
                eased[*q] = v;
            }
        }
        // where the lines still run together harder than the row may take,
        // the lean made: rising along the end as fast as they do, so the ways
        // out cross side by side. It comes in ahead of such a run or goes
        // off after it, half of each, and all from the other side beside an
        // end that stands
        let base: Vec<f64> = (0..m).map(|r| fore[r] - back[r]).collect();
        let need = |a: usize, b: usize| -> f64 {
            // how much more the lean must rise from place a on to place b
            let ds = l.step(a, b);
            let asks = l.over(&out_new, a).max(l.over(&out_new, b));
            asks * ds - (base[b] - base[a])
        };
        // a lean made goes off again over the row's own distance from the
        // end, where the row could take it going sooner: gone as fast as the
        // row may take, it went within a few samples, the row turned there and
        // the surface rippled along that line
        let off = |most: f64, r: usize, ds: f64| most * ds / out_new[r].max(1e-9);
        let mut ahead = vec![0.0f64; m];
        let mut behind = vec![0.0f64; m];
        // the most made since none was, each way
        let (mut most_ahead, mut most_behind) = (0.0f64, 0.0f64);
        for _ in 0..laps {
            for r in (0..m).rev() {
                if let Some(b) = l.after(r) {
                    let n = need(r, b);
                    let a = if n >= 0.0 {
                        ahead[b] - n
                    } else {
                        ahead[b] + (-n).min(off(most_ahead, r, l.step(r, b)))
                    };
                    ahead[r] = a.min(0.0);
                    most_ahead = if ahead[r] < 0.0 {
                        most_ahead.max(-ahead[r])
                    } else {
                        0.0
                    };
                }
            }
            for r in 0..m {
                if let Some(a) = l.before(r) {
                    let n = need(a, r);
                    let v = if n >= 0.0 {
                        behind[a] + n
                    } else {
                        behind[a] - (-n).min(off(most_behind, r, l.step(a, r)))
                    };
                    behind[r] = v.max(0.0);
                    most_behind = if behind[r] > 0.0 {
                        most_behind.max(behind[r])
                    } else {
                        0.0
                    };
                }
            }
        }
        // each run of places a lean is made over, between places none is
        let none_made = |r: usize| ahead[r] > -1e-12 && behind[r] < 1e-12;
        let mut made = vec![0.0f64; m];
        let mut r = 0;
        while r < m {
            if none_made(r) {
                r += 1;
                continue;
            }
            let from = r;
            while r < m && !none_made(r) {
                r += 1;
            }
            let at_first = stand.0 && from == 0;
            let at_last = stand.1 && r == m;
            for q in from..r {
                // the share of it that comes in ahead
                let share = match (at_first, at_last) {
                    (false, true) => 1.0,
                    (true, false) => 0.0,
                    // a stretch too short for either: from each end, none
                    // at it (the rise falls short by the lean over the length)
                    (true, true) => (l.xs[q] - l.xs[0]) / l.total,
                    (false, false) => 0.5,
                };
                made[q] = share * ahead[q] + (1.0 - share) * behind[q];
            }
        }
        for r in 0..m {
            let lean_new = base[r] + made[r];
            if (out_new[r] - l.sigma[r]).abs() <= 1e-12 && (lean_new - l.lean[r]).abs() <= 1e-12 {
                continue;
            }
            // as far from the end as before (or as near as it was brought),
            // leaning as eased; where it leans more than it did (a lean
            // made), never along its own edge
            let least = if lean_new.abs() * l.sigma[r] > l.lean[r].abs() * out_new[r] {
                LEAST_LEAVING * lean_new.abs()
            } else {
                0.0
            };
            let square_new = (out_new[r] * out_new[r] - lean_new * lean_new)
                .max(least * least)
                .sqrt();
            let rest = l.offset[r] - l.frame[r].0 * l.square[r] - l.frame[r].1 * l.lean[r];
            let moved = l.frame[r].0 * square_new + l.frame[r].1 * lean_new + rest;
            let (first, second) = places[run[r]];
            let ends_here = !cyclic && (r == 0 || r + 1 == m);
            changed = true;
            if ends_here || first == second {
                d[l.samples[r]] = moved / h;
            } else {
                // a joint the end runs straight on through: both its samples
                for j in [first, second] {
                    d[j] = moved / h;
                }
            }
        }
    }
    changed
}

/// The places `0..count` along an end in stretches, each from one place that
/// `stands` to the next (an open end's first and last stand too), and whether
/// it is one closed stretch with no place standing. A closed end's last
/// stretch runs on through its seam to the first place that stands.
fn stretches_between(
    count: usize,
    seam: bool,
    stands: &dyn Fn(usize) -> bool,
) -> (Vec<Vec<usize>>, bool) {
    let mut ends: Vec<usize> = (0..count).filter(|k| stands(*k)).collect();
    let cyclic = seam && ends.is_empty();
    if cyclic {
        return (vec![(0..count).collect()], true);
    }
    if !seam {
        if ends.first() != Some(&0) {
            ends.insert(0, 0);
        }
        if ends.last() != Some(&(count - 1)) {
            ends.push(count - 1);
        }
    }
    let mut stretches: Vec<Vec<usize>> = vec![];
    for w in 0..ends.len() {
        if w + 1 == ends.len() && !seam {
            break;
        }
        let (a, b) = (ends[w], ends[(w + 1) % ends.len()]);
        let mut run = vec![a];
        let mut k = a;
        while k != b || run.len() == 1 {
            k = (k + 1) % count;
            run.push(k);
            if run.len() > count + 1 {
                break;
            }
        }
        stretches.push(run);
    }
    (stretches, false)
}

/// A stretch of an end laid out for [`run_on`]: where each of its places is,
/// its frame in the face beside, and the row's offset from it there.
struct Laid {
    /// One closed stretch, its last place followed by its first.
    cyclic: bool,
    /// The whole end's length.
    length: f64,
    /// Each place's sample on this stretch's side of it.
    samples: Vec<usize>,
    /// Lengths along, rising through a seam.
    xs: Vec<f64>,
    /// The stretch's own length.
    total: f64,
    /// Each place's frame in the face beside: out of it, and along the end.
    frame: Vec<(DVec3, DVec3)>,
    /// The row's offset from the end: its part out of the face, its part
    /// along the end, and all of it.
    square: Vec<f64>,
    lean: Vec<f64>,
    offset: Vec<DVec3>,
    /// How far the row lies from the end, whichever way: what it would lie
    /// out of the face leaning not at all, which is what a lean that comes
    /// off turns into (the way out turns, its speed stays).
    sigma: Vec<f64>,
    /// How fast the lines leaving square run together along the end, a mm of
    /// the row's offset: the end's bend in the face, towards the join.
    closing: Vec<f64>,
    /// Each place's share of the end's length.
    width: Vec<f64>,
}

impl Laid {
    /// None where the stretch has no length, a place of it no face beside
    /// it, or its row lies behind the end somewhere: nothing to ease.
    fn of(
        t: &Track,
        places: &[(usize, usize)],
        run: &[usize],
        cyclic: bool,
        d: &[DVec3],
        h: f64,
    ) -> Option<Laid> {
        let m = run.len();
        if m < 2 {
            return None;
        }
        let near = 1e-9 * t.length.max(1.0);
        let samples: Vec<usize> = (0..m)
            .map(|r| {
                let (first, second) = places[run[r]];
                if r == 0 && !cyclic { second } else { first }
            })
            .collect();
        let mut xs: Vec<f64> = Vec::with_capacity(m);
        for r in 0..m {
            let mut x = t.s[samples[r]].x;
            if r > 0 && x < xs[r - 1] - near {
                x += t.length;
            }
            xs.push(x);
        }
        let total = if cyclic { t.length } else { xs[m - 1] - xs[0] };
        if total <= near {
            return None;
        }
        let mut l = Laid {
            cyclic,
            length: t.length,
            samples,
            xs,
            total,
            frame: vec![],
            square: vec![],
            lean: vec![],
            offset: vec![],
            sigma: vec![],
            closing: vec![],
            width: vec![],
        };
        for r in 0..m {
            let s = &t.s[l.samples[r]];
            let (a, b) = (l.before(r).unwrap_or(r), l.after(r).unwrap_or(r));
            let along = t.s[l.samples[b]].p - t.s[l.samples[a]].p;
            let (nm, bs) = (s.n?, s.b?);
            let out = -bs;
            let along = (along - out * out.dot(along) - nm * nm.dot(along)).normalize_or_zero();
            if along == DVec3::ZERO || out == DVec3::ZERO {
                return None;
            }
            l.frame.push((out, along));
        }
        l.offset = (0..m).map(|r| d[l.samples[r]] * h).collect();
        l.square = (0..m).map(|r| l.offset[r].dot(l.frame[r].0)).collect();
        l.lean = (0..m).map(|r| l.offset[r].dot(l.frame[r].1)).collect();
        if l.square.iter().any(|v| *v <= 0.0) {
            return None;
        }
        l.sigma = (0..m).map(|r| l.square[r].hypot(l.lean[r])).collect();
        l.closing = (0..m)
            .map(|r| {
                let (a, b) = (l.before(r).unwrap_or(r), l.after(r).unwrap_or(r));
                let ds = l.step(a, r) + l.step(r, b);
                if ds <= near {
                    return 0.0;
                }
                -(l.frame[b].0 - l.frame[a].0).dot(l.frame[r].1) / ds
            })
            .collect();
        l.width = (0..m)
            .map(|r| match (l.before(r), l.after(r)) {
                (Some(a), Some(b)) => 0.5 * (l.step(a, r) + l.step(r, b)),
                (Some(a), None) => 0.5 * l.step(a, r),
                (None, Some(b)) => 0.5 * l.step(r, b),
                (None, None) => 0.0,
            })
            .collect();
        Some(l)
    }

    /// From place `a` on to place `b` of the stretch, a closed one round.
    fn step(&self, a: usize, b: usize) -> f64 {
        if self.cyclic && b <= a {
            self.xs[b] + self.length - self.xs[a]
        } else {
            self.xs[b] - self.xs[a]
        }
    }

    fn before(&self, r: usize) -> Option<usize> {
        if r > 0 {
            Some(r - 1)
        } else if self.cyclic {
            Some(self.xs.len() - 1)
        } else {
            None
        }
    }

    fn after(&self, r: usize) -> Option<usize> {
        if r + 1 < self.xs.len() {
            Some(r + 1)
        } else if self.cyclic {
            Some(0)
        } else {
            None
        }
    }

    /// How much faster than the row may take the lines run together at a
    /// place, at the row's distance `out`.
    fn over(&self, out: &[f64], r: usize) -> f64 {
        out[r] * self.closing[r] - (1.0 - RUNS_ON)
    }
}

/// What [`soften`] rounds the easing of.
#[derive(Clone, Copy, PartialEq)]
enum Eased {
    /// How far the row lies from the end: eased by a share of it, and past an
    /// end that stands the same as before it.
    Distance,
    /// How far the row leans one way along the end: eased by a distance, and
    /// past an end that stands the other way about.
    Lean,
}

/// Rounds off where `v`, values at the lengths `xs` along a stretch, starts
/// to fall below `was`, what they were before they were eased. It is the
/// easing that is rounded, not the values: how far each was brought down
/// becomes the more of itself and its mean over `half` each way, three times
/// over. So nothing grows, a little easing is rounded a little (rounding the
/// values themselves, a little eased at a leading edge's joint brought the
/// lean down by a hundred times as much for a row's distance before it), and what lies away from every place eased is left as it was.
///
/// `round` is a closed stretch's whole length. `stand` says which ends of an
/// open one stand (a corner, a guide's station). The surface past such an end
/// is another stretch's or another surface's, which cannot be seen from here,
/// and the two meet as the construction has them only if each takes the other
/// for its own mirror image: the row as far from the end past it as before
/// it, so its distance arrives level, and leaning the other way, so its lean
/// runs straight on through. A lean rounded as the distance is came off
/// before a leading edge's tip and stayed off to it, and two halves that
/// shared the guide there met a quarter of a degree apart.
fn soften(
    xs: &[f64],
    v: &mut [f64],
    was: &[f64],
    what: Eased,
    half: f64,
    round: Option<f64>,
    stand: (bool, bool),
) {
    let m = xs.len();
    if m < 3 || half <= 0.0 {
        return;
    }
    let share = what == Eased::Distance;
    let mut down: Vec<f64> = (0..m)
        .map(|r| {
            let d = (was[r] - v[r]).max(0.0);
            if !share {
                d
            } else if was[r] > 0.0 {
                d / was[r]
            } else {
                0.0
            }
        })
        .collect();
    if down.iter().all(|d| *d <= 1e-12) {
        return;
    }
    // past an end that stands: as before it, or the other way about
    let mirrored = if share { 1.0 } else { -1.0 };
    for _ in 0..3 {
        // the integral of the line through them, from the first place
        let mut area = vec![0.0; m];
        for r in 1..m {
            area[r] = area[r - 1] + 0.5 * (down[r] + down[r - 1]) * (xs[r] - xs[r - 1]);
        }
        let (lo, hi) = (xs[0], xs[m - 1]);
        // closed: on from the last place to the first again
        let (span, whole) = match round {
            Some(length) => {
                let gap = (lo + length - hi).max(0.0);
                (
                    hi - lo + gap,
                    area[m - 1] + 0.5 * (down[m - 1] + down[0]) * gap,
                )
            }
            None => (hi - lo, area[m - 1]),
        };
        let upto = |x: f64| -> f64 {
            if round.is_some() {
                let turns = ((x - lo) / span).floor();
                let y = x - turns * span;
                return turns * whole + within(xs, &down, &area, y);
            }
            // past an end that stands, its mirror image; past any other, the
            // end's own
            if x <= lo {
                return if stand.0 {
                    -mirrored * within(xs, &down, &area, (2.0 * lo - x).min(hi))
                } else {
                    down[0] * (x - lo)
                };
            }
            if x >= hi {
                return if stand.1 {
                    let back = area[m - 1] - within(xs, &down, &area, (2.0 * hi - x).max(lo));
                    area[m - 1] + mirrored * back
                } else {
                    area[m - 1] + down[m - 1] * (x - hi)
                };
            }
            within(xs, &down, &area, x)
        };
        let next: Vec<f64> = (0..m)
            .map(|r| {
                let mean = (upto(xs[r] + half) - upto(xs[r] - half)) / (2.0 * half);
                down[r].max(mean)
            })
            .collect();
        down = next;
    }
    for r in 0..m {
        let eased = if share {
            was[r] * (1.0 - down[r].min(1.0))
        } else {
            (was[r] - down[r]).max(0.0)
        };
        v[r] = v[r].min(eased);
    }
}

/// The integral of the line through `v` at `xs` from the first place up to
/// `x`, which lies among them or between the last and the first again.
fn within(xs: &[f64], v: &[f64], area: &[f64], x: f64) -> f64 {
    let m = xs.len();
    if x >= xs[m - 1] {
        // past the last, towards the first again: a closed stretch's gap
        let gap = x - xs[m - 1];
        return area[m - 1] + 0.5 * (v[m - 1] + v[0]) * gap;
    }
    let k = xs.partition_point(|q| *q <= x).clamp(1, m - 1);
    let (a, b) = (xs[k - 1], xs[k]);
    let w = if b > a { (x - a) / (b - a) } else { 0.0 };
    let at = v[k - 1] + (v[k] - v[k - 1]) * w;
    area[k - 1] + 0.5 * (v[k - 1] + at) * (x - a)
}

fn into_plane(d: DVec3, n: Option<DVec3>) -> DVec3 {
    match n {
        Some(n) => (d - n * n.dot(d)).normalize_or_zero(),
        None => d.normalize_or_zero(),
    }
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (6.0 * t - 15.0) + 10.0)
}

/// What an end section gives each point: the way the surface leaves it (unit,
/// to the section across), and its first and second derivatives along v once
/// [`derivatives`] has them.
#[derive(Clone, Debug)]
struct End {
    leave: Vec<DVec3>,
    d: Vec<DVec3>,
    a: Vec<DVec3>,
}

/// Whether samples `l` and `r` of a track (`either_side`'s) are one place
/// twice: a joint, or a closed chain's seam. Two either side of a place
/// between them are not.
fn at_one_place(t: &Track, l: usize, r: usize) -> bool {
    l != r && (t.s[l].x == t.s[r].x || (t.closed && l == t.s.len() - 1 && r == 0))
}

/// The samples' indices either side of a place along a track: the last at or
/// before it, the first at or after.
fn either_side(t: &Track, x: f64) -> (usize, usize) {
    if t.closed && (x <= 1e-9 * t.length || t.length - x <= 1e-9 * t.length) {
        return (t.s.len() - 1, 0);
    }
    let right =
        t.s.partition_point(|q| q.x < x - 1e-9 * t.length)
            .min(t.s.len() - 1);
    let left = t.s.partition_point(|q| q.x <= x + 1e-9 * t.length).max(1) - 1;
    (left.min(right), left.max(right))
}

/// At each corner of the end, one way out for the two sides: what lies in both
/// faces beside where they differ, or the mean; carried back into each side's
/// own over [`BLEND`] of the way, so the two patches there share their edge.
fn shared_at_corners(
    t: &Track,
    q: usize,
    stations: &[Station],
    us: &[f64],
    across: &dyn Fn(usize) -> DVec3,
    leaves: &mut [DVec3],
) {
    let count = stations.len();
    // per station, what its two sides are to share
    let mut shared: Vec<Option<(usize, usize, DVec3)>> = vec![None; count];
    for (i, st) in stations.iter().enumerate() {
        let end = i == 0 || i == count - 1;
        if end && !t.closed {
            continue;
        }
        if i == count - 1 {
            shared[i] = shared[0];
            continue;
        }
        // a corner: two samples at one place (a station between two, a
        // guide's, is no corner, and its two neighbours' mean turned the
        // way out round it from a cone's own)
        let (l, r) = either_side(t, st.x[q]);
        if !at_one_place(t, l, r) {
            continue;
        }
        let (a, b) = (t.s[l], t.s[r]);
        let common = match (a.n, b.n) {
            (Some(p), Some(n)) if faces_differ(&a, &b) > 1.0 => {
                let axis = p.cross(n).normalize_or_zero();
                let aim = across(r) - b.p;
                if axis.dot(aim) >= 0.0 { axis } else { -axis }
            }
            _ => (leaves[l] + leaves[r]).normalize_or_zero(),
        };
        if common != DVec3::ZERO {
            shared[i] = Some((l, r, common));
        }
    }
    let was = leaves.to_vec();
    let mut offs = vec![DVec3::ZERO; leaves.len()];
    for w in 0..count - 1 {
        let (ua, ub) = (stations[w].u, stations[w + 1].u);
        // each stretch takes its two ends' blends, which never overlap
        let reach = BLEND.min(0.5 * (ub - ua));
        if reach <= 0.0 {
            continue;
        }
        let from = either_side(t, stations[w].x[q]).1;
        let to = either_side(t, stations[w + 1].x[q]).0;
        let (from, to) = if t.closed && w == 0 {
            (0, to)
        } else {
            (from, to)
        };
        let to = if t.closed && w == count - 2 {
            t.s.len() - 1
        } else {
            to
        };
        for j in from..=to.min(leaves.len() - 1) {
            if let Some((_, r, common)) = shared[w] {
                let k = 1.0 - smooth((us[j] - ua) / reach);
                if k > 0.0 {
                    offs[j] += (common - was[r]) * k;
                }
            }
            if let Some((l, _, common)) = shared[w + 1] {
                let k = 1.0 - smooth((ub - us[j]) / reach);
                if k > 0.0 {
                    offs[j] += (common - was[l]) * k;
                }
            }
        }
    }
    for (j, v) in leaves.iter_mut().enumerate() {
        *v = into_plane(was[j] + offs[j], t.s[j].n);
    }
}

/// `(v - lo) / (hi - lo)` on a row: a data point at a parameter inside a span.
#[derive(Clone)]
struct Row {
    /// Parameters along the span, 0 to 1, and what the row is to be there.
    l: Vec<f64>,
    v: Vec<DVec3>,
    start: DVec3,
    end: DVec3,
    /// How it leaves its start and arrives at its end, by the span's
    /// parameter ([`leaving`]): held with them where there is one.
    leaves: (Option<DVec3>, Option<DVec3>),
    /// What holding it means, per point.
    check: Check,
}

/// How a row leaves the end of its span (at parameter 0 if `start`, else 1):
/// the slope there of the cubic through its four points nearest the end, by
/// the span's parameter.
///
/// A row is fitted a stretch at a time, and left to the fit, its slope at a
/// stretch's end is whatever suits the points before it: a row that changes
/// within a leading edge's radius of the end (the way out turning through
/// it) arrived at another slope than its points have. The surface the other
/// side of a guide there, fitted from its own side, arrived at another again,
/// and the two turned far apart along the guide. Each side held to what its own points say, they agree
/// wherever the row itself runs smoothly through.
///
/// Its own points only, never the value the row is given at the end: that is
/// read between the two points either side of the station where the station
/// is none of the row's, and where the row turns a corner there (the
/// derivative across of a round section, at the place a corner of the other
/// section stands opposite) it lies off both sides' points. The slope through
/// it was wrong by a third there, and a plain loft from a rectangle to a
/// circle rippled beside every corner.
fn leaving(l: &[f64], v: &[DVec3], start: bool) -> Option<DVec3> {
    // the points nearest the end, by how far along from it, each after those
    // it follows going away from the end
    let mut near: Vec<(f64, DVec3)> = l
        .iter()
        .zip(v)
        .map(|(x, q)| (if start { *x } else { 1.0 - *x }, *q))
        .filter(|(x, _)| *x >= 0.0)
        .collect();
    if !start {
        near.reverse();
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    // of two points at one place (a corner's, one of each side) the one
    // further on from the end is this stretch's own: the other is the last
    // of the side before, and what it says is that side's
    let mut own: Vec<(f64, DVec3)> = vec![];
    for n in near {
        match own.last_mut() {
            Some(last) if n.0 - last.0 < 1e-12 => *last = n,
            _ => own.push(n),
        }
    }
    let mut near = own;
    near.truncate(4);
    if near.len() < 2 {
        return None;
    }
    // the derivative at 0 of the polynomial through these
    let mut slope = DVec3::ZERO;
    for (i, (xi, q)) in near.iter().enumerate() {
        // the derivative at 0 of the polynomial that is 1 at this point and
        // 0 at the others
        let others = || near.iter().enumerate().filter(move |(j, _)| *j != i);
        let below: f64 = others().map(|(_, (xj, _))| xi - xj).product();
        let above: f64 = others()
            .map(|(k, _)| {
                others()
                    .filter(|(j, _)| *j != k)
                    .map(|(_, (xj, _))| -xj)
                    .product::<f64>()
            })
            .sum();
        slope += *q * (above / below);
    }
    Some(if start { slope } else { -slope })
}

#[derive(Clone)]
enum Check {
    /// A position, within a distance.
    Position(f64),
    /// A derivative across: its normal part small against it, by angle.
    Across(Vec<Option<DVec3>>, f64),
    /// A second derivative across: its normal part within this much.
    Bend(Vec<Option<(DVec3, f64)>>),
    Nothing,
}

fn curve_at(knots: &[f64], p: usize, poles: &[DVec3], t: f64) -> DVec3 {
    let span = find_span(knots, p, t);
    let basis = &ders_basis(knots, p, span, t, 0)[0];
    basis
        .iter()
        .enumerate()
        .map(|(j, b)| poles[span - p + j] * *b)
        .sum()
}

fn clamped_with(p: usize, inner: &[f64]) -> Vec<f64> {
    let mut knots = vec![0.0; p + 1];
    knots.extend_from_slice(inner);
    knots.extend(std::iter::repeat_n(1.0, p + 1));
    knots
}

/// The rows of one stretch on knots refined where one misses, repeated to C1
/// at `seeds` (where a chain's curves hand on), and a closed row's at its seam
/// where `seam` (a chain closes there): the knots inside and each row's
/// control points.
fn fit_rows(
    p: usize,
    rows: &[Row],
    seeds: &[f64],
    periodic: bool,
    seam: bool,
    max_spans: usize,
) -> Result<(Vec<f64>, Vec<Vec<DVec3>>), Error> {
    let mut inner: Vec<f64> = seeds.to_vec();
    inner.sort_by(f64::total_cmp);
    inner.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    // where a chain's curves hand on: tangent at most, their curvature apart
    // (a round meeting flats), which rows held smooth across ring round
    // trying to follow, so the knot there is repeated to C1 and each row
    // follows its edge through the joint. A closed row too: fitted periodic,
    // its knots single, a ring of tangent curves was C2 through every joint
    // and missed by hundredths of a millimetre however many spans it was
    // given
    let joints = inner.clone();
    let expand = |inner: &[f64]| -> Vec<f64> {
        inner
            .iter()
            .flat_map(|k| {
                let at_joint = joints.iter().any(|j| (j - k).abs() < 1e-12);
                std::iter::repeat_n(*k, if at_joint { p - 1 } else { 1 })
            })
            .collect()
    };
    // at the least two spans (one, and a chain's curve bends its one row)
    if inner.is_empty() {
        inner.push(0.5);
    }
    // no span narrower than a couple of points hold: nothing then says what
    // it does
    let fewest = rows.iter().map(|r| r.l.len()).min().unwrap_or(0).max(1);
    let narrowest = 2.5 / fewest as f64;
    let mut good: Option<(Vec<f64>, Vec<Vec<DVec3>>)> = None;
    loop {
        let knots = clamped_with(p, &expand(&inner));
        let n = count(&knots, p);
        let mut poles = Vec::with_capacity(rows.len());
        let mut wide = vec![false; inner.len() + 1];
        for row in rows {
            let tried = if periodic {
                fit_periodic(&expand(&inner), seam, p, &row.l, &row.v)
            } else {
                // each end with how the row leaves it, as its second control
                // point (a clamped curve's end slope is p times the step to
                // it over its first span)
                let mut first = vec![row.start];
                let mut last = vec![row.end];
                if n >= 4 {
                    if let Some(d) = row.leaves.0 {
                        first.push(row.start + d * ((knots[p + 1] - knots[0]) / p as f64));
                    }
                    if let Some(d) = row.leaves.1 {
                        last.insert(0, row.end - d * ((knots[n + p] - knots[n - 1]) / p as f64));
                    }
                }
                fit_curve_held(&knots, p, &row.l, &row.v, &first, &last)
            };
            let fitted = match (tried, &good) {
                (Ok(f), _) => f,
                // refined past what its points say: the last that stood
                (Err(_), Some(g)) => return Ok(g.clone()),
                (Err(e), None) => return Err(e),
            };
            debug_assert_eq!(fitted.len(), n);
            for (j, &t) in row.l.iter().enumerate() {
                let got = curve_at(&knots, p, &fitted, t);
                let off = got - row.v[j];
                let missed = match &row.check {
                    Check::Position(tol) => {
                        // across the curve: along it the parameter gives way
                        let d = crate::bspline::curve_ders(&knots, p, &fitted, t, 1)[1]
                            .normalize_or_zero();
                        (off - d * d.dot(off)).length() > *tol
                    }
                    Check::Across(normals, tol) => normals[j].is_some_and(|n| {
                        let along = got.length();
                        along > 1e-12 && (n.dot(got) / along).abs().asin().to_degrees() > *tol
                    }),
                    Check::Bend(tols) => tols[j].is_some_and(|(n, tol)| n.dot(off).abs() > tol),
                    Check::Nothing => false,
                };
                if missed {
                    let at = inner.partition_point(|k| *k <= t);
                    wide[at] = true;
                }
            }
            poles.push(fitted);
        }
        if !wide.iter().any(|w| *w) || inner.len() + 1 >= max_spans {
            return Ok((expand(&inner), poles));
        }
        good = Some((expand(&inner), poles));
        let bounds: Vec<f64> = std::iter::once(0.0)
            .chain(inner.iter().copied())
            .chain(std::iter::once(1.0))
            .collect();
        let mut more = inner.clone();
        for (k, w) in wide.iter().enumerate() {
            if *w && bounds[k + 1] - bounds[k] > narrowest {
                more.push((bounds[k] + bounds[k + 1]) / 2.0);
            }
        }
        more.sort_by(f64::total_cmp);
        if more.len() == inner.len() {
            if let Some(g) = good {
                return Ok(g);
            }
            return Err(Error::Singular);
        }
        inner = more;
    }
}

/// A closed row, its curve running on through where it starts: fitted as a
/// periodic spline on `inner` (a knot repeated as often as it is there), C1
/// at its seam where `seam` and C2 there else, then written on the clamped
/// knots the rest have, which hold it exactly.
fn fit_periodic(
    inner: &[f64],
    seam: bool,
    p: usize,
    params: &[f64],
    values: &[DVec3],
) -> Result<Vec<DVec3>, Error> {
    // one turn's knots: the seam, as often as it is there, then the rest
    let seam_times = if seam { p.saturating_sub(1).max(1) } else { 1 };
    let turn: Vec<f64> = std::iter::repeat_n(0.0, seam_times)
        .chain(inner.iter().copied())
        .collect();
    let spans = turn.len();
    let at = |i: isize| -> f64 {
        // knot i of the periodic curve: 0 at knot 0, 1 at knot `spans`
        let s = spans as isize;
        let w = i.rem_euclid(s);
        let base = (i - w) / s;
        turn[w as usize] + base as f64
    };
    let ext: Vec<f64> = (-(p as isize)..=(spans + p) as isize).map(at).collect();
    // the last knot at or before t, past every knot repeated there
    let span_of = |t: f64| -> usize {
        let k = turn.partition_point(|x| *x <= t).clamp(1, spans);
        k - 1 + p
    };
    let n = spans.max(p + 1);
    let mut a = vec![0.0; n * n];
    let mut rhs = vec![DVec3::ZERO; n];
    for (&t, &q) in params.iter().zip(values) {
        let span = span_of(t);
        let basis = &ders_basis(&ext, p, span, t, 0)[0];
        for (ja, &na) in basis.iter().enumerate() {
            let ia = (span - p + ja) % n;
            rhs[ia] += q * na;
            for (jb, &nb) in basis.iter().enumerate() {
                let ib = (span - p + jb) % n;
                a[ia * n + ib] += na * nb;
            }
        }
    }
    let trace: f64 = (0..n).map(|i| a[i * n + i]).sum::<f64>() / n as f64;
    for i in 0..n {
        // a whisper between neighbours, for a span that holds no point
        let e = 1e-9 * trace.max(1e-12);
        let j = (i + 1) % n;
        a[i * n + i] += e;
        a[j * n + j] += e;
        a[i * n + j] -= e;
        a[j * n + i] -= e;
    }
    let solved = solve_dense(&mut a.clone(), &rhs, n)?;
    let curve = |t: f64| -> DVec3 {
        let span = span_of(t);
        let basis = &ders_basis(&ext, p, span, t, 0)[0];
        basis
            .iter()
            .enumerate()
            .map(|(j, b)| solved[(span - p + j) % n] * *b)
            .sum()
    };
    // the same curve on clamped knots: the space holds it, a fit finds it
    let knots = clamped_with(p, inner);
    let m = (count(&knots, p) * 6).max(64);
    let ts: Vec<f64> = (0..=m).map(|i| i as f64 / m as f64).collect();
    let ps: Vec<DVec3> = ts.iter().map(|&t| curve(t.min(1.0 - 1e-12))).collect();
    let ends = (ps[0] + ps[m]) / 2.0;
    fit_curve(&knots, p, &ts, &ps, ends, ends)
}

/// `a x = b` by Gaussian elimination with partial pivoting: small systems
/// only, a net's rows.
fn solve_dense(a: &mut [f64], b: &[DVec3], n: usize) -> Result<Vec<DVec3>, Error> {
    let mut x = b.to_vec();
    for c in 0..n {
        let mut pivot = c;
        for r in c + 1..n {
            if a[r * n + c].abs() > a[pivot * n + c].abs() {
                pivot = r;
            }
        }
        if a[pivot * n + c].abs() < 1e-14 {
            return Err(Error::Singular);
        }
        if pivot != c {
            for k in 0..n {
                a.swap(c * n + k, pivot * n + k);
            }
            x.swap(c, pivot);
        }
        for r in c + 1..n {
            let f = a[r * n + c] / a[c * n + c];
            if f == 0.0 {
                continue;
            }
            for k in c..n {
                a[r * n + k] -= f * a[c * n + k];
            }
            let xc = x[c];
            x[r] -= xc * f;
        }
    }
    for c in (0..n).rev() {
        let mut v = x[c];
        for k in c + 1..n {
            v -= x[k] * a[c * n + k];
        }
        x[c] = v / a[c * n + c];
    }
    Ok(x)
}

/// Knots across v, the sections at `vs`, and the matrix taking the rows'
/// sections and end derivatives to the control points across.
struct Across {
    knots: Vec<f64>,
    n: usize,
    matrix: Vec<f64>,
    quintic: bool,
}

fn across(p: usize, vs: &[f64]) -> Across {
    let quintic = p >= 5;
    let inner = &vs[1..vs.len() - 1];
    let knots = clamped_with(p, inner);
    let n = count(&knots, p);
    let mut a = vec![0.0; n * n];
    let mut row = 0;
    let mut set = |v: f64, order: usize, row: &mut usize| {
        let span = find_span(&knots, p, v);
        let basis = ders_basis(&knots, p, span, v, order);
        for (j, b) in basis[order].iter().enumerate() {
            a[*row * n + span - p + j] = *b;
        }
        *row += 1;
    };
    set(vs[0], 0, &mut row);
    set(vs[0], 1, &mut row);
    if quintic {
        set(vs[0], 2, &mut row);
    }
    for v in inner {
        set(*v, 0, &mut row);
    }
    if quintic {
        set(1.0, 2, &mut row);
    }
    set(1.0, 1, &mut row);
    set(1.0, 0, &mut row);
    Across {
        knots: knots.clone(),
        n,
        matrix: a,
        quintic,
    }
}

impl Across {
    /// The control points across v at one place along u.
    fn solve(
        &self,
        sections: &[DVec3],
        d0: DVec3,
        d1: DVec3,
        a0: DVec3,
        a1: DVec3,
    ) -> Result<Vec<DVec3>, Error> {
        let mut rhs = Vec::with_capacity(self.n);
        rhs.push(sections[0]);
        rhs.push(d0);
        if self.quintic {
            rhs.push(a0);
        }
        rhs.extend_from_slice(&sections[1..sections.len() - 1]);
        if self.quintic {
            rhs.push(a1);
        }
        rhs.push(d1);
        rhs.push(sections[sections.len() - 1]);
        solve_dense(&mut self.matrix.clone(), &rhs, self.n)
    }
}

/// Builds the surface through `sections`, in order: their first and last met
/// as their curves' normals and curvature say, every section passed through,
/// and each guide (a curve crossing them all) followed.
pub fn skin(sections: &[Section], guides: &[Guide], opts: &SkinOptions) -> Result<Skin, Error> {
    if sections.len() < 2 {
        return Err(Error::FewSections);
    }
    let mut tracks: Vec<Track> = vec![];
    let mut flipped = vec![false];
    for (k, s) in sections.iter().enumerate() {
        tracks.push(Track::new(s, k)?);
    }
    if tracks.iter().any(|t| t.closed != tracks[0].closed) {
        return Err(Error::SectionsMixed);
    }
    let closed = tracks[0].closed;
    // the first starts at its sharpest corner where it has one: the seam
    if closed
        && let Some(c) = corners_of(&tracks[0])
            .into_iter()
            .max_by(|a, b| a.turn.total_cmp(&b.turn))
    {
        tracks[0] = tracks[0].rooted(c.x);
    }
    for k in 1..tracks.len() {
        let (t, flip) = run_with(&tracks[k - 1], &tracks[k]);
        tracks[k] = t;
        flipped.push(flip);
    }
    let mut stations = stations_of(&tracks);
    let size = tracks.iter().map(|t| t.length).fold(0.0, f64::max);
    let rails = place_guides(guides, &tracks, &mut stations, size)?;
    // what each sample of each section is at along u
    let mut us: Vec<Vec<f64>> = vec![];
    for (q, t) in tracks.iter().enumerate() {
        let table = u_table(&stations, q);
        us.push(t.s.iter().map(|s| lerp_on(&table, s.x)).collect());
    }
    let last = tracks.len() - 1;
    let position = |q: usize, u: f64| -> DVec3 {
        let table = x_table(&stations, q);
        tracks[q].at(lerp_on(&table, u))
    };
    // across: each section at v, by its distance from the one before. Open
    // sections by how far apart their ends are, which is all a skin through
    // the other halves of the same closed sections shares with this one, so
    // the two meet along their ends (by the mean over each
    // section, two lofts through the halves of an outline stood 0.025 mm
    // apart between the sections and did not knit); closed ones, and open
    // ones where some two sections' ends are one place, by the mean
    let mean_gap = |q: usize| {
        (0..=48)
            .map(|i| {
                let u = i as f64 / 48.0;
                position(q, u).distance(position(q - 1, u))
            })
            .sum::<f64>()
            / 49.0
    };
    let end_gap = |q: usize| {
        let at = |u: f64| position(q, u).distance(position(q - 1, u));
        (at(0.0) + at(1.0)) / 2.0
    };
    let by_ends = !closed && (1..tracks.len()).all(|q| end_gap(q) > opts.tolerance);
    let mut vs = vec![0.0];
    for q in 1..tracks.len() {
        let gap = if by_ends { end_gap(q) } else { mean_gap(q) };
        vs.push(vs[q - 1] + gap.max(1e-9));
    }
    let total = vs[last];
    for v in &mut vs {
        *v /= total;
    }
    let p = if tracks[0].order >= 2 || tracks[last].order >= 2 {
        5
    } else {
        3
    };
    // each end's way out
    let mut ends: Vec<End> = vec![];
    for (end, q, other) in [(0usize, 0usize, 1usize), (1, last, last - 1)] {
        let t = &tracks[q];
        let across = |j: usize| position(other, us[q][j]);
        let keep = lean_kept(t, &across);
        let mut leaves: Vec<DVec3> =
            t.s.iter()
                .enumerate()
                .map(|(j, s)| leave(s, across(j), keep[j]))
                .collect();
        shared_at_corners(t, q, &stations, &us[q], &across, &mut leaves);
        // where a guide leaves it, the surface leaves with the guide: turned
        // round it by what the guide asks of the way out at its station, read
        // there (from one sample beside it, a cone guided along a line of its
        // own was turned round it by how far its lines turn between samples)
        if t.order > 0 {
            for st in &stations {
                let Some(g) = st.guide else { continue };
                let dir = rails[g].leaving(end == 0);
                let base: DVec3 = t
                    .weights(st.x[q])
                    .into_iter()
                    .map(|(i, w)| leaves[i] * w)
                    .sum::<DVec3>()
                    .normalize_or_zero();
                let reach = guide_reach(&stations, st, closed);
                let aim = dir - base;
                for (j, v) in leaves.iter_mut().enumerate() {
                    let w = bump(us[q][j], st.u, reach, closed);
                    if w > 0.0 {
                        *v = into_plane(*v + aim * w, t.s[j].n);
                    }
                }
            }
        }
        ends.push(End {
            leave: leaves,
            d: vec![],
            a: vec![],
        });
    }
    // how fast: the section across a circular arc, as long as its turn asks.
    // What a section's samples carry, read at u between them as its place is
    // ([`between`]): from the first sample at or after u, the row given the
    // other way round read the other neighbour
    let read = |q: usize, u: f64, v: &[DVec3]| -> DVec3 {
        let t = &tracks[q];
        t.weights(lerp_on(&x_table(&stations, q), u))
            .into_iter()
            .map(|(i, w)| v[i] * w)
            .sum()
    };
    let spans_v = [vs[1] - vs[0], vs[last] - vs[last - 1]];
    let mut pulls = [None; 2];
    // twice where the rows had to be eased ([`run_on`]): the speed is read
    // from how far the ways out turn, so once they are eased it is read again
    // from them (left at the first reading, it rose and fell along the end
    // as the ways out no longer do, and the row with it)
    for round in 0..2 {
        let mut eased = false;
        for e in 0..2 {
            let (q, other, oe, sign, tension) = if e == 0 {
                (0, 1, 1, 1.0, opts.start_tension)
            } else {
                (last, last - 1, 0, -1.0, opts.end_tension)
            };
            let t = &tracks[q];
            let facing_other = tracks[if oe == 1 { last } else { 0 }].order > 0 && last == 1;
            let mut d = Vec::with_capacity(t.s.len());
            let mut a = Vec::with_capacity(t.s.len());
            // the sample its handle leaves, where a face is beside it
            let shown = (round == 0)
                .then(|| {
                    let off = |j: usize| (us[q][j] - PULLS_AT[e]).abs();
                    (0..t.s.len())
                        .filter(|&j| t.s[j].n.is_some())
                        .min_by(|&a, &b| off(a).total_cmp(&off(b)))
                })
                .flatten();
            for (j, s) in t.s.iter().enumerate() {
                let u = us[q][j];
                let c = position(other, u) - s.p;
                let chord = c.length();
                let out = ends[e].leave[j];
                let turn = if facing_other {
                    let far = read(last * oe, u, &ends[oe].leave);
                    out.angle_between(-far)
                } else {
                    2.0 * out.angle_between(c.normalize_or_zero())
                };
                let turn = if turn.is_finite() { turn } else { 0.0 };
                let quarter = (turn.min(std::f64::consts::PI) / 4.0).cos();
                // across the section, before its tension: an arc's
                let arc = chord / (quarter * quarter);
                if shown == Some(j) && arc > 1e-9 && out != DVec3::ZERO {
                    pulls[e] = Some(Pull {
                        part: s.part,
                        at: s.p,
                        way: out,
                        reach: arc / 3.0,
                    });
                }
                let speed = tension * arc / spans_v[e];
                d.push(out * speed * sign);
            }
            // the row beside the end runs on with it: what a guide asks of
            // the way out at its station stands
            if t.order > 0 {
                let stood: Vec<f64> = stations
                    .iter()
                    .filter(|st| st.guide.is_some())
                    .map(|st| st.x[q])
                    .collect();
                eased |= run_on(t, &mut d, sign * spans_v[e] / p as f64, &stood);
            }
            for (s, dv) in t.s.iter().zip(&d) {
                let bend = match (s.n, s.w) {
                    (Some(n), Some(w)) => n * form(&w, *dv, *dv),
                    _ => DVec3::ZERO,
                };
                a.push(bend);
            }
            ends[e].d = d;
            ends[e].a = a;
        }
        if !eased || round == 1 {
            break;
        }
        for (e, sign) in [(0usize, 1.0), (1, -1.0)] {
            let turned: Vec<DVec3> = ends[e]
                .d
                .iter()
                .zip(&ends[e].leave)
                .map(|(d, was)| {
                    let v = (*d * sign).normalize_or_zero();
                    if v == DVec3::ZERO { *was } else { v }
                })
                .collect();
            ends[e].leave = turned;
        }
    }
    // a section met in contact only: what suits the end across
    for e in 0..2 {
        let (q, oe) = if e == 0 { (0, 1) } else { (last, 0) };
        if tracks[q].order > 0 {
            continue;
        }
        let other = if e == 0 { 1 } else { last - 1 };
        let sign = if e == 0 { 1.0 } else { -1.0 };
        let mut d = Vec::with_capacity(tracks[q].s.len());
        for (j, s) in tracks[q].s.iter().enumerate() {
            let u = us[q][j];
            let c = (position(other, u) - s.p) * sign / spans_v[e];
            let opposite_faced = last == 1 && tracks[last * oe].order > 0;
            d.push(if opposite_faced {
                // a parabola: its two ends' derivatives sum to twice the chord
                let far = read(last * oe, u, &ends[oe].d);
                c * 2.0 - far
            } else {
                c
            });
        }
        ends[e].d = d;
        ends[e].a = vec![DVec3::ZERO; tracks[q].s.len()];
    }
    // stretches between stations: rows fitted, joined with knots of p
    let mut knots_u: Vec<f64> = vec![];
    let mut joined: Vec<Vec<DVec3>> = vec![];
    let row_count = tracks.len() + 4;
    joined.resize(row_count, vec![]);
    let mut breaks: Vec<(f64, usize)> = vec![];
    for w in 0..stations.len() - 1 {
        let (ua, ub) = (stations[w].u, stations[w + 1].u);
        let periodic = closed && stations.len() == 2;
        let local = |u: f64| ((u - ua) / (ub - ua)).clamp(0.0, 1.0);
        let inside = |q: usize, j: usize| us[q][j] >= ua - 1e-12 && us[q][j] <= ub + 1e-12;
        let mut rows: Vec<Row> = vec![];
        // the sections' places
        for (q, t) in tracks.iter().enumerate() {
            let mut r = Row {
                l: vec![],
                v: vec![],
                start: t.at(stations[w].x[q]),
                end: t.at(stations[w + 1].x[q]),
                leaves: (None, None),
                check: Check::Position(opts.tolerance),
            };
            for (j, s) in t.s.iter().enumerate() {
                if inside(q, j) {
                    r.l.push(local(us[q][j]));
                    r.v.push(s.p);
                }
            }
            r.leaves = (leaving(&r.l, &r.v, true), leaving(&r.l, &r.v, false));
            rows.push(r);
        }
        // the ends' derivatives across, first and second
        for (e, q) in [(0usize, 0usize), (1, last)] {
            let t = &tracks[q];
            let pick = |pos: f64, v: &[DVec3]| -> DVec3 {
                // at a station: a corner's two sides agreeing, else read on
                // the curve as its place is (at a guide's, between samples;
                // their mean was a chord's)
                let (l, r) = either_side(t, pos);
                if at_one_place(t, l, r) {
                    (v[l] + v[r]) / 2.0
                } else {
                    t.weights(pos).into_iter().map(|(i, w)| v[i] * w).sum()
                }
            };
            let mut dr = Row {
                l: vec![],
                v: vec![],
                start: pick(stations[w].x[q], &ends[e].d),
                end: pick(stations[w + 1].x[q], &ends[e].d),
                leaves: (None, None),
                check: Check::Nothing,
            };
            let mut normals = vec![];
            let mut ar = Row {
                l: vec![],
                v: vec![],
                start: pick(stations[w].x[q], &ends[e].a),
                end: pick(stations[w + 1].x[q], &ends[e].a),
                leaves: (None, None),
                check: Check::Nothing,
            };
            let mut bends = vec![];
            for (j, s) in t.s.iter().enumerate() {
                if !inside(q, j) {
                    continue;
                }
                let lj = local(us[q][j]);
                dr.l.push(lj);
                dr.v.push(ends[e].d[j]);
                normals.push(s.n);
                ar.l.push(lj);
                ar.v.push(ends[e].a[j]);
                bends.push(s.n.filter(|_| s.w.is_some()).map(|n| {
                    let speed = ends[e].d[j].length_squared();
                    let wanted = ends[e].a[j].dot(n).abs() / speed.max(1e-12);
                    (
                        n,
                        opts.curvature_tolerance * wanted.max(1.0 / size.max(1e-9)) * speed,
                    )
                }));
            }
            dr.check = Check::Across(normals, opts.angle_tolerance);
            ar.check = Check::Bend(bends);
            for r in [&mut dr, &mut ar] {
                r.leaves = (leaving(&r.l, &r.v, true), leaving(&r.l, &r.v, false));
            }
            rows.push(dr);
            rows.push(ar);
        }
        // seeds: where a chain's curves hand on
        let mut seeds: Vec<f64> = vec![];
        for (q, t) in tracks.iter().enumerate() {
            let table = u_table(&stations, q);
            for j in &t.joints {
                let u = lerp_on(&table, *j);
                if u > ua + 1e-6 && u < ub - 1e-6 {
                    seeds.push(local(u));
                }
            }
        }
        // a closed chain of several curves closes at a joint too
        let seam = periodic && tracks.iter().any(Track::closes_at_a_joint);
        let (inner, poles) = fit_rows(p, &rows, &seeds, periodic, seam, opts.max_spans)?;
        // joined on to what came before, with a corner's full multiplicity
        if knots_u.is_empty() {
            knots_u.extend(std::iter::repeat_n(ua, p + 1));
        } else {
            knots_u.extend(std::iter::repeat_n(ua, p));
            breaks.push((ua, joined[0].len() - 1));
        }
        knots_u.extend(inner.iter().map(|k| ua + k * (ub - ua)));
        for (r, ps) in poles.iter().enumerate() {
            let skip = usize::from(!joined[r].is_empty());
            joined[r].extend_from_slice(&ps[skip..]);
        }
    }
    knots_u.extend(std::iter::repeat_n(1.0, p + 1));
    // across v at each place along u
    let plan = across(p, &vs);
    let nu = joined[0].len();
    let k_sections = tracks.len();
    let mut net: Vec<Vec<DVec3>> = (0..nu)
        .map(|i| {
            let places: Vec<DVec3> = joined[..k_sections].iter().map(|r| r[i]).collect();
            let at = |r: usize| joined[k_sections + r][i];
            plan.solve(&places, at(0), at(2), at(1), at(3))
        })
        .collect::<Result<_, _>>()?;
    // guides are held by moving the net across, once the rest stands
    let mut knots_v = plan.knots.clone();
    let mut guide_report: Vec<Option<f64>> = vec![None; guides.len()];
    if !rails.is_empty() {
        let holds = (
            usize::from(tracks[0].order) + 1,
            usize::from(tracks[last].order) + 1,
        );
        guide_report = hold_guides(
            &rails,
            &stations,
            &vs,
            p,
            &knots_u,
            &mut knots_v,
            &mut net,
            holds,
            closed,
            opts,
        )?;
    }
    // between two ends, the inside a thin plate's; a ring (whose seam the
    // plate would crease), a loft through middle sections (which it would
    // leave) and guides (which it would let go) keep the rows' inside
    if opts.even && rails.is_empty() && tracks.len() == 2 && !closed {
        fair_inside(
            &mut net,
            &knots_u,
            &mut knots_v,
            p,
            &tracks,
            &us,
            &breaks,
            total,
            opts.tolerance,
        );
    }
    let nv = knots_v.len() - p - 1;
    // split where every section has a vertex at a corner, and at nothing else
    let mut cuts: Vec<(f64, usize)> = vec![(0.0, 0)];
    for s in stations
        .iter()
        .skip(1)
        .take(stations.len().saturating_sub(2))
    {
        if s.split
            && let Some(b) = breaks.iter().find(|b| (b.0 - s.u).abs() < 1e-12)
        {
            cuts.push(*b);
        }
    }
    cuts.push((1.0, nu - 1));
    let mut patches = vec![];
    let total_poles = nu * nv;
    for c in cuts.windows(2) {
        let ((ua, ia), (ub, ib)) = (c[0], c[1]);
        let nu_here = ib - ia + 1;
        let mut poles = Vec::with_capacity(nu_here * nv);
        for row in net.iter().take(ib + 1).skip(ia) {
            poles.extend_from_slice(row);
        }
        // its stretch of the knots, on [0, 1]
        let mut ku: Vec<f64> = vec![0.0; p + 1];
        let lo = knots_u.partition_point(|k| *k <= ua + 1e-12);
        let hi = knots_u.partition_point(|k| *k < ub - 1e-12);
        ku.extend(knots_u[lo..hi].iter().map(|k| (k - ua) / (ub - ua)));
        ku.extend(std::iter::repeat_n(1.0, p + 1));
        let surface = Surface {
            degree: p,
            knots_u: ku,
            knots_v: knots_v.clone(),
            nu: nu_here,
            nv,
            poles,
        };
        let runs = |q: usize, section: usize, v: f64| -> Vec<Run> {
            let t = &tracks[q];
            let mut out: Vec<Run> = vec![];
            for (j, s) in t.s.iter().enumerate() {
                let u = us[q][j];
                if u < ua - 1e-12 || u > ub + 1e-12 {
                    continue;
                }
                // where the surface comes nearest it, along this edge
                let u0 = ((u - ua) / (ub - ua)).clamp(0.0, 1.0);
                let lu = nearest_along(&surface, u0, v, s.p);
                // a closed curve the chain starts elsewhere on starts again
                // at its own seam, where the chain stands still: a curve on
                // the surface wants its parameter rising, so that is two
                // stretches of it (`Track::rooted`)
                let seam = j > 0 && {
                    let before = &t.s[j - 1];
                    before.part == s.part
                        && (s.x - before.x).abs() <= 1e-9 * t.length
                        && (s.t - before.t).abs() > 1e-12
                };
                let open_new = seam || out.last().is_none_or(|r| r.part != s.part);
                if open_new {
                    out.push(Run {
                        section,
                        part: s.part,
                        t: vec![],
                        u: vec![],
                    });
                }
                if let Some(r) = out.last_mut() {
                    // a corner's point is in both stretches; a repeated
                    // parameter is no use to a curve on the surface
                    if r.t.last().is_none_or(|x| (x - s.t).abs() > 1e-12) {
                        r.t.push(s.t);
                        r.u.push(lu);
                    }
                }
            }
            out.retain(|r| r.t.len() >= 2);
            out
        };
        let first = runs(0, 0, 0.0);
        let last_runs = runs(last, last, 1.0);
        patches.push(Patch {
            surface,
            first,
            last: last_runs,
            closed: closed && cuts.len() == 2,
        });
    }
    // how close it came
    let mut sections_report: Vec<Vec<SideReport>> = vec![vec![]; tracks.len()];
    for (q, v) in [(0usize, 0.0f64), (last, 1.0)] {
        let t = &tracks[q];
        let parts = sections[q].parts.len();
        let mut reports = vec![
            SideReport {
                gap: 0.0,
                angle: None,
                curvature: None,
            };
            parts
        ];
        // the patch a sample's own stretch lies on: at a corner its neighbour
        // along its curve says which side it is
        let patch_at = |u_on: f64, u: f64| -> (&Patch, f64) {
            for (c, patch) in cuts.windows(2).zip(&patches) {
                if u_on <= c[1].0 + 1e-12 {
                    return (patch, ((u - c[0].0) / (c[1].0 - c[0].0)).clamp(0.0, 1.0));
                }
            }
            let last = patches.len() - 1;
            (&patches[last], 1.0)
        };
        for (j, s) in t.s.iter().enumerate() {
            let beside = if j + 1 < t.s.len() && t.s[j + 1].part == s.part {
                j + 1
            } else {
                j.saturating_sub(1)
            };
            let (patch, u0) = patch_at((us[q][j] + us[q][beside]) / 2.0, us[q][j]);
            let lu = nearest_along(&patch.surface, u0, v, s.p);
            let sec = patch.surface.second(lu, v);
            let r = &mut reports[s.part];
            r.gap = r.gap.max(sec[0].distance(s.p));
            if let Some(n) = s.n {
                let mine = sec[1].cross(sec[2]).normalize_or_zero();
                if mine != DVec3::ZERO {
                    let a = mine.angle_between(n).to_degrees();
                    let a = a.min(180.0 - a);
                    r.angle = Some(r.angle.unwrap_or(0.0).max(a));
                    if let Some(w) = s.w {
                        let d = sec[2].normalize_or_zero();
                        let d = (d - n * n.dot(d)).normalize_or_zero();
                        let off = (normal_curvature(&sec, n, d) - form(&w, d, d)).abs();
                        r.curvature = Some(r.curvature.unwrap_or(0.0).max(off));
                    }
                }
            }
        }
        sections_report[q] = reports;
    }
    Ok(Skin {
        patches,
        closed,
        report: SkinReport {
            pulls,
            poles: total_poles,
            sections: sections_report,
            flipped,
            guides: guide_report,
            sides: (0..guides.len())
                .map(|g| {
                    let u = stations.iter().find(|st| st.guide == Some(g))?.u;
                    match () {
                        _ if closed => None,
                        _ if u <= 1e-9 => Some(false),
                        _ if u >= 1.0 - 1e-9 => Some(true),
                        _ => None,
                    }
                })
                .collect(),
        },
    })
}

/// Spans across a join once its inside is faired ([`fair_inside`]): on fewer
/// the plate has too little room between the rows its ends hold, and the
/// ripples stay; on more it is no fairer.
const FAIR_SPANS: usize = 6;
/// Rows beside each end that stay when the inside is faired: as many as
/// curvature needs, at every end, the free ends along the join too.
const HELD_ROWS: usize = 2;
/// Over what share of a join's length the frame [`fair_inside`] works in is
/// evened ([`join_frames`]): enough that it turns as the join does overall,
/// not with each change of the edges' curvature, which a bulge carried round
/// a tight nose turns into a crease; little enough that a short join
/// turning half round keeps a bulge that turns with it.
const FRAME_REACH: f64 = 0.1;

/// The worst a join's ends are met at their samples: how far its edges stray,
/// how far it turns from the faces beside, degrees, and how far its bend
/// across strays from theirs, 1/mm.
fn ends_met(surface: &Surface, tracks: &[Track], us: &[Vec<f64>]) -> (f64, f64, f64) {
    let last = tracks.len() - 1;
    let (mut gap, mut angle, mut bend) = (0.0f64, 0.0f64, 0.0f64);
    for (q, v) in [(0usize, 0.0f64), (last, 1.0)] {
        for (j, s) in tracks[q].s.iter().enumerate() {
            let lu = nearest_along(surface, us[q][j], v, s.p);
            let sec = surface.second(lu, v);
            gap = gap.max(sec[0].distance(s.p));
            let Some(n) = s.n else { continue };
            let mine = sec[1].cross(sec[2]).normalize_or_zero();
            if mine == DVec3::ZERO {
                continue;
            }
            let a = mine.angle_between(n).to_degrees();
            angle = angle.max(a.min(180.0 - a));
            if let Some(w) = s.w {
                let d = sec[2].normalize_or_zero();
                let d = (d - n * n.dot(d)).normalize_or_zero();
                bend = bend.max((normal_curvature(&sec, n, d) - form(&w, d, d)).abs());
            }
        }
    }
    (gap, angle, bend)
}

/// The inside of a join between two ends where a thin plate bends least. The rows across are set from the ends alone (each
/// end's place, the way it leaves and its bend) on one span across, and each
/// row is fitted along u to its samples: where the ends turn or bend fast
/// (round a fairing's nose) the rows ripple from knot to knot and nothing
/// evens the inside, so zebra stripes waver there, where they should not. Here
/// the net gets [`FAIR_SPANS`] spans across (the same surface, knots put in),
/// the rows at each end stay (the edge and the [`HELD_ROWS`] beside it: its
/// place, how it leaves and its bend across, as made), and every other
/// control point goes where the plate's energy is least, one linear
/// solve. The columns at the join's own ends and at corners stay. Harmonic
/// fairing (as a fill's) was tried first and never settled here, leaving a
/// twist where the strip leaves a leading edge's round. Kept only where the
/// ends come out no worse.
///
/// The plate fairs what the construction adds to the straight join between
/// the two edges, never the surface itself: its energy counts
/// the bend along u too, so on the surface it flattened the sections' own
/// bend, and a long strip between two half circles sank to near their chord
/// in the middle. And what is added is read in a frame per column that turns
/// with the join ([`join_frames`]): in the model's axes a bulge that follows
/// round sections round (tangent ends flaring out) bends along u as much as
/// the sections do, and the plate pulled it in to a waist. What is left for
/// the plate is how the added part changes along the join, which is where the
/// ripple of the rows is. Where the construction adds nothing worth a
/// tolerance (both ends in contact: it is the straight join) the inside
/// stays as built, on one span across.
#[allow(clippy::too_many_arguments)]
fn fair_inside(
    net: &mut Vec<Vec<DVec3>>,
    knots_u: &[f64],
    knots_v: &mut Vec<f64>,
    p: usize,
    tracks: &[Track],
    us: &[Vec<f64>],
    breaks: &[(f64, usize)],
    width: f64,
    tolerance: f64,
) {
    let nu = net.len();
    // more spans across, the surface as it was
    let mut kv = knots_v.clone();
    let mut columns: Vec<Vec<DVec3>> = net.clone();
    for k in 1..FAIR_SPANS {
        let t = k as f64 / FAIR_SPANS as f64;
        if kv.iter().any(|x| (x - t).abs() < 1e-9) {
            continue;
        }
        for col in columns.iter_mut() {
            *col = inserted(&kv, p, col, t);
        }
        let at = kv.partition_point(|x| *x <= t);
        kv.insert(at, t);
    }
    let nv = kv.len() - p - 1;
    // each end's place, the way it leaves and its bend across, as made: what
    // meets it as asked, and in contact or tangency what the construction
    // chose there (its tension, its arc), which the plate would remake
    let (lo, hi) = (HELD_ROWS, HELD_ROWS);
    if lo + hi + 2 >= nv {
        return;
    }
    let mut poles: Vec<DVec3> = columns.iter().flatten().copied().collect();
    let before = Surface {
        degree: p,
        knots_u: knots_u.to_vec(),
        knots_v: kv.clone(),
        nu,
        nv,
        poles: poles.clone(),
    };
    let greville = |knots: &[f64], n: usize| -> Vec<f64> {
        (0..n)
            .map(|j| knots[j + 1..=j + p].iter().sum::<f64>() / p as f64)
            .collect()
    };
    let (along, across) = (greville(knots_u, nu), greville(&kv, nv));
    // the straight join between the edges, exactly: each column's poles on
    // the line between its two edge poles, at the v knots' Greville abscissae
    let straight: Vec<DVec3> = columns
        .iter()
        .flat_map(|col| {
            let (a, b) = (col[0], col[nv - 1]);
            across.iter().map(move |g| a.lerp(b, *g))
        })
        .collect();
    // what the construction adds to it, in its column's frame: the only
    // thing the plate fairs (the model's axes where the join gives no frame).
    // Across, its poles, which a construction's cubic across is exactly; along,
    // each row of them read as a curve at the columns' Greville abscissae, not
    // at its poles: a curved row's poles sit off it by more
    // inside than at its ends, so a bulge the same all along read smaller at
    // the ends, the plate took that for a bend and moved the columns beside a
    // free end, and two strips ending where they meet turned up to 14 degrees
    // apart across it
    let frames = join_frames(&columns, knots_u, &kv, p, tolerance)
        .unwrap_or_else(|| vec![[DVec3::X, DVec3::Y, DVec3::Z]; nu]);
    let mut added = vec![DVec3::ZERO; nu * nv];
    for j in 0..nv {
        let row: Vec<DVec3> = (0..nu)
            .map(|i| poles[i * nv + j] - straight[i * nv + j])
            .collect();
        for (i, u) in along.iter().enumerate() {
            let (f, d) = (&frames[i], curve_ders(knots_u, p, &row, *u, 0)[0]);
            added[i * nv + j] = DVec3::new(d.dot(f[0]), d.dot(f[1]), d.dot(f[2]));
        }
    }
    if added.iter().all(|d| d.length() <= tolerance) {
        return;
    }
    let held: Vec<usize> = breaks.iter().map(|b| b.1).collect();
    // the column at each free end along the join and the two beside it stay:
    // the end as built, the way the strip leaves it and its bend there, so a
    // strip cut in two meets itself across the cut, each half's end its
    // construction's, which is local to it (moved, two
    // strips ending where they met turned up to 14 degrees apart). A join of
    // six columns or fewer is left as built
    let moving = |i: usize, j: usize| {
        j > lo && j + 1 + hi < nv && i > HELD_ROWS && i + 1 + HELD_ROWS < nu && !held.contains(&i)
    };
    let mut index: Vec<Option<usize>> = vec![None; nu * nv];
    let mut n = 0;
    for i in 0..nu {
        for j in 0..nv {
            if moving(i, j) {
                index[i * nv + j] = Some(n);
                n += 1;
            }
        }
    }
    if n == 0 {
        return;
    }
    // numbered column by column, so a point meets only those within the
    // degree along u: the band is that many columns wide
    let length = tracks.iter().map(|t| t.length).sum::<f64>() / tracks.len() as f64;
    let plate = crate::energy::Plate::new(knots_u, &kv, p, length, width);
    let mut a = crate::band::Band::new(n, (p + 1) * nv);
    let mut rhs = vec![vec![0.0; n]; 3];
    for i in 0..nu {
        for j in 0..nv {
            let Some(r) = index[i * nv + j] else { continue };
            for k in i.saturating_sub(p)..=(i + p).min(nu - 1) {
                for l in j.saturating_sub(p)..=(j + p).min(nv - 1) {
                    let e = plate.entry(i, j, k, l);
                    match index[k * nv + l] {
                        Some(c) if c <= r => a.add(r, c, e),
                        Some(_) => {}
                        None => {
                            let q = added[k * nv + l];
                            rhs[0][r] -= e * q.x;
                            rhs[1][r] -= e * q.y;
                            rhs[2][r] -= e * q.z;
                        }
                    }
                }
            }
        }
    }
    let Ok(x) = a.solve_each(&rhs) else { return };
    // each pole moved by what the plate changed of the construction there
    for (k, at) in index.iter().enumerate() {
        if let Some(r) = *at {
            let (f, d) = (&frames[k / nv], added[k]);
            poles[k] += f[0] * (x[0][r] - d.x) + f[1] * (x[1][r] - d.y) + f[2] * (x[2][r] - d.z);
        }
    }
    let after = Surface {
        poles,
        ..before.clone()
    };
    // the rows that meet the ends stayed, so they are met as before; this
    // only guards what is numerical
    let (was, now) = (ends_met(&before, tracks, us), ends_met(&after, tracks, us));
    let close = |a: f64, b: f64| a <= b * 1.01 + 1e-12;
    if close(now.0, was.0) && close(now.1, was.1) && close(now.2, was.2) {
        *knots_v = kv;
        *net = (0..nu)
            .map(|i| after.poles[i * nv..(i + 1) * nv].to_vec())
            .collect();
    }
}

/// A frame for each column of a join's net (`columns`, on `knots_u` and
/// `knots_v`) that turns with the join: along it, across to the other edge
/// and square to both. Each is read from both edges at the
/// column's Greville abscissa and evened along the join over [`FRAME_REACH`]
/// of its length, by a line through its neighbours weighted by how near
/// they lie, so a frame turning steadily stays as it is up to the join's
/// ends. A column whose edges meet (within `tolerance`: a wedge's tip) has
/// no way across and gives the fit none, its own read from its neighbours:
/// normalised, the rounding between two equal points would point wherever
/// the model's axes put it. `None` where some column
/// gives none (its edges running along the chord between them).
fn join_frames(
    columns: &[Vec<DVec3>],
    knots_u: &[f64],
    knots_v: &[f64],
    p: usize,
    tolerance: f64,
) -> Option<Vec<[DVec3; 3]>> {
    let (nu, nv) = (columns.len(), columns.first()?.len());
    let net = Surface {
        degree: p,
        knots_u: knots_u.to_vec(),
        knots_v: knots_v.to_vec(),
        nu,
        nv,
        poles: columns.iter().flatten().copied().collect(),
    };
    // along (each edge's way on, alike whatever its speed), across (none
    // where the edges meet), and where the column's middle is, for how far
    // apart they lie
    let raw: Vec<(DVec3, Option<DVec3>, DVec3)> = (0..nu)
        .map(|i| {
            let u = knots_u[i + 1..=i + p].iter().sum::<f64>() / p as f64;
            let (a, b) = (net.second(u, 0.0), net.second(u, 1.0));
            let along = a[1].normalize_or_zero() + b[1].normalize_or_zero();
            let across = b[0] - a[0];
            (
                along,
                (across.length() > tolerance).then(|| across.normalize()),
                a[0].midpoint(b[0]),
            )
        })
        .collect();
    let mut at = vec![0.0; nu];
    for i in 1..nu {
        at[i] = at[i - 1] + raw[i].2.distance(raw[i - 1].2);
    }
    let reach = FRAME_REACH * at[nu - 1];
    if reach <= 1e-12 {
        return None;
    }
    // a line through the values within reach weighted by how near they lie,
    // its value at the column (their weighted sum where they lie all on one
    // point: only its way counts)
    struct Fit {
        s: [f64; 3],
        v: [DVec3; 2],
    }
    impl Fit {
        fn add(&mut self, w: f64, d: f64, x: DVec3) {
            self.s = [self.s[0] + w, self.s[1] + w * d, self.s[2] + w * d * d];
            self.v = [self.v[0] + x * w, self.v[1] + x * (w * d)];
        }
        fn at(&self) -> DVec3 {
            let [s0, s1, s2] = self.s;
            let det = s0 * s2 - s1 * s1;
            if det > 1e-12 * s0 * s0 {
                (self.v[0] * s2 - self.v[1] * s1) / det
            } else {
                self.v[0]
            }
        }
    }
    (0..nu)
        .map(|i| {
            let empty = || Fit {
                s: [0.0; 3],
                v: [DVec3::ZERO; 2],
            };
            let (mut along, mut across) = (empty(), empty());
            for (k, (a, c, _)) in raw.iter().enumerate() {
                let d = (at[k] - at[i]) / reach;
                if d.abs() > 3.0 {
                    continue;
                }
                let w = (-0.5 * d * d).exp();
                along.add(w, d, *a);
                if let Some(c) = c {
                    across.add(w, d, *c);
                }
            }
            let (along, across) = (along.at(), across.at().normalize_or_zero());
            let e1 = (along - across * along.dot(across)).normalize_or_zero();
            let e3 = e1.cross(across).normalize_or_zero();
            (across != DVec3::ZERO && e1 != DVec3::ZERO && e3 != DVec3::ZERO)
                .then_some([e1, across, e3])
        })
        .collect()
}

/// Where along the edge at `v` the surface comes nearest `q`, from `u`.
fn nearest_along(s: &Surface, u: f64, v: f64, q: DVec3) -> f64 {
    let mut t = u;
    for _ in 0..6 {
        let d = s.second(t, v);
        let r = d[0] - q;
        let f = d[1].dot(r);
        let df = d[3].dot(r) + d[1].length_squared();
        if df <= 0.0 {
            break;
        }
        let next = (t - f / df).clamp(0.0, 1.0);
        if (next - t).abs() < 1e-13 {
            t = next;
            break;
        }
        t = next;
    }
    t
}

/// How far along u a guide's station draws the surface round it: to the next
/// guide, half the way round at most.
fn guide_reach(stations: &[Station], st: &Station, closed: bool) -> f64 {
    let mut reach: f64 = 0.5;
    for other in stations {
        if other.guide.is_some() && !std::ptr::eq(other, st) {
            let d = (other.u - st.u).abs();
            let d = if closed { d.min(1.0 - d) } else { d };
            if d > 1e-9 {
                reach = reach.min(d);
            }
        }
    }
    reach
}

/// 1 at `at`, 0 from `reach` away, smoothly, flat at both.
fn bump(u: f64, at: f64, reach: f64, closed: bool) -> f64 {
    let d = (u - at).abs();
    let d = if closed { d.min(1.0 - d) } else { d };
    1.0 - smooth(d / reach)
}

/// `poles` (at `knots`, degree `p`) with `t` inserted (Boehm's).
fn inserted(knots: &[f64], p: usize, poles: &[DVec3], t: f64) -> Vec<DVec3> {
    let k = find_span(knots, p, t);
    let mut out = Vec::with_capacity(poles.len() + 1);
    for i in 0..=poles.len() {
        if i + p <= k {
            out.push(poles[i]);
        } else if i > k {
            out.push(poles[i - 1]);
        } else {
            let a = (t - knots[i]) / (knots[i + p] - knots[i]);
            out.push(poles[i - 1] * (1.0 - a) + poles[i] * a);
        }
    }
    out
}

/// The row of poles nearest a guide: on `knots`, its first `holds.0` and last
/// `holds.1` poles left as `row` has them (the end's place and how it leaves).
/// A pole no point of the guide bears on stays where `row` has it: the
/// least squares are evened towards `row`, not towards nothing, which put
/// such poles at the origin and refined the knots after them round after
/// round.
fn fit_guide(
    knots: &[f64],
    p: usize,
    row: &[DVec3],
    holds: (usize, usize),
    vs: &[f64],
    target: &[(f64, DVec3)],
) -> Result<Vec<DVec3>, Error> {
    let n = row.len();
    let free = n.saturating_sub(holds.0 + holds.1);
    if free == 0 {
        return Ok(row.to_vec());
    }
    let mut a = vec![0.0; free * free];
    let mut b = vec![DVec3::ZERO; free];
    let weight_of = |v: f64| {
        // it holds to the sections it crosses
        if vs.iter().any(|x| (x - v).abs() < 1e-9) {
            1e3
        } else {
            1.0
        }
    };
    for &(v, q) in target {
        let span = find_span(knots, p, v);
        let basis = &ders_basis(knots, p, span, v, 0)[0];
        let w = weight_of(v);
        let mut rest = q;
        for (j, nb) in basis.iter().enumerate() {
            let i = span - p + j;
            if i < holds.0 || i >= n - holds.1 {
                rest -= row[i] * *nb;
            }
        }
        for (ja, na) in basis.iter().enumerate() {
            let ia = span - p + ja;
            if ia < holds.0 || ia >= n - holds.1 {
                continue;
            }
            b[ia - holds.0] += rest * (*na * w);
            for (jb, nb) in basis.iter().enumerate() {
                let ib = span - p + jb;
                if ib < holds.0 || ib >= n - holds.1 {
                    continue;
                }
                a[(ia - holds.0) * free + ib - holds.0] += na * nb * w;
            }
        }
    }
    let trace = (0..free).map(|i| a[i * free + i]).sum::<f64>() / free as f64;
    let even = 1e-9 * trace.max(1e-12);
    for i in 0..free {
        a[i * free + i] += even;
        b[i] += row[holds.0 + i] * even;
    }
    let solved = solve_dense(&mut a, &b, free)?;
    let mut out = row.to_vec();
    out[holds.0..n - holds.1].copy_from_slice(&solved);
    Ok(out)
}

/// Where along a curve (at `knots`, degree `p`) is nearest `q`, kept inside
/// `within` short of its ends (a section's place is not slid onto): from `v`
/// where no sample of the curve is nearer `q` than the curve is there, else
/// from the nearest sample, and never leaving the stretch between the samples
/// either side. (By Newton's steps from `v` alone, a guide paced unlike the
/// row it lies along had its points run to the row's ends and stay there: the
/// row was then fitted at the guide's pace, and the rows round it carried
/// along the surface by that.)
fn foot(knots: &[f64], p: usize, poles: &[DVec3], v: f64, q: DVec3, within: (f64, f64)) -> f64 {
    const SAMPLES: usize = 32;
    let margin = (within.1 - within.0) * 1e-6;
    let (lo, hi) = (within.0 + margin, within.1 - margin);
    if hi <= lo {
        return v.clamp(lo.min(hi), lo.max(hi));
    }
    let away = |x: f64| crate::bspline::curve_ders(knots, p, poles, x, 0)[0].distance_squared(q);
    let step = (hi - lo) / SAMPLES as f64;
    let mut v = v.clamp(lo, hi);
    let mut least = away(v);
    for k in 0..=SAMPLES {
        let x = lo + step * k as f64;
        let d = away(x);
        if d < least {
            (v, least) = (x, d);
        }
    }
    // the nearest place between the samples either side: Newton's step where
    // it stays between them, else half way to the side the curve nears on
    let (mut a, mut b) = ((v - step).max(lo), (v + step).min(hi));
    for _ in 0..60 {
        let d = crate::bspline::curve_ders(knots, p, poles, v, 2);
        let off = d[0] - q;
        let nearing = off.dot(d[1]);
        if nearing > 0.0 {
            b = v;
        } else {
            a = v;
        }
        let slope = d[1].dot(d[1]) + off.dot(d[2]);
        let newton = if slope > 1e-18 {
            v - nearing / slope
        } else {
            f64::NAN
        };
        let next = if newton > a && newton < b {
            newton
        } else {
            0.5 * (a + b)
        };
        let done = (next - v).abs() < 1e-12;
        v = next;
        if done {
            break;
        }
    }
    v
}

/// How far a curve (at `knots`, degree `p`) comes from a guide's points at
/// its farthest, each measured from where along the curve is nearest it.
fn off_guide(knots: &[f64], p: usize, poles: &[DVec3], target: &[(f64, DVec3)], vs: &[f64]) -> f64 {
    let whole = (vs[0], vs[vs.len() - 1]);
    target
        .iter()
        .map(|&(v, q)| {
            let at = foot(knots, p, poles, v, q, whole);
            crate::bspline::curve_ders(knots, p, poles, at, 0)[0].distance(q)
        })
        .fold(0.0, f64::max)
}

/// The sharpest turn of a curve's tangent between neighbouring samples of
/// 400, degrees: a curve that doubles back on itself turns half round.
fn sharpest_turn(knots: &[f64], p: usize, poles: &[DVec3]) -> f64 {
    let (a, b) = (knots[p], knots[knots.len() - p - 1]);
    let mut last: Option<DVec3> = None;
    let mut worst: f64 = 0.0;
    for i in 0..=400 {
        let v = a + (b - a) * i as f64 / 400.0;
        let t = crate::bspline::curve_ders(knots, p, poles, v, 1)[1];
        if let Some(l) = last {
            worst = worst.max(l.angle_between(t).to_degrees());
        }
        last = Some(t);
    }
    worst
}

/// Moves the net across so each guide lies on it: the row at its station
/// fitted to it, knots across refined for all where one misses, and the rows
/// round it carried along, less and less to the next guide (the sections, and
/// how the surface leaves its ends, stay as they are). How near it came to
/// each, mm.
///
/// Where along v each point of the guide is met is the guide's own pace at
/// first, and slid as the fit goes to where the curve fitted passes it,
/// carried from round to round: the first rounds' curves, too stiff to reach
/// the guide, give each point the place that suits the surface, and the finer
/// ones meet it there. Held to the guide's pace, a curve whose ends leave
/// slower or faster than the guide met every point and doubled back between
/// them. Where a guide cannot be met (it reaches an end at
/// another angle than the end's leave) sliding chases it into a fold and the
/// guide's pace misses it gently: the fit that does not fold is kept, else
/// the nearer. Where it crosses a section a point stays.
///
/// A guide along an end of an open skin keeps its own pace unless that folds:
/// the skin past it is another's, and the guide is all the two share. At its
/// pace both fit it as one curve; slid along each one's own row they met it
/// at its points and differed between them, and stood half a degree apart
/// along it.
#[allow(clippy::too_many_arguments)]
fn hold_guides(
    rails: &[Rail],
    stations: &[Station],
    vs: &[f64],
    p: usize,
    knots_u: &[f64],
    knots_v: &mut Vec<f64>,
    net: &mut [Vec<DVec3>],
    holds: (usize, usize),
    closed: bool,
    opts: &SkinOptions,
) -> Result<Vec<Option<f64>>, Error> {
    let nu = net.len();
    let row_of = |u: f64| -> usize {
        // the row its station's knots hold exactly
        let mut best = 0;
        let mut d = f64::INFINITY;
        for i in 0..nu {
            let g = crate::bspline::greville(knots_u, p, i);
            if (g - u).abs() < d {
                d = (g - u).abs();
                best = i;
            }
        }
        best
    };
    // what each guide asks along v
    type Target<'a> = (usize, &'a Station, Vec<(f64, DVec3)>);
    let mut targets: Vec<Target<'_>> = stations
        .iter()
        .filter_map(|st| {
            let g = st.guide?;
            let r = &rails[g];
            let mut out = vec![];
            for k in 0..vs.len() - 1 {
                let steps = 32;
                for i in 0..=steps {
                    if i == steps && k + 2 < vs.len() {
                        continue;
                    }
                    let f = i as f64 / steps as f64;
                    let v = vs[k] + (vs[k + 1] - vs[k]) * f;
                    let s = r.s[k] + (r.s[k + 1] - r.s[k]) * f;
                    out.push((v, r.at(s)));
                }
            }
            Some((g, st, out))
        })
        .collect();
    // each guide at its own pace along v, and slid to where the fit meets it:
    // from the first, where the row as it stands comes nearest each of its
    // points, so a guide the row already runs along asks it no move (at the
    // guide's pace, a row of a tangent join, which runs along a cone's line
    // at the join's own speed, was fitted as the line at another, and the
    // rows round it carried by that)
    let mut paced: Vec<Vec<(f64, DVec3)>> = vec![vec![]; rails.len()];
    for (g, _, target) in &targets {
        paced[*g] = target.clone();
    }
    let mut slid = paced.clone();
    for (g, st, _) in &targets {
        let row = &net[row_of(st.u)];
        for (v, q) in slid[*g].iter_mut() {
            if vs.iter().any(|x| (x - *v).abs() < 1e-9) {
                continue;
            }
            let k = vs.partition_point(|x| *x <= *v).clamp(1, vs.len() - 1);
            *v = foot(knots_v, p, row, *v, *q, (vs[k - 1], vs[k]));
        }
    }
    let mut rows: Vec<Vec<DVec3>> = vec![];
    let mut report = vec![None; rails.len()];
    // refine across v until every guide is met, or there is nothing more to
    // do; the last round refines nothing, so the rows fitted are the net's
    // (refined after them, they were carried on to poles not theirs)
    const ROUNDS: usize = 7;
    const SLIDES: usize = 8;
    // a curve's tangent turning this far between neighbouring samples has
    // doubled back on itself, degrees
    const FOLD: f64 = 45.0;
    for round in 0..ROUNDS {
        rows.clear();
        let mut wide: Vec<f64> = vec![];
        let mut worst = vec![0.0f64; rails.len()];
        for (g, st, target) in targets.iter_mut() {
            let i = row_of(st.u);
            let paced_row = fit_guide(knots_v, p, &net[i], holds, vs, &paced[*g])?;
            let mut row = fit_guide(knots_v, p, &net[i], holds, vs, &slid[*g])?;
            for _ in 0..SLIDES {
                let mut moved: f64 = 0.0;
                for (v, q) in slid[*g].iter_mut() {
                    if vs.iter().any(|x| (x - *v).abs() < 1e-9) {
                        continue;
                    }
                    let k = vs.partition_point(|x| *x <= *v).clamp(1, vs.len() - 1);
                    let f = foot(knots_v, p, &row, *v, *q, (vs[k - 1], vs[k]));
                    moved = moved.max((f - *v).abs());
                    *v = f;
                }
                row = fit_guide(knots_v, p, &net[i], holds, vs, &slid[*g])?;
                if moved < 1e-9 {
                    break;
                }
            }
            let judge = |r: &[DVec3], t: &[(f64, DVec3)]| {
                (
                    sharpest_turn(knots_v, p, r) > FOLD,
                    off_guide(knots_v, p, r, t, vs),
                )
            };
            let ((slid_folds, slid_off), (paced_folds, paced_off)) =
                (judge(&row, &slid[*g]), judge(&paced_row, &paced[*g]));
            // a guide along an end of the skin is another skin's end too, and
            // all the two share is the guide: at its own pace both fit it as
            // one curve, slid along each one's own row they differ between
            // its points
            let along_an_end = !closed && (st.u <= 1e-9 || st.u >= 1.0 - 1e-9);
            let take_slid = match (slid_folds, paced_folds) {
                (false, true) => true,
                (true, false) => false,
                _ => !along_an_end && slid_off < paced_off,
            };
            if take_slid {
                target.clone_from(&slid[*g]);
            } else {
                target.clone_from(&paced[*g]);
                row = paced_row;
            }
            for &(v, q) in target.iter() {
                let d = crate::bspline::curve_ders(knots_v, p, &row, v, 1);
                let t = d[1].normalize_or_zero();
                let off = d[0] - q;
                let miss = (off - t * t.dot(off)).length();
                worst[*g] = worst[*g].max(miss);
                if miss > opts.tolerance * 10.0 {
                    wide.push(v);
                }
            }
            rows.push(row);
        }
        for (g, w) in worst.iter().enumerate() {
            report[g] = Some(*w);
        }
        if wide.is_empty() || round + 1 == ROUNDS {
            break;
        }
        // midpoints of the spans missed
        let mut more = vec![];
        for w in wide {
            let k = find_span(knots_v, p, w);
            let (a, b) = (knots_v[k], knots_v[k + 1]);
            if b - a > 1e-3 {
                let m = (a + b) / 2.0;
                if !more.iter().any(|x: &f64| (*x - m).abs() < 1e-9) {
                    more.push(m);
                }
            }
        }
        if more.is_empty() || knots_v.len() > 2 * p + 80 {
            break;
        }
        more.sort_by(f64::total_cmp);
        for m in more {
            for row in net.iter_mut() {
                *row = inserted(knots_v, p, row, m);
            }
            let at = knots_v.partition_point(|k| *k <= m);
            knots_v.insert(at, m);
        }
    }
    // the rows round each guide carried with it
    for ((_, st, _), row) in targets.iter().zip(&rows) {
        let i0 = row_of(st.u);
        let delta: Vec<DVec3> = row.iter().zip(&net[i0]).map(|(a, b)| *a - *b).collect();
        let reach = guide_reach(stations, st, closed);
        for (i, r) in net.iter_mut().enumerate() {
            let w = bump(crate::bspline::greville(knots_u, p, i), st.u, reach, closed);
            if w > 0.0 {
                for (pole, d) in r.iter_mut().zip(&delta) {
                    *pole += *d * w;
                }
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    #[test]
    fn a_row_leaves_its_end_as_its_own_points_do() {
        // a cubic's slope at each end, from points of it that start short of
        // the end or on it, evenly spaced or not
        let f = |x: f64| DVec3::new(3.0 * x * x * x - x, 2.0 * x * x + 5.0 * x, 7.0 - x);
        let df = |x: f64| DVec3::new(9.0 * x * x - 1.0, 4.0 * x + 5.0, -1.0);
        for l in [
            vec![0.0, 0.01, 0.02, 0.03, 0.5, 0.97, 0.98, 0.99, 1.0],
            vec![0.004, 0.011, 0.02, 0.05, 0.5, 0.9, 0.93, 0.98, 0.997],
        ] {
            let v: Vec<DVec3> = l.iter().map(|x| f(*x)).collect();
            let first = leaving(&l, &v, true).unwrap();
            let last = leaving(&l, &v, false).unwrap();
            assert!((first - df(0.0)).length() < 1e-9, "leaves {first}");
            assert!((last - df(1.0)).length() < 1e-9, "arrives {last}");
        }
        // at a corner the row has a point of each side at one place, and
        // the one of the side before says nothing of this stretch
        let mut l = vec![0.0, 0.0, 0.01, 0.02, 0.03, 0.5, 0.97, 0.98, 0.99, 1.0, 1.0];
        let mut v: Vec<DVec3> = l.iter().map(|x| f(*x)).collect();
        v[0] += DVec3::new(3.0, -2.0, 1.0);
        v[10] += DVec3::new(-1.0, 4.0, 2.0);
        let first = leaving(&l, &v, true).unwrap();
        let last = leaving(&l, &v, false).unwrap();
        assert!((first - df(0.0)).length() < 1e-9, "leaves a corner {first}");
        assert!((last - df(1.0)).length() < 1e-9, "arrives at one {last}");
        // one point says nothing of a slope, nor two at one place
        assert!(leaving(&[0.5], &[DVec3::X], true).is_none());
        l.truncate(2);
        v.truncate(2);
        assert!(leaving(&l, &v, true).is_none());
    }

    #[test]
    fn the_foot_of_a_point_is_the_nearest_place_wherever_it_is_looked_for_from() {
        // a row slow at its ends and fast between, as a tangent join's is,
        // and points of it looked for from where a curve paced by its length
        // has them (by Newton's steps from there alone they
        // stayed where they started or ran to the row's ends)
        let knots = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let poles = [
            DVec3::ZERO,
            DVec3::new(2.0, 1.0, 0.0),
            DVec3::new(58.0, 3.0, 0.0),
            DVec3::new(60.0, 0.0, 0.0),
        ];
        for k in 1..20 {
            let at = k as f64 / 20.0;
            let q = crate::bspline::curve_ders(&knots, 3, &poles, at, 0)[0];
            for from in [0.02, 0.3, 0.5, 0.7, 0.98] {
                let v = foot(&knots, 3, &poles, from, q, (0.0, 1.0));
                assert!(
                    (v - at).abs() < 1e-7,
                    "the point at {at} looked for from {from}: found at {v}"
                );
            }
        }
    }

    /// A side with no face beside it.
    fn bare(points: Vec<DVec3>) -> Side {
        Side {
            points,
            normals: None,
            beside: None,
            curvature: None,
            params: None,
            knots: None,
            degree: None,
            contact: false,
        }
    }

    fn circle(r: f64, z: f64, n: usize) -> Vec<DVec3> {
        (0..=n)
            .map(|k| {
                let a = TAU * k as f64 / n as f64;
                DVec3::new(r * a.cos(), r * a.sin(), z)
            })
            .collect()
    }

    /// The rim of a hole in a flat plate at z = 0, the plate lying outside it.
    fn plate_hole(r: f64, n: usize) -> Side {
        let points = circle(r, 0.0, n);
        let normals = vec![DVec3::Z; points.len()];
        let beside = points
            .iter()
            .map(|p| DVec3::new(p.x, p.y, 0.0).normalize())
            .collect();
        Side {
            points,
            normals: Some(normals),
            beside: Some(beside),
            ..bare(vec![])
        }
    }

    /// The bottom of a tube of radius `r` rising from z, the tube above it.
    fn tube_end(r: f64, z: f64, n: usize) -> Side {
        let points = circle(r, z, n);
        let normals = points
            .iter()
            .map(|p| DVec3::new(p.x, p.y, 0.0).normalize())
            .collect();
        let beside = vec![DVec3::Z; points.len()];
        Side {
            points,
            normals: Some(normals),
            beside: Some(beside),
            ..bare(vec![])
        }
    }

    fn section(side: Side) -> Section {
        Section {
            parts: vec![side],
            joints: vec![],
        }
    }

    fn worst(skin: &Skin) -> (f64, f64) {
        let mut gap: f64 = 0.0;
        let mut angle: f64 = 0.0;
        for s in &skin.report.sections {
            for r in s {
                gap = gap.max(r.gap);
                angle = angle.max(r.angle.unwrap_or(0.0));
            }
        }
        (gap, angle)
    }

    #[test]
    fn two_lines_met_in_contact_are_a_ruled_strip() {
        let a: Vec<DVec3> = (0..=20)
            .map(|k| DVec3::new(k as f64 * 5.0, 0.0, 0.0))
            .collect();
        let b: Vec<DVec3> = (0..=20)
            .map(|k| DVec3::new(k as f64 * 5.0, 30.0, 10.0))
            .collect();
        let s = skin(
            &[section(bare(a)), section(bare(b))],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        assert_eq!(s.patches.len(), 1);
        assert!(!s.closed);
        let f = &s.patches[0].surface;
        let mid = f.point(0.5, 0.5);
        assert!(mid.distance(DVec3::new(50.0, 15.0, 5.0)) < 1e-6, "{mid}");
    }

    /// A half circle of radius `r` in the plane at `y`, from (-r, y, 0) over
    /// (0, y, r) to (r, y, 0).
    fn half_circle(r: f64, y: f64) -> Vec<DVec3> {
        (0..=64)
            .map(|k| {
                let a = std::f64::consts::PI * k as f64 / 64.0;
                DVec3::new(-r * a.cos(), y, r * a.sin())
            })
            .collect()
    }

    /// How far `p` lies out from the half cone between the half circles of
    /// radius 10 at y = 0 and 24 at y = 180.
    fn off_the_cone(p: DVec3) -> f64 {
        (p.x * p.x + p.z * p.z).sqrt() - (10.0 + 14.0 * p.y / 180.0)
    }

    #[test]
    fn two_half_circles_met_in_contact_are_the_half_cone_between_them() {
        // the plate fairing the whole inside flattened the sections' own
        // bend along the strip, and the middle sank 15 mm towards the chord; it now fairs only what the ends add to the
        // straight join, and in contact they add nothing
        let s = skin(
            &[
                section(bare(half_circle(10.0, 0.0))),
                section(bare(half_circle(24.0, 180.0))),
            ],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        let f = &s.patches[0].surface;
        let worst = (0..=20)
            .flat_map(|i| (0..=20).map(move |j| (i as f64 / 20.0, j as f64 / 20.0)))
            .map(|(u, v)| off_the_cone(f.point(u, v)).abs())
            .fold(0.0, f64::max);
        assert!(worst < 1e-3, "{worst}");
    }

    /// `a` with the faces beside it leaving it towards `b` along the straight
    /// join, turned out from the axis (y) by `flare` degrees.
    fn flared(a: Vec<DVec3>, b: &[DVec3], flare: f64) -> Side {
        let n = a.len();
        let (mut normals, mut beside) = (vec![], vec![]);
        for i in 0..n {
            let t = (a[(i + 1).min(n - 1)] - a[i.saturating_sub(1)]).normalize();
            let r = b[i] - a[i];
            let r = (r - t * t.dot(r)).normalize();
            let out = DVec3::new(a[i].x, 0.0, a[i].z);
            let out = (out - t * t.dot(out) - r * r.dot(out)).normalize_or_zero();
            let (c, s) = (flare.to_radians().cos(), flare.to_radians().sin());
            let leave = (r * c + out * s).normalize();
            normals.push(t.cross(-leave).normalize());
            beside.push(-leave);
        }
        Side {
            normals: Some(normals),
            beside: Some(beside),
            ..bare(a)
        }
    }

    #[test]
    fn tangent_ends_flared_out_keep_their_bulge() {
        // between the half circles above, both ends met tangent to faces
        // flaring out by 20 degrees: the strip bulges out round the round,
        // 15.9 mm in the middle as built; the plate in the model's axes
        // pulled that bulge in as it does the sections' bend, to 13.6 mm
        // under the straight join; in a frame that turns with
        // the join it stays
        let (near, far) = (half_circle(10.0, 0.0), half_circle(24.0, 180.0));
        let s = skin(
            &[
                section(flared(near.clone(), &far, 20.0)),
                section(flared(far, &near, 20.0)),
            ],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        let bulge = off_the_cone(s.patches[0].surface.point(0.5, 0.5));
        assert!(bulge > 15.0, "{bulge}");
    }

    #[test]
    fn a_line_turned_the_other_way_runs_with_the_first() {
        let a: Vec<DVec3> = (0..=8)
            .map(|k| DVec3::new(k as f64 * 5.0, 0.0, 0.0))
            .collect();
        let b: Vec<DVec3> = (0..=8)
            .map(|k| DVec3::new(40.0 - k as f64 * 5.0, 20.0, 0.0))
            .collect();
        let s = skin(
            &[section(bare(a)), section(bare(b))],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        assert_eq!(s.report.flipped, vec![false, true]);
        let f = &s.patches[0].surface;
        assert!(f.point(0.0, 1.0).distance(DVec3::new(0.0, 20.0, 0.0)) < 1e-9);
    }

    #[test]
    fn a_tube_rises_from_a_plate_tangent_to_both() {
        // a ring between a hole's rim and a tube's end: a fillet's job
        let s = skin(
            &[
                section(plate_hole(40.0, 256)),
                section(tube_end(20.0, 20.0, 256)),
            ],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        assert!(s.closed);
        assert_eq!(s.patches.len(), 1);
        assert!(s.patches[0].closed);
        let (gap, angle) = worst(&s);
        assert!(gap < 2e-4, "{gap}");
        assert!(angle < 0.1, "{angle}");
        // a quarter round, near enough: halfway across, on the fillet's circle
        let f = &s.patches[0].surface;
        for i in 0..8 {
            let mid = f.point(i as f64 / 8.0, 0.5);
            let r = (mid.x * mid.x + mid.y * mid.y).sqrt();
            let on = ((r - 40.0).powi(2) + (mid.z - 20.0).powi(2)).sqrt();
            assert!((on - 20.0).abs() < 0.6, "{on}");
        }
        // round the seam it runs on smoothly
        let [_, a, _] = f.derivs(0.0, 0.5);
        let [_, b, _] = f.derivs(1.0, 0.5);
        assert!(a.normalize().angle_between(b.normalize()).to_degrees() < 0.05);
    }

    #[test]
    fn a_ring_started_elsewhere_and_run_the_other_way_comes_out_the_same() {
        let turned: Vec<DVec3> = circle(20.0, 20.0, 256)
            .into_iter()
            .rev()
            .map(|p| {
                let a = PI / 3.0;
                DVec3::new(
                    p.x * a.cos() - p.y * a.sin(),
                    p.x * a.sin() + p.y * a.cos(),
                    p.z,
                )
            })
            .collect();
        let normals = turned
            .iter()
            .map(|p| DVec3::new(p.x, p.y, 0.0).normalize())
            .collect();
        let tube = Side {
            normals: Some(normals),
            beside: Some(vec![DVec3::Z; 257]),
            ..bare(turned)
        };
        let s = skin(
            &[section(plate_hole(40.0, 256)), section(tube)],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        assert_eq!(s.report.flipped, vec![false, true]);
        let f = &s.patches[0].surface;
        // no twist: each point of the rim goes straight in and up
        for i in 0..8 {
            let u = i as f64 / 8.0;
            let a = f.point(u, 0.0);
            let b = f.point(u, 1.0);
            let (pa, pb) = (DVec3::new(a.x, a.y, 0.0), DVec3::new(b.x, b.y, 0.0));
            assert!(pa.angle_between(pb).to_degrees() < 2.0);
        }
    }

    /// A rectangle and a circle: the circle starts at a corner's place, in the
    /// middle of its own parameter, which then starts again partway round the
    /// ring. Each stretch of it goes in a run its parameter rises along, for a
    /// curve on the surface wants that, and the runs leave no gap.
    #[test]
    fn a_closed_curve_started_elsewhere_is_two_runs_at_its_own_seam() {
        let line = |a: DVec3, b: DVec3| -> Side {
            bare(
                (0..=8)
                    .map(|k| a.lerp(b, k as f64 / 8.0))
                    .collect::<Vec<_>>(),
            )
        };
        let c = [
            DVec3::new(-15.0, -10.0, 0.0),
            DVec3::new(15.0, -10.0, 0.0),
            DVec3::new(15.0, 10.0, 0.0),
            DVec3::new(-15.0, 10.0, 0.0),
        ];
        let rectangle = Section {
            parts: (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect(),
            joints: vec![],
        };
        let points = circle(10.0, 40.0, 128);
        let params = (0..=128).map(|k| TAU * k as f64 / 128.0).collect();
        let round = section(Side {
            params: Some(params),
            ..bare(points)
        });
        let s = skin(&[rectangle, round], &[], &SkinOptions::default()).unwrap();
        assert_eq!(
            s.patches.len(),
            1,
            "corners only one section has split nothing"
        );
        let p = &s.patches[0];
        assert_eq!(p.first.len(), 4, "the rectangle's four curves");
        assert_eq!(p.last.len(), 2, "the circle, apart at its own seam");
        for r in &p.last {
            let rising = r.t.windows(2).all(|w| w[1] > w[0]);
            let falling = r.t.windows(2).all(|w| w[1] < w[0]);
            assert!(rising || falling, "{:?}", r.t);
            assert!(r.u.windows(2).all(|w| w[1] >= w[0]), "{:?}", r.u);
        }
        // between them they reach all the way round, with no gap
        let (a, b) = (&p.last[0], &p.last[1]);
        assert!(a.u[0] < 1e-3, "{}", a.u[0]);
        assert!(*b.u.last().unwrap() > 1.0 - 1e-3, "{:?}", b.u.last());
        let (end, start) = (*a.u.last().unwrap(), b.u[0]);
        assert!(
            (end - start).abs() < 1e-3,
            "a gap at the seam: {end} {start}"
        );
    }

    /// A curved plate's bend across a side met in curvature comes out as the
    /// face beside bends.
    #[test]
    fn a_strip_met_in_curvature_bends_as_the_face_beside() {
        let r = 100.0;
        // a cylinder of radius r about the x axis: an arc of it ends at the
        // line y = 0, z = r, the strip carrying on past it in +y
        let line: Vec<DVec3> = (0..=64).map(|k| DVec3::new(k as f64, 0.0, r)).collect();
        let normals = vec![DVec3::Z; 65];
        let beside = vec![-DVec3::Y; 65];
        // II of the cylinder with its normal out: -1/r round it
        let w = [0.0, 0.0, 0.0, -1.0 / r, 0.0, 0.0];
        let a = Side {
            normals: Some(normals),
            beside: Some(beside),
            curvature: Some(vec![w; 65]),
            ..bare(line)
        };
        let far: Vec<DVec3> = (0..=64)
            .map(|k| DVec3::new(k as f64, 30.0, r - 5.0))
            .collect();
        let s = skin(
            &[section(a), section(bare(far))],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        let f = &s.patches[0].surface;
        assert_eq!(f.degree, 5);
        let report = &s.report.sections[0][0];
        assert!(report.gap < 2e-4, "{}", report.gap);
        assert!(report.angle.unwrap() < 0.1, "{:?}", report.angle);
        assert!(report.curvature.unwrap() < 2e-4, "{:?}", report.curvature);
        let sec = f.second(0.5, 0.0);
        let d = sec[2].normalize();
        let k = normal_curvature(&sec, DVec3::Z, d);
        assert!((k + 1.0 / r).abs() < 2e-4, "{k}");
        let _ = FRAC_PI_2;
    }

    /// Two chains with sharp corners at the same places, as a wing's section
    /// and the hole for it, go corner to corner, split there.
    #[test]
    fn corners_go_to_corners_and_the_patches_share_their_edges() {
        let lens = |half_chord: f64, height: f64, z: f64| -> Vec<Side> {
            let upper: Vec<DVec3> = (0..=64)
                .map(|k| {
                    let t = k as f64 / 64.0;
                    DVec3::new(
                        -half_chord + 2.0 * half_chord * t,
                        height * (PI * t).sin(),
                        z,
                    )
                })
                .collect();
            let lower: Vec<DVec3> = (0..=64)
                .map(|k| {
                    let t = k as f64 / 64.0;
                    DVec3::new(
                        half_chord - 2.0 * half_chord * t,
                        -height * (PI * t).sin(),
                        z,
                    )
                })
                .collect();
            vec![bare(upper), bare(lower)]
        };
        let a = Section {
            parts: lens(100.0, 20.0, 0.0),
            joints: vec![],
        };
        let b = Section {
            parts: lens(60.0, 8.0, 30.0),
            joints: vec![],
        };
        let s = skin(&[a, b], &[], &SkinOptions::default()).unwrap();
        assert!(s.closed);
        assert_eq!(s.patches.len(), 2, "split at the two sharp ends");
        for p in &s.patches {
            assert!(!p.closed);
            assert_eq!(p.first.len(), 1);
            assert_eq!(p.last.len(), 1);
        }
        // the far tip goes to the far tip
        let f = &s.patches[0].surface;
        let (start, end) = (f.point(0.0, 1.0), f.point(1.0, 1.0));
        assert!(start.x.abs() > 59.9 && end.x.abs() > 59.9, "{start} {end}");
        // the two meet along their shared edge, wherever across
        let g = &s.patches[1].surface;
        for i in 0..=8 {
            let v = i as f64 / 8.0;
            assert!(f.point(1.0, v).distance(g.point(0.0, v)) < 1e-9);
            assert!(f.point(0.0, v).distance(g.point(1.0, v)) < 1e-9);
        }
    }

    #[test]
    fn a_chain_of_two_curves_running_straight_on_has_no_corner_and_stays_one_patch() {
        let one: Vec<DVec3> = (0..=16).map(|k| DVec3::new(k as f64, 0.0, 0.0)).collect();
        let two: Vec<DVec3> = (0..=16)
            .map(|k| DVec3::new(16.0 + k as f64, 0.0, 0.0))
            .collect();
        let far: Vec<DVec3> = (0..=32).map(|k| DVec3::new(k as f64, 20.0, 0.0)).collect();
        let a = Section {
            parts: vec![bare(one), bare(two)],
            joints: vec![],
        };
        let s = skin(&[a, section(bare(far))], &[], &SkinOptions::default()).unwrap();
        assert_eq!(s.patches.len(), 1);
        assert_eq!(s.patches[0].first.len(), 2);
        assert_eq!(s.patches[0].last.len(), 1);
    }

    /// A joint said to be a corner breaks there, though it runs straight on;
    /// one said not to be stays smooth, though it turns.
    #[test]
    fn a_joint_is_a_corner_where_it_is_said_to_be() {
        let one: Vec<DVec3> = (0..=16).map(|k| DVec3::new(k as f64, 0.0, 0.0)).collect();
        let two: Vec<DVec3> = (0..=16)
            .map(|k| DVec3::new(16.0 + k as f64, 0.0, 0.0))
            .collect();
        let far_one: Vec<DVec3> = (0..=16).map(|k| DVec3::new(k as f64, 20.0, 0.0)).collect();
        let far_two: Vec<DVec3> = (0..=16)
            .map(|k| DVec3::new(16.0 + k as f64, 20.0, 0.0))
            .collect();
        let s = skin(
            &[
                Section {
                    parts: vec![bare(one), bare(two)],
                    joints: vec![Some(true)],
                },
                Section {
                    parts: vec![bare(far_one), bare(far_two)],
                    joints: vec![Some(true)],
                },
            ],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        assert_eq!(s.patches.len(), 2, "split at the corner said");
    }

    /// Three circles lofted: through the middle one, ends met in tangency.
    #[test]
    fn a_loft_passes_through_its_middle_section() {
        let s = skin(
            &[
                section(plate_hole(40.0, 128)),
                section(bare(circle(25.0, 30.0, 128))),
                section(tube_end(15.0, 60.0, 128)),
            ],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        let (gap, angle) = worst(&s);
        assert!(gap < 2e-4, "{gap}");
        assert!(angle < 0.1, "{angle}");
        let f = &s.patches[0].surface;
        // somewhere across it lies on the middle circle, all the way round
        let mut best = f64::INFINITY;
        for k in 0..=200 {
            let v = k as f64 / 200.0;
            let q = f.point(0.3, v);
            let off = ((q.x * q.x + q.y * q.y).sqrt() - 25.0).abs() + (q.z - 30.0).abs();
            best = best.min(off);
        }
        assert!(best < 0.05, "{best}");
    }

    /// A guide bulges a strip where a straight one would run: it lies on the
    /// guide, and on its two lines.
    #[test]
    fn a_strip_follows_its_guide() {
        let a: Vec<DVec3> = (0..=40).map(|k| DVec3::new(k as f64, 0.0, 0.0)).collect();
        let b: Vec<DVec3> = (0..=40).map(|k| DVec3::new(k as f64, 30.0, 0.0)).collect();
        let guide: Vec<DVec3> = (0..=60)
            .map(|k| {
                let t = k as f64 / 60.0;
                DVec3::new(20.0, 30.0 * t, 10.0 * (PI * t).sin())
            })
            .collect();
        let s = skin(
            &[section(bare(a)), section(bare(b))],
            &[Guide {
                points: guide.clone(),
            }],
            &SkinOptions::default(),
        )
        .unwrap();
        assert!(s.report.guides[0].unwrap() < 2e-3, "{:?}", s.report.guides);
        let f = &s.patches[0].surface;
        let (gap, _) = worst(&s);
        assert!(gap < 2e-4, "{gap}");
        // the middle of the guide lies on it, and away from the guide it
        // falls back to the straight strip
        let mut best = f64::INFINITY;
        for i in 0..=200 {
            let u = i as f64 / 200.0;
            for j in 0..=200 {
                let v = j as f64 / 200.0;
                best = best.min(f.point(u, v).distance(DVec3::new(20.0, 15.0, 10.0)));
            }
        }
        assert!(best < 0.2, "{best}");
        assert!(f.point(0.0, 0.5).z.abs() < 1e-6);
    }

    /// A guide along a side of an open skin is said to be: the surface is
    /// bounded there by the guide's own curve, so what is made the other side
    /// of the guide has the same edge. One inside the skin is
    /// no side of it, and a skin that closes round has none.
    #[test]
    fn a_guide_along_a_side_is_said_to_be_that_side() {
        let line =
            |y: f64| -> Vec<DVec3> { (0..=40).map(|k| DVec3::new(k as f64, y, 0.0)).collect() };
        let arch = |x: f64| Guide {
            points: (0..=60)
                .map(|k| {
                    let t = k as f64 / 60.0;
                    DVec3::new(x, 30.0 * t, 6.0 * (PI * t).sin())
                })
                .collect(),
        };
        let s = skin(
            &[section(bare(line(0.0))), section(bare(line(30.0)))],
            &[arch(40.0), arch(20.0), arch(0.0)],
            &SkinOptions::default(),
        )
        .unwrap();
        assert_eq!(s.report.sides, [Some(true), None, Some(false)]);
        // the same sections run the other way: the same guides, the other sides
        let back = |y: f64| -> Vec<DVec3> { line(y).into_iter().rev().collect() };
        let s = skin(
            &[section(bare(back(0.0))), section(bare(back(30.0)))],
            &[arch(40.0), arch(20.0), arch(0.0)],
            &SkinOptions::default(),
        )
        .unwrap();
        assert_eq!(s.report.sides, [Some(false), None, Some(true)]);
        // round a tube no guide is a side
        let s = skin(
            &[
                section(tube_end(10.0, 0.0, 96)),
                section(tube_end(10.0, 30.0, 96)),
            ],
            &[Guide {
                points: (0..=30).map(|k| DVec3::new(10.0, 0.0, k as f64)).collect(),
            }],
            &SkinOptions::default(),
        )
        .unwrap();
        assert_eq!(s.report.sides, [None]);
    }

    /// An arch between two walls met in tangency, held to two guides of
    /// different heights: the surface lies on both, and nowhere doubles back
    /// on itself where they leave the walls. Held to the guides' own pace
    /// along v it did, wherever a guide crossed the walls
    /// between their samples (192 here; the guides at 22 and 56 fall between).
    #[test]
    fn an_arch_held_to_two_guides_does_not_fold() {
        let wall = |y: f64| {
            section(Side {
                normals: Some(vec![DVec3::Y; 193]),
                beside: Some(vec![-DVec3::Z; 193]),
                ..bare(
                    (0..=192)
                        .map(|k| DVec3::new(80.0 * k as f64 / 192.0, y, 20.0))
                        .collect(),
                )
            })
        };
        // a cubic across the gap in the plane x, straight up off each wall,
        // its middle poles at height h
        let arch = |x: f64, h: f64| Guide {
            points: (0..=128)
                .map(|k| {
                    let t = k as f64 / 128.0;
                    let (b1, b2) = (3.0 * (1.0 - t).powi(2) * t, 3.0 * (1.0 - t) * t * t);
                    let (b0, b3) = ((1.0 - t).powi(3), t.powi(3));
                    DVec3::new(x, 30.0 * (b2 + b3), 20.0 * (b0 + b3) + h * (b1 + b2))
                })
                .collect(),
        };
        let s = skin(
            &[wall(0.0), wall(30.0)],
            &[arch(22.0, 36.0), arch(56.0, 46.0)],
            &SkinOptions::default(),
        )
        .unwrap();
        for g in &s.report.guides {
            assert!(g.unwrap() < 0.1, "{:?}", s.report.guides);
        }
        let f = &s.patches[0].surface;
        // on each guide's crown
        for q in [DVec3::new(22.0, 15.0, 32.0), DVec3::new(56.0, 15.0, 39.5)] {
            let mut best = f64::INFINITY;
            for i in 0..=400 {
                for j in 0..=200 {
                    best = best.min(f.point(i as f64 / 400.0, j as f64 / 200.0).distance(q));
                }
            }
            assert!(best < 0.1, "{q}: {best}");
        }
        // no fold: the normal never turns over between neighbours across
        for i in 0..=80 {
            let u = i as f64 / 80.0;
            let mut last: Option<DVec3> = None;
            for j in 0..=400 {
                let d = f.second(u, j as f64 / 400.0);
                let n = d[1].cross(d[2]).normalize_or_zero();
                if let Some(m) = last {
                    assert!(n.dot(m) > 0.0, "folds at u {u} v {}", j as f64 / 400.0);
                }
                last = Some(n);
            }
        }
    }

    #[test]
    fn a_guide_that_misses_a_section_is_refused() {
        let a: Vec<DVec3> = (0..=40).map(|k| DVec3::new(k as f64, 0.0, 0.0)).collect();
        let b: Vec<DVec3> = (0..=40).map(|k| DVec3::new(k as f64, 30.0, 0.0)).collect();
        let guide = vec![DVec3::new(20.0, 0.0, 0.0), DVec3::new(20.0, 15.0, 5.0)];
        let e = skin(
            &[section(bare(a)), section(bare(b))],
            &[Guide { points: guide }],
            &SkinOptions::default(),
        )
        .unwrap_err();
        assert!(matches!(e, Error::GuideOff(0, 1, _)), "{e:?}");
    }

    /// One rim of a walled rectangular tube at height z: four sides, each with
    /// its wall beside it, below (`below`) or above.
    fn rim(hx: f64, hy: f64, z: f64, below: bool) -> Section {
        let corners = [
            DVec3::new(-hx, -hy, z),
            DVec3::new(hx, -hy, z),
            DVec3::new(hx, hy, z),
            DVec3::new(-hx, hy, z),
        ];
        let outs = [-DVec3::Y, DVec3::X, DVec3::Y, -DVec3::X];
        let parts = (0..4)
            .map(|k| {
                let (a, b) = (corners[k], corners[(k + 1) % 4]);
                let points: Vec<DVec3> = (0..=128).map(|j| a.lerp(b, j as f64 / 128.0)).collect();
                Side {
                    normals: Some(vec![outs[k]; 129]),
                    beside: Some(vec![if below { -DVec3::Z } else { DVec3::Z }; 129]),
                    ..bare(points)
                }
            })
            .collect();
        Section {
            parts,
            joints: vec![],
        }
    }

    /// Corner to corner of two walled rectangles, all the way along each side
    /// the surface stays in the wall's plane, the corners too.
    #[test]
    fn a_ring_between_rectangles_is_tangent_to_every_wall() {
        let s = skin(
            &[rim(50.0, 20.0, 0.0, true), rim(30.0, 10.0, 30.0, false)],
            &[],
            &SkinOptions::default(),
        )
        .unwrap();
        assert_eq!(s.patches.len(), 4);
        let (gap, angle) = worst(&s);
        assert!(gap < 2e-4, "{gap}");
        assert!(angle < 0.1, "{angle} {:?}", s.report.sections);
        // the patches meet along their shared edges, all the way across
        for k in 0..4 {
            let (a, b) = (&s.patches[k].surface, &s.patches[(k + 1) % 4].surface);
            for i in 0..=8 {
                let v = i as f64 / 8.0;
                assert!(a.point(1.0, v).distance(b.point(0.0, v)) < 1e-9);
            }
        }
    }

    #[test]
    fn sections_closed_and_open_together_are_refused() {
        let a = section(bare(circle(10.0, 0.0, 64)));
        let b: Vec<DVec3> = (0..=8).map(|k| DVec3::new(k as f64, 0.0, 10.0)).collect();
        assert_eq!(
            skin(&[a, section(bare(b))], &[], &SkinOptions::default()).unwrap_err(),
            Error::SectionsMixed
        );
    }
}
