//! Solving one component: its rows reduced by union-find, then dog-leg
//! with minimum-norm Gauss-Newton steps, Levenberg-Marquardt where that
//! stalls; and a drag's prioritised least squares.
//!
//! **Reduction.** Each `Equal` between two unknowns merges them (a
//! coincident, a horizontal, equal radii, a control point's centre on its
//! pole), and each between an unknown and a constant pins it (a radius, a
//! coordinate, what a Fix holds), as planegcs's `initSolution` reduces
//! equalities; what is left is solved over the merged classes.
//!
//! **Minimum-norm steps.** A step is the least change of the parameters
//! that meets the rows to first order (`J⁺r`), each class counted as the
//! parameters it merges, so geometry nothing holds moves as little as it
//! can. planegcs's dog-leg takes a full-pivoting LU's solution, which sets
//! some free parameters to zero change and moves others more than needed.
//! A pattern's copies and an offset's curves count for next to nothing, so a
//! new spacing or distance moves them and not what they copy; a size given on
//! an offset can only be met by moving its original, and is solved with every
//! parameter counted alike where that stops it ([`Problem::follows`]).
//!
//! **Dog-leg** is Powell's (Madsen, Nielsen and Tingleff 3.3) with the
//! sign of `h_sd·(h_gn - h_sd)` kept: planegcs takes its absolute value
//! (GCS.cpp's `gb = (h_sd.transpose() * b).norm()`), so
//! where it is negative the step stops short of the trust region.
//!
//! **Drags** are prioritised least squares: the relations met exactly,
//! the dragged points as near the pointer as they allow, and the rest
//! changed as little as it can, in that order (each step the minimum-norm
//! step of the relations, then the drag's best within their null space).

use crate::build::{Role, Row, System};
use crate::eqs::{self, Eq, NONE, Scalar};
use crate::geom::Kind;
use crate::linalg::{
    Bordered, InOrder, Places, SparseCholesky, SparseVec, cholesky, cholesky_apply,
};
use crate::num::Slots;

/// A residual this small (mm, radians) is met (planegcs's `DL_tolf`).
pub(crate) const MET: f64 = 1e-10;
/// Dog-leg's and Levenberg-Marquardt's iterations each, at most; but a
/// solve stops sooner where it stalls (`Progress`).
const ITERATIONS: usize = 1000;
/// Iterations between a solve's checks of its progress.
const STRETCH: usize = 50;

/// How long a solve is given: its iterations, how many between checks of its
/// progress, and what of its error a stretch may leave.
struct Patience {
    iterations: usize,
    stretch: usize,
    left: f64,
}

/// A solve whose answer is the sketch's.
const FULL: Patience = Patience {
    iterations: ITERATIONS,
    stretch: STRETCH,
    left: 0.99,
};

/// One way of several that a relation may be met ([`tried`]): the way that
/// serves closes in at once, and one that cannot creeps to its last iteration.
const TRIAL: Patience = Patience {
    iterations: 100,
    stretch: 10,
    left: 0.5,
};

/// The most rows a trial is given [`FULL`] patience for: there it costs a few
/// milliseconds whatever comes of it.
const SMALL: usize = 60;

/// Whether a solve is still getting somewhere: its error checked every
/// `STRETCH` iterations, and stalled where a stretch took off less than a
/// hundredth of it. planegcs stops each of its solvers at 100 iterations
/// whatever they are doing (`maxIter`, GCS.cpp), and so did the engine:
/// an elliptical arc's end taken 50 mm to a line's, the trust region held
/// small by a model that only fairly predicts the arc, was still closing
/// in steadily at 100 and reported failed where FreeCAD solved it
/// (it needs some 200). A solve that is stuck stops
/// at its first check, sooner than at 100.
struct Progress<'a> {
    at: f64,
    given: &'a Patience,
}

impl Progress<'_> {
    fn new(err: f64, given: &Patience) -> Progress<'_> {
        Progress { at: err, given }
    }

    /// At iteration `i` with error `err`: whether to go on.
    fn going(&mut self, i: usize, err: f64) -> bool {
        if i == 0 || !i.is_multiple_of(self.given.stretch) {
            return true;
        }
        let on = err < self.given.left * self.at;
        self.at = err;
        on
    }
}
/// A component of more reduced unknowns than this steps through sparse
/// QR.
const DENSE_STEP: usize = 300;
/// The most rows whose normal equations are factored full; past it the
/// sparse factor of a sketch's few entries a row is quicker.
const DENSE_ROWS: usize = 48;

/// How much cheaper moving a pattern's copy is than anything else
/// (its column's scale; the square of it in a step's measure).
const COPIED_SCALE: f64 = 10_000.0;
/// An offset this near where its curve puts it follows it (mm, radians): far
/// more than a solve leaves, far less than any distance typed changes.
const FOLLOWS: f64 = 1e-7;

/// One component made ready to solve: its unknowns merged into classes.
pub(crate) struct Problem {
    /// The rows left to solve (indices into the system's rows).
    pub rows: Vec<usize>,
    /// Per parameter: its class, or `NONE` for a constant or a pinned one.
    pub unknown_of: Places,
    /// Per class: its parameters.
    pub members: Vec<Vec<usize>>,
    /// Per class: `1/sqrt(members)`, the column scale that makes a step's
    /// norm the parameters' own.
    pub weight: Vec<f64>,
    /// Whether what moves before anything else is offsets alone, each where
    /// its curve puts it as the solve starts. No distance has changed then, so
    /// nothing asks for the offsets to move without their curves: a size given
    /// on one moves both.
    pub follows: bool,
}

fn find(root: &mut [usize], mut i: usize) -> usize {
    while root[i] != i {
        root[i] = root[root[i]];
        i = root[i];
    }
    i
}

/// A scalar's constant value, where it is one (a fixed parameter too).
fn constant(sys: &System, s: &Scalar) -> Option<f64> {
    match s {
        Scalar::Fixed(v) => Some(*v),
        Scalar::Param(p) if sys.constant(*p) => Some(sys.curves.values[*p]),
        _ => None,
    }
}

