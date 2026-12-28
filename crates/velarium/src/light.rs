//! The lightest net that keeps a fill: every Velarium surface as simple and light as it can be
//! while its shape and its edges stay correct.
//!
//! A fill is solved on as many spans as its shape needs (a trimmed fill
//! from 32 each way, on fewer, a cap on a ball came back
//! ten times further off the ball, the solve's own shape and not the net's
//! reach), then fitted in least squares onto lighter nets of degree
//! [`DEGREE`]. A net stands for the fill where it stays on the solved
//! surface within [`SHAPE`] times the distance tolerance and turns with it
//! within the angle tolerance wherever the face is, and still meets the
//! sides and the guides as the path measures them, to the tolerances
//! ([`lightest`]'s `accept`). On the surface: by its offset along the
//! solved surface's normal, not the whole offset at the same parameters,
//! which counts a net whose parameters run a little differently as off
//! where its shape is not (a four-sided fill's boundary rows run at their
//! sides' own speed, and a dome's refit, within 1e-4 mm of it, was 3e-3
//! off at the same parameters and kept the solved net).
//! The shape's allowance is about the solve's
//! own accuracy, not half the edges': a cap on a tube comes back 3e-4 mm
//! off its half ball, and held to 5e-5 mm from that it kept its 1225
//! control points. A net that saves less than a quarter of the solved
//! one's is not taken ([`SAVING`]).
//!
//! The nets tried are first even, the lightest first, each as many spans
//! each way as the solved one's in the same proportion; then, lighter than
//! the lightest even one that stands, nets with knots where the shape
//! needs them ([`adaptive`]): a fill bends hardest at its corners and
//! along its sides, where it turns to meet the faces beside, and an even
//! net fine enough there is as fine everywhere else. Each round halves
//! the spans of the cells straying most, across the way their error
//! changes. A fill met in curvature is refitted as any other, its sides
//! measured in curvature too. [`crate::Options::light`] false keeps the
//! solve's own net.

use std::ops::Range;

use glam::{DVec2, DVec3};

use crate::bspline::{Ders, Surface, clamped_uniform, count, ders_into, find_span};
use crate::fill::Options;
use crate::net::{Net, Rows};
use crate::share::{runs, side_by_side};

/// The lighter nets' degree: per control point the furthest reach, a
/// four-sided corner blend met tangent on 4 spans each way where cubics
/// took 16 (81 control points for 361).
pub(crate) const DEGREE: usize = 5;

/// The spans tried along the solved net's longer way, lightest first.
const SPANS: [usize; 11] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48];

/// How far a lighter net may stray from the solved surface on the face,
/// in distance tolerances: about the solve's own accuracy, the holes it
/// was tried on no further off their true surfaces than solved (by 0.0003 mm at
/// most) and their zebra stripes the same, where at 2 a quarter more
/// control points were kept and at 20 caps on a ball and a tube came back
/// 0.0015 mm further off them.
const SHAPE: f64 = 5.0;

/// The most a lighter net may weigh, against the solved one's control
/// points: one that saves less is not worth what it gives up of the
/// solve's own exactness (a notch met in curvature came back 6% lighter
/// and 300 times further off its faces' curvature across its sides, if
/// within the tolerance).
const SAVING: f64 = 0.75;

/// The fewest spans the shape's error is extrapolated from: on fewer it
/// falls slower than it goes on to (a cap on a tube: 0.44 mm off on one
/// span, 0.14 on two, read as never within reach; 2e-4 on twelve).
const EXTRAPOLATED: f64 = 6.0;

/// Grid points each way per span of the lighter net, where it is fitted:
/// thirty-six to a span for its one new control point.
const PER_SPAN: usize = 6;

/// How much a grid point outside the face weighs in the fit against one
/// on it: the outside only carries the surface on.
const OUTSIDE: f64 = 1e-4;

/// How much a point of a side or a guide weighs against a grid point: the
/// edges are what must stay exact (fitted as the face's other points, a
/// cap on a tube came back with its rim 9.9e-5 mm off, at the tolerance,
/// on 24 spans).
const ANCHOR: f64 = 1e1;

/// Grid points each way per span of the solved net where a lighter one is
/// measured against it.
const MEASURED: usize = 4;

/// Spans along the solved net's longer way the knots placed where the
/// shape needs them start from.
const START: usize = 4;

