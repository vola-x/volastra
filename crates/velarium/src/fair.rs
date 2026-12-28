//! Fairing: after the first solve, the fill's inside moves along its
//! normals until its mean curvature is harmonic.
//!
//! The first solve ([`crate::fill()`]) places every control point: the
//! edges on the sides (a four-sided fill's boundary rows, a trimmed
//! fill's surface along its boundary), the tangent planes held, the rest
//! where the thin plate bends least. The plate measures bending in the
//! parameters, so its shape is only a start (it flattens a dome).
//! Fairing then solves the weak form of ΔH = 0 ([`bending`]) one linear
//! solve a round, each round's equations taken at the surface as it
//! stands:
//!
//! - The right-hand side is the equations' residual there, exact; the
//!   matrix only approximates how a move changes it (the Hessian of the
//!   squared second fundamental form with the normal, metric and
//!   Christoffel symbols held). So the rounds settle exactly where the
//!   residual vanishes, however rough the matrix. Minimising the held
//!   energy instead settles where its own gradient vanishes, which is not
//!   ΔH = 0: the held normal's turn adds the curvature cubed (2 ΔH = κ1³
//!   + κ2³), and a fillet bulged 1.7 mm.
//! - Only the control points the caller names move, each along the
//!   surface's normal at its Greville point. A move along the surface
//!   changes where the parameters run, not the shape, so the equations
//!   give it no reason to settle.
//! - The edges keep what the first solve gave them. A four-sided fill
//!   holds its boundary rows and the row beside each edge, and its test
//!   functions leave them out, so an edge's position and the derivative
//!   across it are all the equation is given there: beside an edge met in
//!   position only, the first solve's, the Coons patch's as the plate kept
//!   it. A trimmed fill's boundary crosses its control
//!   net, so each round keeps the surface on it and its tangent planes
//!   ([`Keep`]) as penalties instead. Beside an edge it holds only in
//!   position the equation asks no curvature across the edge (a deleted
//!   fillet's end arcs: a cylinder has none along its axis), which is
//!   wrong where the surface bends across it.
//! - Each round's move is damped a little by the plate energy of the move
//!   itself. That keeps a round well posed where the equations cannot
//!   choose (sides held in position only, lying on a circle, make a dome
//!   of any height as good as a plane) without pulling the answer: a move
//!   of nothing costs nothing, so a surface that needs no move keeps it.
//! - Each step is checked. One that leaves the equations' residual larger
//!   is undone and the damping raised tenfold (Levenberg and Marquardt),
//!   no step moves a point further than a twentieth of the hole, and
//!   rounds reduced to crawling give up: where the surface must turn
//!   sharply (a corner whose faces meet square) the held coefficients are
//!   far off, and an unchecked step threw the surface away.
//!
//! - The rounds' moves shrink by a steady share each round where the held
//!   coefficients are a steady share off (half, round a junction of tubes:
//!   22 rounds to settle), so each round's move is taken together with the
//!   last few as Anderson's acceleration takes them: the move that best
//!   cancels what those rounds left (13 rounds there).
//! - Each round's equations are summed on threads, each over a run of the
//!   knot spans into the rows of the system those spans touch.
//!
//! The rounds stop when no control point is asked to move as far as the
//! distance tolerance, or after [`Options::fairing_rounds`]. A hundredth
//! of it, as before, took twice the rounds for moves no zebra shows.

use std::ops::Range;

use glam::{DVec2, DVec3};
use serde::Deserialize;

use crate::Options;
use crate::band::{Band, Sink, Slab};
use crate::bspline::{
    Ders, MAX_DEGREE, Surface, ders_basis, ders_into, find_span, gauss_legendre, greville,
};
use crate::energy::{Plate, bending_on, variation_on};
use crate::share::{runs as shared, side_by_side};

/// What fairing makes of the fill's inside.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fairness {
    /// Its mean curvature harmonic, ΔH = 0 ([`bending`]).
    #[default]
    Harmonic,
    /// Its curvature varying least ([`variation`]). Sixth order: with
    /// sides held in position and tangent only it asks a third condition
    /// of each that freeform surfaces do not meet. With
    /// sides held in curvature too (G2) it has it, and still came further
    /// from the answer than harmonic mean curvature on seven of nine
    /// holes (0.011 mm off a ball it should keep exactly; a star's fill
    /// broke), nearer on a paraboloid's.
    Variation,
}