impl Problem {
    /// The component of `params` with `rows` to meet (the dependent ones
    /// left out): merges and pins applied to `sys`'s values.
    pub fn new(sys: &mut System, params: &[usize], rows: &[usize]) -> Problem {
        let mut place = std::collections::HashMap::with_capacity(params.len());
        for (k, &p) in params.iter().enumerate() {
            place.insert(p, k);
        }
        let n = params.len();
        // (before the merges and the pins below move anything)
        let of = |ties: &[usize], r: usize| ties.binary_search(&sys.rows[r].rel).is_ok();
        let follows = !sys.offsets.is_empty()
            && rows.iter().all(|&r| {
                !of(&sys.patterns, r)
                    && (!of(&sys.offsets, r)
                        || eqs::value_of(&sys.rows[r].eq, &sys.curves).abs() <= FOLLOWS)
            });
        let mut root: Vec<usize> = (0..n).collect();
        let mut pin: Vec<Option<f64>> = vec![None; n];
        let mut left = vec![];
        let unknown = |p: usize, sys: &System| !sys.fixed[p];
        // merges first, then pins on the merged classes: a pin a class has
        // already, at another value, is no pin but a row (a conflict the
        // solve then cannot meet, never a silent override)
        let mut pins = vec![];
        for &r in rows {
            match &sys.rows[r].eq {
                Eq::Equal {
                    a: Scalar::Param(p),
                    b: Scalar::Param(q),
                    ratio,
                } if *ratio == 1.0 && unknown(*p, sys) && unknown(*q, sys) => {
                    let (a, b) = (find(&mut root, place[p]), find(&mut root, place[q]));
                    if a != b {
                        root[a.max(b)] = a.min(b);
                    }
                }
                Eq::Equal {
                    a: Scalar::Param(p),
                    b,
                    ratio,
                } if unknown(*p, sys) && constant(sys, b).is_some() => {
                    pins.push((r, place[p], ratio * constant(sys, b).unwrap_or(0.0)));
                }
                Eq::Equal {
                    a,
                    b: Scalar::Param(q),
                    ratio,
                } if unknown(*q, sys) && *ratio != 0.0 && constant(sys, a).is_some() => {
                    pins.push((r, place[q], constant(sys, a).unwrap_or(0.0) / ratio));
                }
                Eq::Hold { param, value } if place.contains_key(param) => {
                    pins.push((r, place[param], *value));
                }
                _ => left.push(r),
            }
        }
        for (r, k, v) in pins {
            let c = find(&mut root, k);
            match pin[c] {
                None => pin[c] = Some(v),
                Some(w) if (w - v).abs() <= 1e-12 * (1.0 + w.abs()) => {}
                Some(_) => left.push(r),
            }
        }
        // each class: its members, its pin, its value
        let mut class_of = vec![usize::MAX; n];
        let mut members: Vec<Vec<usize>> = vec![];
        let mut pinned: Vec<Option<f64>> = vec![];
        for k in 0..n {
            let r = find(&mut root, k);
            if class_of[r] == usize::MAX {
                class_of[r] = members.len();
                members.push(vec![]);
                pinned.push(None);
            }
            let c = class_of[r];
            class_of[k] = c;
            members[c].push(params[k]);
            if pinned[c].is_none() {
                pinned[c] = pin[r];
            }
        }
        let mut unknown_of = Places::new(sys.curves.values.len());
        let mut free_members = vec![];
        for (c, m) in members.iter().enumerate() {
            let value = match pinned[c] {
                Some(v) => v,
                None => m.iter().map(|&p| sys.curves.values[p]).sum::<f64>() / m.len() as f64,
            };
            for &p in m {
                sys.curves.values[p] = value;
            }
            if pinned[c].is_none() {
                let u = free_members.len() as u32;
                for &p in m {
                    unknown_of.put(p, u);
                }
                free_members.push(m.clone());
            }
        }
        sys.curves.carry();
        // a pattern's copy moves before anything else: its
        // parameters held to its original are as good as free, so a
        // change to the pattern's spacing moves the copies, not the
        // original (least change measured mostly on what is not copied)
        let copied = |p: &usize| sys.copied.get(*p).copied().unwrap_or(false);
        let weight = free_members
            .iter()
            .map(|m| {
                let w = 1.0 / (m.len() as f64).sqrt();
                if m.iter().all(copied) {
                    w * COPIED_SCALE
                } else {
                    w
                }
            })
            .collect();
        Problem {
            rows: left,
            unknown_of,
            members: free_members,
            weight,
            follows,
        }
    }

    /// The same problem with every parameter counted alike.
    fn even(&self) -> Problem {
        Problem {
            rows: self.rows.clone(),
            unknown_of: self.unknown_of.clone(),
            members: self.members.clone(),
            weight: self
                .members
                .iter()
                .map(|m| 1.0 / (m.len() as f64).sqrt())
                .collect(),
            follows: self.follows,
        }
    }

    pub fn x(&self, sys: &System) -> Vec<f64> {
        self.members
            .iter()
            .map(|m| sys.curves.values[m[0]])
            .collect()
    }

    pub fn set(&self, sys: &mut System, x: &[f64]) {
        for (m, v) in self.members.iter().zip(x) {
            for &p in m {
                sys.curves.values[p] = *v;
            }
        }
        sys.curves.carry();
    }

    pub fn residuals(&self, sys: &System) -> Vec<f64> {
        self.rows
            .iter()
            .map(|&r| eqs::value_of(&sys.rows[r].eq, &sys.curves))
            .collect()
    }

    /// The residuals and the Jacobian over the classes, its columns scaled
    /// by the classes' weights.
    pub fn jacobian(&self, sys: &System, slots: &mut Slots) -> (Vec<f64>, Vec<SparseVec>) {
        let mut out = vec![];
        let mut f = Vec::with_capacity(self.rows.len());
        let mut j = Vec::with_capacity(self.rows.len());
        for &r in &self.rows {
            let v = eqs::gradient(
                &sys.rows[r].eq,
                &sys.curves,
                &self.unknown_of,
                slots,
                &mut out,
            );
            f.push(v);
            j.push(
                out.iter()
                    .map(|&(u, g)| (u, g * self.weight[u as usize]))
                    .collect(),
            );
        }
        (f, j)
    }
}

fn max_abs(v: &[f64]) -> f64 {
    v.iter().fold(0.0f64, |m, x| m.max(x.abs()))
}

fn sq(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum()
}

/// `J v` for sparse rows.
fn mul(j: &[SparseVec], v: &[f64]) -> Vec<f64> {
    j.iter()
        .map(|r| r.iter().map(|&(c, x)| x * v[c as usize]).sum())
        .collect()
}

/// `Jᵀ w`.
fn mul_t(j: &[SparseVec], w: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![0.0; n];
    for (r, wi) in j.iter().zip(w) {
        if *wi != 0.0 {
            for &(c, x) in r {
                out[c as usize] += x * wi;
            }
        }
    }
    out
}

/// `(J Jᵀ + mu I) y = b` solved; `None` where it cannot be.
fn normal_solve(j: &[SparseVec], n: usize, mu: f64, b: &[f64]) -> Option<Vec<f64>> {
    Some(Normal::new(j, n, mu)?.solve(b))
}