/// Rounds of halving the spans where a net strays, at the most: from
/// [`START`], each halving where the shape needs it, the solved net's
/// spans are reached in a few.
const ROUNDS: usize = 12;

/// How many points of a grid make it worth another thread: a tenth of a
/// millisecond's work or more.
const SHARED: usize = 1000;

/// How many times more a stray cell's error changes across it one way
/// than the other for only that way's span to be halved: a fill turning
/// to meet a side changes across the side, not along it.
const ONE_WAY: f64 = 2.0;

/// The share of the worst cell's stray a cell needs for its spans to be
/// halved in a round: where a net cannot follow the shape, its error
/// spreads along it through the spans' continuity, and cells far from
/// where it starts stray too until that is followed (a bend near one side
/// of a net, every cell halved along it, 37 by 6 control points, where
/// only those near that side needed it).
const WORST: f64 = 0.25;

/// Whether a lighter net still meets the sides and guides as the path
/// measures them: refused, where in the square it misses them (none when
/// that is not known), for finer knots there.
pub(crate) type Accept<'a> = dyn FnMut(&Surface) -> Result<(), Vec<DVec2>> + 'a;

/// Where the face is, in the solved surface's square.
pub(crate) type Inside<'a> = dyn Fn(f64, f64) -> bool + Sync + 'a;

/// The lightest net found for `surface` (`inside` says where its face is,
/// in its square), or none lighter that keeps it and that `accept` takes.
/// `anchors` are the sides' and guides' points and their places in the
/// square, held harder ([`ANCHOR`]).
pub(crate) fn lightest(
    surface: &Surface,
    inside: &Inside,
    anchors: &[(DVec2, DVec3)],
    opts: &Options,
    accept: &mut Accept,
) -> Option<Surface> {
    // each anchor where the solved surface passes nearest it: fairing
    // slides a surface along itself under its boundary, and held where it
    // was laid instead, a lighter net was pulled along with it, a cap on a
    // tube 3.7e-4 mm off on 12 spans for 1.8e-4
    let anchors: Vec<(DVec2, DVec3)> = anchors
        .iter()
        .map(|&(uv, q)| (crate::trim::nearest(surface, uv, q).0, q))
        .collect();
    let grid = Grid::new(surface, inside);
    let most = (SAVING * (surface.nu * surface.nv) as f64) as usize;
    let even = even(surface, &grid, inside, &anchors, opts, accept, most);
    let limit = even.as_ref().map_or(most, |s| s.nu * s.nv);
    adaptive(surface, &grid, inside, &anchors, opts, accept, limit).or(even)
}

/// The spans each way of `surface`'s net.
fn spans(surface: &Surface) -> (usize, usize) {
    let p = surface.degree;
    (
        count(&surface.knots_u, p) - p,
        count(&surface.knots_v, p) - p,
    )
}

/// The lightest even net in the solved one's proportions that stands for
/// it, lightest first, of at most `most` control points.
fn even(
    surface: &Surface,
    grid: &Grid,
    inside: &Inside,
    anchors: &[(DVec2, DVec3)],
    opts: &Options,
    accept: &mut Accept,
    most: usize,
) -> Option<Surface> {
    let (su, sv) = spans(surface);
    let longer = su.max(sv) as f64;
    let poles = surface.nu * surface.nv;
    let allowed = SHAPE * opts.tolerance;
    let mut last: Option<(f64, f64)> = None;
    for &spans in &SPANS {
        let along = |s: usize| ((spans as f64 * s as f64 / longer).ceil() as usize).max(1);
        let (lu, lv) = (along(su), along(sv));
        if (lu + DEGREE) * (lv + DEGREE) > most {
            break;
        }
        let (ku, kv) = (clamped_uniform(DEGREE, lu), clamped_uniform(DEGREE, lv));
        let Some(light) = fit(surface, &ku, &kv, inside, anchors) else {
            continue;
        };
        let (off, turned) = grid.deviation(&grid.errors(&light));
        if off <= allowed && turned <= opts.angle_tolerance && accept(&light).is_ok() {
            return Some(light);
        }
        // the shape's error falls as a power of the spans: where the last
        // two say no net lighter than the solved one comes within the
        // allowance, the rest are not fitted (a peak a guide point pulls up
        // fell from 0.033 mm off on 8 spans to 0.011 on 16, and 24 more
        // fits took a second)
        if let Some((s0, off0)) = last
            && s0 >= EXTRAPOLATED
            && off > allowed
            && off < off0
        {
            let order = (off0 / off).ln() / (spans as f64 / s0).ln();
            let needed = spans as f64 * (off / allowed).powf(1.0 / order.max(1e-9));
            let at_most = (poles as f64).sqrt() - DEGREE as f64;
            if needed >= at_most {
                break;
            }
        }
        last = Some((spans as f64, off));
    }
    None
}