/// How many rows of control points beside each edge of a four-sided fill
/// stay, besides the edge's own: one, the derivative across, whether the
/// edge is met in position, tangency or curvature (the second derivative
/// across, reaching the third row, is kept by [`Keep`] instead).
#[derive(Debug, Clone, Copy, Default)]
pub struct Held {
    /// The v = 0 edge.
    pub v0: usize,
    /// The v = 1 edge.
    pub v1: usize,
    /// The u = 0 edge.
    pub u0: usize,
    /// The u = 1 edge.
    pub u1: usize,
}

impl Held {
    /// Whether control point (i, j) of a net `nu` by `nv` moves: inside,
    /// and not among the rows held beside an edge.
    pub fn moving(self, nu: usize, nv: usize) -> impl Fn(usize, usize) -> bool {
        move |i, j| {
            let lo_i = 1 + self.u0;
            let lo_j = 1 + self.v0;
            let hi_i = (nu - 1).saturating_sub(self.u1);
            let hi_j = (nv - 1).saturating_sub(self.v1);
            (lo_i..hi_i).contains(&i) && (lo_j..hi_j).contains(&j)
        }
    }
}

/// What a trimmed fill's fairing keeps where its boundary crosses the
/// parameters: the surface through `point` at `at` (along the normal: a
/// move along the normal cannot slide an edge sideways, and the first
/// solve left it within tolerance that way), and tangent to the plane of
/// `normal` there, as much as `tangency` (0 to 1: less near a corner
/// whose two faces disagree); where `bend` gives a face's curvature and
/// the direction across the boundary in the square, the normal part of
/// the second derivative across bent as that face bends the derivative
/// across (G2).
#[derive(Debug, Clone, Copy)]
pub struct Keep {
    pub at: (f64, f64),
    pub point: DVec3,
    pub normal: Option<DVec3>,
    pub tangency: f64,
    pub bend: Option<([f64; 6], DVec2)>,
}

/// How the fairing went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fairing {
    pub rounds: usize,
    /// The last round's largest move, mm.
    pub step: f64,
    /// Whether the rounds settled (the last move below a hundredth of the
    /// distance tolerance), rather than running out or giving up, steps
    /// failing however damped.
    pub settled: bool,
}

/// How hard a [`Keep`] holds against the equations: its penalty over the
/// system's mean stiffness, shared among the kept points as many as the
/// spans each way.
const KEEP_WEIGHT: f64 = 1e5;

/// How many rounds back Anderson's acceleration looks.
const DEPTH: usize = 3;

/// The rounds give up after this many steps undone.
const UNDONE: usize = 4;

/// At most this many threads sum a round's equations.
const THREADS: usize = 8;

/// One thread's share of a round: a run of the knot spans along the outer
/// direction of the unknowns' numbering, and the rows of the system the
/// control points over them hold.
struct Run {
    spans: Range<usize>,
    rows: Range<usize>,
}