/// `J Jᵀ + mu I` factored, for as many right-hand sides as asked: a
/// drag's step, its targets' projections and its corrections share one.
enum Normal {
    Empty,
    /// The Cholesky factor of the rows' Gram matrix.
    Dense {
        l: Vec<f64>,
        m: usize,
    },
    /// The sparse Cholesky factor, in a fill-reducing order.
    Sparse(SparseCholesky),
    /// The same where some unknowns are in many of the rows.
    Bordered(Box<Bordered>),
}

impl Normal {
    fn new(j: &[SparseVec], n: usize, mu: f64) -> Option<Normal> {
        Normal::damped(j, n, &|_| mu)
    }

    /// `J Jᵀ` with `mu` of each row on its diagonal, factored.
    fn damped(j: &[SparseVec], n: usize, mu: &dyn Fn(usize) -> f64) -> Option<Normal> {
        let m = j.len();
        if m == 0 {
            return Some(Normal::Empty);
        }
        if m <= DENSE_ROWS {
            let mut dense = vec![vec![0.0; n]; m];
            for (i, r) in j.iter().enumerate() {
                for &(c, x) in r {
                    dense[i][c as usize] += x;
                }
            }
            let mut a = vec![0.0; m * m];
            for p in 0..m {
                for q in p..m {
                    let s: f64 = j[p].iter().map(|&(c, x)| x * dense[q][c as usize]).sum();
                    a[p * m + q] = s;
                    a[q * m + p] = s;
                }
                a[p * m + p] += mu(p);
            }
            return Some(Normal::Dense {
                l: cholesky(a, m)?,
                m,
            });
        }
        if let Some(b) = Bordered::new(j, n, mu) {
            return Some(Normal::Bordered(Box::new(b)));
        }
        SparseCholesky::new(j, n, mu).map(Normal::Sparse)
    }

    fn solve(&self, b: &[f64]) -> Vec<f64> {
        match self {
            Normal::Empty => vec![],
            Normal::Dense { l, m } => cholesky_apply(l, *m, b.to_vec()),
            Normal::Sparse(f) => f.solve(b),
            Normal::Bordered(f) => f.solve(b),
        }
    }
}

/// The minimum-norm Gauss-Newton step `-J⁺ f`: through QR of Jᵀ when
/// small (dependent rows skipped), the damped normal equations of the
/// rows when large.
fn gauss_newton(j: &[SparseVec], f: &[f64], n: usize) -> Option<Vec<f64>> {
    if n <= DENSE_STEP && j.len() <= DENSE_STEP {
        let refs: Vec<&[(u32, f64)]> = j.iter().map(|r| r.as_slice()).collect();
        let qr = InOrder::new(&refs, n, 1e-13);
        let b: Vec<f64> = qr
            .place
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.map(|_| -f[i]))
            .collect();
        return Some(qr.min_norm(&b));
    }
    let scale = j
        .iter()
        .map(|r| r.iter().map(|x| x.1 * x.1).sum::<f64>())
        .fold(0.0f64, f64::max);
    let y = normal_solve(j, n, 1e-14 * scale.max(1e-300), f)?;
    Some(mul_t(j, &y, n).into_iter().map(|x| -x).collect())
}

/// Minimum-norm steps on `pb`'s rows alone from `x` (set in `sys`), a
/// few, until they are met: what a drag's step along the relations needs
/// to land on them again. The step's own Jacobian and its factor serve
/// (a chord method: the step is short, and no factoring again).
fn back_onto(sys: &mut System, pb: &Problem, j: &[SparseVec], normal: &Normal, x: &mut [f64]) {
    if j.is_empty() {
        return;
    }
    for _ in 0..8 {
        let f = pb.residuals(sys);
        if max_abs(&f) <= MET {
            return;
        }
        let y = normal.solve(&f);
        let h = mul_t(j, &y, x.len());
        for ((xi, hi), wt) in x.iter_mut().zip(&h).zip(&pb.weight) {
            *xi -= hi * wt;
        }
        pb.set(sys, x);
    }
}

/// How a solve ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Solved,
    Failed,
}

/// Solves one problem in place: dog-leg, then Levenberg-Marquardt from
/// where it started if dog-leg did not meet every row. Then, for a size given
/// on an offset, dog-leg with every parameter counted alike:
/// the step that moves the offset and its curve together is a long one as
/// [`COPIED_SCALE`] measures it, so the trust region cuts it short, and the
/// offset, cheap to move, turns instead until neither solver gets further.
pub(crate) fn solve(sys: &mut System, pb: &Problem) -> Outcome {
    solve_given(sys, pb, &FULL)
}

/// [`solve`] for one way of several to meet a relation (`relate`'s stages): on
/// a large component given up as soon as it stops closing in. Kept at it to
/// the last iteration, a stage that could not serve took seconds: a leg of a
/// control polygon made horizontal in a spline of 100 points, 2.5 s, where the
/// stage that served took 57 ms.
pub(crate) fn tried(sys: &mut System, pb: &Problem) -> Outcome {
    let small = pb.rows.len() <= SMALL;
    solve_given(sys, pb, if small { &FULL } else { &TRIAL })
}

fn solve_given(sys: &mut System, pb: &Problem, given: &Patience) -> Outcome {
    let x0 = pb.x(sys);
    if pb.rows.is_empty() || pb.members.is_empty() {
        return if max_abs(&pb.residuals(sys)) <= MET {
            Outcome::Solved
        } else {
            Outcome::Failed
        };
    }
    if dog_leg(sys, pb, given) == Outcome::Solved {
        return Outcome::Solved;
    }
    pb.set(sys, &x0);
    if levenberg_marquardt(sys, pb, given) == Outcome::Solved {
        return Outcome::Solved;
    }
    if pb.follows {
        pb.set(sys, &x0);
        return dog_leg(sys, &pb.even(), given);
    }
    Outcome::Failed
}