/// A net with knots where the shape needs them, lighter than `limit`
/// control points: from [`START`] spans along the longer way, each span of
/// a cell where the net strays most from the solved surface ([`WORST`])
/// halved, across the way its error changes ([`ONE_WAY`]), until none
/// strays; where then the sides are not met, the spans where `accept` says
/// it misses them are halved.
fn adaptive(
    surface: &Surface,
    grid: &Grid,
    inside: &Inside,
    anchors: &[(DVec2, DVec3)],
    opts: &Options,
    accept: &mut Accept,
    limit: usize,
) -> Option<Surface> {
    let (su, sv) = spans(surface);
    let longer = su.max(sv) as f64;
    let along = |s: usize| ((START as f64 * s as f64 / longer).ceil() as usize).max(1);
    let (mut ku, mut kv) = (
        clamped_uniform(DEGREE, along(su)),
        clamped_uniform(DEGREE, along(sv)),
    );
    let allowed = SHAPE * opts.tolerance;
    for _ in 0..ROUNDS {
        if count(&ku, DEGREE) * count(&kv, DEGREE) >= limit {
            return None;
        }
        let light = fit(surface, &ku, &kv, inside, anchors)?;
        let (mut at_u, mut at_v) = (Vec::new(), Vec::new());
        let errors = grid.errors(&light);
        let cells = grid.cells(&errors, light.degree, &ku, &kv);
        // kept where it stays on the surface and turns with it, whatever
        // its parameters do
        let (off, turned) = grid.deviation(&errors);
        let keeps_shape = off <= allowed && turned <= opts.angle_tolerance;
        // how far each cell strays, in its allowances
        let stray = |c: &Cell| (c.off / allowed).max(c.turned / opts.angle_tolerance);
        let worst = cells.iter().map(stray).fold(0.0_f64, f64::max);
        for cell in &cells {
            let s = stray(cell);
            if keeps_shape || s <= 1.0 || s < WORST * worst {
                continue;
            }
            if cell.across_u * ONE_WAY >= cell.across_v {
                at_u.push(cell.u);
            }
            if cell.across_v * ONE_WAY >= cell.across_u {
                at_v.push(cell.v);
            }
        }
        if at_u.is_empty() && at_v.is_empty() {
            // its shape kept and its sides not met: finer where it misses
            // them (a notch met in curvature, refined at every side point
            // where only its curvature was missed at a few, came to the
            // solved net's weight), else wherever they are
            let missed = match accept(&light) {
                Ok(()) => return Some(light),
                Err(missed) => missed,
            };
            let at: Vec<DVec2> = if missed.is_empty() {
                anchors.iter().map(|(uv, _)| *uv).collect()
            } else {
                missed
            };
            at_u.extend(at.iter().map(|uv| uv.x));
            at_v.extend(at.iter().map(|uv| uv.y));
        }
        let finer_u = crate::trim::refined_at(DEGREE, &ku, at_u.into_iter(), su);
        let finer_v = crate::trim::refined_at(DEGREE, &kv, at_v.into_iter(), sv);
        if finer_u.is_none() && finer_v.is_none() {
            return None;
        }
        ku = finer_u.unwrap_or(ku);
        kv = finer_v.unwrap_or(kv);
    }
    None
}

/// Whether the face is at or within `reach` of (u, v): there the fit
/// holds the surface fully, the derivatives across the boundary with it.
fn near(inside: &Inside, u: f64, v: f64, reach: f64) -> bool {
    [
        (0.0, 0.0),
        (reach, 0.0),
        (-reach, 0.0),
        (0.0, reach),
        (0.0, -reach),
    ]
    .iter()
    .chain(&[
        (reach, reach),
        (reach, -reach),
        (-reach, reach),
        (-reach, -reach),
    ])
    .any(|&(du, dv)| {
        let (a, b) = (u + du, v + dv);
        (0.0..=1.0).contains(&a) && (0.0..=1.0).contains(&b) && inside(a, b)
    })
}

