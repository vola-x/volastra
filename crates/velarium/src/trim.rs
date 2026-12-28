//! Fills of any number of sides: one B-spline surface over the parameter
//! square, the boundary laid into it, the face that surface trimmed by
//! the hole's own edges.
//!
//! A hole of one closed side, of two, three, five or twelve, convex or
//! not, round a pipe or across most of a ball, takes the same path:
//!
//! - The boundary is laid flat into the square ([`crate::lay`]): onto a
//!   plane, a sphere or a cylinder fitted to it, whichever lays it as a
//!   simple curve its faces are seen squarely along, or, where none sees
//!   it squarely or evenly or the sides do not meet, developed at its
//!   own lengths (the fill then a plate of its own, on no surface).
//! - Sides that do not meet ([`crate::Options::open`]) have free samples
//!   straight across between them: they lay the boundary out and bound
//!   the region, and nothing holds the fill to them; the report says
//!   where the fill runs there ([`crate::FreeReport`]), to trim it by its
//!   own curves.
//! - The first solve starts from that surface: the thin plate of the fill
//!   less it, weighed in full inside the curve and a hundredth outside
//!   (the outside only carries the surface on), with each sample of the
//!   sides held: the surface through its point (G0) by a penalty and,
//!   where a face lies beside, the derivative across the boundary in the
//!   face's tangent plane (G1), one sparse solve (see `solve`): on a
//!   projected boundary held where the layout's surface aims it, on a
//!   developed one by its part along the normal, pulled softly to the
//!   boundary's own length across the side and its lean left to the
//!   plate, and along the side too where it ends beside a free stretch.
//!   A cap on a ball whose sides lie on it starts as the ball. The rows
//!   the solve leaves out of tolerance have their targets moved by what
//!   it left and the same factor solves again ([`CORRECTED`]), so that a
//!   penalty's own residual costs no spans. From 32 spans each way, the
//!   spans where a side is missed are halved until every side is met
//!   within the tolerances. A developed fill is solved as quintics first,
//!   from 16 spans ([`SMOOTH`]): on no surface, its cubic solve holds its
//!   sides with a layer of knot-scale detail no lighter net follows, and
//!   the quintic meets them from fewer spans on half the control points; where it has not within 40 spans, the cubic.
//! - A corner where the faces beside its two sides meet at an angle
//!   cannot be tangent to both. Its tangent plane there is the one the
//!   two sides span, whatever is held, and the fill's normal is turned
//!   from each face's to it over a stretch of the sides, longer the more
//!   the faces disagree ([`fade`], [`turns`], [`turned`]): the angles to the faces are not counted there,
//!   and the report names the corner with the angle between the faces.
//!   Left to the plate, with the faces' own normals fading out towards
//!   the corner, the turn was taken all at once at the corner point, a
//!   twist no net resolves, and the corner sat 1e-3 mm off its sides.
//! - Fairing ([`crate::fair`]) then moves the control points the inside
//!   holds a twentieth of or more until the mean curvature is harmonic
//!   inside the curve, keeping the sides' points and tangent planes,
//!   also where the most spans left the sides a little out of the
//!   tolerances. If it does not settle and lets the
//!   sides go, or takes them further than the first solve had them, the
//!   first solve stands. A developed fill is faired only where its first
//!   solve missed its sides and it runs free between some (see `fill`).
//!
//! Four sides meeting at four real corners whose faces agree take the
//! four-sided path instead ([`crate::fill()`]): their edges are fitted
//! exactly, on lighter nets.

use glam::{DVec2, DVec3};
use serde::Serialize;

use crate::Error;
use crate::band::Sink;
use crate::bspline::{Surface, clamped_uniform, count, ders_basis, find_span, gauss_legendre};
use crate::fair::{Fairing, Keep, fair};
use crate::fill::{
    Fill, FreeReport, Options, Report, Side, SideReport, curvature_met, form, gap_after,
    normal_curvature,
};
use crate::fit::{CurveFit, chord_params};
use crate::guide::{self, Guide, GuideReport, Placed};
use crate::lay::{Laid, Layout, lay};
use crate::net::Net;

/// How much the first solve's plate weighs outside the boundary, against
/// 1 inside.
const OUTSIDE: f64 = 1e-2;

/// How a developed boundary's tangency fades towards a relaxed corner,
/// against the plate's stiffness shared among the samples: held RELAX t /
/// (1 - t) as hard where it fades to t (see [`fading`]), as the rounds
/// of the solve before [`solve`]'s held it.
const RELAX: f64 = 10.0;

/// A tangent sample this many samples or fewer from a free stretch holds
/// its derivative along the side in the face's plane as well.
const FREE_ENDS: usize = 3;

/// How much harder the first solve holds a side's points where it is
/// held in position only: no tangency there to fight, and a bare curve's
/// fill meets it on half the spans (a saddle curve: 32, not 64).
pub(crate) const POSITION_ONLY: f64 = 10.0;

/// The fewest spans each way a trimmed fill starts from: its boundary
/// cuts across the net, and the shape inside needs them even where the
/// sides are met on fewer (a hole in a ball whose sides hold on 8 spans
/// comes back 0.02 mm off the ball there, 0.002 on 16; a cap on a tube,
/// its sides met on 24, 0.008 off its half ball, 0.0014 on 32, and a
/// hole round a pipe 0.019 off it, 0.0016 on 32).
const FLOOR: usize = 32;

/// A corner is relaxed where the faces beside its sides meet at more than
/// this many times the angle tolerance.
const DISAGREE: f64 = 10.0;

/// How far from a side's end its curvature is let go where it meets the
/// next side at a corner, as a share of the side ([`curving`]).
const BEND_CLEAR: f64 = 0.05;

/// A side met in contact lays the hole out by its face only where the
/// boundary arrives at its ends and leaves them within this of the face's
/// tangent plane: the sine of 45 degrees ([`unhint_steep`]).
const STEEP: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// How far from a relaxed corner its tangency fades in, as a share of the
/// shorter of the two sides meeting there: from the first for faces that
/// barely disagree to the second for faces meeting square, the surface
/// needing room to turn from one tangent plane to the other (a tenth is
/// too little for a square turn: no net meets the sides beyond it).
const FADE: (f64, f64) = (0.05, 0.3);

/// The share of the sides a corner between faces at `angle` degrees
/// relaxes (`FADE`).
pub fn fade(angle: f64) -> f64 {
    FADE.0 + (FADE.1 - FADE.0) * (angle / 90.0).min(1.0)
}

/// A corner whose faces disagree, so the fill is not tangent to both
/// there.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CornerReport {
    /// The side the corner starts, in the order the sides were given.
    pub side: usize,
    /// The angle between the faces beside the two sides, degrees.
    pub angle: f64,
}

/// A point of the boundary: where it is, the normal of the face beside
/// (none: held in position only) and the direction into that face where
/// the side says it, the face's curvature where the side is met in
/// curvature, its side and how far along it (0 to 1), and how much of its
/// tangency to hold (less near a relaxed corner). A free one lies between
/// sides that do not meet ([`Options::open`]): it shapes the layout and
/// the region, and nothing holds the fill to it.
struct Sample {
    point: DVec3,
    normal: Option<DVec3>,
    /// The face beside's normal, held tangent or only given to lay the
    /// boundary by (`Side::contact`).
    hint: Option<DVec3>,
    beside: Option<DVec3>,
    form: Option<[f64; 6]>,
    side: usize,
    along: f64,
    tangency: f64,
    /// Where along its side its curvature is held and measured: short of
    /// an end at a corner by [`BEND_CLEAR`], to an end that runs on into
    /// the next side ([`run_on`]).
    bend_held: (f64, f64),
    /// Whether `normal` is turned towards the plane the two sides span at
    /// a relaxed corner ([`turned`]): held at [`TURNED`] then, the point
    /// beside it harder.
    turned: bool,
    free: bool,
}

/// The direction across the laid boundary at sample `k` of `uv`, in the
/// square: square to the curve there, either way.
fn across_at(uv: &[DVec2], k: usize) -> DVec2 {
    let count = uv.len();
    let along = (uv[(k + 1) % count] - uv[(k + count - 1) % count]).normalize_or_zero();
    DVec2::new(-along.y, along.x)
}

/// A sample's curvature is held and measured away from its side's ends at
/// a corner: where two sides met in curvature meet at an angle, each one's
/// curvature across is the other's along, which a corner cannot give both.
/// Where a side runs on into the next ([`run_on`]: a closed side's own seam,
/// a rim of two arcs) it is held to the end, across being across for both:
/// let go there, a tenth of a tube's rim went unheld and unmeasured, its
/// cap leaning off its axis.
fn curving(s: &Sample) -> Option<[f64; 6]> {
    let (from, to) = s.bend_held;
    s.form
        .filter(|_| s.tangency >= 1.0 && s.along >= from && s.along <= to)
}

/// For each corner (side k starts, side k - 1 ends), whether the two sides
/// run on into each other there: they meet, the boundary turns there no more
/// than twice as much as it does beside it, and their faces agree in slope
/// (`relaxed`, from [`disagreements`]) and in bend.
fn run_on(sides: &[Side], relaxed: &[Option<f64>], gapped: &[bool], opts: &Options) -> Vec<bool> {
    let n = sides.len();
    let turn = |a: DVec3, b: DVec3| {
        if a == DVec3::ZERO || b == DVec3::ZERO {
            std::f64::consts::PI
        } else {
            a.angle_between(b)
        }
    };
    (0..n)
        .map(|k| {
            let before = (k + n - 1) % n;
            let (a, b) = (&sides[before].points, &sides[k].points);
            if gapped[before] || relaxed[k].is_some() || a.len() < 3 || b.len() < 3 {
                return false;
            }
            let m = a.len();
            let (ending, arriving) = (a[m - 1] - a[m - 2], a[m - 2] - a[m - 3]);
            let (starting, leaving) = (b[1] - b[0], b[2] - b[1]);
            let beside = turn(arriving, ending).max(turn(starting, leaving));
            if turn(ending, starting) > 2.0 * beside + 1e-3 {
                return false;
            }
            let last = sides[before].curvature.as_ref().and_then(|c| c.last());
            let first = sides[k].curvature.as_ref().and_then(|c| c.first());
            match (last, first) {
                (Some(x), Some(y)) => {
                    let most = x.iter().chain(y).fold(0.0_f64, |m, v| m.max(v.abs()));
                    let apart = x
                        .iter()
                        .zip(y)
                        .fold(0.0_f64, |m, (p, q)| m.max((p - q).abs()));
                    apart <= opts.curvature_tolerance * most.max(1e-12)
                }
                _ => true,
            }
        })
        .collect()
}

/// Whether every side `met` reports is within the tolerances, and none
/// strays from a face's curvature (`bent`).
fn within(met: &[SideReport], bent: bool, opts: &Options) -> bool {
    !bent
        && met
            .iter()
            .all(|s| s.gap <= opts.tolerance && s.angle.is_none_or(|a| a <= opts.angle_tolerance))
}

/// A developed fill is solved in this degree first, from
/// [`SMOOTH_FLOOR`] spans, on at most [`SMOOTH_SPANS`]: a plate of its
/// own on no surface, its cubic solve from 32 spans holds its sides with
/// a layer of knot-scale detail in the first span inside them, which no
/// lighter net follows (the third derivative's jumps across the knots
/// there are nine times the inside's on a junction of three tubes, a
/// hundred on a pentagon of five kinds of face), so it kept its 1225 to
/// 2703 control points. Solved as quintics the layer is smoother and
/// the sides are met from fewer spans: the junction of three tubes on
/// 23 by 24 control points for 35 by 35, of four 41 by 39 for 53 by 51,
/// two strips bridged 21 by 21 for 35 by 35, three tube ends 25 by 28
/// for 37 by 37. Where the sides are not met within
/// [`SMOOTH_SPANS`] spans the quintic gains nothing and costs three
/// times the time (a pentagon whose corners are relaxed, five edges
/// apart with free stretches between), and the cubic solve from
/// [`FLOOR`] is taken instead.
const SMOOTH: usize = crate::light::DEGREE;

/// The spans each way a developed fill's quintic solve starts from.
const SMOOTH_FLOOR: usize = 16;

/// The spans each way past which a developed fill's quintic solve gives
/// way to the cubic.
const SMOOTH_SPANS: usize = 40;

/// The share of the held samples a developed fill's quintic solve may
/// still miss from its second round on; more, and it gives way to the
/// cubic at once rather than halve its spans to the limit for nothing
/// (a pentagon whose corners are relaxed misses 13% at 32 spans and
/// the cubic afterwards anyway; a junction of four tubes 1% and meets
/// them on 36 by 34).
const SMOOTH_MISSES: f64 = 0.05;

/// A fill solved and refined on its knots until its sides and guides
/// are met or no span can be halved: what the fairing and the refit
/// take up.
struct Solved {
    p: usize,
    surface: Surface,
    met: Vec<SideReport>,
    bent: bool,
    guided: Vec<GuideReport>,
    placed: Vec<Placed>,
    rounds: usize,
    /// Whether the sides and guides are met.
    done: bool,
}