/// A point's parameter on a B-spline kept between the curve's ends: where
/// a solve took one past an end, it is put at that end and held there,
/// and `rows` solved again over `params` (sorted), until none passes; a
/// periodic curve's is put back in its first turn. Whether `rows` are then
/// met with every such parameter on its curve. planegcs bounds none, so a
/// point "on" a B-spline can land on the polynomial continued past an
/// end, tens of millimetres from the curve itself.
pub(crate) fn bounded(sys: &mut System, params: &[usize], rows: &[usize]) -> bool {
    let first = sys.rows.len();
    let mut ok = true;
    for round in 0.. {
        let mut held = false;
        for k in 0..sys.on_spline.len() {
            let (p, c) = sys.on_spline[k];
            if params.binary_search(&p).is_err() {
                continue;
            }
            let Kind::BSpline(s) = sys.curves.kind(c) else {
                continue;
            };
            let (a, b) = s.domain();
            let u = sys.curves.values[p];
            if s.periodic {
                sys.curves.values[p] = a + (u - a).rem_euclid(b - a);
                continue;
            }
            let slack = 1e-9 * (b - a);
            if u < a - slack || u > b + slack {
                sys.rows.push(Row {
                    eq: Eq::Hold {
                        param: p,
                        value: u.clamp(a, b),
                    },
                    rel: usize::MAX,
                    role: Role::Hold,
                });
                held = true;
            }
        }
        if !held {
            break;
        }
        if round == 4 {
            ok = false;
            break;
        }
        let with: Vec<usize> = rows.iter().copied().chain(first..sys.rows.len()).collect();
        let pb = Problem::new(sys, params, &with);
        if solve(sys, &pb) != Outcome::Solved
            || rows
                .iter()
                .any(|&r| eqs::value_of(&sys.rows[r].eq, &sys.curves).abs() > 10.0 * MET)
        {
            ok = false;
            break;
        }
    }
    sys.rows.truncate(first);
    ok
}

/// Powell's dog-leg in the classes' scaled coordinates.
/// Where the leg from `h_sd` to `h_gn` meets the trust region's edge
/// (`|h_sd| < delta < |h_gn|`): `h_sd + beta (h_gn - h_sd)` with
/// `|h_sd + beta b| = delta`, `c = h_sd . b` keeping its sign. planegcs
/// takes `|c|` (GCS.cpp, DogLeg), so where `c < 0` its
/// step stops short of the edge and it converges more slowly.
fn leg(h_sd: &[f64], h_gn: &[f64], delta: f64) -> Vec<f64> {
    let b: Vec<f64> = h_gn.iter().zip(h_sd).map(|(a, s)| a - s).collect();
    let bb = sq(&b);
    let c: f64 = h_sd.iter().zip(&b).map(|(s, bi)| s * bi).sum();
    let s = delta * delta - sq(h_sd);
    let root = (c * c + bb * s).max(0.0).sqrt();
    let beta = if c <= 0.0 {
        (-c + root) / bb
    } else {
        s / (c + root)
    };
    h_sd.iter().zip(&b).map(|(a, bi)| a + beta * bi).collect()
}

fn dog_leg(sys: &mut System, pb: &Problem, given: &Patience) -> Outcome {
    let n = pb.members.len();
    let mut slots = Slots::default();
    let mut x = pb.x(sys);
    let (mut f, mut j) = pb.jacobian(sys, &mut slots);
    let mut err = 0.5 * sq(&f);
    let diverging = 1e6 * err + 1e12;
    let mut delta = 0.1;
    let mut nu = 2.0;
    let mut progress = Progress::new(err, given);
    for i in 0..given.iterations {
        if max_abs(&f) <= MET {
            return Outcome::Solved;
        }
        if err > diverging || !err.is_finite() || !progress.going(i, err) {
            break;
        }
        // steepest descent, scaled
        let g: Vec<f64> = mul_t(&j, &f, n).into_iter().map(|v| -v).collect();
        let gg = sq(&g);
        if gg == 0.0 {
            break;
        }
        let jg = mul(&j, &g);
        let jgjg = sq(&jg);
        let alpha = if jgjg > 0.0 { gg / jgjg } else { 0.0 };
        let h_sd: Vec<f64> = g.iter().map(|v| alpha * v).collect();
        let Some(h_gn) = gauss_newton(&j, &f, n) else {
            break;
        };
        let gn_norm = sq(&h_gn).sqrt();
        let h_dl: Vec<f64> = if gn_norm <= delta {
            h_gn.clone()
        } else if alpha * gg.sqrt() >= delta {
            let k = delta / gg.sqrt();
            g.iter().map(|v| k * v).collect()
        } else {
            leg(&h_sd, &h_gn, delta)
        };
        let h_norm = sq(&h_dl).sqrt();
        if h_norm <= 1e-80 {
            break;
        }
        let x_new: Vec<f64> = x
            .iter()
            .zip(&h_dl)
            .zip(&pb.weight)
            .map(|((xi, hi), w)| xi + hi * w)
            .collect();
        pb.set(sys, &x_new);
        let f_new = pb.residuals(sys);
        let err_new = 0.5 * sq(&f_new);
        let jh = mul(&j, &h_dl);
        let model: Vec<f64> = f.iter().zip(&jh).map(|(a, b)| a + b).collect();
        let dl = err - 0.5 * sq(&model);
        let df = err - err_new;
        let rho = if dl > 0.0 { df / dl } else { -1.0 };
        if df > 0.0 && dl > 0.0 {
            x = x_new;
            let (fn_, jn) = pb.jacobian(sys, &mut slots);
            f = fn_;
            j = jn;
            err = err_new;
        } else {
            pb.set(sys, &x);
        }
        if rho > 0.75 && h_norm > delta / 3.0 {
            delta *= 3.0;
            nu = 2.0;
        } else if rho < 0.25 {
            delta /= nu;
            nu *= 2.0;
        }
        if delta < 1e-15 * (1.0 + sq(&x).sqrt()) {
            break;
        }
    }
    if max_abs(&f) <= MET {
        Outcome::Solved
    } else {
        Outcome::Failed
    }
}

/// Levenberg-Marquardt, minimum-norm form: `h = -Jᵀ (J Jᵀ + mu I)⁻¹ f`,
/// mu adapted as Nielsen's (planegcs's `solve_LM`).
fn levenberg_marquardt(sys: &mut System, pb: &Problem, given: &Patience) -> Outcome {
    let n = pb.members.len();
    let mut slots = Slots::default();
    let mut x = pb.x(sys);
    let (mut f, mut j) = pb.jacobian(sys, &mut slots);
    let diag_max = j
        .iter()
        .map(|r| r.iter().map(|e| e.1 * e.1).sum::<f64>())
        .fold(0.0f64, f64::max);
    let mut mu = 1e-3 * diag_max.max(1e-12);
    let mut nu = 2.0;
    let mut progress = Progress::new(sq(&f), given);
    for i in 0..given.iterations {
        if max_abs(&f) <= MET {
            return Outcome::Solved;
        }
        if !progress.going(i, sq(&f)) {
            break;
        }
        let mut stepped = false;
        for _ in 0..50 {
            let Some(y) = normal_solve(&j, n, mu, &f) else {
                mu *= nu;
                nu *= 2.0;
                continue;
            };
            let h: Vec<f64> = mul_t(&j, &y, n).into_iter().map(|v| -v).collect();
            let x_new: Vec<f64> = x
                .iter()
                .zip(&h)
                .zip(&pb.weight)
                .map(|((xi, hi), w)| xi + hi * w)
                .collect();
            pb.set(sys, &x_new);
            let f_new = pb.residuals(sys);
            let df = sq(&f) - sq(&f_new);
            // predicted: |f|² - |f + J h|²
            let jh = mul(&j, &h);
            let model: f64 = f.iter().zip(&jh).map(|(a, b)| (a + b) * (a + b)).sum();
            let dl = sq(&f) - model;
            if df > 0.0 && dl > 0.0 {
                let t = 2.0 * df / dl - 1.0;
                mu *= (1.0f64 / 3.0).max(1.0 - t * t * t);
                nu = 2.0;
                x = x_new;
                let (fn_, jn) = pb.jacobian(sys, &mut slots);
                f = fn_;
                j = jn;
                stepped = true;
                break;
            }
            pb.set(sys, &x);
            mu *= nu;
            nu *= 2.0;
        }
        if !stepped {
            break;
        }
    }
    if max_abs(&f) <= MET {
        Outcome::Solved
    } else {
        Outcome::Failed
    }
}