/// Parameters along `knots` (degree `p`) where a net on them is fitted:
/// evenly within each span, [`PER_SPAN`] to a span, or more, so that
/// there are at least `least` in all.
fn samples(knots: &[f64], p: usize, least: usize) -> Vec<f64> {
    let spans = count(knots, p) - p;
    let per = PER_SPAN.max(least.div_ceil(spans));
    let mut out = vec![0.0];
    for s in 0..spans {
        let (a, b) = (knots[p + s], knots[p + s + 1]);
        out.extend((1..=per).map(|k| a + (b - a) * k as f64 / per as f64));
    }
    out
}

/// `surface` fitted in least squares onto a net of [`DEGREE`] on the knots
/// `ku` and `kv`, on a grid of the lighter net's spans, the face and half
/// a span of the solved net round it weighed fully, the `anchors` harder.
///
/// The band round the face holds the derivatives across its boundary with
/// it: on the face alone, fills met in curvature kept a
/// quarter more control points. Half a lighter span wide instead, it
/// reached far outside on a light net, where the solved surface only
/// carries on, and the fit spent itself following that: holes
/// and curvature fills kept a tenth more.
pub(crate) fn fit(
    surface: &Surface,
    ku: &[f64],
    kv: &[f64],
    inside: &Inside,
    anchors: &[(DVec2, DVec3)],
) -> Option<Surface> {
    let p = DEGREE;
    let (nu, nv) = (count(ku, p), count(kv, p));
    let (su, sv) = spans(surface);
    let reach = 0.5 / su.max(sv) as f64;
    let mut net = Net::new(nu, nv, 1, p);
    let mut rhs = vec![0.0; 3 * nu * nv];
    // and twice as many as the control points each way at the least: a
    // span or two of degree 5 has more control points than four grid
    // points a span
    let (us, vs) = (samples(ku, p, 2 * nu), samples(kv, p, 2 * nv));
    let (along_u, along_v): (Vec<Basis>, Vec<Basis>) = (
        us.iter().map(|&u| Basis::at(ku, u)).collect(),
        vs.iter().map(|&v| Basis::at(kv, v)).collect(),
    );
    // what each sample is fitted to, and whether the face or its band is
    // there: a thread's rows of samples each
    let shared = runs(us.len(), SHARED.div_ceil(vs.len()));
    let sampled = side_by_side(shared, |rows| {
        let mut at = Vec::with_capacity(rows.len() * vs.len());
        sweep(
            surface,
            &us[rows.clone()],
            &vs,
            &|_, _| true,
            |i, j, q, _| {
                at.push((q, near(inside, us[rows.start + i], vs[j], reach)));
            },
        );
        at
    })
    .concat();
    // which samples lie in each span, each way, and the sums of their
    // bases' outer products there
    let grouped = |along: &[Basis], count: usize| {
        let mut of = vec![Vec::new(); count];
        let mut sums = vec![[0.0; PATCH]; count];
        for (k, b) in along.iter().enumerate() {
            of[b.first].push(k);
            for (s, o) in sums[b.first].iter_mut().zip(b.outer()) {
                *s += o;
            }
        }
        (of, sums)
    };
    let (in_u, sums_u) = grouped(&along_u, nu - p);
    let (in_v, sums_v) = grouped(&along_v, nv - p);
    // a sample's part in the rows of control points `rows`, `rhs` theirs
    let pull = |rhs: &mut [f64], rows: &Range<usize>, bu: &Basis, bv: &Basis, w, target: DVec3| {
        for a in 0..=p {
            if !rows.contains(&(bu.first + a)) {
                continue;
            }
            for b in 0..=p {
                let at = 3 * ((bu.first + a - rows.start) * nv + bv.first + b);
                let c = w * bu.over[a] * bv.over[b];
                for k in 0..3 {
                    rhs[at + k] += c * target[k];
                }
            }
        }
    };
    // each thread its own rows of control points: every sample in reach of
    // them, in the one order
    let shared = runs(nu, nu.min((SHARED * nu).div_ceil(sampled.len())));
    let mut shares: Vec<(Range<usize>, Rows, &mut [f64])> = Vec::new();
    let mut rest = &mut rhs[..];
    for (rows, held) in shared.iter().zip(net.rows_mut(&shared)) {
        let (ours, after) = std::mem::take(&mut rest).split_at_mut(3 * nv * rows.len());
        rest = after;
        shares.push((rows.clone(), held, ours));
    }
    side_by_side(shares, |(rows, mut net, rhs)| {
        let cells = rows.start.saturating_sub(p)..rows.end.min(in_u.len());
        for a in cells {
            let ii = &in_u[a];
            for (b, jj) in in_v.iter().enumerate() {
                // the face and its band weighed fully, the outside lightly; a
                // span of points weighed alike added at once
                let mut near_points = Vec::new();
                for &i in ii {
                    for &j in jj {
                        let (target, near) = sampled[i * vs.len() + j];
                        let w = if near {
                            near_points.push((i, j));
                            1.0
                        } else {
                            OUTSIDE
                        };
                        pull(rhs, &rows, &along_u[i], &along_v[j], w, target);
                    }
                }
                if near_points.len() == ii.len() * jj.len() {
                    net.add_kron(a, b, p + 1, &sums_u[a], &sums_v[b], 1.0);
                } else {
                    net.add_kron(a, b, p + 1, &sums_u[a], &sums_v[b], OUTSIDE);
                    for (i, j) in near_points {
                        let (ou, ov) = (along_u[i].outer(), along_v[j].outer());
                        net.add_kron(a, b, p + 1, &ou, &ov, 1.0 - OUTSIDE);
                    }
                }
            }
        }
    });
    for &(uv, target) in anchors {
        let (bu, bv) = (Basis::at(ku, uv.x), Basis::at(kv, uv.y));
        net.add_kron(bu.first, bv.first, p + 1, &bu.outer(), &bv.outer(), ANCHOR);
        pull(&mut rhs, &(0..nu), &bu, &bv, ANCHOR, target);
    }
    let factor = net.factor().ok()?;
    let each = [0, 1, 2].map(|k| -> Vec<f64> { rhs[k..].iter().step_by(3).copied().collect() });
    let solved = factor.solve_each(&net, &each);
    let poles = (0..nu * nv)
        .map(|a| DVec3::new(solved[0][a], solved[1][a], solved[2][a]))
        .collect();
    Some(Surface {
        degree: p,
        knots_u: ku.to_vec(),
        knots_v: kv.to_vec(),
        nu,
        nv,
        poles,
    })
}