/// Each of `runs` worked by `work` on a thread of its own, the answers in
/// order. A thread's panic carries on in the caller's.
fn in_threads<T: Send>(runs: &[Run], work: &(dyn Fn(&Run) -> T + Sync)) -> Vec<T> {
    if runs.len() == 1 {
        return vec![work(&runs[0])];
    }
    std::thread::scope(|scope| {
        let handles: Vec<_> = runs
            .iter()
            .map(|run| scope.spawn(move || work(run)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

/// The solution of the small system `g x = b` (Gauss with pivoting), none
/// where it is singular.
pub(crate) fn solve_small(mut g: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let m = b.len();
    for c in 0..m {
        let pivot = (c..m).max_by(|&x, &y| g[x][c].abs().total_cmp(&g[y][c].abs()))?;
        if g[pivot][c].abs() < 1e-300 {
            return None;
        }
        g.swap(c, pivot);
        b.swap(c, pivot);
        for r in c + 1..m {
            let f = g[r][c] / g[c][c];
            let (above, below) = g.split_at_mut(r);
            for (x, y) in below[0][c..m].iter_mut().zip(&above[c][c..m]) {
                *x -= f * y;
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; m];
    for r in (0..m).rev() {
        x[r] = (b[r] - (r + 1..m).map(|k| g[r][k] * x[k]).sum::<f64>()) / g[r][r];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// Anderson's move from the rounds `past` (each the moving points' places
/// and the move its solve asked of them, the last this round's): the
/// asked move less the mix of the past rounds' changes that best cancels
/// it.
fn accelerated(past: &[(Vec<DVec3>, Vec<DVec3>)]) -> Option<Vec<DVec3>> {
    let m = past.len().checked_sub(1).filter(|&m| m > 0)?;
    let asked = &past[m].1;
    let diff = |a: &[DVec3], b: &[DVec3]| -> Vec<DVec3> {
        a.iter().zip(b).map(|(x, y)| *x - *y).collect()
    };
    let dot = |a: &[DVec3], b: &[DVec3]| a.iter().zip(b).map(|(x, y)| x.dot(*y)).sum::<f64>();
    let df: Vec<Vec<DVec3>> = (0..m).map(|i| diff(&past[i + 1].1, &past[i].1)).collect();
    let dx: Vec<Vec<DVec3>> = (0..m).map(|i| diff(&past[i + 1].0, &past[i].0)).collect();
    let mut g: Vec<Vec<f64>> = (0..m)
        .map(|i| (0..m).map(|j| dot(&df[i], &df[j])).collect())
        .collect();
    let trace = (0..m).map(|i| g[i][i]).sum::<f64>();
    for (i, row) in g.iter_mut().enumerate() {
        row[i] += 1e-10 * trace;
    }
    let b: Vec<f64> = df.iter().map(|d| dot(d, asked)).collect();
    let gamma = solve_small(g, b)?;
    Some(
        (0..asked.len())
            .map(|k| {
                asked[k]
                    - (0..m)
                        .map(|i| (dx[i][k] + df[i][k]) * gamma[i])
                        .sum::<DVec3>()
            })
            .collect(),
    )
}

/// How unfair `surface` is where `inside` says: the mean of the worst
/// hundredth of how fast its mean curvature changes between neighbouring
/// places of a grid over the square, per mm. What zebra stripes show as
/// ripples, and as a pinch; a sphere's and a cylinder's is nothing. A fill
/// keeps its fairing only where this does not rise noticeably (or fairing
/// met the sides or guides better): harmonic mean curvature, a sphere where
/// the sides lie on one, trebled it in the open middle of a cushion tangent
/// to walls through two points, and made it a saddle. The
/// worst hundredth's mean, not its least: the stripes of a crater pinched
/// to the point it dips through unfaired, too few places to move the 99th
/// percentile, and fairing, which rounds its bottom, was refused.
pub(crate) fn unfairness(surface: &Surface, inside: &(dyn Fn(f64, f64) -> bool + Sync)) -> f64 {
    let n = (2 * (surface.nu.max(surface.nv) - surface.degree)).clamp(32, 160);
    let place = |i: usize| i as f64 / n as f64;
    // a column's basis functions are every row's there, and a row's its own
    let along_u: Vec<_> = (0..=n).map(|i| surface.along_u(place(i), 2)).collect();
    let at = |i: usize, j: usize, along_v: &(usize, Ders)| {
        inside(place(i), place(j)).then(|| {
            let [s, su, sv, suu, suv, svv] = surface.second_on(&along_u[i], along_v);
            let nr = su.cross(sv).normalize_or_zero();
            let (e, f, g) = (su.dot(su), su.dot(sv), sv.dot(sv));
            let den = e * g - f * f;
            let h = match den > 1e-30 {
                true => (e * svv.dot(nr) - 2.0 * f * suv.dot(nr) + g * suu.dot(nr)) / (2.0 * den),
                false => 0.0,
            };
            (s, h)
        })
    };
    let grid: Vec<Option<(DVec3, f64)>> = side_by_side(shared(n + 1, 8), |rows| {
        let mut out = Vec::with_capacity(rows.len() * (n + 1));
        for j in rows {
            let along_v = surface.along_v(place(j), 2);
            out.extend((0..=n).map(|i| at(i, j, &along_v)));
        }
        out
    })
    .concat();
    let mut rates = Vec::new();
    for j in 0..=n {
        for i in 0..=n {
            let Some((p, h)) = grid[j * (n + 1) + i] else {
                continue;
            };
            let right = (i < n).then(|| grid[j * (n + 1) + i + 1]).flatten();
            let up = (j < n).then(|| grid[(j + 1) * (n + 1) + i]).flatten();
            for (q, k) in [right, up].into_iter().flatten() {
                let d = p.distance(q);
                if d > 1e-9 {
                    rates.push((h - k).abs() / d);
                }
            }
        }
    }
    if rates.is_empty() {
        return 0.0;
    }
    rates.sort_by(f64::total_cmp);
    let worst = &rates[rates.len() * 99 / 100..];
    worst.iter().sum::<f64>() / worst.len() as f64
}

/// Whether fairing left `after` no less fair than `before` was, by more
/// than [`NOTICEABLY`]: on a cylinder or a cone, where fairing is what
/// keeps the answer on it, the two differ by rounding (a few percent of
/// next to nothing), and held to the last bit a window cut in a cone lost
/// its fairing and came 0.0013 mm off the cone.
pub(crate) fn fairer(
    after: &Surface,
    before: &Surface,
    inside: &(dyn Fn(f64, f64) -> bool + Sync),
) -> bool {
    let (a, b) = (unfairness(after, inside), unfairness(before, inside));
    a <= b * NOTICEABLY + 1e-9
}

/// How much less fair fairing may leave a fill and still be kept: a tenth.
/// Where it rippled a cushion or marked a dome it left it a quarter as
/// unfair again or worse (1.29 to 5.2); where it is what keeps a window on
/// its cylinder, cone or sphere, or rounds a crater's bottom, it left it as
/// fair or fairer (0.36 to 1.0).
const NOTICEABLY: f64 = 1.1;

/// Fairs `surface` in place (see the module): the control points
/// `moving` names move, the equations weigh each point of the parameter
/// square by `weight(u, v)`, and each round keeps `keep`. `lu` and `lv`
/// are the hole's sizes along u and v, for the damping's plate.
pub fn fair(
    surface: &mut Surface,
    moving: &dyn Fn(usize, usize) -> bool,
    weight: &(dyn Fn(f64, f64) -> f64 + Sync),
    keep: &[Keep],
    lu: f64,
    lv: f64,
    opts: &Options,
) -> Fairing {
    let p = surface.degree;
    let (nu, nv) = (surface.nu, surface.nv);
    let still = Fairing {
        rounds: 0,
        step: 0.0,
        settled: true,
    };
    if p < 3 || opts.fairing_rounds == 0 {
        return still;
    }
    // ordered along the shorter direction first, which keeps the band
    // narrow
    let along_v = nv <= nu;
    let mut index: Vec<Option<usize>> = vec![None; nu * nv];
    let mut n = 0;
    let order: Vec<(usize, usize)> = if along_v {
        (0..nu).flat_map(|i| (0..nv).map(move |j| (i, j))).collect()
    } else {
        (0..nv).flat_map(|j| (0..nu).map(move |i| (i, j))).collect()
    };
    for &(i, j) in &order {
        if moving(i, j) {
            index[i * nv + j] = Some(n);
            n += 1;
        }
    }
    if n == 0 {
        return still;
    }
    let near = |i: usize, j: usize| {
        let ks = i.saturating_sub(p)..=(i + p).min(nu - 1);
        ks.flat_map(move |k| (j.saturating_sub(p)..=(j + p).min(nv - 1)).map(move |l| (k, l)))
    };
    let mut band = 0;
    for &(i, j) in &order {
        if let Some(r) = index[i * nv + j] {
            for (k, l) in near(i, j) {
                if let Some(c) = index[k * nv + l] {
                    band = band.max(r.abs_diff(c));
                }
            }
        }
    }
    let at = |i: usize, j: usize| index[i * nv + j];
    // the threads' runs of spans along the numbering's outer direction,
    // each with the rows its control points hold
    let (outer, inner) = if along_v { (nu, nv) } else { (nv, nu) };
    let numbered =
        |o: usize| (0..inner).filter_map(move |k| if along_v { at(o, k) } else { at(k, o) });
    let threads = std::thread::available_parallelism()
        .map_or(1, |t| t.get())
        .clamp(1, THREADS)
        .min(outer - p);
    let runs: Vec<Run> = (0..threads)
        .map(|t| {
            let spans = p + (outer - p) * t / threads..p + (outer - p) * (t + 1) / threads;
            // span s holds control points s - p to s along the outer way
            let held = spans.start - p..spans.end;
            let first = held.clone().flat_map(numbered).min().unwrap_or(0);
            let last = held.flat_map(numbered).max().map_or(first, |r| r + 1);
            Run {
                spans,
                rows: first..last.max(first),
            }
        })
        .collect();
    let width = band.min(n - 1);
    let plate = Plate::new(&surface.knots_u, &surface.knots_v, p, lu, lv);
    let plate_mean = order
        .iter()
        .filter(|&&(i, j)| at(i, j).is_some())
        .map(|&(i, j)| plate.entry(i, j, i, j))
        .sum::<f64>()
        / n as f64;
    let spans = (nu - p).max(nv - p) as f64;
    let mut step = 0.0;
    // the surface last taken, the equations' residual there, and how much
    // harder than asked the moves are damped: a step that leaves the
    // residual larger is undone and the damping raised tenfold, one that
    // does not lowers it again (Levenberg and Marquardt). The held
    // coefficients can be far off where the surface turns sharply (a
    // corner whose faces meet square), and an undamped step there throws
    // the surface away.
    let mut taken: Option<(Vec<DVec3>, f64)> = None;
    let mut trial = false;
    let mut harder = 1.0_f64;
    let mut undone = 0;
    // the last rounds' places and asked moves, for Anderson's acceleration
    let mut past: Vec<(Vec<DVec3>, Vec<DVec3>)> = Vec::new();
    // where it counts (its weight whole), how unfair it was, and after the
    // last round
    let inside = |u: f64, v: f64| weight(u, v) >= 0.5;
    let before = unfairness(surface, &inside);
    let mut last: Option<f64> = None;
    for round in 1..=opts.fairing_rounds {
        let reference: &Surface = surface;
        let directions = acting(reference, weight, &runs, along_v);
        let parts = in_threads(&runs, &|run: &Run| {
            let mut slab = Slab::new(run.rows.clone(), width);
            let mut rhs = vec![0.0; n];
            let ours = |su: usize, sv: usize| run.spans.contains(&if along_v { su } else { sv });
            match opts.fairness {
                Fairness::Harmonic => bending_on(
                    reference,
                    &directions,
                    weight,
                    &ours,
                    |points, coefs, along, values| {
                        take(&mut slab, &mut rhs, &at, points, coefs, along, &values)
                    },
                ),
                Fairness::Variation => variation_on(
                    reference,
                    &directions,
                    weight,
                    &ours,
                    |points, coefs, along, values| {
                        take(&mut slab, &mut rhs, &at, points, coefs, along, &values)
                    },
                ),
            }
            (slab, rhs)
        });
        let mut a = Band::new(n, width);
        let mut rhs = vec![0.0; n];
        for (slab, part) in &parts {
            a.merge(slab);
            for (r, v) in rhs.iter_mut().zip(part) {
                *r += v;
            }
        }
        let stiffness = a.mean_diagonal().max(1e-300);
        if !keep.is_empty() {
            let w = KEEP_WEIGHT * stiffness * spans / keep.len() as f64;
            for k in keep {
                hold(&mut a, &mut rhs, surface, &directions, &at, k, w);
            }
        }
        let residual = rhs.iter().map(|r| r * r).sum::<f64>().sqrt();
        if let Some((poles, before)) = &taken
            && trial
            && residual > *before
        {
            surface.poles.clone_from(poles);
            harder *= 10.0;
            trial = false;
            past.clear();
            undone += 1;
            // only crawling on, or step after step undone: the equations
            // have no fair answer here (corners whose faces meet at 40 to 80
            // degrees: 19 rounds before the damping alone gave up)
            if harder > 1e5 || undone >= UNDONE {
                return Fairing {
                    rounds: round,
                    step,
                    settled: false,
                };
            }
            continue;
        }
        if trial {
            harder = (harder / 3.0).max(1.0);
        }
        taken = Some((surface.poles.clone(), residual));
        let damping = harder * opts.damping.max(1e-12) * stiffness / plate_mean;
        for &(i, j) in &order {
            let Some(r) = at(i, j) else { continue };
            for (k, l) in near(i, j) {
                if let Some(c) = at(k, l)
                    && c <= r
                {
                    let turn = directions[i * nv + j].dot(directions[k * nv + l]);
                    a.add(r, c, damping * plate.entry(i, j, k, l) * turn);
                }
            }
        }
        // a round that cannot be solved leaves the surface as it stands,
        // a valid fill if a less fair one; the report shows the rounds
        // stopped short
        let Ok(x) = a.solve(&rhs) else {
            return Fairing {
                rounds: round - 1,
                step,
                settled: false,
            };
        };
        // the moves asked, along each point's direction, and where the
        // points stand
        let mut places = Vec::with_capacity(n);
        let mut asked = Vec::with_capacity(n);
        for &(i, j) in &order {
            if let Some(r) = at(i, j) {
                places.push(surface.poles[i * nv + j]);
                asked.push(directions[i * nv + j] * x[r]);
            }
        }
        let largest = |moves: &[DVec3]| moves.iter().fold(0.0_f64, |m, d| m.max(d.length()));
        let wanted = largest(&asked);
        // no point moves further in a round than a twentieth of the hole;
        // a move cut short is no round of a steady run, nor is one after
        // a step undone
        let reach = 0.05 * (lu * lv).sqrt();
        let mut moves = if wanted > reach {
            past.clear();
            asked.iter().map(|d| *d * (reach / wanted)).collect()
        } else {
            past.push((places, asked.clone()));
            if past.len() > DEPTH + 1 {
                past.remove(0);
            }
            accelerated(&past).unwrap_or(asked)
        };
        let far = largest(&moves);
        if far > reach {
            past.clear();
            for d in &mut moves {
                *d *= reach / far;
            }
        }
        step = largest(&moves);
        let mut k = 0;
        for &(i, j) in &order {
            if at(i, j).is_some() {
                surface.poles[i * nv + j] += moves[k];
                k += 1;
            }
        }
        trial = true;
        // fairing that leaves the fill noticeably less fair than it found
        // it, and no fairer than the round before, is given up: it will be
        // thrown away (`fairer`), and on a star's cushion its rounds were
        // three quarters of the time. Every fairing kept on the showcases
        // stayed under the mark or fell back under it every round.
        let now = unfairness(surface, &inside);
        if now > before * NOTICEABLY + 1e-9 && last.is_some_and(|l| now >= l) {
            return Fairing {
                rounds: round,
                step,
                settled: false,
            };
        }
        last = Some(now);
        if wanted < opts.tolerance {
            return Fairing {
                rounds: round,
                step,
                settled: true,
            };
        }
    }
    Fairing {
        rounds: opts.fairing_rounds,
        step,
        settled: false,
    }
}

/// The direction each control point moves in: the surface's normal where
/// the point acts, the mean of the normals over the weighed part of its
/// support, each by the point's basis function there. (The normal at the
/// point's Greville abscissa will not do for a trimmed fill: a point
/// outside the boundary has it out on the surface's extension, where the
/// surface may turn far from where the point's moves count, and a move
/// along it barely changes the equations that drive it, which then drive
/// it on round after round.) Where a point acts nowhere, its Greville
/// normal; where the surface has none either (a corner pinched to a
/// point), the mean of the others, so no row of the system is empty.
fn acting(
    surface: &Surface,
    weight: &(dyn Fn(f64, f64) -> f64 + Sync),
    runs: &[Run],
    along_v: bool,
) -> Vec<DVec3> {
    let p = surface.degree;
    let (nu, nv) = (surface.nu, surface.nv);
    let (ku, kv) = (&surface.knots_u, &surface.knots_v);
    let (nodes, _) = gauss_legendre(p + 1);
    // each span's Gauss points along each way, with the basis functions
    // and their first derivatives there, worked out once
    type Points = Vec<(f64, [f64; 8], [f64; 8])>;
    let along = |knots: &[f64], n: usize| -> Vec<Points> {
        (p..n)
            .map(|s| {
                let (t0, t1) = (knots[s], knots[s + 1]);
                nodes
                    .iter()
                    .map(|x| {
                        let t = (t0 + t1) / 2.0 + (t1 - t0) / 2.0 * x;
                        let d = ders_into(knots, p, s, t, 1);
                        (t, d[0], d[1])
                    })
                    .collect()
            })
            .collect()
    };
    let (gu, gv) = (along(ku, nu), along(kv, nv));
    let parts = in_threads(runs, &|run: &Run| {
        let mut sums = vec![DVec3::ZERO; nu * nv];
        for su in p..nu {
            for sv in p..nv {
                if !run.spans.contains(&if along_v { su } else { sv }) {
                    continue;
                }
                if ku[su + 1] <= ku[su] || kv[sv + 1] <= kv[sv] {
                    continue;
                }
                for (u, fu, du) in &gu[su - p] {
                    for (v, fv, dv) in &gv[sv - p] {
                        let w = weight(*u, *v);
                        if w == 0.0 {
                            continue;
                        }
                        let (mut su_, mut sv_) = (DVec3::ZERO, DVec3::ZERO);
                        for a in 0..=p {
                            let row = (su - p + a) * nv + sv - p;
                            for b in 0..=p {
                                let q = surface.poles[row + b];
                                su_ += q * (du[a] * fv[b]);
                                sv_ += q * (fu[a] * dv[b]);
                            }
                        }
                        let n = su_.cross(sv_).normalize_or_zero();
                        for (a, &fa) in fu.iter().take(p + 1).enumerate() {
                            let row = (su - p + a) * nv + sv - p;
                            for (b, &fb) in fv.iter().take(p + 1).enumerate() {
                                // by the weight squared: where a point acts
                                // in full, not where it is only weighed a
                                // little, if it acts anywhere
                                sums[row + b] += n * (w * w * fa * fb);
                            }
                        }
                    }
                }
            }
        }
        sums
    });
    let mut sums = vec![DVec3::ZERO; nu * nv];
    for part in parts {
        for (s, x) in sums.iter_mut().zip(part) {
            *s += x;
        }
    }
    let mut directions: Vec<DVec3> = sums.iter().map(|s| s.normalize_or_zero()).collect();
    for i in 0..nu {
        let u = greville(ku, p, i);
        for j in 0..nv {
            if directions[i * nv + j] == DVec3::ZERO {
                directions[i * nv + j] = surface.normal(u, greville(kv, p, j));
            }
        }
    }
    let mean = directions.iter().sum::<DVec3>().normalize_or_zero();
    for d in directions.iter_mut().filter(|d| **d == DVec3::ZERO) {
        *d = mean;
    }
    directions
}

/// Adds one quadrature point's equations to the round's system: each
/// moving control point's test function against the residuals at the
/// surface as it stands (the right-hand side), and the moves' effect on
/// them (the matrix, symmetric: the residuals' squares' Hessian). The
/// right-hand side alone decides where the rounds settle, where it
/// vanishes; the matrix only how they get there.
fn take<const R: usize>(
    a: &mut impl Sink,
    rhs: &mut [f64],
    index: &impl Fn(usize, usize) -> Option<usize>,
    points: &[(usize, usize)],
    coefs: &[[f64; R]],
    along: &[f64],
    values: &[f64; R],
) {
    let dot = |x: &[f64; R], y: &[f64; R]| x.iter().zip(y).map(|(a, b)| a * b).sum::<f64>();
    // the moving points among them, each looked up once
    let mut at = [(0usize, 0usize); (MAX_DEGREE + 1) * (MAX_DEGREE + 1)];
    let mut count = 0;
    for (k, &(i, j)) in points.iter().enumerate() {
        if let Some(r) = index(i, j) {
            at[count] = (k, r);
            count += 1;
        }
    }
    let at = &at[..count];
    for &(ka, r) in at {
        rhs[r] -= dot(&coefs[ka], values);
        let scaled: [f64; R] = std::array::from_fn(|x| along[ka] * coefs[ka][x]);
        for &(kb, c) in at {
            if c <= r {
                a.add(r, c, along[kb] * dot(&scaled, &coefs[kb]));
            }
        }
    }
}

/// Adds the penalties that keep `k` through a round, weighing `w`: the
/// surface's distance from the point along its normal, and the tangent
/// plane's tilt from the kept one, both as they change with the moves.
fn hold(
    a: &mut Band,
    rhs: &mut [f64],
    surface: &Surface,
    directions: &[DVec3],
    index: &impl Fn(usize, usize) -> Option<usize>,
    k: &Keep,
    w: f64,
) {
    let p = surface.degree;
    let (u, v) = k.at;
    let (su, sv) = (
        find_span(&surface.knots_u, p, u),
        find_span(&surface.knots_v, p, v),
    );
    let bu = ders_basis(&surface.knots_u, p, su, u, 2);
    let bv = ders_basis(&surface.knots_v, p, sv, v, 2);
    let [s, s_u, s_v, s_uu, s_uv, s_vv] = surface.second(u, v);
    let n_here = s_u.cross(s_v).normalize_or_zero();
    // the rows: the moving points' coefficients and the target
    let mut row = |coef: &dyn Fn(usize, usize, usize, usize) -> f64, target: f64, w: f64| {
        let mut terms: Vec<(usize, f64)> = Vec::with_capacity((p + 1) * (p + 1));
        for a_ in 0..=p {
            for b_ in 0..=p {
                let (i, j) = (su - p + a_, sv - p + b_);
                if let Some(r) = index(i, j) {
                    let c = coef(a_, b_, i, j);
                    if c != 0.0 {
                        terms.push((r, c));
                    }
                }
            }
        }
        let norm2 = terms.iter().map(|(_, c)| c * c).sum::<f64>();
        if norm2 < 1e-24 {
            return;
        }
        for (x, &(r, cr)) in terms.iter().enumerate() {
            rhs[r] += w * cr * target / norm2;
            for &(c, cc) in &terms[..=x] {
                a.add(r, c, w * cr * cc / norm2);
            }
        }
    };
    let nv = surface.nv;
    // on the point, along the normal here
    row(
        &|a_, b_, i, j| bu[0][a_] * bv[0][b_] * n_here.dot(directions[i * nv + j]),
        n_here.dot(k.point - s),
        w,
    );
    if let Some(n) = k.normal
        && k.tangency > 0.0
    {
        row(
            &|a_, b_, i, j| bu[1][a_] * bv[0][b_] * n.dot(directions[i * nv + j]),
            -n.dot(s_u),
            w * k.tangency,
        );
        row(
            &|a_, b_, i, j| bu[0][a_] * bv[1][b_] * n.dot(directions[i * nv + j]),
            -n.dot(s_v),
            w * k.tangency,
        );
        if let Some((form, a)) = k.bend {
            // the second derivative across along the normal, against what
            // the face's form makes of the derivative across as it stands
            // (a move along the normal barely turns that derivative)
            let slope = s_u * a.x + s_v * a.y;
            let bend = s_uu * (a.x * a.x) + s_uv * (2.0 * a.x * a.y) + s_vv * (a.y * a.y);
            row(
                &|a_, b_, i, j| {
                    (bu[2][a_] * bv[0][b_] * a.x * a.x
                        + bu[1][a_] * bv[1][b_] * 2.0 * a.x * a.y
                        + bu[0][a_] * bv[2][b_] * a.y * a.y)
                        * n.dot(directions[i * nv + j])
                },
                crate::fill::form(&form, slope, slope) - n.dot(bend),
                w * k.tangency,
            );
        }
    }
}