/// From where `pb`'s rows are met, the place nearest `start` (a value per
/// parameter of the system; each class weighed by its members, so the
/// distance is the parameters' own) where they are still met: Newton
/// steps on the distance within the rows' null space, each put back onto
/// the rows. The plain solve's minimum-norm steps take the least change
/// step by step, which a large turn leaves some way from the least change
/// itself (a line swung onto another lands along it from where it was
/// nearest); relating wants the least change of what it leaves free.
pub(crate) fn nearest(sys: &mut System, pb: &Problem, start: &[f64]) -> Outcome {
    let n = pb.members.len();
    let goal: Vec<f64> = pb
        .members
        .iter()
        .map(|m| m.iter().map(|&p| start[p]).sum::<f64>() / m.len() as f64)
        .collect();
    if n == 0 {
        return Outcome::Solved;
    }
    if pb.rows.is_empty() {
        pb.set(sys, &goal);
        return Outcome::Solved;
    }
    let mut slots = Slots::default();
    let mut x = pb.x(sys);
    // in the classes' scaled coordinates, the distance's own
    let off = |x: &[f64]| -> Vec<f64> {
        x.iter()
            .zip(&goal)
            .zip(&pb.weight)
            .map(|((xi, gi), w)| (xi - gi) / w)
            .collect()
    };
    for _ in 0..50 {
        let (f, j) = pb.jacobian(sys, &mut slots);
        if max_abs(&f) > 10.0 * MET {
            break;
        }
        let d = off(&x);
        let scale = j
            .iter()
            .map(|r| r.iter().map(|x| x.1 * x.1).sum::<f64>())
            .fold(0.0f64, f64::max);
        let Some(normal) = Normal::new(&j, n, 1e-14 * scale.max(1e-300)) else {
            break;
        };
        // h = -d + Jᵀ (J Jᵀ)⁻¹ (J d - f): the distance's step within the
        // rows' null space, and back onto them
        let rhs: Vec<f64> = mul(&j, &d).iter().zip(&f).map(|(a, b)| a - b).collect();
        let back = mul_t(&j, &normal.solve(&rhs), n);
        let h: Vec<f64> = d.iter().zip(&back).map(|(di, bi)| bi - di).collect();
        let now = sq(&d);
        if sq(&h).sqrt() <= 1e-12 * (1.0 + now.sqrt()) {
            break;
        }
        let mut t = 1.0;
        let mut taken = false;
        for _ in 0..12 {
            let mut x_new: Vec<f64> = x
                .iter()
                .zip(&h)
                .zip(&pb.weight)
                .map(|((xi, hi), w)| xi + t * hi * w)
                .collect();
            pb.set(sys, &x_new);
            back_onto(sys, pb, &j, &normal, &mut x_new);
            if max_abs(&pb.residuals(sys)) <= MET && sq(&off(&x_new)) < now {
                x = x_new;
                taken = true;
                break;
            }
            t *= 0.5;
        }
        if !taken {
            pb.set(sys, &x);
            break;
        }
    }
    if max_abs(&pb.residuals(sys)) <= MET {
        Outcome::Solved
    } else {
        Outcome::Failed
    }
}

/// How hard a drag's target pulls against the rest moving, squared: a
/// pointer's target (weight 1) comes within a ten-thousand-millionth of its
/// way of where it could be, and what must move a hundred thousand times as
/// far for it starts to refuse.
const PULL: f64 = 1e10;
/// The weight of what a drag would rather leave where it is (a control
/// point's neighbours, an arc's centre): it gives way to the pointer, and is
/// still held ten times harder than what nothing asks for. At the pointer's own weight a dragged control point
/// stopped halfway between the pointer and its neighbours' places.
pub(crate) const HELD: f64 = 1e-4;
/// The steps a drag tries, at most: where it is by then is on the relations
/// and nearer, and the pointer's next move goes on from there.
const DRAG_TRIES: usize = 60;
/// Once the pointer has what it drags, the steps the rest of the sketch may
/// take to come to rest: where it has far to go, it goes there over the
/// pointer's next moves and not at once.
const SETTLING: usize = 4;

/// A drag's target: a row `value - target` the drag would like to be 0,
/// weighed.
#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub eq: Eq,
    pub weight: f64,
}

/// A parameter that stays between two values: a point's on a curve that
/// ends.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bound {
    pub param: usize,
    pub least: f64,
    pub most: f64,
}

/// Where a drag leaves what nothing asks to move: per parameter of the
/// system, a place, and how much it is held to it (1, what moves with the
/// dragged thing all but not).
#[derive(Clone, Debug)]
pub(crate) struct Rest {
    at: Vec<f64>,
    hold: Vec<f64>,
}

impl Rest {
    /// Every parameter where it is in `values`: a drag's as it began, not
    /// as its last step left it, so where the pointer is says where the
    /// sketch is, whichever way it went there, and a pointer brought back
    /// brings the sketch back.
    pub fn at(values: &[f64]) -> Rest {
        Rest {
            at: values.to_vec(),
            hold: vec![1.0; values.len()],
        }
    }

    /// `param` moves `by` as far as what is dragged, which says where it
    /// goes should that get elsewhere.
    pub fn with(&mut self, param: usize, by: f64) {
        self.at[param] += by;
        self.hold[param] = 1e-4;
    }

    /// Per class of `pb`: its members' place, and how much it is held.
    fn classes(&self, pb: &Problem) -> (Vec<f64>, Vec<f64>) {
        pb.members
            .iter()
            .map(|m| {
                let hold: f64 = m.iter().map(|&p| self.hold[p]).sum();
                let at: f64 = m.iter().map(|&p| self.hold[p] * self.at[p]).sum();
                (at / hold, hold / m.len() as f64)
            })
            .unzip()
    }
}