/// Where a lighter net is measured against the solved surface: at
/// [`MEASURED`] points a span of the solved net each way, those on the
/// face, the solved surface's point and normal there, taken once for
/// every net tried.
struct Grid {
    us: Vec<f64>,
    vs: Vec<f64>,
    /// Per point (us[i], vs[j]), `i * vs.len() + j`; none off the face.
    at: Vec<Option<(DVec3, DVec3)>>,
}

/// A cell of a lighter net's knots, as it measured: the middle of its
/// spans, how far the net strays from the solved surface in it and turns
/// from it at most (mm, degrees), and how much that error changes across
/// it each way (mm).
struct Cell {
    u: f64,
    v: f64,
    off: f64,
    turned: f64,
    across_u: f64,
    across_v: f64,
}

impl Grid {
    fn new(surface: &Surface, inside: &Inside) -> Self {
        let (su, sv) = spans(surface);
        let (gu, gv) = (MEASURED * su, MEASURED * sv);
        let us: Vec<f64> = (0..=gu).map(|i| i as f64 / gu as f64).collect();
        let vs: Vec<f64> = (0..=gv).map(|j| j as f64 / gv as f64).collect();
        let n = vs.len();
        let at = side_by_side(runs(us.len(), SHARED.div_ceil(n)), |rows| {
            let us = &us[rows];
            let on: Vec<bool> = us
                .iter()
                .flat_map(|&u| vs.iter().map(move |&v| inside(u, v)))
                .collect();
            let mut at = vec![None; on.len()];
            sweep(
                surface,
                us,
                &vs,
                &|i, j| on[i * n + j],
                |i, j, q, normal| at[i * n + j] = Some((q, normal)),
            );
            at
        })
        .concat();
        Self { us, vs, at }
    }