/// Solves the fill in degree `p` on `start` spans each way, the guides
/// placed on it first, and halves the spans where a side or a guide is
/// missed, up to `cap` spans each way, until every one is met; given up
/// where, from the second round on, more than the share `give_up` of
/// the held samples are still missed.
#[allow(clippy::too_many_arguments)]
fn refined(
    p: usize,
    start: usize,
    cap: usize,
    give_up: Option<f64>,
    samples: &[Sample],
    laid: &Laid,
    region: &Region,
    guides: &[Guide],
    sides_count: usize,
    opts: &Options,
) -> Result<Solved, Error> {
    let (mut ku, mut kv) = (clamped_uniform(p, start), clamped_uniform(p, start));
    let size = (laid.lu * laid.lv).sqrt();
    // the guides placed where the fill without them comes nearest them,
    // then held there ([`crate::guide`]), none within two of the
    // boundary's steps of a point a side holds
    let placed = if guides.is_empty() {
        Vec::new()
    } else {
        let bare = solve(p, &ku, &kv, samples, laid, region, &[], opts)?;
        let held: Vec<DVec3> = samples
            .iter()
            .filter(|s| !s.free)
            .map(|s| s.point)
            .collect();
        let n = samples.len();
        let step = (0..n)
            .map(|k| samples[k].point.distance(samples[(k + 1) % n].point))
            .sum::<f64>()
            / n as f64;
        let inside = |q: DVec2| region.contains(q.x, q.y);
        let at = guide::place(&bare, guides, &inside, &held, 2.0 * step, size);
        // relaxed: where the fill comes to rest with the guides as springs on
        // it is held from here on ([`guide::relaxed`])
        match opts.relax_within.filter(|_| !at.is_empty()) {
            Some(within) => {
                let mut rest =
                    |springs: &[Placed]| solve(p, &ku, &kv, samples, laid, region, springs, opts);
                guide::rest_within(&at, guides.len(), within, size, &mut rest)?
            }
            None => at,
        }
    };
    let mut rounds = 0;
    loop {
        rounds += 1;
        let surface = solve(p, &ku, &kv, samples, laid, region, &placed, opts)?;
        let (met, bent, misses) = measure(&surface, samples, &laid.uv, sides_count, size, opts);
        let (guided, guide_misses) =
            guide::measured(&surface, guides.len(), &placed, opts.tolerance);
        let done = within(&met, bent, opts) && guide::met(&guided, opts.tolerance);
        let hopeless = give_up.is_some_and(|share| {
            let held = samples.iter().filter(|s| !s.free).count();
            rounds >= 2 && misses.len() as f64 > share * held as f64
        });
        if !done && !hopeless {
            // finer only where a side or a guide is missed: every span
            // halved took a junction of tubes to 64 each way for the four
            // tight bends of its seams alone
            let missed = || misses.iter().chain(&guide_misses);
            let finer_u = refined_at(p, &ku, missed().map(|m| m.x), cap);
            let finer_v = refined_at(p, &kv, missed().map(|m| m.y), cap);
            if finer_u.is_some() || finer_v.is_some() {
                ku = finer_u.unwrap_or(ku);
                kv = finer_v.unwrap_or(kv);
                continue;
            }
        }
        return Ok(Solved {
            p,
            surface,
            met,
            bent,
            guided,
            placed,
            rounds,
            done,
        });
    }
}

pub fn fill(sides: &[Side], guides: &[Guide], opts: &Options) -> Result<Fill, Error> {
    let (samples, corners, gaps) = boundary(sides, opts);
    let points: Vec<DVec3> = samples.iter().map(|s| s.point).collect();
    // laid by the faces' own normals, not those turned at relaxed corners
    let normals: Vec<Option<DVec3>> = samples
        .iter()
        .map(|s| s.hint.filter(|_| s.normal.is_some()))
        .collect();
    let hints: Vec<Option<DVec3>> = samples.iter().map(|s| s.hint).collect();
    let besides: Vec<Option<DVec3>> = samples.iter().map(|s| s.beside).collect();
    let laid = lay(&points, &normals, &hints, &besides, !gaps.is_empty()).ok_or(Error::Folds)?;
    let region = Region::new(&laid.uv);
    let max = opts.across_spans.max(1);
    let size = (laid.lu * laid.lv).sqrt();
    let cubic = (opts.degree, opts.min_spans.max(FLOOR).clamp(1, max), max);
    // a developed fill as quintics first ([`SMOOTH`]), the cubic where
    // they do not meet it within their spans (a preview's fewer, too)
    let mut solved = None;
    let mut rounds = 0;
    if laid.layout == Layout::Developed && opts.degree < SMOOTH {
        let cap = SMOOTH_SPANS.min(max);
        let smooth = refined(
            SMOOTH,
            opts.min_spans.max(SMOOTH_FLOOR).clamp(1, cap),
            cap,
            Some(SMOOTH_MISSES),
            &samples,
            &laid,
            &region,
            guides,
            sides.len(),
            opts,
        )?;
        rounds += smooth.rounds;
        // a preview's fewer spans take the quintic as it is: at 32 spans
        // it is nearer the sides than the cubic would be (a junction of
        // four tubes 0.02 degrees off for 0.045), and lighter
        if smooth.done || cap < SMOOTH_SPANS {
            solved = Some(smooth);
        }
    }
    let mut solved = match solved {
        Some(s) => s,
        None => {
            let s = refined(
                cubic.0,
                cubic.1,
                cubic.2,
                None,
                &samples,
                &laid,
                &region,
                guides,
                sides.len(),
                opts,
            )?;
            rounds += s.rounds;
            s
        }
    };
    solved.rounds = rounds;
    let Solved {
        p,
        mut surface,
        met,
        bent,
        guided,
        placed,
        rounds,
        done: _,
    } = solved;
    let (ku, kv) = (surface.knots_u.clone(), surface.knots_v.clone());
    {
        let shares = shares(&surface, &region);
        let nv = surface.nv;
        let keep: Vec<Keep> = samples
            .iter()
            .zip(&laid.uv)
            .enumerate()
            .filter(|(_, (s, _))| !s.free)
            .map(|(k, (s, uv))| Keep {
                at: (uv.x, uv.y),
                point: s.point,
                normal: s.normal,
                tangency: if s.turned { 1.0 } else { s.tangency },
                bend: curving(s).map(|w| (w, across_at(&laid.uv, k))),
            })
            .chain(placed.iter().map(guide::kept))
            .collect();
        // the outside weighed only in the spans next to the boundary's,
        // where the points that graze the inside reach: further out
        // nothing moves and nothing counts
        let near = near_spans(&surface, &region);
        let spans_v = nv - p;
        let span_of = |u: f64, v: f64| {
            let (su, sv) = (find_span(&ku, p, u) - p, find_span(&kv, p, v) - p);
            su * spans_v + sv
        };
        let weight = |u: f64, v: f64| {
            if region.contains(u, v) {
                1.0
            } else if near[span_of(u, v)] {
                FAIR_OUTSIDE
            } else {
                0.0
            }
        };
        // faired even where the most spans left the sides a little out of
        // the tolerances: unfaired, the plate flattens a dome and bends a
        // crossing's arms into parabolas
        let first = surface.clone();
        let first_met = met;
        let first_guided = guided;
        let met_already =
            within(&first_met, bent, opts) && guide::met(&first_guided, opts.tolerance);
        // a developed fill, a plate of its own on no surface, is left as
        // its first solve made it: faired, a junction of tubes came back
        // lumpier in zebra stripes (islands along its seams) at three
        // times the time, and before the first solve met such holes their
        // fairing never settled, so they were always the plate. Only one that misses its sides and carries
        // on free between some is faired, which turns it into them where a
        // side ends beside a free stretch; a pentagon of five kinds of
        // face, missed only where its corners' faces disagree, never
        // settled and was thrown away, 0.4 s for nothing
        let mut fairing = if laid.layout == Layout::Developed && (met_already || gaps.is_empty()) {
            Fairing {
                rounds: 0,
                step: 0.0,
                settled: true,
            }
        } else {
            fair(
                &mut surface,
                &|i, j| shares[i * nv + j] > INSIDE_SHARE,
                &weight,
                &keep,
                laid.lu,
                laid.lv,
                opts,
            )
        };
        let (mut met, bent, _) = measure(&surface, &samples, &laid.uv, sides.len(), size, opts);
        let (mut guided, _) = guide::measured(&surface, guides.len(), &placed, opts.tolerance);
        let sides_lost =
            !within(&met, bent, opts) && (!fairing.settled || further(&met, &first_met, opts));
        let guides_lost = !guide::met(&guided, opts.tolerance)
            && (!fairing.settled || guide::further(&guided, &first_guided, opts.tolerance));
        // fairing that left it less fair keeps the first solve, unless it
        // met the sides or the guides better ([`crate::fair::unfairness`])
        let rippled = fairing.rounds > 0
            && !further(&first_met, &met, opts)
            && !guide::further(&first_guided, &guided, opts.tolerance)
            && !crate::fair::fairer(&surface, &first, &|u, v| region.contains(u, v));
        if sides_lost || guides_lost || rippled {
            // fairing found no fair answer and let the sides or the guides
            // go, or took them further than the first solve had them, or
            // left it less fair: that surface
            surface = first;
            met = first_met;
            guided = first_guided;
            fairing.rounds = 0;
            // the first solve kept, nothing left unsettled (a fairing given up
            // early stops unsettled, `fair::fair`)
            fairing.settled = true;
        }
        // the lightest net that keeps it, meeting its sides, in curvature
        // too, and its guides as well as it did ([`crate::light`])
        if opts.light {
            let inside = |u: f64, v: f64| region.contains(u, v);
            let mut accept = |light: &Surface| {
                let (m, bent, misses) = measure(light, &samples, &laid.uv, sides.len(), size, opts);
                let (g, guide_misses) =
                    guide::measured(light, guides.len(), &placed, opts.tolerance);
                if no_worse(&m, &met, bent, opts) && guide::no_worse(&g, &guided, opts.tolerance) {
                    Ok(())
                } else {
                    Err(misses.into_iter().chain(guide_misses).collect())
                }
            };
            let anchors: Vec<(DVec2, DVec3)> = samples
                .iter()
                .zip(&laid.uv)
                .filter(|(s, _)| !s.free)
                .map(|(s, uv)| (*uv, s.point))
                .chain(placed.iter().map(|g| (g.uv, g.point)))
                .collect();
            if let Some(light) =
                crate::light::lightest(&surface, &inside, &anchors, opts, &mut accept)
            {
                met = measure(&light, &samples, &laid.uv, sides.len(), size, opts).0;
                guided = guide::measured(&light, guides.len(), &placed, opts.tolerance).0;
                surface = light;
            }
        }
        let free = free_reports(&surface, &gaps, &samples, &laid.uv);
        let q = surface.degree;
        Ok(Fill {
            report: Report {
                spans_u: count(&surface.knots_u, q) - q,
                spans_v: count(&surface.knots_v, q) - q,
                rounds,
                fairing: fairing.rounds,
                step: fairing.step,
                settled: fairing.settled,
                layout: laid.layout,
                corners,
                sides: met,
                free,
                guides: match opts.relax_within {
                    Some(_) => guide::reported(&surface, guides.len(), &placed),
                    None => guided,
                },
            },
            surface,
        })
    }
}

/// Whether the sides `after` reports are met within the tolerances, or
/// at least as well as `before` (`light`'s fills keep what the solve did).
/// `bent`: whether `after` strays from a face's curvature out of the
/// tolerance anywhere (`measure`'s), and then no side may stray further
/// than before.
pub(crate) fn no_worse(
    after: &[SideReport],
    before: &[SideReport],
    bent: bool,
    opts: &Options,
) -> bool {
    after.iter().zip(before).all(|(a, b)| {
        let gap = a.gap <= opts.tolerance || a.gap <= 1.05 * b.gap;
        let angle = match (a.angle, b.angle) {
            (Some(x), Some(y)) => x <= opts.angle_tolerance || x <= 1.05 * y,
            _ => true,
        };
        let curvature = !bent
            || match (a.curvature, b.curvature) {
                (Some(x), Some(y)) => x <= 1.05 * y,
                _ => true,
            };
        gap && angle && curvature
    })
}

/// `knots` with each span holding one of the parameters `at` halved, as
/// many of the widest as keep within `max` spans and none narrower than
/// half a `max`th: where a side is missed the net may be finer than `max`
/// spans across would make it (three tube ends picked apart, missed where
/// a side ends beside a free stretch, met so without fairing); none when there are none to halve.
pub(crate) fn refined_at(
    p: usize,
    knots: &[f64],
    at: impl Iterator<Item = f64>,
    max: usize,
) -> Option<Vec<f64>> {
    let n = count(knots, p);
    let spans = n - p;
    if spans >= max {
        return None;
    }
    let narrowest = 0.5 / max as f64;
    let mut marked: Vec<usize> = at
        .map(|t| find_span(knots, p, t.clamp(0.0, 1.0)))
        .filter(|&s| knots[s + 1] - knots[s] > narrowest * 1.5)
        .collect();
    marked.sort_unstable();
    marked.dedup();
    if marked.is_empty() {
        return None;
    }
    marked.sort_by(|&a, &b| (knots[b + 1] - knots[b]).total_cmp(&(knots[a + 1] - knots[a])));
    marked.truncate(max - spans);
    let mut inner = knots[p + 1..knots.len() - p - 1].to_vec();
    inner.extend(marked.iter().map(|&s| (knots[s] + knots[s + 1]) / 2.0));
    inner.sort_by(f64::total_cmp);
    let mut out = vec![0.0; p + 1];
    out.extend(inner);
    out.extend(std::iter::repeat_n(1.0, p + 1));
    Some(out)
}