/// Where each point's parameter on a B-spline with ends stays.
pub(crate) fn bounds(sys: &System) -> Vec<Bound> {
    sys.on_spline
        .iter()
        .filter_map(|&(param, c)| match sys.curves.kind(c) {
            Kind::BSpline(s) if !s.periodic => {
                let (least, most) = s.domain();
                Some(Bound { param, least, most })
            }
            _ => None,
        })
        .collect()
}

/// One damped step of a drag: what [`drag`] tries.
struct Step {
    /// In the classes' scaled coordinates.
    h: Vec<f64>,
    /// The rows (the relations', then the targets' that read more than one
    /// unknown), their columns scaled by `metric`, and `K Kᵀ` factored.
    k: Vec<SparseVec>,
    normal: Normal,
    /// Per class: how readily it moves, `1/√` of what holds it.
    metric: Vec<f64>,
}

/// `K Kᵀ` factored, each of its rows softened by `soft`.
fn factor(k: &[SparseVec], n: usize, soft: &[f64]) -> Option<Normal> {
    Normal::damped(k, n, &|i| {
        let own: f64 = k[i].iter().map(|e| e.1 * e.1).sum();
        // a row nothing here can move holds nothing
        if own == 0.0 {
            1.0
        } else {
            1e-14 * own + soft[i]
        }
    })
}

/// A drag's goal at one place: the relations' and the targets' first order.
struct Goal {
    f: Vec<f64>,
    j: Vec<SparseVec>,
    /// Targets of more than one unknown: residual, row, softness.
    rows: Vec<(f64, SparseVec, f64)>,
    /// Per class, of the targets that read it alone and of its own place as
    /// the step began: how stiffly it is held, and the pull.
    stiff: Vec<f64>,
    pull: Vec<f64>,
}

impl Goal {
    fn at(
        sys: &System,
        pb: &Problem,
        targets: &[Target],
        x: &[f64],
        (x0, hold): (&[f64], &[f64]),
        slots: &mut Slots,
    ) -> Goal {
        let (f, j) = pb.jacobian(sys, slots);
        let mut stiff = hold.to_vec();
        let mut pull: Vec<f64> = x
            .iter()
            .zip(x0)
            .zip(&pb.weight)
            .zip(hold)
            .map(|(((a, b), w), hold)| hold * (a - b) / w)
            .collect();
        let mut rows = vec![];
        let mut out = vec![];
        for t in targets {
            let v = eqs::gradient(&t.eq, &sys.curves, &pb.unknown_of, slots, &mut out);
            let s = PULL * t.weight * t.weight;
            match out.as_slice() {
                [] => {}
                [(u, g)] => {
                    let u = *u as usize;
                    let g = g * pb.weight[u];
                    stiff[u] += s * g * g;
                    pull[u] += s * g * v;
                }
                several => rows.push((
                    v,
                    several
                        .iter()
                        .map(|&(u, g)| (u, g * pb.weight[u as usize]))
                        .collect(),
                    1.0 / s,
                )),
            }
        }
        Goal {
            f,
            j,
            rows,
            stiff,
            pull,
        }
    }

    /// The step that meets the relations to first order and comes nearest
    /// the goal, `damp` holding every class back, those `stopped` not moving:
    /// `min h·(S + damp)h + 2 p·h` and the soft rows', with `J h = -f`.
    fn step(&self, damp: f64, stopped: &[bool]) -> Option<Step> {
        let n = self.stiff.len();
        let metric: Vec<f64> = self
            .stiff
            .iter()
            .zip(stopped)
            .map(|(s, at)| if *at { 0.0 } else { 1.0 / (s + damp).sqrt() })
            .collect();
        let alone: Vec<f64> = self
            .pull
            .iter()
            .zip(&metric)
            .map(|(p, m)| -p * m * m)
            .collect();
        let scaled = |r: &SparseVec| -> SparseVec {
            r.iter()
                .map(|&(c, v)| (c, v * metric[c as usize]))
                .collect()
        };
        let mut k: Vec<SparseVec> = Vec::with_capacity(self.j.len() + self.rows.len());
        let mut b = Vec::with_capacity(k.capacity());
        let mut soft = Vec::with_capacity(k.capacity());
        let rest = |r: &SparseVec| r.iter().map(|&(c, v)| v * alone[c as usize]).sum::<f64>();
        for (f, r) in self.f.iter().zip(&self.j) {
            b.push(-(f + rest(r)));
            k.push(scaled(r));
            soft.push(0.0);
        }
        for (v, r, s) in &self.rows {
            b.push(-(v + rest(r)));
            k.push(scaled(r));
            soft.push(*s);
        }
        let normal = factor(&k, n, &soft)?;
        let y = refined(&k, n, &normal, &soft, &b);
        let h = mul_t(&k, &y, n)
            .iter()
            .zip(&metric)
            .zip(&alone)
            .map(|((v, m), a)| v * m + a)
            .collect();
        Some(Step {
            h,
            k,
            normal,
            metric,
        })
    }
}

impl Goal {
    /// Along `h`: half its slope, and how stiffly it is held.
    fn along(&self, h: &[f64]) -> (f64, f64) {
        let mut slope: f64 = self.pull.iter().zip(h).map(|(p, h)| p * h).sum();
        let mut stiff: f64 = self.stiff.iter().zip(h).map(|(s, h)| s * h * h).sum();
        for (v, r, s) in &self.rows {
            let by: f64 = r.iter().map(|&(c, g)| g * h[c as usize]).sum();
            slope += v * by / s;
            stiff += by * by / s;
        }
        (slope, stiff)
    }
}

/// `(K Kᵀ + soft) y = b` by `normal`, and once more for what its own
/// diagonal ([`factor`]) left: near where two relations say all but the same
/// (an ellipse's axes as it becomes a circle) that is not little, and a step
/// off the relations by it goes nowhere.
fn refined(k: &[SparseVec], n: usize, normal: &Normal, soft: &[f64], b: &[f64]) -> Vec<f64> {
    let mut y = normal.solve(b);
    let by = mul_t(k, &y, n);
    let left: Vec<f64> = k
        .iter()
        .zip(b)
        .zip(&y)
        .zip(soft)
        .map(|(((r, b), y), s)| b - s * y - r.iter().map(|&(c, v)| v * by[c as usize]).sum::<f64>())
        .collect();
    for (y, d) in y.iter_mut().zip(normal.solve(&left)) {
        *y += d;
    }
    y
}