    /// How far each of `light`'s points on the face, as [`Grid::at`] lists
    /// them, is from the solved surface's at the same parameters, and the
    /// angle between their normals.
    fn errors(&self, light: &Surface) -> Vec<Option<(DVec3, f64)>> {
        let n = self.vs.len();
        side_by_side(runs(self.us.len(), SHARED.div_ceil(n)), |rows| {
            let solved = &self.at[rows.start * n..rows.end * n];
            let mut errors = vec![None; solved.len()];
            sweep(
                light,
                &self.us[rows],
                &self.vs,
                &|i, j| solved[i * n + j].is_some(),
                |i, j, q, normal| {
                    errors[i * n + j] =
                        solved[i * n + j].map(|(q0, n0)| (q - q0, turn(normal, n0)));
                },
            );
            errors
        })
        .concat()
    }

    /// How far an offset `r` from the solved surface's point takes a
    /// lighter net off the surface: its part along the solved normal `n0`.
    /// The rest is along the surface, where the lighter net's parameters
    /// run a little differently, and no change of shape: a four-sided
    /// fill's boundary rows run at their sides' own speed, and a lighter
    /// net following the surface within 1e-4 mm was 3e-3 off at the same
    /// parameters near them, and kept the solved net for it.
    fn off_surface(r: DVec3, n0: DVec3) -> f64 {
        r.dot(n0).abs()
    }

    /// How far a net with these `errors` strays from the solved surface and
    /// turns from it, at most, on the face.
    fn deviation(&self, errors: &[Option<(DVec3, f64)>]) -> (f64, f64) {
        let (mut d, mut a) = (0.0_f64, 0.0_f64);
        for (solved, error) in self.at.iter().zip(errors) {
            if let (Some((_, n0)), Some((r, turned))) = (solved, error) {
                d = d.max(Self::off_surface(*r, *n0));
                a = a.max(*turned);
            }
        }
        (d, a)
    }

    /// The cells of a net of degree `p` on the knots `ku` and `kv`, u-major,
    /// as it measured in each by its `errors`: its error changing across a cell as the error's steps from
    /// one grid point to the next inside it, on the mean, times the grid
    /// points across it.
    fn cells(
        &self,
        measured: &[Option<(DVec3, f64)>],
        p: usize,
        ku: &[f64],
        kv: &[f64],
    ) -> Vec<Cell> {
        let (cu, cv) = (count(ku, p) - p, count(kv, p) - p);
        let mut cells: Vec<Cell> = (0..cu * cv)
            .map(|c| {
                let (a, b) = (p + c / cv, p + c % cv);
                Cell {
                    u: (ku[a] + ku[a + 1]) / 2.0,
                    v: (kv[b] + kv[b + 1]) / 2.0,
                    off: 0.0,
                    turned: 0.0,
                    across_u: 0.0,
                    across_v: 0.0,
                }
            })
            .collect();
        let (in_u, in_v): (Vec<usize>, Vec<usize>) = (
            self.us.iter().map(|&u| find_span(ku, p, u) - p).collect(),
            self.vs.iter().map(|&v| find_span(kv, p, v) - p).collect(),
        );
        let row = self.vs.len();
        // the error at each grid point on the face, and its cell
        let mut errors: Vec<Option<(DVec3, usize)>> = vec![None; self.at.len()];
        // by the whole offset, along the surface too: where a net's
        // parameters run differently it is still not following the
        // surface, and halving there finds the net sooner (steered by the
        // part off the surface alone, a saddle curve's refit took 24 by 22
        // spans for 17 by 22)
        for (k, e) in measured.iter().enumerate() {
            let Some((r, turned)) = *e else {
                continue;
            };
            let c = in_u[k / row] * cv + in_v[k % row];
            let cell = &mut cells[c];
            cell.off = cell.off.max(r.length());
            cell.turned = cell.turned.max(turned);
            errors[k] = Some((r, c));
        }
        let mut steps = vec![(0.0, 0usize, 0.0, 0usize); cells.len()];
        for (k, e) in errors.iter().enumerate() {
            let Some((r, c)) = e else {
                continue;
            };
            if let Some(Some((r1, c1))) = errors.get(k + row)
                && c1 == c
            {
                steps[*c].0 += (*r1 - *r).length();
                steps[*c].1 += 1;
            }
            if (k + 1) % row != 0
                && let Some(Some((r1, c1))) = errors.get(k + 1)
                && c1 == c
            {
                steps[*c].2 += (*r1 - *r).length();
                steps[*c].3 += 1;
            }
        }
        for (c, (cell, (su, nu, sv, nv))) in cells.iter_mut().zip(steps).enumerate() {
            let (a, b) = (p + c / cv, p + c % cv);
            if nu > 0 {
                cell.across_u = su / nu as f64 * (ku[a + 1] - ku[a]) * (self.us.len() - 1) as f64;
            }
            if nv > 0 {
                cell.across_v = sv / nv as f64 * (kv[b + 1] - kv[b]) * (row - 1) as f64;
            }
        }
        cells
    }
}