/// For each corner (corner k where side k starts and side k - 1 ends),
/// the angle between the faces beside its two sides where they disagree
/// by more than [`DISAGREE`] times the angle tolerance: tangent to both
/// a fill cannot be there. A side met in contact is held tangent to no
/// face, so its corners never disagree, whatever face it gives.
fn disagreements(sides: &[Side], opts: &Options) -> Vec<Option<f64>> {
    let n = sides.len();
    (0..n)
        .map(|k| {
            // no corner where the sides do not meet
            if opts.open && gap_after(sides, (k + n - 1) % n) {
                return None;
            }
            // a side met in contact holds no face, whatever face it gives
            let (before, after) = (&sides[(k + n - 1) % n], &sides[k]);
            let ending = before
                .normals
                .as_ref()
                .filter(|_| !before.contact)?
                .last()?;
            let starting = after.normals.as_ref().filter(|_| !after.contact)?.first()?;
            let cos = ending
                .normalize_or_zero()
                .dot(starting.normalize_or_zero())
                .abs();
            let angle = cos.min(1.0).acos().to_degrees();
            (angle > DISAGREE * opts.angle_tolerance).then_some(angle)
        })
        .collect()
}

/// Whether any corner's faces disagree (`disagreements`).
pub fn disagreeing(sides: &[Side], opts: &Options) -> bool {
    disagreements(sides, opts).iter().any(Option::is_some)
}

/// The sides' points in one loop, each side's last left to the next
/// side's first, with the corners whose faces disagree relaxed; where a
/// side ends away from the next one's start, its last too and free
/// samples straight across to the next, at the sides' mean spacing, and
/// that gap: (the side it follows, its first sample, its last).
fn boundary(sides: &[Side], opts: &Options) -> (Vec<Sample>, Vec<CornerReport>, Vec<Gap>) {
    let n = sides.len();
    let gapped: Vec<bool> = (0..n).map(|k| opts.open && gap_after(sides, k)).collect();
    let spacing = sides.iter().map(|s| chord_params(&s.points).1).sum::<f64>()
        / sides
            .iter()
            .map(|s| s.points.len().max(2) - 1)
            .sum::<usize>()
            .max(1) as f64;
    let mut gaps = Vec::new();
    let lengths: Vec<f64> = sides.iter().map(|s| chord_params(&s.points).1).collect();
    let relaxed = disagreements(sides, opts);
    let corners: Vec<CornerReport> = relaxed
        .iter()
        .enumerate()
        .filter_map(|(side, angle)| angle.map(|angle| CornerReport { side, angle }))
        .collect();
    // level in slope and bend at both ends: the fill's normal field along
    // a side then keeps the face's own bend where it joins the face's
    // normals again, which a ramp level in slope alone broke (0.06 degrees
    // off the face there, a kink in the bend a cubic net follows only on
    // fine spans)
    let ramp = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        x * x * x * (x * (6.0 * x - 15.0) + 10.0)
    };
    // at each relaxed corner, how far each side's face normal turns about
    // the side to the plane the fill must have there ([`turns`])
    let forced: Vec<Option<Turns>> = (0..n)
        .map(|k| relaxed[k].and_then(|_| turns(&sides[(k + n - 1) % n], &sides[k])))
        .collect();
    let runs_on = run_on(sides, &relaxed, &gapped, opts);
    let mut samples = Vec::new();
    for (k, side) in sides.iter().enumerate() {
        let (t, len) = chord_params(&side.points);
        let fade_in = relaxed[k].map(|a| fade(a) * len.min(lengths[(k + n - 1) % n]));
        let fade_out = relaxed[(k + 1) % n].map(|a| fade(a) * len.min(lengths[(k + 1) % n]));
        let kept = side.points.len() - usize::from(!gapped[k]);
        let bend_held = (
            if runs_on[k] { 0.0 } else { BEND_CLEAR },
            if runs_on[(k + 1) % n] {
                1.0
            } else {
                1.0 - BEND_CLEAR
            },
        );
        for (m, point) in side.points.iter().enumerate().take(kept) {
            let s = t[m] * len;
            // the nearer relaxed corner's share of the face's tangency held,
            // and the turn towards its plane: the corner's whole turn and
            // its rate, by the distance from the corner
            let mut tangency = 1.0_f64;
            let mut towards: Option<(f64, f64, f64)> = None;
            if let Some(r) = fade_in {
                let share = ramp(s / r);
                if share < tangency {
                    tangency = share;
                    towards = forced[k].map(|t| (t.starting, t.rate_starting, s));
                }
            }
            if let Some(r) = fade_out {
                let share = ramp((len - s) / r);
                if share < tangency {
                    tangency = share;
                    towards = forced[(k + 1) % n].map(|t| (t.ending, -t.rate_ending, len - s));
                }
            }
            let hint = side.normals.as_ref().map(|v| v[m].normalize_or_zero());
            let face = hint.filter(|_| !side.contact);
            let turn = towards.filter(|_| tangency < 1.0 && face.is_some());
            let normal = match (face, turn) {
                (Some(face), Some((whole, rate, from_corner))) => {
                    let along = (side.points[(m + 1).min(side.points.len() - 1)]
                        - side.points[m.saturating_sub(1)])
                    .normalize_or_zero();
                    let by = (whole + rate * from_corner) * (1.0 - tangency);
                    Some(turned(face, along, by))
                }
                _ => face,
            };
            samples.push(Sample {
                point: *point,
                normal,
                hint,
                beside: side
                    .beside
                    .as_ref()
                    .map(|v| v[m].normalize_or_zero())
                    .filter(|b| *b != DVec3::ZERO),
                form: side
                    .curvature
                    .as_ref()
                    .map(|c| c[m])
                    .filter(|_| normal.is_some()),
                side: k,
                along: t[m],
                tangency,
                bend_held,
                turned: turn.is_some(),
                free: false,
            });
        }
        if gapped[k] {
            let (a, b) = (
                side.points[side.points.len() - 1],
                sides[(k + 1) % n].points[0],
            );
            let count = ((a.distance(b) / spacing).ceil() as usize).max(4);
            let first = samples.len() - 1;
            for m in 1..count {
                samples.push(Sample {
                    point: a.lerp(b, m as f64 / count as f64),
                    normal: None,
                    hint: None,
                    beside: None,
                    form: None,
                    side: k,
                    along: 1.0,
                    tangency: 0.0,
                    bend_held: (BEND_CLEAR, 1.0 - BEND_CLEAR),
                    turned: false,
                    free: true,
                });
            }
            gaps.push(Gap {
                after: k,
                from: first,
                // the next side's first sample, the loop's first after the
                // last side
                to: if k + 1 == n { 0 } else { samples.len() },
            });
        }
    }
    unhint_steep(&mut samples, sides);
    (samples, corners, gaps)
}

/// A side met in contact gives its face to lay the hole out by
/// (`Side::contact`) only where the fill could carry that face on. Where
/// the boundary arrives at the side's first sample, or leaves its last,
/// further than 45 degrees out of the face's tangent plane ([`STEEP`]), the
/// fill leaves the face at an angle there (a web between two plates, the
/// edges' faces square to it), and the developed layout, turning the
/// boundary in the face's plane, kept less than half of that leg and
/// turned the corner by half a turn, one way or the other by rounding: a
/// fill between two such edges came out skewed, and differently for the
/// order they were picked in. Such a side lays out as
/// one with no face does.
fn unhint_steep(samples: &mut [Sample], sides: &[Side]) {
    let count = samples.len();
    for (k, side) in sides.iter().enumerate() {
        if !side.contact {
            continue;
        }
        let mine: Vec<usize> = (0..count)
            .filter(|&i| samples[i].side == k && !samples[i].free)
            .collect();
        let (Some(&first), Some(&last)) = (mine.first(), mine.last()) else {
            continue;
        };
        let steep = |i: usize, leg: DVec3| {
            samples[i]
                .hint
                .is_some_and(|m| m.dot(leg.normalize_or_zero()).abs() > STEEP)
        };
        let arriving = samples[first].point - samples[(first + count - 1) % count].point;
        let leaving = samples[(last + 1) % count].point - samples[last].point;
        if steep(first, arriving) || steep(last, leaving) {
            for &i in &mine {
                samples[i].hint = None;
                samples[i].beside = None;
            }
        }
    }
}

/// How the fill's normal turns from the faces' at a relaxed corner
/// ([`turns`]): the whole turn of each side's face normal about that side
/// to the corner's plane, radians, and the rate the turn changes at along
/// each side there, radians a millimetre the way the side runs.
#[derive(Debug, Clone, Copy)]
struct Turns {
    ending: f64,
    starting: f64,
    rate_ending: f64,
    rate_starting: f64,
}

/// Where the sides `ending` and `starting` meet at a corner whose faces
/// disagree, the plane the fill must have there is the one the two sides
/// span: the surface holds both, so its tangent plane holds both their
/// directions. How far each side's face normal turns about that side,
/// where it arrives at the corner or leaves it, to the normal of that
/// plane, signed about the way the side runs; and how fast each turn
/// goes on changing at the corner. The two sides' normals along them
/// give the surface's shape operator at the corner its two columns, and
/// it is symmetric: W ta · tb = ta · W tb, which the faces' own normals,
/// turned by a constant, do not give (two faces of a pentagon, a
/// cylinder and a sphere, bend differently along the corner's two
/// sides). What the two sides lack of it is made up by the turns' rates,
/// half each: a surface through both sides with a tangent plane and a
/// curvature at the corner then exists, where without it the corner
/// held a crease no net resolves, 5e-4 mm off its sides. None where the
/// sides run straight on (no corner, no plane) or double back.
fn turns(ending: &Side, starting: &Side) -> Option<Turns> {
    let (a, b) = (&ending.points, &starting.points);
    if a.len() < 3 || b.len() < 3 {
        return None;
    }
    let arriving = (a[a.len() - 1] - a[a.len() - 2]).normalize_or_zero();
    let leaving = (b[1] - b[0]).normalize_or_zero();
    let sine = arriving.cross(leaving).length();
    let turn = arriving.angle_between(leaving).to_degrees();
    if !(20.0..=160.0).contains(&turn) || sine < 1e-9 {
        return None;
    }
    let plane = arriving.cross(leaving) / sine;
    // the turn of `face` about `along` to the plane's normal, the nearer
    // sign of it (a tangent plane has no side), and that sign
    let by = |face: DVec3, along: DVec3| -> (f64, f64) {
        let face = face.normalize_or_zero();
        let sign = if plane.dot(face) < 0.0 { -1.0 } else { 1.0 };
        let to = plane * sign;
        (face.cross(to).dot(along).atan2(face.dot(to)), sign)
    };
    let normals_a = ending.normals.as_ref()?;
    let normals_b = starting.normals.as_ref()?;
    let (phi_a, sign_a) = by(normals_a[a.len() - 1], arriving);
    let (phi_b, sign_b) = by(normals_b[0], leaving);
    // how each side's turned normal changes along the side at the corner,
    // the turn held constant: by the last two samples arriving, the
    // first two leaving
    let chord = |p: DVec3, q: DVec3| (q - p).normalize_or_zero();
    let la = a.len() - 1;
    let step_a = a[la].distance(a[la - 1]);
    let step_b = b[1].distance(b[0]);
    if step_a < 1e-12 || step_b < 1e-12 {
        return None;
    }
    let g_a = (turned(normals_a[la], chord(a[la - 1], a[la]), phi_a)
        - turned(normals_a[la - 1], chord(a[la - 2], a[la - 1]), phi_a))
        / step_a;
    let g_b = (turned(normals_b[1], chord(b[1], b[2]), phi_b)
        - turned(normals_b[0], chord(b[0], b[1]), phi_b))
        / step_b;
    // W ta · tb - ta · W tb as the faces leave it, made up by the rates
    let lack = sign_a * g_a.dot(leaving) - sign_b * arriving.dot(g_b);
    let rate = lack / (2.0 * sine);
    Some(Turns {
        ending: phi_a,
        starting: phi_b,
        rate_ending: rate,
        rate_starting: rate,
    })
}

/// The face's normal `face` at a point of a side turned about the side
/// (`along`, unit, the way it runs) by `angle` radians: still square to
/// the side, so a surface through it can have it. Towards a relaxed
/// corner the fill's normal is turned from the face's by more of the
/// corner's own turn ([`turns`]) the nearer the corner, the whole of it
/// there, so that it turns from one face's plane to the other's over the
/// corner's relaxed stretch. Held to each face's own normal right up to
/// the corner, where the two sides' directions force the plane between
/// them, and only ever more softly, the plate turned it there all at
/// once: a box corner cut flat swung 50 degrees in the last 0.4 mm of
/// its sides, a twist no net resolves, and sat 1.6e-3 mm off the corner. Turned towards the corner's normal itself rather
/// than by its angle, a curved side's samples near the corner were held
/// to normals not square to it, which no surface through the side has.
fn turned(face: DVec3, along: DVec3, angle: f64) -> DVec3 {
    let face = (face - along * along.dot(face)).normalize_or_zero();
    if face == DVec3::ZERO {
        return face;
    }
    (face * angle.cos() + along.cross(face) * angle.sin()).normalize_or_zero()
}