/// How far from its goal a drag is: the targets', and the rest's from where
/// the step began (what [`Goal`] is the first order of).
///
/// The whole of it, and the pointer's part.
fn short_of(
    sys: &System,
    pb: &Problem,
    targets: &[Target],
    x: &[f64],
    (x0, hold): (&[f64], &[f64]),
) -> (f64, f64) {
    let (mut to, mut led) = (0.0, 0.0);
    for t in targets {
        let d = (eqs::value_of(&t.eq, &sys.curves) * t.weight).powi(2);
        to += d;
        if t.weight >= 1.0 {
            led += d;
        }
    }
    let moved: f64 = x
        .iter()
        .zip(x0)
        .zip(&pb.weight)
        .zip(hold)
        .map(|(((a, b), w), hold)| hold * ((a - b) / w).powi(2))
        .sum();
    (PULL * to + moved, PULL * led)
}

/// Prioritised least squares: the problem's rows met exactly, the targets as
/// nearly as they allow, the rest moved as little as it can. The solved
/// state stays in `sys` when the rows are met.
///
/// Damped (Levenberg-Marquardt within the relations): a target nothing can
/// reach, a linkage drawn out straight or a curvature passing through none
/// gives a first-order step that says little of where it lands, and taking
/// it whole threw the sketch to another of its solutions, metres away, or
/// back and forth between two. So a step is taken only
/// where it brings the drag nearer its goal and the way back onto the
/// relations is short beside it, which keeps it on the solution it was on;
/// else a shorter one is tried, its length read from how the last came out.
/// `bounds`' parameters stop at their ends.
pub(crate) fn drag(
    sys: &mut System,
    pb: &Problem,
    targets: &[Target],
    bounds: &[Bound],
    rest: &Rest,
) -> Outcome {
    let n = pb.members.len();
    if n == 0 {
        return Outcome::Solved;
    }
    // where the relations are not met yet, they come first
    if max_abs(&pb.residuals(sys)) > FOLLOWS && solve(sys, pb) != Outcome::Solved {
        return Outcome::Failed;
    }
    let mut slots = Slots::default();
    let mut x = pb.x(sys);
    let (x0, hold) = rest.classes(pb);
    let rest = (x0.as_slice(), hold.as_slice());
    let ends: Vec<(usize, f64, f64)> = bounds
        .iter()
        .filter(|b| pb.unknown_of[b.param] != NONE)
        .map(|b| (pb.unknown_of[b.param] as usize, b.least, b.most))
        .collect();
    let mut stopped = vec![false; n];
    let mut damp = 0.0f64;
    // how long a step has served, in the classes' scaled coordinates
    let mut trust = f64::INFINITY;
    let (mut now, mut led) = short_of(sys, pb, targets, &x, rest);
    // the last length refused
    let mut wall = f64::INFINITY;
    let mut met = max_abs(&pb.residuals(sys)) <= MET;
    let (mut tries, mut settling) = (0, 0);
    'steps: while tries < DRAG_TRIES {
        let goal = Goal::at(sys, pb, targets, &x, rest, &mut slots);
        loop {
            tries += 1;
            if tries > DRAG_TRIES {
                break 'steps;
            }
            let Some(step) = goal.step(damp, &stopped) else {
                damp = (10.0 * damp).max(1.0);
                continue;
            };
            // what the step is to do: its slope and its bend
            let (slope, stiff) = goal.along(&step.h);
            let long = sq(&step.h).max(1e-300);
            // the damping that leaves about `share` of the step's length
            let held_to = |share: f64| ((stiff + damp * long) / share - stiff) / long;
            if long.sqrt() > 1.5 * trust {
                damp = held_to(trust / long.sqrt()).max(1.5 * damp);
                continue;
            }
            // no further than a curve's end: there it stops, the rest of the
            // step taken without it
            let mut part = 1.0f64;
            let mut at_end = false;
            for &(c, least, most) in &ends {
                if stopped[c] {
                    continue;
                }
                let to = x[c] + step.h[c] * pb.weight[c];
                let room = if to < least {
                    (x[c] - least) / (x[c] - to)
                } else if to > most {
                    (most - x[c]) / (to - x[c])
                } else {
                    continue;
                };
                if room <= 1e-9 {
                    stopped[c] = true;
                    at_end = true;
                }
                part = part.min(room.max(0.0));
            }
            if at_end {
                continue;
            }
            let hoped = -part * (2.0 * slope + part * stiff);
            let length = part * long.sqrt();
            let went = part
                * step
                    .h
                    .iter()
                    .zip(&pb.weight)
                    .fold(0.0f64, |m, (h, w)| m.max((h * w).abs()));
            // nothing more to have: where the pointer is, all but exactly;
            // of how little the rest moves, no more than shows; nor where a
            // step is no longer than the arithmetic's own error
            settling += usize::from(met && led <= 0.01 * (now - led));
            if settling > SETTLING
                || met && went <= 1e-9
                || met && hoped <= 1e-12 * led + 1e-4 * (now - led) + 1e-14
            {
                break 'steps;
            }
            let ahead: Vec<f64> = x
                .iter()
                .zip(&step.h)
                .zip(&pb.weight)
                .map(|((xi, h), w)| xi + part * h * w)
                .collect();
            // back onto the relations, what the drag holds moved least; or,
            // where that asks the rest to go far (an ellipse all but a
            // circle, its focus the only way to give), all of it alike
            let mut then = (f64::INFINITY, 0.0);
            let mut to = None;
            for even in [false, true] {
                let mut x_new = ahead.clone();
                pb.set(sys, &x_new);
                let back = onto(sys, pb, &step, even, &ends, &stopped, &mut x_new);
                if back.is_some_and(|b| b <= 0.5 * length.max(1e-12)) {
                    then = short_of(sys, pb, targets, &x_new, rest);
                    // far better than it was to be, and further than the
                    // pointer is off, is another way to put the sketch than
                    // the one it is on
                    let leapt = now - then.0 > 3.0 * hoped && went > (led / PULL).sqrt().max(1e-3);
                    if (then.0 < now && !leapt) || !met {
                        to = Some(x_new);
                        break;
                    }
                }
            }
            if let Some(to) = to {
                let kept = (now - then.0) / hoped.max(1e-300);
                trust = if kept > 0.75 {
                    let far = (3.0 * length).min((0.6 * wall).max(1.3 * length));
                    if trust.is_finite() { far } else { trust }
                } else if kept > 0.25 {
                    trust.min(2.0 * length)
                } else {
                    0.5 * length
                };
                x = to;
                (now, led) = then;
                met = true;
                // undamped and whole, a step leaves a millionth of itself
                let left = if damp < 1.0 && part == 1.0 {
                    1e-5 * went
                } else {
                    went
                };
                if left <= 1e-10 {
                    break 'steps;
                }
                damp = if damp < 1.0 {
                    0.0
                } else if kept > 0.75 {
                    damp / 10.0
                } else {
                    damp
                };
                continue 'steps;
            }
            pb.set(sys, &x);
            // how much of the step would have served, by the parabola through
            // what it was to do and what it did; held to that by damping
            let bend = then.0 - now - 2.0 * part * slope;
            let share = if bend.is_finite() && bend > 0.0 && slope < 0.0 {
                (-part * slope / bend).clamp(0.05, 0.4)
            } else {
                0.25
            };
            wall = length;
            trust = share * length;
            damp = held_to(share * part).max(2.0 * damp);
        }
    }
    pb.set(sys, &x);
    if met {
        land(sys, pb, targets, (&hold, led), &ends, &stopped, &mut x);
    }
    if max_abs(&pb.residuals(sys)) <= MET || solve(sys, pb) == Outcome::Solved {
        Outcome::Solved
    } else {
        Outcome::Failed
    }
}