/// The entries of a span's outer product of bases, (degree + 1)².
const PATCH: usize = (DEGREE + 1) * (DEGREE + 1);

/// A parameter's place on a lighter net's knots, as a fit weighs a row
/// there (each the product of one along u and one along v): the first of
/// its span's control points, and its basis functions there scaled to unit
/// length and over their length squared ([`Net::hold`] weighs a row over
/// its norm², which is the product of its two bases').
struct Basis {
    first: usize,
    unit: [f64; DEGREE + 1],
    over: [f64; DEGREE + 1],
}

impl Basis {
    fn at(knots: &[f64], t: f64) -> Self {
        let p = DEGREE;
        let s = find_span(knots, p, t);
        let d = ders_into(knots, p, s, t, 0);
        let norm2: f64 = d[0][..=p].iter().map(|x| x * x).sum();
        let (mut unit, mut over) = ([0.0; DEGREE + 1], [0.0; DEGREE + 1]);
        for a in 0..=p {
            unit[a] = d[0][a] / norm2.sqrt();
            over[a] = d[0][a] / norm2;
        }
        Self {
            first: s - p,
            unit,
            over,
        }
    }

    /// The unit basis's outer product with itself, row-major.
    fn outer(&self) -> [f64; PATCH] {
        let mut m = [0.0; PATCH];
        for a in 0..=DEGREE {
            for b in 0..=DEGREE {
                m[a * (DEGREE + 1) + b] = self.unit[a] * self.unit[b];
            }
        }
        m
    }
}

/// The angle between two unit normals, degrees.
fn turn(a: DVec3, b: DVec3) -> f64 {
    a.dot(b).min(1.0).acos().to_degrees()
}

/// Each parameter's span on `knots` (degree `p`) and its basis functions
/// there, with their first derivatives when `nd` is 1.
fn bases(knots: &[f64], p: usize, at: &[f64], nd: usize) -> Vec<(usize, Ders)> {
    at.iter()
        .map(|&t| {
            let s = find_span(knots, p, t);
            (s, ders_into(knots, p, s, t, nd))
        })
        .collect()
}