/// Whether `after` meets its sides worse than `before` did: a gap or an
/// angle more than doubled and out of the tolerances.
fn further(after: &[SideReport], before: &[SideReport], opts: &Options) -> bool {
    let worst = |m: &[SideReport]| {
        m.iter().fold((0.0_f64, 0.0_f64), |(g, a), s| {
            (g.max(s.gap), a.max(s.angle.unwrap_or(0.0)))
        })
    };
    let ((g1, a1), (g0, a0)) = (worst(after), worst(before));
    g1 > (2.0 * g0).max(opts.tolerance) || a1 > (2.0 * a0).max(opts.angle_tolerance)
}

/// Where the fill carries on free: after which side, between which
/// samples.
struct Gap {
    after: usize,
    from: usize,
    to: usize,
}

/// The free stretches on the fill: straight across the square from where
/// it meets the end of each side that does not meet the next to where it
/// meets that one's start. Where the fill meets them, not where they
/// were laid: fairing may slide the surface along itself under the
/// boundary, and the fill's own curve there would then miss the sides'
/// ends.
fn free_reports(
    surface: &Surface,
    gaps: &[Gap],
    samples: &[Sample],
    uv: &[DVec2],
) -> Vec<FreeReport> {
    let on = |k: usize| {
        let k = k % samples.len();
        nearest(surface, uv[k], samples[k].point).0.to_array()
    };
    gaps.iter()
        .map(|g| FreeReport {
            after: g.after,
            from: on(g.from),
            to: on(g.to),
        })
        .collect()
}

/// The inside of the laid boundary, for telling quickly whether a point
/// of the square is in it: the curve's segments sorted into horizontal
/// bands, a point inside where a ray from it crosses its band's segments
/// an odd number of times.
pub(crate) struct Region {
    bands: Vec<Vec<(DVec2, DVec2)>>,
}

impl Region {
    const BANDS: usize = 256;

    pub(crate) fn new(curve: &[DVec2]) -> Self {
        let mut bands = vec![Vec::new(); Self::BANDS];
        let n = curve.len();
        for k in 0..n {
            let (a, b) = (curve[k], curve[(k + 1) % n]);
            if a.y == b.y {
                continue;
            }
            let lo = Self::band(a.y.min(b.y));
            let hi = Self::band(a.y.max(b.y));
            for band in &mut bands[lo..=hi] {
                band.push((a, b));
            }
        }
        Self { bands }
    }

    fn band(v: f64) -> usize {
        ((v * Self::BANDS as f64) as usize).min(Self::BANDS - 1)
    }

    pub(crate) fn contains(&self, u: f64, v: f64) -> bool {
        let mut inside = false;
        for &(a, b) in &self.bands[Self::band(v.clamp(0.0, 1.0))] {
            if (a.y > v) != (b.y > v) && u < a.x + (v - a.y) * (b.x - a.x) / (b.y - a.y) {
                inside = !inside;
            }
        }
        inside
    }
}

/// How hard a developed boundary's derivative across is pulled, in the
/// face's plane and square to the side, towards the boundary's own length
/// there (the reach a surface laid at its own lengths would have), against
/// the plate's stiffness shared among the samples. The plate alone cuts
/// it short and draws the fill tight along its sides: a junction of tubes
/// sank 0.07 mm just inside its smaller tubes' ends before rising, a lens
/// in its zebra stripes where the seams meet them, and two strips bridged
/// turned within 2 mm of one edge where they now turn over 10. At 0.3 the lens was half a millimetre long, at 1
/// gone; 3 and 10 fill no differently. Its lean along the side is left to
/// the plate: held there too, every side of the junction rippled.
const SPRING: f64 = 1.0;

/// At most this many solves, a side met in curvature on a developed
/// boundary aimed again from each (two to six settle).
const BENDING: usize = 12;

/// How hard a normal turned towards a relaxed corner's plane is held,
/// as a share of the full hold: the turn's rates make up the corner's
/// bend only to first order, with the sides' bend read off their
/// samples, and held in full a pentagon of five kinds of face sat 2.8e-4
/// mm off its sides within a millimetre of its corners, held so
/// 9e-5; at a tenth a box corner cut flat was 1.4e-4
/// off (6.5e-5 in full).
const TURNED: f64 = 0.3;

/// `w` (3 by 3, row-major) times `v`.
fn times(w: &[f64; 9], v: DVec3) -> DVec3 {
    DVec3::new(
        w[0] * v.x + w[1] * v.y + w[2] * v.z,
        w[3] * v.x + w[4] * v.y + w[5] * v.z,
        w[6] * v.x + w[7] * v.y + w[8] * v.z,
    )
}

/// `s` a b, the outer product (3 by 3, row-major).
fn outer(a: DVec3, b: DVec3, s: f64) -> [f64; 9] {
    let (a, b) = (a.to_array(), b.to_array());
    std::array::from_fn(|k| s * a[k / 3] * b[k % 3])
}

/// `s` times the identity (3 by 3).
fn even(s: f64) -> [f64; 9] {
    [s, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, s]
}

/// Adds the penalty (row·P - target)ᵀ w (row·P - target) / |row|² to the
/// first solve's system: its matrix `net` (x, y and z together, or, where
/// `w` weighs them alike, one of them for all three) and right-hand side
/// `rhs` (x, y and z of each point together).
fn pull(net: &mut Net, rhs: &mut [f64], row: &[(usize, f64)], w: &[f64; 9], target: DVec3) {
    let norm2 = if net.dim() == 3 {
        net.hold(row, w)
    } else {
        debug_assert!(w[0] == w[4] && w[4] == w[8], "x, y and z weighed apart");
        net.hold(row, &w[..1])
    };
    let Some(norm2) = norm2 else { return };
    let wt = times(w, target);
    for &(a, v) in row {
        for (k, t) in wt.to_array().into_iter().enumerate() {
            rhs[3 * a + k] += v * t / norm2;
        }
    }
}

/// How hard a developed boundary's tangency is held where it fades
/// towards a relaxed corner (`Sample::tangency` below 1): as the rounds of
/// the solve before this one held it, `RELAX` t / (1 - t) the plate's
/// share, all but free where t fades to nothing, never harder than the
/// points; in full, as hard as the points.
fn fading(tangency: f64, weight: f64, share: f64) -> f64 {
    if tangency >= 1.0 {
        weight
    } else {
        (RELAX * share * tangency / (1.0 - tangency)).min(weight)
    }
}

/// A penalty row the first solve corrects after solving ([`CORRECTED`]):
/// its coefficients on the points, its weights (3 by 3), its target, and
/// the one direction of it that is held where only that is (a developed
/// boundary's tangency, by the normal's part), else the whole.
/// A point's rows for the derivatives along u and v (`Exact::slopes`).
type Slopes = (Vec<(usize, f64)>, Vec<(usize, f64)>);

struct Exact {
    row: Vec<(usize, f64)>,
    w: [f64; 9],
    target: DVec3,
    part: Option<DVec3>,
    /// A point's rows for the derivatives along u and v, for the
    /// surface's normal there: a point is corrected along it alone, its
    /// offset along the surface being where the parameters run, not a gap
    /// (held along the surface too, the plate's sliding under the
    /// boundary was fought and a cap's net came back a third heavier).
    slopes: Option<Slopes>,
}

/// How many times the first solve is corrected: each row held in full has
/// its target moved by what the last solve left of it, and the same
/// factor solves again. A penalty leaves a residual in proportion to the
/// plate's pull against it, whatever the net could do: a pentagon of five
/// kinds of face sat 4e-4 mm off its sides at its relaxed corners, and
/// took more spans for it, where the same net holds them to 1e-4 once
/// the targets are moved. A row the net cannot meet
/// keeps its residual, and the spans are halved there as before; the
/// rounds are few so that such rows are not pushed further.
const CORRECTED: usize = 2;

/// A side met in curvature on a developed boundary: the row the first
/// solve holds (n · S_aa less twice the face's form of the aim and S_a,
/// `q` by point), its scale, the face's form, the derivative across's
/// row, and the aim the form is taken about.
struct Bending {
    q: Vec<(usize, [f64; 3])>,
    norm2: f64,
    form: [f64; 6],
    slope: Vec<(usize, f64)>,
    aim: DVec3,
}

/// What share of the four-sided fill's tangency weight a trimmed fill
/// holds its faces by, on up to [`Options::across_spans`] spans each way. Its boundary runs across its net, not along its edges,
/// and a smooth surface cannot be tangent where the boundary's curvature
/// jumps (a straight wall running on into a round one: its normal along a
/// curve turns by a curvature that is smooth). Held as hard as the
/// four-sided fill holds its edges, on 64 spans, the fill chased those
/// joints with ripples round its rim, each joint as it fell on the net: a
/// cushion on walls round a rounded triangle came back 0.26 to 0.53 mm
/// unlike itself turned a third. Held a tenth as hard on up to 128 spans,
/// 0.014 to 0.046 mm, the ripples gone, and the joints' misses smaller
/// (1.9 to 1.3 degrees on a star's, 1.8 to 0.7 on a rounded rectangle's).
/// The showcase's cushions take 2.2 to 3.7 times as long as on 64 (Star
/// Cushion 0.48 to 1.49 s, with fairing given up early).
const ACROSS_TANGENT: f64 = 0.1;