/// The furthest the last step of a drag goes, in the classes' scaled
/// coordinates: what is left at home pulls the rest back by a hundred
/// millionth of its way.
const LANDS: f64 = 1e-4;

/// A drag put as near the pointer as it can be, which the pull home keeps it
/// a hair from (a point snapped to is then where it was snapped to): one step
/// more from `x`, for the pointer alone. Only a short one that ends no
/// further off: where the pointer is out of a linkage's reach, drawn out
/// straight, the step for the last of the way is long.
fn land(
    sys: &mut System,
    pb: &Problem,
    targets: &[Target],
    (hold, led): (&[f64], f64),
    ends: &[(usize, f64, f64)],
    stopped: &[bool],
    x: &mut Vec<f64>,
) {
    let leading: Vec<Target> = targets
        .iter()
        .filter(|t| t.weight >= 1.0)
        .cloned()
        .collect();
    let goal = Goal::at(sys, pb, &leading, x, (&x[..], hold), &mut Slots::default());
    if let Some(step) = goal.step(0.0, stopped)
        && sq(&step.h).sqrt() <= LANDS
    {
        let mut to: Vec<f64> = x
            .iter()
            .zip(&step.h)
            .zip(&pb.weight)
            .map(|((xi, h), w)| xi + h * w)
            .collect();
        let inside = ends
            .iter()
            .all(|&(c, least, most)| stopped[c] || (least..=most).contains(&to[c]));
        pb.set(sys, &to);
        if inside
            && onto(sys, pb, &step, false, ends, stopped, &mut to).is_some()
            && short_of(sys, pb, &leading, &to, (&x[..], hold)).1 <= led * (1.0 + 1e-12)
        {
            *x = to;
        }
    }
    pb.set(sys, x);
}

/// `x` (set in `sys`) put back onto the relations after `step`: how far that
/// took it, in the classes' scaled coordinates; `None` where it did not get
/// there. What the drag holds moves least, unless `even`. By the step's own
/// factor while that serves, by one made where it is where it does not (a
/// long step off a tight curve); `ends`' classes stop at their ends.
fn onto(
    sys: &mut System,
    pb: &Problem,
    step: &Step,
    even: bool,
    ends: &[(usize, f64, f64)],
    stopped: &[bool],
    x: &mut [f64],
) -> Option<f64> {
    let from = x.to_vec();
    let n = from.len();
    let mut metric = step.metric.clone();
    if even {
        for (m, at) in metric.iter_mut().zip(stopped) {
            *m = if *at { 0.0 } else { 1.0 };
        }
    }
    let relations = pb.rows.len();
    let mut last = f64::INFINITY;
    let mut fresh: Option<(Vec<SparseVec>, Normal)> = None;
    let mut anew = even;
    for _ in 0..10 {
        let mut f = pb.residuals(sys);
        let off = max_abs(&f);
        if off <= MET {
            break;
        }
        // from a factor made where it is, a step that far off is no way back
        if off.is_nan() || off > if fresh.is_some() { 0.3 * last } else { last } {
            return None;
        }
        if anew || off > 0.02 * last {
            let (_, j) = pb.jacobian(sys, &mut Slots::default());
            let k: Vec<SparseVec> = j
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|&(c, v)| (c, v * metric[c as usize]))
                        .collect()
                })
                .collect();
            let normal = factor(&k, n, &vec![0.0; relations])?;
            fresh = Some((k, normal));
            anew = false;
        }
        last = off;
        let (k, normal) = fresh
            .as_ref()
            .map_or((&step.k, &step.normal), |(k, normal)| (k, normal));
        f.resize(k.len(), 0.0);
        let y = normal.solve(&f);
        for (((xi, hi), m), w) in x
            .iter_mut()
            .zip(mul_t(k, &y, n))
            .zip(&metric)
            .zip(&pb.weight)
        {
            *xi -= hi * m * w;
        }
        for &(c, least, most) in ends {
            if metric[c] > 0.0 && (x[c] < least || x[c] > most) {
                x[c] = x[c].clamp(least, most);
                metric[c] = 0.0;
                anew = true;
            }
        }
        pb.set(sys, x);
    }
    if max_abs(&pb.residuals(sys)) > MET {
        return None;
    }
    let went: f64 = x
        .iter()
        .zip(&from)
        .zip(&pb.weight)
        .map(|((a, b), w)| ((a - b) / w).powi(2))
        .sum();
    Some(went.sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dog-leg's step between the steepest descent
    /// and Gauss-Newton ends on the trust region's edge, also where
    /// `h_sd . (h_gn - h_sd)` is negative (planegcs's ends short there:
    /// 1.09 of 2 here).
    #[test]
    fn the_dog_leg_ends_on_the_trust_region_whatever_the_sign() {
        for (h_sd, h_gn) in [
            ([1.0, 0.0], [-1.0, 3.0]), // c = -2
            ([1.0, 0.0], [3.0, 2.0]),  // c = 2
            ([0.5, 0.5], [-2.0, 2.5]), // c < 0
        ] {
            let delta = 2.0;
            let h = leg(&h_sd, &h_gn, delta);
            assert!(
                (sq(&h).sqrt() - delta).abs() < 1e-12,
                "{h_sd:?} {h_gn:?}: {h:?}"
            );
            // on the leg: h - h_sd parallel to h_gn - h_sd, forwards
            let b = [h_gn[0] - h_sd[0], h_gn[1] - h_sd[1]];
            let d = [h[0] - h_sd[0], h[1] - h_sd[1]];
            assert!((d[0] * b[1] - d[1] * b[0]).abs() < 1e-12);
            assert!(d[0] * b[0] + d[1] * b[1] > 0.0);
        }
    }
}