/// `surface`'s point and unit normal at each (us[i], vs[j]) `wanted`, row
/// by row: a row's control points summed along u once, each point then a
/// sum of the degree's own along v. `Surface::point` and `normal` take
/// each a point's every second derivative too: on the thousands of points
/// a net is measured at, most of the refit's time.
fn sweep(
    surface: &Surface,
    us: &[f64],
    vs: &[f64],
    wanted: &dyn Fn(usize, usize) -> bool,
    mut f: impl FnMut(usize, usize, DVec3, DVec3),
) {
    let p = surface.degree;
    let nv = surface.nv;
    let along_v = bases(&surface.knots_v, p, vs, 1);
    let (mut row, mut row_u) = (vec![DVec3::ZERO; nv], vec![DVec3::ZERO; nv]);
    for (i, &u) in us.iter().enumerate() {
        if !(0..vs.len()).any(|j| wanted(i, j)) {
            continue;
        }
        let su = find_span(&surface.knots_u, p, u);
        let du = ders_into(&surface.knots_u, p, su, u, 1);
        for (j, (q, q_u)) in row.iter_mut().zip(row_u.iter_mut()).enumerate() {
            (*q, *q_u) = (DVec3::ZERO, DVec3::ZERO);
            for (a, (&n, &n_u)) in du[0].iter().zip(&du[1]).take(p + 1).enumerate() {
                let pole = surface.poles[(su - p + a) * nv + j];
                *q += pole * n;
                *q_u += pole * n_u;
            }
        }
        for (j, (sv, dv)) in along_v.iter().enumerate() {
            if !wanted(i, j) {
                continue;
            }
            let (mut s, mut s_u, mut s_v) = (DVec3::ZERO, DVec3::ZERO, DVec3::ZERO);
            for (b, (&n, &n_v)) in dv[0].iter().zip(&dv[1]).take(p + 1).enumerate() {
                let k = sv - p + b;
                s += row[k] * n;
                s_u += row_u[k] * n;
                s_v += row[k] * n_v;
            }
            f(i, j, s, s_u.cross(s_v).normalize_or_zero());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sweep_finds_the_points_and_normals_the_surface_does() {
        // a bent quintic net on uneven knots, swept row by row where asked:
        // each point and normal the surface's own
        let p = DEGREE;
        let (ku, kv): (Vec<f64>, Vec<f64>) = (
            [vec![0.0; p + 1], vec![0.2, 0.5], vec![1.0; p + 1]].concat(),
            [vec![0.0; p + 1], vec![0.7], vec![1.0; p + 1]].concat(),
        );
        let (nu, nv) = (count(&ku, p), count(&kv, p));
        let poles = (0..nu * nv)
            .map(|k| {
                let (i, j) = (k / nv, k % nv);
                DVec3::new(i as f64, j as f64, ((i * 7 + j * 3) % 5) as f64 * 0.3)
            })
            .collect();
        let surface = Surface {
            degree: p,
            knots_u: ku,
            knots_v: kv,
            nu,
            nv,
            poles,
        };
        let (us, vs) = ([0.0, 0.1, 0.2, 0.33, 0.9, 1.0], [0.0, 0.25, 0.7, 0.95, 1.0]);
        let mut seen = 0;
        sweep(
            &surface,
            &us,
            &vs,
            &|i, j| (i + j) % 2 == 0,
            |i, j, q, n| {
                assert_eq!((i + j) % 2, 0, "only where asked");
                assert!(q.distance(surface.point(us[i], vs[j])) < 1e-12);
                assert!(n.distance(surface.normal(us[i], vs[j])) < 1e-12);
                seen += 1;
            },
        );
        assert_eq!(seen, 15);
    }

    #[test]
    fn knots_go_where_the_shape_needs_them() {
        // a quintic bent near u = 0 on knots there from 1/32 to 1/2, and
        // along v not at all, fitted exactly onto even knots of 32 by 8
        // spans as the solved surface: no even net light enough keeps it,
        // and the one found halves its spans along u, towards u = 0, back
        // onto the knots it was made on, one span along v
        let p = DEGREE;
        let ku = [
            vec![0.0; p + 1],
            vec![1.0 / 32.0, 1.0 / 16.0, 0.125, 0.25, 0.5],
            vec![1.0; p + 1],
        ]
        .concat();
        let kv = clamped_uniform(p, 1);
        let (nu, nv) = (count(&ku, p), count(&kv, p));
        let bend = [0.0, 3.0, -2.0, 4.0, -1.0];
        let poles = (0..nu * nv)
            .map(|k| {
                let (i, j) = (k / nv, k % nv);
                DVec3::new(
                    100.0 * crate::bspline::greville(&ku, p, i),
                    50.0 * crate::bspline::greville(&kv, p, j),
                    bend.get(i).copied().unwrap_or(0.0),
                )
            })
            .collect();
        let made = Surface {
            degree: p,
            knots_u: ku,
            knots_v: kv,
            nu,
            nv,
            poles,
        };
        let all = |_: f64, _: f64| true;
        let solved = fit(
            &made,
            &clamped_uniform(p, 32),
            &clamped_uniform(p, 8),
            &all,
            &[],
        )
        .unwrap();
        let mut accept = |_: &Surface| Ok(());
        let light = lightest(&solved, &all, &[], &Options::default(), &mut accept).unwrap();
        assert_eq!(light.knots_v, clamped_uniform(p, 1), "nothing along v");
        assert!(
            light
                .knots_u
                .iter()
                .any(|&k| (k - 1.0 / 32.0).abs() < 1e-12),
            "{:?}",
            light.knots_u
        );
        assert!(light.nu * light.nv < 150, "{} by {}", light.nu, light.nv);
        for i in 0..=64 {
            for j in 0..=8 {
                let (u, v) = (i as f64 / 64.0, j as f64 / 8.0);
                assert!(light.point(u, v).distance(made.point(u, v)) < 1e-6);
            }
        }
    }
}