/// The first solve on knots `ku` along u and `kv` along v: the thin plate
/// of the fill less the surface the boundary was laid from, weighed in
/// full inside the boundary and [`OUTSIDE`] beyond it, each sample's
/// point held by a penalty and, beside a face, the derivative across the
/// boundary held in the face's tangent plane.
///
/// On a projected boundary the derivative is held whole where the
/// layout's surface aims it, in the plane: x, y and z weighed alike and
/// apart, one matrix of the control points for all three. On a developed
/// one it is held by its part along the normal alone (n · S_a = 0, S_a
/// the derivative across), as hard as the points, and pulled softly to
/// the boundary's own length square to the side ([`SPRING`]), its lean
/// along the side the plate's: that ties x, y and z together through the
/// normal, the three solved at once ([`crate::net`]). The
/// rounds of the alternating direction method that held the plane
/// before, x, y and z apart, never settled where knots could not meet
/// every sample's plane, their answer where they stopped (a pentagon of
/// five kinds of face: 600 rounds in curvature). A side met in curvature
/// holds the normal part of the second derivative across as the face
/// bends the derivative across, which on a developed boundary the solve
/// itself moves: aimed again from each solve, the matrix factored once.
#[allow(clippy::too_many_arguments)]
fn solve(
    p: usize,
    ku: &[f64],
    kv: &[f64],
    samples: &[Sample],
    laid: &Laid,
    region: &Region,
    placed: &[Placed],
    opts: &Options,
) -> Result<Surface, Error> {
    let (nu, nv) = (count(ku, p), count(kv, p));
    let developed = laid.layout == Layout::Developed;
    let point = |i: usize, j: usize| i * nv + j;
    let mut net = Net::new(nu, nv, if developed { 3 } else { 1 }, p);
    plate(&mut net, p, ku, kv, laid, region, &point);
    // the plate of the fill less the surface the boundary was laid from:
    // its pull towards that surface, the plate's matrix on its control
    // points (a developed boundary's is none), as hard as the boundary
    // lies on it (`Laid::pull`)
    let base = base_poles(laid, ku, kv, p)?;
    let mut rhs = vec![0.0; 3 * nu * nv];
    if !developed {
        for k in 0..3 {
            let b: Vec<f64> = base.iter().map(|q| q[k] * laid.pull).collect();
            for (a, v) in net.mul(&b).into_iter().enumerate() {
                rhs[3 * a + k] = v;
            }
        }
    }
    // penalties weighed against the plate's mean stiffness, shared among
    // the samples as many as the spans each way
    let share = net.mean_diagonal() * (nu.max(nv) - p) as f64 / samples.len() as f64;
    let weight = opts.tangent_weight * ACROSS_TANGENT * share;
    let count = samples.len();
    let mut bendings: Vec<Bending> = Vec::new();
    let mut exact: Vec<Exact> = Vec::new();
    for (k, (s, uv)) in samples.iter().zip(&laid.uv).enumerate() {
        if s.free {
            continue;
        }
        let (su, sv) = (find_span(ku, p, uv.x), find_span(kv, p, uv.y));
        let bu = ders_basis(ku, p, su, uv.x, 2);
        let bv = ders_basis(kv, p, sv, uv.y, 2);
        let at = |ia: usize, jb: usize| point(su - p + ia, sv - p + jb);
        let points = || (0..=p).flat_map(|ia| (0..=p).map(move |jb| (ia, jb)));
        let row: Vec<(usize, f64)> = points()
            .map(|(ia, jb)| (at(ia, jb), bu[0][ia] * bv[0][jb]))
            .collect();
        // a point is held harder where no face's own tangency is held
        // beside it: none, or one turned towards a relaxed corner's plane,
        // which asks nothing of the plate the point does not
        let hold = if s.normal.is_some() && !s.turned {
            1.0
        } else {
            POSITION_ONLY
        };
        pull(&mut net, &mut rhs, &row, &even(hold * weight), s.point);
        let slope_of = |du: usize, dv: usize| -> Vec<(usize, f64)> {
            points()
                .map(|(ia, jb)| (at(ia, jb), bu[du][ia] * bv[dv][jb]))
                .collect()
        };
        exact.push(Exact {
            row: row.clone(),
            w: even(hold * weight),
            target: s.point,
            part: None,
            slopes: Some((slope_of(1, 0), slope_of(0, 1))),
        });
        let Some(normal) = s.normal else { continue };
        if s.tangency <= 0.0 {
            continue;
        }
        // across the boundary where it is laid, either way
        let across = across_at(&laid.uv, k);
        let aim = if developed {
            // on no surface: into the hole, square to the side in the
            // face's tangent plane, as far as the square reaches that way
            // on the boundary's own lengths
            let reach = DVec2::new(across.x * laid.lu, across.y * laid.lv).length();
            let inwards = region.contains(uv.x + 1e-4 * across.x, uv.y + 1e-4 * across.y);
            into_hole(samples, k, normal) * if inwards { reach } else { -reach }
        } else {
            let h = 1e-6;
            let base_across = (laid.base(uv.x + h * across.x, uv.y + h * across.y)
                - laid.base(uv.x - h * across.x, uv.y - h * across.y))
                / (2.0 * h);
            // lifted along the view into the face's tangent plane: the
            // derivative of the face itself seen as a height over the
            // laid surface, as the layout lays it (turned into the plane
            // instead, a steep side's would be cut short and lean)
            let view = laid.view[k];
            let facing = normal.dot(view);
            let lifted = if facing.abs() > 0.1 {
                base_across - view * (normal.dot(base_across) / facing)
            } else {
                base_across
            };
            lifted - normal * normal.dot(lifted)
        };
        let slope: Vec<(usize, f64)> = points()
            .map(|(ia, jb)| {
                let c = bu[1][ia] * bv[0][jb] * across.x + bu[0][ia] * bv[1][jb] * across.y;
                (at(ia, jb), c)
            })
            .collect();
        // a normal turned towards a relaxed corner's plane is held at
        // [`TURNED`] of the full hold, the face's own where it is not
        // turned fading out ([`fading`])
        let held = if s.turned {
            (weight * TURNED).max(fading(s.tangency, weight, share))
        } else {
            fading(s.tangency, weight, share)
        };
        if developed {
            // its normal part held, its part square to the side pulled to
            // the boundary's own length, its lean along the side free
            let e = aim.normalize_or_zero();
            let mut w = outer(normal, normal, held);
            for (x, y) in w.iter_mut().zip(outer(e, e, SPRING * share)) {
                *x += y;
            }
            pull(&mut net, &mut rhs, &slope, &w, aim);
            if held >= weight {
                exact.push(Exact {
                    row: slope.clone(),
                    w,
                    target: aim,
                    part: Some(normal),
                    slopes: None,
                });
            }
        } else {
            // held as hard as the points where the layout's surface aims
            // it, and the less near a relaxed corner it is not turned to
            pull(&mut net, &mut rhs, &slope, &even(held), aim);
            if held >= weight {
                exact.push(Exact {
                    row: slope.clone(),
                    w: even(held),
                    target: aim,
                    part: None,
                    slopes: None,
                });
            }
        }
        if let Some(face) = curving(s) {
            // the second derivative across, its part along the normal bent
            // as the face beside bends the derivative across
            let (xx, xy, yy) = (
                across.x * across.x,
                2.0 * across.x * across.y,
                across.y * across.y,
            );
            let bend: Vec<(usize, f64)> = points()
                .map(|(ia, jb)| {
                    let c = bu[2][ia] * bv[0][jb] * xx
                        + bu[1][ia] * bv[1][jb] * xy
                        + bu[0][ia] * bv[2][jb] * yy;
                    (at(ia, jb), c)
                })
                .collect();
            if developed {
                // n · S_aa = II(S_a, S_a), II the face's form: about the
                // aim a, II(S_a, S_a) = 2 II(a, S_a) - II(a, a) + II(S_a -
                // a, S_a - a); the first two held with n · S_aa in the
                // matrix, the last, small while S_a keeps near a, aimed
                // from each solve (aimed whole from each, the bend grew
                // with the square of S_a's length, held only softly, and
                // ran away: two strips' fill came back infinite)
                let g = DVec3::new(
                    form(&face, aim, DVec3::X),
                    form(&face, aim, DVec3::Y),
                    form(&face, aim, DVec3::Z),
                );
                let q: Vec<(usize, [f64; 3])> = bend
                    .iter()
                    .zip(&slope)
                    .map(|(&(a, c2), &(_, c1))| (a, (normal * c2 - g * (2.0 * c1)).to_array()))
                    .collect();
                let norm2 = bend.iter().map(|(_, c)| c * c).sum::<f64>();
                if norm2 > 1e-24 {
                    net.hold_vectors(&q, weight, norm2);
                    bendings.push(Bending {
                        q,
                        norm2,
                        form: face,
                        slope: slope.clone(),
                        aim,
                    });
                }
            } else {
                // the laid surface's second derivative in the plane, the
                // face's bend along the normal, the derivative across held
                // where it is aimed
                let h = 1e-4;
                let base_bend = (laid.base(uv.x + h * across.x, uv.y + h * across.y)
                    - laid.base(uv.x, uv.y) * 2.0
                    + laid.base(uv.x - h * across.x, uv.y - h * across.y))
                    / (h * h);
                let target =
                    base_bend - normal * normal.dot(base_bend) + normal * form(&face, aim, aim);
                pull(&mut net, &mut rhs, &bend, &even(weight), target);
            }
        }
        // and along the side where it ends beside a free stretch: there
        // its points hold it from one way only, and the fill leaned out
        // of the face's plane along it, three tube ends picked apart
        // missing their faces at their ends by 0.34 degrees where across
        // they met them within 0.06 (0.12 held so; held so all along
        // every side, a junction of tubes came back lumpier)
        // (free stretches lie only on developed boundaries)
        let near_free = (1..=FREE_ENDS)
            .any(|d| samples[(k + d) % count].free || samples[(k + count - d) % count].free);
        if developed && near_free {
            let prev = (k + count - 1) % count;
            let next = (k + 1) % count;
            let prev = if samples[prev].free { k } else { prev };
            let next = if samples[next].free { k } else { next };
            let step = laid.uv[next] - laid.uv[prev];
            if step.length() > 1e-12 {
                let along = step.normalize();
                let row: Vec<(usize, f64)> = points()
                    .map(|(ia, jb)| {
                        let c = bu[1][ia] * bv[0][jb] * along.x + bu[0][ia] * bv[1][jb] * along.y;
                        (at(ia, jb), c)
                    })
                    .collect();
                let w = outer(normal, normal, held);
                pull(&mut net, &mut rhs, &row, &w, DVec3::ZERO);
                if held >= weight {
                    exact.push(Exact {
                        row,
                        w,
                        target: DVec3::ZERO,
                        part: Some(normal),
                        slopes: None,
                    });
                }
            }
        }
    }
    // the guides' points, held where they were placed as hard as a side's
    // point held in position alone ([`crate::guide`])
    for g in placed {
        let (su, sv) = (find_span(ku, p, g.uv.x), find_span(kv, p, g.uv.y));
        let bu = ders_basis(ku, p, su, g.uv.x, 1);
        let bv = ders_basis(kv, p, sv, g.uv.y, 1);
        let row: Vec<(usize, f64)> = (0..=p)
            .flat_map(|ia| (0..=p).map(move |jb| (ia, jb)))
            .map(|(ia, jb)| (point(su - p + ia, sv - p + jb), bu[0][ia] * bv[0][jb]))
            .collect();
        // a relaxed guide's spring ([`guide::springs`]) weighs the gap itself,
        // not the gap over its row's length, and is never made exact
        if let Some(k) = g.soft {
            let w = k * row.iter().map(|(_, c)| c * c).sum::<f64>();
            pull(&mut net, &mut rhs, &row, &even(w), g.point);
            continue;
        }
        pull(
            &mut net,
            &mut rhs,
            &row,
            &even(POSITION_ONLY * weight),
            g.point,
        );
        let slope_of = |du: usize, dv: usize| -> Vec<(usize, f64)> {
            (0..=p)
                .flat_map(|ia| (0..=p).map(move |jb| (ia, jb)))
                .map(|(ia, jb)| (point(su - p + ia, sv - p + jb), bu[du][ia] * bv[dv][jb]))
                .collect()
        };
        exact.push(Exact {
            row,
            w: even(POSITION_ONLY * weight),
            target: g.point,
            part: None,
            slopes: Some((slope_of(1, 0), slope_of(0, 1))),
        });
    }
    let factor = net.factor()?;
    let solved = |rhs: &[f64]| -> Vec<DVec3> {
        if net.dim() == 3 {
            factor
                .solve(&net, rhs)
                .chunks_exact(3)
                .map(|c| DVec3::new(c[0], c[1], c[2]))
                .collect()
        } else {
            let each =
                [0, 1, 2].map(|k| -> Vec<f64> { rhs[k..].iter().step_by(3).copied().collect() });
            let solved = factor.solve_each(&net, &each);
            (0..nu * nv)
                .map(|a| DVec3::new(solved[0][a], solved[1][a], solved[2][a]))
                .collect()
        }
    };
    // the bends' remainders, II(S_a - a, S_a - a), nought first, then as
    // each solve's derivatives across have them, until they settle
    let size = (laid.lu * laid.lv).sqrt();
    let mut rests: Vec<f64> = vec![0.0; bendings.len()];
    let with_bends = |rhs: &[f64], rests: &[f64]| -> Vec<f64> {
        let mut r = rhs.to_vec();
        for (b, rest) in bendings.iter().zip(rests) {
            let target = rest - form(&b.form, b.aim, b.aim);
            for &(a, q) in &b.q {
                for (k, qk) in q.into_iter().enumerate() {
                    r[3 * a + k] += weight * qk * target / b.norm2;
                }
            }
        }
        r
    };
    let mut poles = solved(&with_bends(&rhs, &rests));
    // the rows held in full, corrected by what the solve left of them
    // ([`CORRECTED`]): a row's target moved by its residual, in the one
    // direction it holds or every way
    for _ in 0..CORRECTED {
        let mut largest = 0.0_f64;
        for e in &exact {
            let norm2: f64 = e.row.iter().map(|(_, v)| v * v).sum();
            if norm2 < 1e-24 {
                continue;
            }
            let got: DVec3 = e.row.iter().map(|&(a, v)| poles[a] * v).sum();
            let r = got - e.target;
            let along =
                |row: &[(usize, f64)]| -> DVec3 { row.iter().map(|&(a, v)| poles[a] * v).sum() };
            let part = match (&e.part, &e.slopes) {
                (Some(n), _) => Some(*n),
                (None, Some((du, dv))) => {
                    let n = along(du).cross(along(dv)).normalize_or_zero();
                    (n != DVec3::ZERO).then_some(n)
                }
                (None, None) => None,
            };
            let shift = match part {
                Some(n) => -n * n.dot(r),
                None => -r,
            };
            // only a row out of its tolerance: a point further than the
            // distance tolerance, a derivative turned further than the
            // angle tolerance (every row corrected, a cap on a ball was
            // followed into the last micron and its refit came back a
            // third heavier)
            let out = if e.slopes.is_some() {
                shift.length() > opts.tolerance
            } else {
                shift.length() > got.length().max(1e-300) * opts.angle_tolerance.to_radians()
            };
            if !out {
                continue;
            }
            largest = largest.max(shift.length());
            let ws = times(&e.w, shift);
            for &(a, v) in &e.row {
                for (k, t) in ws.to_array().into_iter().enumerate() {
                    rhs[3 * a + k] += v * t / norm2;
                }
            }
        }
        if largest < 0.1 * opts.tolerance {
            break;
        }
        poles = solved(&with_bends(&rhs, &rests));
    }
    for _ in 1..BENDING {
        if bendings.is_empty() {
            break;
        }
        // how far the remainders would move, as curvatures across
        let mut moved = 0.0_f64;
        for (b, rest) in bendings.iter().zip(&mut rests) {
            let d: DVec3 = b.slope.iter().map(|&(c, v)| poles[c] * v).sum();
            let off = d - b.aim;
            let now = form(&b.form, off, off);
            let speed = d.length_squared().max(1e-300);
            let want = form(&b.form, d, d);
            let allowed = opts.curvature_tolerance * (want / speed).abs().max(1.0 / size.max(1e-9));
            moved = moved.max((now - *rest).abs() / speed / allowed);
            *rest = now;
        }
        if moved < 0.1 {
            break;
        }
        poles = solved(&with_bends(&rhs, &rests));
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

/// A knot span's Gauss points along one direction ((p + 1) of them):
/// their parameters, their weights with the span's half width folded in,
/// the basis functions' values and first two derivatives there
/// (`ders[g][d][a]`), the Gram matrices of each over the span
/// (`gram[d][a * (p + 1) + b]`), and the first control point its
/// functions belong to.
struct SpanBasis {
    first: usize,
    at: Vec<f64>,
    weight: Vec<f64>,
    ders: Vec<Vec<Vec<f64>>>,
    gram: [Vec<f64>; 3],
}

fn spans_basis(knots: &[f64], p: usize, nodes: &[f64], weights: &[f64]) -> Vec<SpanBasis> {
    let m = p + 1;
    (p..count(knots, p))
        .filter(|&s| knots[s + 1] > knots[s])
        .map(|s| {
            let (t0, t1) = (knots[s], knots[s + 1]);
            let half = (t1 - t0) / 2.0;
            let at: Vec<f64> = nodes.iter().map(|x| (t0 + t1) / 2.0 + half * x).collect();
            let weight: Vec<f64> = weights.iter().map(|w| half * w).collect();
            let ders: Vec<Vec<Vec<f64>>> =
                at.iter().map(|&t| ders_basis(knots, p, s, t, 2)).collect();
            let mut gram = [vec![0.0; m * m], vec![0.0; m * m], vec![0.0; m * m]];
            for (w, d) in weight.iter().zip(&ders) {
                for (g, dk) in gram.iter_mut().zip(d) {
                    for a in 0..m {
                        for b in 0..m {
                            g[a * m + b] += w * dk[a] * dk[b];
                        }
                    }
                }
            }
            SpanBasis {
                first: s - p,
                at,
                weight,
                ders,
                gram,
            }
        })
        .collect()
}

/// Adds the thin plate of the fill on knots `ku` by `kv` to `a`, its
/// unknowns numbered by `index`, weighed in full inside `region` and
/// [`OUTSIDE`] beyond it at each of a span's Gauss points. The basis
/// functions are worked out once a span along each direction; a span all
/// inside or all outside then adds its two directions' Gram matrices
/// crossed, the energy separating there, and only a span the boundary
/// crosses sums its points one by one (most spans are one or the other:
/// the point by point sum took 90 ms on 64 spans).
fn plate(
    a: &mut impl Sink,
    p: usize,
    ku: &[f64],
    kv: &[f64],
    laid: &Laid,
    region: &Region,
    index: &dyn Fn(usize, usize) -> usize,
) {
    let (lu, lv) = (laid.lu, laid.lv);
    let (cuu, cuv, cvv) = (lv / (lu * lu * lu), 2.0 / (lu * lv), lu / (lv * lv * lv));
    let (nodes, weights) = gauss_legendre(p + 1);
    let along_u = spans_basis(ku, p, &nodes, &weights);
    let along_v = spans_basis(kv, p, &nodes, &weights);
    let m = p + 1;
    let local = m * m;
    let mut e = vec![0.0; local * local];
    let mut inside = vec![false; local];
    // over one u point, the v direction's Gram matrices, each point weighed
    let mut h = [vec![0.0; local], vec![0.0; local], vec![0.0; local]];
    for su in &along_u {
        for sv in &along_v {
            for (gu, &u) in su.at.iter().enumerate() {
                for (gv, &v) in sv.at.iter().enumerate() {
                    inside[gu * m + gv] = region.contains(u, v);
                }
            }
            let all_in = inside.iter().all(|&x| x);
            if all_in || inside.iter().all(|&x| !x) {
                let w = if all_in { 1.0 } else { OUTSIDE };
                let (gu, gv) = (&su.gram, &sv.gram);
                for ka in 0..local {
                    let (ia, ja) = (ka / m, ka % m);
                    for kb in 0..=ka {
                        let (ib, jb) = (kb / m, kb % m);
                        let (x, y) = (ia * m + ib, ja * m + jb);
                        e[ka * local + kb] = w
                            * (cuu * gu[2][x] * gv[0][y]
                                + cuv * gu[1][x] * gv[1][y]
                                + cvv * gu[0][x] * gv[2][y]);
                    }
                }
            } else {
                e.fill(0.0);
                for (gu, (&wu, du)) in su.weight.iter().zip(&su.ders).enumerate() {
                    for hd in h.iter_mut() {
                        hd.fill(0.0);
                    }
                    for (gv, (&wv, dv)) in sv.weight.iter().zip(&sv.ders).enumerate() {
                        let w = wv * if inside[gu * m + gv] { 1.0 } else { OUTSIDE };
                        for (hd, dk) in h.iter_mut().zip(dv) {
                            for b in 0..m {
                                for c in 0..m {
                                    hd[b * m + c] += w * dk[b] * dk[c];
                                }
                            }
                        }
                    }
                    for ka in 0..local {
                        let (ia, ja) = (ka / m, ka % m);
                        for kb in 0..=ka {
                            let (ib, jb) = (kb / m, kb % m);
                            let y = ja * m + jb;
                            e[ka * local + kb] += wu
                                * (cuu * du[2][ia] * du[2][ib] * h[0][y]
                                    + cuv * du[1][ia] * du[1][ib] * h[1][y]
                                    + cvv * du[0][ia] * du[0][ib] * h[2][y]);
                        }
                    }
                }
            }
            for ka in 0..local {
                let r = index(su.first + ka / m, sv.first + ka % m);
                for kb in 0..=ka {
                    let c = index(su.first + kb / m, sv.first + kb % m);
                    a.add(r, c, e[ka * local + kb]);
                }
            }
        }
    }
}

/// The way into the hole at sample `k` of a tangent side: square to the
/// side in the face's tangent plane, away from the face beside where the
/// side says where it lies, else towards the boundary's middle.
fn into_hole(samples: &[Sample], k: usize, normal: DVec3) -> DVec3 {
    let n = samples.len();
    let along = samples[(k + 1) % n].point - samples[(k + n - 1) % n].point;
    let across = normal.cross(along).normalize_or_zero();
    let away = match samples[k].beside {
        Some(b) => -b,
        None => samples.iter().map(|s| s.point).sum::<DVec3>() / n as f64 - samples[k].point,
    };
    if across.dot(away) < 0.0 {
        -across
    } else {
        across
    }
}

/// The control points, u-major, of the surface on knots `ku` by `kv`
/// nearest the one the boundary was laid from, in least squares over the
/// square, four points a span: its rows first, then their columns. A
/// developed boundary lies on no surface: the fill is a plate of its own.
fn base_poles(laid: &Laid, ku: &[f64], kv: &[f64], p: usize) -> Result<Vec<DVec3>, Error> {
    let (nu, nv) = (count(ku, p), count(kv, p));
    if laid.layout == Layout::Developed {
        return Ok(vec![DVec3::ZERO; nu * nv]);
    }
    let along = |knots: &[f64]| -> Vec<f64> {
        let mut ts: Vec<f64> = (p..count(knots, p))
            .filter(|&s| knots[s + 1] > knots[s])
            .flat_map(|s| {
                (0..4).map(move |k| knots[s] + (knots[s + 1] - knots[s]) * k as f64 / 4.0)
            })
            .collect();
        ts.push(1.0);
        ts
    };
    let (tu, tv) = (along(ku), along(kv));
    // the rows are fitted at the same places all, and so are the columns
    let ends = |fit: &CurveFit, points: &[DVec3]| {
        fit.fit(points, &points[..1], &points[points.len() - 1..])
    };
    let along_u = CurveFit::new(ku, p, &tu, 1, 1)?;
    let rows: Vec<Vec<DVec3>> = tv
        .iter()
        .map(|&v| {
            let points: Vec<DVec3> = tu.iter().map(|&u| laid.base(u, v)).collect();
            ends(&along_u, &points)
        })
        .collect();
    let along_v = CurveFit::new(kv, p, &tv, 1, 1)?;
    let mut poles = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        let column: Vec<DVec3> = rows.iter().map(|r| r[i]).collect();
        poles.extend(ends(&along_v, &column));
    }
    Ok(poles)
}

/// The parameters of the point of `surface` nearest `target`, by Newton's
/// method from `start`, and its distance.
pub(crate) fn nearest(surface: &Surface, start: DVec2, target: DVec3) -> (DVec2, f64) {
    let mut q = start;
    for _ in 0..8 {
        let [s, su, sv, suu, suv, svv] = surface.second(q.x, q.y);
        let r = s - target;
        let g = DVec2::new(su.dot(r), sv.dot(r));
        let (a, b, d) = (
            su.dot(su) + suu.dot(r),
            su.dot(sv) + suv.dot(r),
            sv.dot(sv) + svv.dot(r),
        );
        let det = a * d - b * b;
        if det <= 0.0 {
            break;
        }
        let step = DVec2::new(d * g.x - b * g.y, a * g.y - b * g.x) / det;
        q = (q - step).clamp(DVec2::ZERO, DVec2::ONE);
        if step.length() < 1e-12 {
            break;
        }
    }
    (q, surface.point(q.x, q.y).distance(target))
}

/// How close each of the `count` sides came: the largest distance from
/// its samples to the surface, and the largest angle to the faces beside
/// them there, away from relaxed corners. Measured where each sample's
/// nearest point is, not where it was laid: fairing may slide the
/// surface along itself under the boundary, which moves no edge.
///
/// Where a side is met in curvature, also how far the fill's normal
/// curvature across it strays from the face's, square to the side in
/// the tangent plane, away from its ends (`curving`); and whether any
/// sample is out of [`Options::curvature_tolerance`] on a hole `size`
/// across. And where in the square the samples out of the tolerances
/// lie, for finer knots there.
fn measure(
    surface: &Surface,
    samples: &[Sample],
    uv: &[DVec2],
    count: usize,
    size: f64,
    opts: &Options,
) -> (Vec<SideReport>, bool, Vec<DVec2>) {
    let mut sides = vec![
        SideReport {
            gap: 0.0,
            angle: None,
            curvature: None,
        };
        count
    ];
    let mut bent = false;
    let mut misses = Vec::new();
    for (k, (s, q)) in samples.iter().zip(uv).enumerate() {
        if s.free {
            continue;
        }
        let (at, gap) = nearest(surface, *q, s.point);
        let side = &mut sides[s.side];
        side.gap = side.gap.max(gap);
        let mut missed = gap > opts.tolerance;
        if let Some(normal) = s.normal {
            let counted = if s.tangency >= 1.0 {
                let cos = surface.normal(at.x, at.y).dot(normal).abs().min(1.0);
                cos.acos().to_degrees()
            } else {
                0.0
            };
            missed |= counted > opts.angle_tolerance;
            side.angle = Some(side.angle.unwrap_or(0.0).max(counted));
        }
        if let (Some(normal), Some(w)) = (s.normal, curving(s)) {
            let second = surface.second(at.x, at.y);
            let across = across_at(uv, k);
            let along = second[1] * across.y - second[2] * across.x;
            let d = normal.cross(along).normalize_or_zero();
            let wanted = form(&w, d, d);
            let off = (normal_curvature(&second, normal, d) - wanted).abs();
            side.curvature = Some(side.curvature.unwrap_or(0.0).max(off));
            let out = !curvature_met(off, wanted, size, opts);
            bent |= out;
            missed |= out;
        }
        if missed {
            misses.push(*q);
        }
    }
    (sides, bent, misses)
}

/// How much of a control point's basis function must lie inside the
/// boundary for fairing to move it. Less, and its equation is mostly the
/// outside's, where the surface only carries on: such a point would
/// rather fair the extension than the fill (a star in a dome: a point a
/// thousandth inside moved 46 mm in a round), and on a boundary held in
/// position only the rounds never settle (a bare saddle curve). Held
/// where the first solve put it, near the surface the boundary was laid
/// from, it costs the inside nothing: a pentagon in a ball 0.0007 mm off
/// it held so, 0.002 moving.
const INSIDE_SHARE: f64 = 0.05;

/// How much fairing's equations weigh outside the boundary, against 1
/// inside. A control point that only grazes the inside is then held by
/// the outside part of its equation too: weighed nothing there, it barely
/// touches the inside or the sides' penalties, its equation keeps a term
/// from the boundary that nothing balances, and it drifts round after
/// round (a pentagon in a ball: 1.7 µm a round, never settling). A
/// hundredth bends the inside towards the outside's fairness (0.005 mm
/// off the ball where a thousandth is 0.002); a ten-thousandth lets the
/// drift back.
const FAIR_OUTSIDE: f64 = 1e-3;

/// The knot spans, u-major, with a Gauss point inside the boundary or a
/// neighbour (by a side or a corner) that has one.
fn near_spans(surface: &Surface, region: &Region) -> Vec<bool> {
    let p = surface.degree;
    let (su_count, sv_count) = (surface.nu - p, surface.nv - p);
    let (ku, kv) = (&surface.knots_u, &surface.knots_v);
    let (nodes, _) = gauss_legendre(p + 1);
    let at = |x: f64, k: &[f64], s: usize| (k[s] + k[s + 1]) / 2.0 + (k[s + 1] - k[s]) / 2.0 * x;
    let inside: Vec<bool> = (0..su_count)
        .flat_map(|a| (0..sv_count).map(move |b| (a, b)))
        .map(|(a, b)| {
            nodes.iter().any(|&xu| {
                nodes
                    .iter()
                    .any(|&xv| region.contains(at(xu, ku, a + p), at(xv, kv, b + p)))
            })
        })
        .collect();
    let mut near = inside.clone();
    for a in 0..su_count {
        for b in 0..sv_count {
            if inside[a * sv_count + b] {
                for da in a.saturating_sub(1)..=(a + 1).min(su_count - 1) {
                    for db in b.saturating_sub(1)..=(b + 1).min(sv_count - 1) {
                        near[da * sv_count + db] = true;
                    }
                }
            }
        }
    }
    near
}

/// How much of each control point's basis function (by its integral)
/// lies inside the boundary, u-major: fairing moves those with more than
/// [`INSIDE_SHARE`].
fn shares(surface: &Surface, region: &Region) -> Vec<f64> {
    let p = surface.degree;
    let (nu, nv) = (surface.nu, surface.nv);
    let (ku, kv) = (&surface.knots_u, &surface.knots_v);
    let (nodes, weights) = gauss_legendre(p + 1);
    let (mut inside, mut all) = (vec![0.0; nu * nv], vec![0.0; nu * nv]);
    for su in p..nu {
        for sv in p..nv {
            let (u0, u1, v0, v1) = (ku[su], ku[su + 1], kv[sv], kv[sv + 1]);
            for (xu, wu) in nodes.iter().zip(&weights) {
                let u = (u0 + u1) / 2.0 + (u1 - u0) / 2.0 * xu;
                let bu = ders_basis(ku, p, su, u, 0);
                for (xv, wv) in nodes.iter().zip(&weights) {
                    let v = (v0 + v1) / 2.0 + (v1 - v0) / 2.0 * xv;
                    let bv = ders_basis(kv, p, sv, v, 0);
                    let area = (u1 - u0) * (v1 - v0) * wu * wv;
                    let within = region.contains(u, v);
                    for (a, fu) in bu[0].iter().enumerate() {
                        for (b, fv) in bv[0].iter().enumerate() {
                            let c = (su - p + a) * nv + sv - p + b;
                            all[c] += fu * fv * area;
                            if within {
                                inside[c] += fu * fv * area;
                            }
                        }
                    }
                }
            }
        }
    }
    inside
        .iter()
        .zip(&all)
        .map(|(i, a)| if *a > 0.0 { i / a } else { 0.0 })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_spans_a_side_is_missed_in_are_halved() {
        // two misses in one span and one in another: those two halved, the
        // rest as they were
        let knots = clamped_uniform(3, 16);
        let finer = refined_at(3, &knots, [0.51, 0.52, 0.9].into_iter(), 64).unwrap();
        assert_eq!(count(&finer, 3) - 3, 18);
        assert!(finer.contains(&0.53125) && finer.contains(&0.90625));
        // none past the most spans, nor narrower than half one of them: a span as wide as one of 64 halved once
        // more where a side is missed, not again
        assert!(refined_at(3, &clamped_uniform(3, 64), [0.5].into_iter(), 64).is_none());
        assert!(refined_at(3, &knots, std::iter::empty(), 64).is_none());
        let at = || [0.5].into_iter();
        let once = refined_at(3, &clamped_uniform(3, 32), at(), 64).unwrap();
        let twice = refined_at(3, &once, at(), 64).unwrap();
        assert!(twice.contains(&(0.5 + 1.0 / 128.0)));
        assert!(refined_at(3, &twice, at(), 64).is_none());
    }

    #[test]
    fn the_region_is_the_inside_of_its_curve() {
        // an L: the square [0.1, 0.9]² less its upper right quarter
        let corners = [
            DVec2::new(0.1, 0.1),
            DVec2::new(0.9, 0.1),
            DVec2::new(0.9, 0.5),
            DVec2::new(0.5, 0.5),
            DVec2::new(0.5, 0.9),
            DVec2::new(0.1, 0.9),
        ];
        let curve: Vec<DVec2> = (0..6)
            .flat_map(|k| {
                let (a, b) = (corners[k], corners[(k + 1) % 6]);
                (0..20).map(move |m| a.lerp(b, m as f64 / 20.0))
            })
            .collect();
        let region = Region::new(&curve);
        assert!(region.contains(0.3, 0.3));
        assert!(region.contains(0.7, 0.3));
        assert!(region.contains(0.3, 0.7));
        assert!(!region.contains(0.7, 0.7));
        assert!(!region.contains(0.05, 0.5));
        assert!(!region.contains(0.95, 0.2));
    }

    /// The side from `a` to `b` through `f(t)`, 65 points, with `n(t)`'s
    /// normals if given.
    fn side(f: &dyn Fn(f64) -> DVec3, n: Option<&dyn Fn(f64) -> DVec3>) -> Side {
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

    /// Five great-circle arcs round a hole 30 degrees from the pole of a
    /// ball of radius 100, tangent to the ball.
    fn pentagon_in_a_ball() -> Vec<Side> {
        let corner = |k: usize| {
            let a = std::f64::consts::TAU * k as f64 / 5.0 + 0.3;
            let polar = 30f64.to_radians();
            DVec3::new(polar.sin() * a.cos(), polar.sin() * a.sin(), polar.cos())
        };
        (0..5)
            .map(|k| {
                let (a, b) = (corner(k), corner(k + 1));
                let arc = move |t: f64| a.lerp(b, t).normalize();
                side(&|t| arc(t) * 100.0, Some(&arc))
            })
            .collect()
    }

    #[test]
    fn a_pentagon_in_a_ball_comes_back_the_ball() {
        // laid on the sphere, met within the tolerances, and the ball
        // again inside; refitted onto a net of degree 5 lighter than 11 by
        // 11 control points, where it is solved on 35 by 35
        let opts = Options::default();
        let fill = crate::fill(&pentagon_in_a_ball(), &opts).unwrap();
        assert_eq!(fill.report.layout, crate::lay::Layout::Sphere);
        for s in &fill.report.sides {
            assert!(s.gap <= opts.tolerance, "{s:?}");
            assert!(s.angle.unwrap() <= opts.angle_tolerance, "{s:?}");
        }
        let s = &fill.surface;
        assert_eq!(s.degree, crate::light::DEGREE);
        assert!(s.nu * s.nv < 11 * 11, "{} by {}", s.nu, s.nv);
        // within 20 degrees of the pole, well inside the pentagon
        let mut checked = 0;
        for i in 0..=40 {
            for j in 0..=40 {
                let q = s.point(i as f64 / 40.0, j as f64 / 40.0);
                if q.normalize().z > 20f64.to_radians().cos() {
                    assert!((q.length() - 100.0).abs() < 0.005, "{}", q.length() - 100.0);
                    checked += 1;
                }
            }
        }
        assert!(checked > 50);
    }

    /// A cap on a cone's rim of radius 15, the cone running down from it,
    /// its radius growing by `flare` a mm down (0 a tube, less than 0 a
    /// cup flaring out to the rim): the rim's circle, the cone's normals,
    /// and the way down it beside.
    fn rim(flare: f64) -> Side {
        let r = 15.0;
        let at = move |t: f64| {
            let a = std::f64::consts::TAU * t;
            DVec3::new(r * a.cos(), r * a.sin(), 0.0)
        };
        let normal = move |t: f64| (at(t) / r + DVec3::Z * flare).normalize();
        let mut rim = side(&at, Some(&normal));
        let down = |p: &DVec3| (DVec3::NEG_Z + *p / r * flare).normalize();
        rim.beside = Some(rim.points.iter().map(down).collect());
        rim
    }

    /// Where the fill is, inside its rim: the points of its net's middle.
    fn middle(fill: &crate::Fill) -> DVec3 {
        fill.surface.point(0.5, 0.5)
    }

    #[test]
    fn a_point_beside_the_rim_is_out_of_reach() {
        // A tube's cap through a point 5 above where the
        // half ball tops out, and a point far out beside the tube, level
        // with its rim: the fill passes through the first, and the second
        // is none of its business (no gap), its nearest place on the fill
        // the rim the side holds
        let guides = [
            crate::Guide {
                points: vec![DVec3::new(0.0, 0.0, 20.0)],
            },
            crate::Guide {
                points: vec![DVec3::new(100.0, 0.0, 0.0)],
            },
        ];
        let fill = crate::fill_through(&[rim(0.0)], &guides, &Options::default()).unwrap();
        let r = &fill.report;
        assert!(r.guides[0].gap.is_some_and(|g| g < 1e-4), "{:?}", r.guides);
        assert_eq!(r.guides[1].gap, None, "{:?}", r.guides);
        assert!(r.sides.iter().all(|s| s.gap < 1e-4), "{:?}", r.sides);
    }

    #[test]
    fn a_tube_is_capped_by_a_half_ball_away_from_it() {
        // its rim lies on the equator of the ball its normals meet the
        // middle of, and normals alone cannot say which half is the hole
        // (a flat disc came back, 90° off); the tube
        // beside it does
        let opts = Options::default();
        let fill = crate::fill(&[rim(0.0)], &opts).unwrap();
        assert_eq!(fill.report.layout, crate::lay::Layout::Sphere);
        let met = &fill.report.sides[0];
        assert!(met.angle.unwrap() <= opts.angle_tolerance, "{met:?}");
        let top = middle(&fill);
        assert!((top - DVec3::Z * 15.0).length() < 0.01, "{top}");
        // the tube above instead: the cap hangs under it
        let mut under = rim(0.0);
        for b in under.beside.as_mut().unwrap() {
            *b = -*b;
        }
        let fill = crate::fill(&[under], &opts).unwrap();
        assert!((middle(&fill) + DVec3::Z * 15.0).length() < 0.01);
    }

    #[test]
    fn a_fill_comes_back_on_the_lightest_net_that_keeps_it() {
        // A cap on a tube, solved on 32 spans each way, comes back on a
        // lighter quintic net, its middle where the solve put it and its
        // rim met as before; asked not to, on the solve's own net; and a
        // flat hole on one span
        let opts = Options::default();
        let light = crate::fill(&[rim(0.0)], &opts).unwrap();
        let solved = crate::fill(
            &[rim(0.0)],
            &Options {
                light: false,
                ..opts.clone()
            },
        )
        .unwrap();
        assert_eq!(solved.surface.degree, 3);
        assert_eq!(solved.surface.nu * solved.surface.nv, 35 * 35);
        assert_eq!(light.surface.degree, crate::light::DEGREE);
        assert!(
            light.surface.nu * light.surface.nv < 35 * 35,
            "{} by {}",
            light.surface.nu,
            light.surface.nv
        );
        let met = &light.report.sides[0];
        assert!(met.gap <= opts.tolerance, "{met:?}");
        assert!(met.angle.unwrap() <= opts.angle_tolerance, "{met:?}");
        // within the refit's allowance (light::SHAPE)
        assert!((middle(&light) - middle(&solved)).length() < 5.0 * opts.tolerance);
        let corner = |k: usize| {
            let a = std::f64::consts::TAU * k as f64 / 5.0;
            DVec3::new(20.0 * a.cos(), 20.0 * a.sin(), 0.0)
        };
        let flat: Vec<Side> = (0..5)
            .map(|k| {
                let (a, b) = (corner(k), corner(k + 1));
                side(&move |t| a.lerp(b, t), None)
            })
            .collect();
        let fill = crate::fill(&flat, &opts).unwrap();
        assert_eq!((fill.surface.nu, fill.surface.nv), (6, 6));
        assert!(fill.report.sides.iter().all(|s| s.gap <= opts.tolerance));
    }

    #[test]
    fn a_cup_flaring_out_holds_a_ball_larger_than_half() {
        // the cup's normals lean down: the ball they meet the middle of
        // sits above its rim, and the rays to the rim lean back down into
        // the cup, so the cap they point at folds into it. The way up the
        // cup says the hole is the ball's larger part, above the rim
        let opts = Options::default();
        let flare = -0.15;
        let fill = crate::fill(&[rim(flare)], &opts).unwrap();
        assert_eq!(fill.report.layout, crate::lay::Layout::Sphere);
        assert!(fill.report.sides[0].angle.unwrap() <= opts.angle_tolerance);
        // the ball: centre on the axis where the normals meet it, above
        // the rim
        let n = DVec3::new(1.0, 0.0, flare).normalize();
        let radius = 15.0 / n.x;
        let centre = DVec3::Z * (-radius * n.z);
        let top = middle(&fill);
        assert!(
            (top - (centre + DVec3::Z * radius)).length() < 0.05,
            "{top}"
        );
    }

    #[test]
    fn a_tube_met_in_curvature_leaves_its_rim_unbent_upward() {
        // the tube bends round its rim, not along its axis: a cap met in
        // curvature too (G2) leaves the rim with no bend
        // upward all round, its seam too, where the half ball bends by 1/15
        // at once. It stands on its axis, and no lower than the half ball
        // (within the tolerance, where both stand on the ball): how much
        // higher is its net's, the bend coming in over its first rows
        // inside the rim (16.5 on 8 spans, 15.06 on 64, 15.00004 on 128)
        let r = 15.0;
        let mut side = rim(0.0);
        let forms = side
            .normals
            .as_ref()
            .unwrap()
            .iter()
            .map(|n| {
                let e = DVec3::Z.cross(*n).normalize();
                let w = |a: f64, b: f64| -a * b / r;
                [
                    w(e.x, e.x),
                    w(e.x, e.y),
                    w(e.x, e.z),
                    w(e.y, e.y),
                    w(e.y, e.z),
                    w(e.z, e.z),
                ]
            })
            .collect();
        side.curvature = Some(forms);
        let opts = Options::default();
        let fill = crate::fill(&[side], &opts).unwrap();
        let met = &fill.report.sides[0];
        assert!(met.curvature.unwrap() < 1e-3, "{met:?}");
        assert!(met.angle.unwrap() <= opts.angle_tolerance, "{met:?}");
        let half_ball = crate::fill(&[rim(0.0)], &opts).unwrap();
        let (top, ball) = (middle(&fill), middle(&half_ball));
        assert!(DVec2::new(top.x, top.y).length() < 1e-6, "{top}");
        assert!(top.z >= ball.z - opts.tolerance, "{top} {ball}");
    }

    #[test]
    fn a_bare_planar_curve_fills_flat() {
        // one closed side held in position only, an ellipse in a tilted
        // plane: the fill is the plane
        let (a, b) = (DVec3::new(30.0, 0.0, 10.0), DVec3::new(0.0, 12.0, 0.0));
        let normal = a.cross(b).normalize();
        let ellipse = move |t: f64| {
            let t = std::f64::consts::TAU * t;
            DVec3::new(5.0, -3.0, 2.0) + a * t.cos() + b * t.sin()
        };
        let fill = crate::fill(&[side(&ellipse, None)], &Options::default()).unwrap();
        assert_eq!(fill.report.layout, crate::lay::Layout::Plane);
        let origin = DVec3::new(5.0, -3.0, 2.0);
        for q in &fill.surface.poles {
            assert!(
                (*q - origin).dot(normal).abs() < 1e-6,
                "{}",
                (*q - origin).dot(normal)
            );
        }
    }

    #[test]
    fn corners_whose_faces_meet_square_are_relaxed_and_named() {
        // a box's corner cut off flat, filled tangent to the three faces:
        // at each of the hole's corners two of them meet square
        let (a, b, c) = (
            DVec3::new(70.0, 80.0, 60.0),
            DVec3::new(100.0, 50.0, 60.0),
            DVec3::new(100.0, 80.0, 30.0),
        );
        let line = |p: DVec3, q: DVec3| move |t: f64| p.lerp(q, t);
        let sides = vec![
            side(&line(a, b), Some(&|_| DVec3::Z)),
            side(&line(b, c), Some(&|_| DVec3::X)),
            side(&line(c, a), Some(&|_| DVec3::Y)),
        ];
        let opts = Options::default();
        let fill = crate::fill(&sides, &opts).unwrap();
        assert_eq!(fill.report.corners.len(), 3);
        for corner in &fill.report.corners {
            assert!((corner.angle - 90.0).abs() < 1e-6, "{corner:?}");
        }
        // away from them, tangent to each face; and on its sides right into
        // the corners (the fill's normal turned from one
        // face's to the other's over the relaxed stretch, where left to
        // the plate it twisted at the corner point and sat 1.8e-3 mm off),
        // on far fewer spans than the 64 that twist took
        for s in &fill.report.sides {
            assert!(s.angle.unwrap() < opts.angle_tolerance, "{s:?}");
            assert!(s.gap <= 2.0 * opts.tolerance, "{s:?}");
        }
        assert!(
            fill.report.spans_u.max(fill.report.spans_v) < 48,
            "{} by {} spans",
            fill.report.spans_u,
            fill.report.spans_v
        );
    }

    #[test]
    fn a_relaxed_corners_normal_turns_to_the_plane_its_sides_span() {
        // two sides of the box corner cut flat above, meeting at (100, 50,
        // 60): one in the top face (normal Z), one in the front (normal X).
        // The fill's plane there is the cut's, the one the sides span
        // (normal along (1, 1, 1)), and each face's normal is turned to it
        // about its side: square to the side all the way, by nothing where
        // the face's tangency is held in full, and by nothing more along
        // straight sides with constant normals (no rate)
        let line = |p: DVec3, q: DVec3| move |t: f64| p.lerp(q, t);
        let (a, b, c) = (
            DVec3::new(70.0, 80.0, 60.0),
            DVec3::new(100.0, 50.0, 60.0),
            DVec3::new(100.0, 80.0, 30.0),
        );
        let ending = side(&line(a, b), Some(&|_| DVec3::Z));
        let starting = side(&line(b, c), Some(&|_| DVec3::X));
        let t = turns(&ending, &starting).unwrap();
        let cut = DVec3::ONE.normalize();
        let runs = [
            (DVec3::Z, (b - a).normalize(), t.ending),
            (DVec3::X, (c - b).normalize(), t.starting),
        ];
        for (face, along, by) in runs {
            let at_corner = turned(face, along, by);
            assert!(at_corner.cross(cut).length() < 1e-9, "{at_corner}");
            assert!(turned(face, along, 0.0).distance(face) < 1e-12);
            for share in [0.25, 0.5, 0.75] {
                let n = turned(face, along, by * share);
                assert!(n.dot(along).abs() < 1e-12, "{n} along {along}");
                assert!((n.length() - 1.0).abs() < 1e-12);
            }
        }
        assert!(t.rate_ending.abs() < 1e-9 && t.rate_starting.abs() < 1e-9);
        // sides running straight on make no corner
        let on = side(&line(b, b + (b - a)), Some(&|_| DVec3::Z));
        assert!(turns(&ending, &on).is_none());
    }

    #[test]
    fn four_sides_without_real_corners_are_trimmed() {
        // a stadium: two lines and two half circles, each running on
        // tangent from the last
        let half = |centre: DVec3, from: f64| {
            move |t: f64| {
                let a = from + std::f64::consts::PI * t;
                centre + DVec3::new(12.0 * a.cos(), 12.0 * a.sin(), 0.0)
            }
        };
        let line = |p: DVec3, q: DVec3| move |t: f64| p.lerp(q, t);
        let (left, right) = (DVec3::new(-30.0, 0.0, 0.0), DVec3::new(30.0, 0.0, 0.0));
        let sides = vec![
            side(
                &line(DVec3::new(-30.0, -12.0, 0.0), DVec3::new(30.0, -12.0, 0.0)),
                None,
            ),
            side(&half(right, -std::f64::consts::FRAC_PI_2), None),
            side(
                &line(DVec3::new(30.0, 12.0, 0.0), DVec3::new(-30.0, 12.0, 0.0)),
                None,
            ),
            side(&half(left, std::f64::consts::FRAC_PI_2), None),
        ];
        let fill = crate::fill(&sides, &Options::default()).unwrap();
        assert_eq!(fill.report.layout, crate::lay::Layout::Plane);
        // a square's four do take the square's edges
        let corners = [
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 0.0, 0.0),
            DVec3::new(10.0, 10.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
        ];
        let square: Vec<Side> = (0..4)
            .map(|k| side(&line(corners[k], corners[(k + 1) % 4]), None))
            .collect();
        let fill = crate::fill(&square, &Options::default()).unwrap();
        assert_eq!(fill.report.layout, crate::lay::Layout::Square);
    }

    #[test]
    fn two_sides_apart_are_filled_between_free_across() {
        // two level strips' facing edges, 20 apart and 10 up, that do not
        // meet: filled between, tangent to both, free at its ends
        let level = |t: f64| {
            let _ = t;
            DVec3::Z
        };
        let mut low = side(&|t| DVec3::new(40.0 * t, 0.0, 0.0), Some(&level));
        low.beside = Some(vec![DVec3::NEG_Y; low.points.len()]);
        let mut high = side(&|t| DVec3::new(40.0 * (1.0 - t), 20.0, 10.0), Some(&level));
        high.beside = Some(vec![DVec3::Y; high.points.len()]);
        let sides = [low, high];
        assert!(matches!(
            crate::fill(&sides, &Options::default()),
            Err(Error::Open(0, 1, _))
        ));
        let open = Options {
            open: true,
            ..Options::default()
        };
        let fill = crate::fill(&sides, &open).unwrap();
        assert_eq!(fill.report.layout, crate::lay::Layout::Developed);
        assert_eq!(fill.report.free.len(), 2);
        for s in &fill.report.sides {
            assert!(s.gap < 1e-3, "{:?}", fill.report.sides);
            assert!(s.angle.is_some_and(|a| a < 0.2), "{:?}", fill.report.sides);
        }
        // a developed fill is solved as quintics from 16 spans, and two
        // level strips bridged come back on no more than their 21 by 21
        // (the cubic from 32 spans was 35 by 35)
        assert_eq!(fill.surface.degree, SMOOTH);
        assert!(
            fill.surface.nu * fill.surface.nv <= 21 * 21,
            "{} by {}",
            fill.surface.nu,
            fill.surface.nv
        );
        // each free stretch runs from where the fill meets one side's end
        // to the other's start
        for f in &fill.report.free {
            let (a, b) = (
                fill.surface.point(f.from[0], f.from[1]),
                fill.surface.point(f.to[0], f.to[1]),
            );
            let ends = [
                DVec3::new(40.0, 0.0, 0.0),
                DVec3::new(40.0, 20.0, 10.0),
                DVec3::new(0.0, 20.0, 10.0),
                DVec3::ZERO,
            ];
            for q in [a, b] {
                let near = ends
                    .iter()
                    .map(|e| e.distance(q))
                    .fold(f64::INFINITY, f64::min);
                assert!(near < 1e-3, "{q} {near}");
            }
        }
    }

    /// A web between two plates: a top curve dipping in the middle and a
    /// sloping bottom edge 100 apart in the plane y = 0, each the open edge
    /// of a face going off along y (level where the edge is, square to the
    /// fill between them), met in contact; the top first.
    fn web() -> (Side, Side) {
        fn edge(f: &dyn Fn(f64) -> DVec3) -> Side {
            let tangent = |t: f64| (f((t + 1e-6).min(1.0)) - f((t - 1e-6).max(0.0))).normalize();
            let mut s = side(f, Some(&|t| tangent(t).cross(DVec3::Y).normalize()));
            s.beside = Some(vec![DVec3::Y; s.points.len()]);
            s.contact = true;
            s
        }
        let top = edge(&|t| {
            DVec3::new(
                40.0 * t,
                0.0,
                100.0 - 6.0 * (std::f64::consts::PI * t).sin() + 2.0 * t,
            )
        });
        let bottom = edge(&|t| DVec3::new(40.0 * (1.0 - t), 0.0, 18.0 * (1.0 - t)));
        (top, bottom)
    }

    #[test]
    fn a_face_met_in_contact_lays_the_hole_out_only_where_the_fill_carries_it_on() {
        // The web's faces stand square to the fill, the
        // boundary leaving their edges' ends steeply out of their planes, so
        // they lay nothing out; faces that carry the fill on (upright, in
        // its plane, away from the hole) keep theirs
        let (top, bottom) = web();
        let open = Options {
            open: true,
            ..Options::default()
        };
        let (samples, _, _) = boundary(&[top.clone(), bottom.clone()], &open);
        assert!(
            samples
                .iter()
                .all(|s| s.hint.is_none() && s.beside.is_none())
        );
        let upright = |mut s: Side, away: DVec3| {
            s.normals = Some(vec![DVec3::Y; s.points.len()]);
            s.beside = Some(vec![away; s.points.len()]);
            s
        };
        let sides = [upright(top, DVec3::Z), upright(bottom, DVec3::NEG_Z)];
        let (samples, _, _) = boundary(&sides, &open);
        assert!(
            samples
                .iter()
                .filter(|s| !s.free)
                .all(|s| s.hint.is_some() && s.beside.is_some())
        );
    }

    #[test]
    fn edges_apart_whose_faces_stand_square_fill_flat_either_way_round() {
        // the web's faces, turning the developed layout in their planes,
        // read its corners as half a turn, which way by rounding: it is the flat quad between, its free sides
        // straight, whichever side comes first and whichever way round
        let (top, bottom) = web();
        let turned = |s: &Side| {
            let mut s = s.clone();
            s.points.reverse();
            for v in [&mut s.normals, &mut s.beside].into_iter().flatten() {
                v.reverse();
            }
            s
        };
        let open = Options {
            open: true,
            ..Options::default()
        };
        for sides in [
            [top.clone(), bottom.clone()],
            [bottom.clone(), top.clone()],
            [turned(&bottom), turned(&top)],
        ] {
            let fill = crate::fill(&sides, &open).unwrap();
            assert_eq!(fill.report.free.len(), 2);
            for f in &fill.report.free {
                let at = |s: f64| {
                    fill.surface.point(
                        f.from[0] + (f.to[0] - f.from[0]) * s,
                        f.from[1] + (f.to[1] - f.from[1]) * s,
                    )
                };
                let (a, b) = (at(0.0), at(1.0));
                for k in 1..20 {
                    let off = (at(k as f64 / 20.0) - a).cross(b - a).length() / a.distance(b);
                    assert!(off < 0.1, "a free side bows {off} mm");
                }
            }
        }
    }
}
