//! Symmetric positive definite systems stored by their lower band, solved
//! by Cholesky with one step of iterative refinement.
//!
//! A fill's unknowns are its inner control points. Energy and constraints
//! couple a control point only with those within the degree of it each
//! way, so ordered row by row along the shorter direction the matrix is a
//! band about three times (degree x the shorter row) wide: factoring costs
//! n b^2, not n^3, and a 64 x 64-span fill solves in moments. The
//! refinement step wins back the digits the tangency penalty's large
//! weights cost.
//!
//! Each row's band is stored left to right, its diagonal last, so that
//! every inner loop (the factor's dot products, both substitutions) runs
//! over memory in order, and the dot products keep eight sums apart: in
//! one running sum each product waits for the last, which made the factor
//! of a 64-span fill take 50 ms where it needs a few.

use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::Error;
use crate::share::{runs, side_by_side, threads};

/// Where an assembly adds its entries: a whole [`Band`], or one thread's
/// rows of one ([`Slab`]).
pub trait Sink {
    /// Adds `v` at (r, c) and, the matrix being symmetric, at (c, r).
    fn add(&mut self, r: usize, c: usize, v: f64);
}

impl Sink for Band {
    fn add(&mut self, r: usize, c: usize, v: f64) {
        Band::add(self, r, c, v);
    }
}

/// Some rows of a band: one thread's share of an assembly, every entry it
/// adds lying in a row (the larger of its two indices) among them, added
/// into the whole by [`Band::merge`].
pub struct Slab {
    rows: Range<usize>,
    b: usize,
    a: Vec<f64>,
}

impl Slab {
    /// Rows `rows` of a band `b` wide, all nought.
    pub fn new(rows: Range<usize>, b: usize) -> Self {
        let a = vec![0.0; rows.len() * (b + 1)];
        Self { rows, b, a }
    }
}

impl Sink for Slab {
    fn add(&mut self, r: usize, c: usize, v: f64) {
        let (r, c) = if r >= c { (r, c) } else { (c, r) };
        debug_assert!(self.rows.contains(&r), "entry outside the slab");
        debug_assert!(r - c <= self.b, "entry outside the band");
        self.a[(r - self.rows.start) * (self.b + 1) + self.b - (r - c)] += v;
    }
}

/// A symmetric matrix of order `n` holding entries up to `b` off the
/// diagonal; only the lower band is stored.
#[derive(Debug, Clone)]
pub struct Band {
    n: usize,
    b: usize,
    /// `a[r * (b + 1) + b - (r - c)]` is the entry at (r, c), c <= r
    a: Vec<f64>,
}

/// The dot product of `x` and `y`, in eight sums kept apart.
fn dot(x: &[f64], y: &[f64]) -> f64 {
    let n = x.len().min(y.len());
    let (x, y) = (&x[..n], &y[..n]);
    let mut s = [0.0; 8];
    let mut xs = x.chunks_exact(8);
    let mut ys = y.chunks_exact(8);
    for (a, b) in (&mut xs).zip(&mut ys) {
        for k in 0..8 {
            s[k] += a[k] * b[k];
        }
    }
    let mut t = ((s[0] + s[1]) + (s[2] + s[3])) + ((s[4] + s[5]) + (s[6] + s[7]));
    for (a, b) in xs.remainder().iter().zip(ys.remainder()) {
        t += a * b;
    }
    t
}

/// How many products a factor takes before its rows are shared among threads:
/// under a millisecond's, starting them costs more than they save.
const SHARED: usize = 4_000_000;

/// How many entries a band holds before its right-hand sides are solved side
/// by side.
const SOLVED_APART: usize = 100_000;

/// A row of a factor once the thread working it out has it; none if the
/// matrix turned out singular first.
fn when_done<'a>(row: &OnceLock<&'a [f64]>, singular: &AtomicBool) -> Option<&'a [f64]> {
    let mut turns = 0;
    loop {
        if let Some(row) = row.get() {
            return Some(row);
        }
        if singular.load(Ordering::Acquire) {
            return None;
        }
        // nearly always there at once; where other work has the processors,
        // they are given up to it
        turns += 1;
        if turns < 200 {
            std::hint::spin_loop();
        } else {
            std::thread::yield_now();
        }
    }
}

impl Band {
    pub fn new(n: usize, b: usize) -> Self {
        Self {
            n,
            b,
            a: vec![0.0; n * (b + 1)],
        }
    }

    pub fn order(&self) -> usize {
        self.n
    }

    /// Adds a slab of a band as wide as this one into it.
    pub fn merge(&mut self, slab: &Slab) {
        assert_eq!(slab.b, self.b, "a slab of another band");
        let w = self.b + 1;
        let rows = &mut self.a[slab.rows.start * w..slab.rows.end * w];
        for (x, y) in rows.iter_mut().zip(&slab.a) {
            *x += y;
        }
    }

    /// Adds `v` at (r, c) and, the matrix being symmetric, at (c, r).
    pub fn add(&mut self, r: usize, c: usize, v: f64) {
        let (r, c) = if r >= c { (r, c) } else { (c, r) };
        debug_assert!(r - c <= self.b, "entry outside the band");
        self.a[r * (self.b + 1) + self.b - (r - c)] += v;
    }

    fn at(&self, r: usize, c: usize) -> f64 {
        self.a[r * (self.b + 1) + self.b - (r - c)]
    }

    /// Row `r`'s stored entries from column `lo` up to and including the
    /// diagonal.
    fn row(&self, r: usize, lo: usize) -> &[f64] {
        let w = self.b + 1;
        &self.a[r * w + self.b - (r - lo)..(r + 1) * w]
    }

    /// The mean of the diagonal: the scale the penalties are weighed
    /// against.
    pub fn mean_diagonal(&self) -> f64 {
        (0..self.n).map(|r| self.at(r, r)).sum::<f64>() / self.n.max(1) as f64
    }

    pub fn mul(&self, x: &[f64]) -> Vec<f64> {
        let mut y = vec![0.0; self.n];
        for r in 0..self.n {
            let lo = r.saturating_sub(self.b);
            let row = self.row(r, lo);
            let (off, diagonal) = row.split_at(row.len() - 1);
            y[r] += diagonal[0] * x[r] + dot(off, &x[lo..r]);
            let xr = x[r];
            for (yc, v) in y[lo..r].iter_mut().zip(off) {
                *yc += v * xr;
            }
        }
        y
    }

    /// The Cholesky factor L (A = L L^T) in the same band.
    pub fn factor(&self) -> Result<Band, Error> {
        let apart = match self.n * self.b * self.b {
            work if work < SHARED => 1,
            _ => threads(),
        };
        self.factor_on(apart)
    }

    /// [`Band::factor`] on `apart` threads, the same to the last bit on any
    /// number of them: an entry is worked out whole by one thread, from the
    /// rows above it and what stands before it in its own. A row needs the
    /// row just above it for its last entry alone, so as many rows as there
    /// are threads are under way at once, hardly waiting for each other.
    fn factor_on(&self, apart: usize) -> Result<Band, Error> {
        let (n, b) = (self.n, self.b);
        let w = b + 1;
        let mut l = self.clone();
        {
            // each row once it is done, for the rows below it
            let done: Vec<OnceLock<&[f64]>> = (0..n).map(|_| OnceLock::new()).collect();
            let singular = AtomicBool::new(false);
            // each thread's rows, dealt out in turn
            let mut dealt: Vec<Vec<(usize, &mut [f64])>> = (0..apart).map(|_| vec![]).collect();
            for (i, row) in l.a.chunks_exact_mut(w).enumerate() {
                dealt[i % apart].push((i, row));
            }
            side_by_side(dealt, |rows| {
                for (i, row) in rows {
                    let lo = i.saturating_sub(b);
                    for j in lo..i {
                        // L(i, j) from row i and row j over the columns both
                        // reach
                        let from = lo.max(j.saturating_sub(b));
                        let Some(above) = when_done(&done[j], &singular) else {
                            return;
                        };
                        let row_i = &row[b - (i - from)..];
                        let row_j = &above[b - (j - from)..];
                        let s = row_i[j - from] - dot(&row_i[..j - from], &row_j[..j - from]);
                        row[b - (i - j)] = s / above[b];
                    }
                    let (known, diagonal) = row[b - (i - lo)..].split_at(i - lo);
                    let s = diagonal[0] - dot(known, known);
                    if s <= 0.0 || !s.is_finite() {
                        singular.store(true, Ordering::Release);
                        return;
                    }
                    row[b] = s.sqrt();
                    let _ = done[i].set(row);
                }
            });
            if singular.into_inner() {
                return Err(Error::Singular);
            }
        }
        Ok(l)
    }

    /// Solves L L^T x = rhs with `self` the factor from [`Band::factor`].
    pub fn substitute(&self, rhs: &[f64]) -> Vec<f64> {
        let mut y = rhs.to_vec();
        self.substitute_in_place(&mut y);
        y
    }

    /// [`Band::substitute`] in place: `y` holds the right-hand side and
    /// then the solution.
    pub fn substitute_in_place(&self, y: &mut [f64]) {
        let (n, b) = (self.n, self.b);
        for i in 0..n {
            let lo = i.saturating_sub(b);
            let row = self.row(i, lo);
            let (off, diagonal) = row.split_at(row.len() - 1);
            y[i] = (y[i] - dot(off, &y[lo..i])) / diagonal[0];
        }
        // L^T x = y by rows of L: each solved unknown taken out of the
        // ones before it at once
        for i in (0..n).rev() {
            let lo = i.saturating_sub(b);
            let row = self.row(i, lo);
            let (off, diagonal) = row.split_at(row.len() - 1);
            let xi = y[i] / diagonal[0];
            y[i] = xi;
            for (yk, v) in y[lo..i].iter_mut().zip(off) {
                *yk -= v * xi;
            }
        }
    }

    /// Adds the penalty `w (row · x - target)² / |row|²` to the system
    /// whose matrix is `self` and right-hand side `rhs`: `row` lists the
    /// unknowns it touches and their coefficients, scaled to unit length
    /// so that `w` alone says how hard it pulls.
    pub fn penalise(&mut self, rhs: &mut [f64], row: &[(usize, f64)], target: f64, w: f64) {
        let norm2 = row.iter().map(|(_, v)| v * v).sum::<f64>();
        if norm2 < 1e-24 {
            return;
        }
        for (ra, &(ca, va)) in row.iter().enumerate() {
            rhs[ca] += w * va * target / norm2;
            for &(cb, vb) in &row[..=ra] {
                self.add(ca, cb, w * va * vb / norm2);
            }
        }
    }

    /// Adds the penalty `w (row · x_k - targets[k])² / |row|²` to the
    /// systems that share the matrix `self`, one right-hand side each in
    /// `rhs` (x, y and z alike, say): the matrix takes it once.
    pub fn penalise_each(
        &mut self,
        rhs: &mut [Vec<f64>],
        row: &[(usize, f64)],
        targets: &[f64],
        w: f64,
    ) {
        let norm2 = row.iter().map(|(_, v)| v * v).sum::<f64>();
        if norm2 < 1e-24 {
            return;
        }
        for (ra, &(ca, va)) in row.iter().enumerate() {
            for (side, target) in rhs.iter_mut().zip(targets) {
                side[ca] += w * va * target / norm2;
            }
            for &(cb, vb) in &row[..=ra] {
                self.add(ca, cb, w * va * vb / norm2);
            }
        }
    }

    /// Solves A x = rhs, refined once against the residual.
    pub fn solve(&self, rhs: &[f64]) -> Result<Vec<f64>, Error> {
        Ok(self.solve_each(&[rhs.to_vec()])?.remove(0))
    }

    /// Solves A x = b for each b of `rhs`, A factored once, each refined
    /// once against its residual.
    pub fn solve_each(&self, rhs: &[Vec<f64>]) -> Result<Vec<Vec<f64>>, Error> {
        let l = self.factor()?;
        // each on its own, side by side where that is worth a thread
        let least = if self.n * self.b < SOLVED_APART {
            rhs.len()
        } else {
            1
        };
        let solved = side_by_side(runs(rhs.len(), least), |run| -> Vec<Vec<f64>> {
            rhs[run].iter().map(|b| self.refined(&l, b)).collect()
        });
        Ok(solved.concat())
    }

    /// The solution of A x = `b` by `l`, A's factor, refined once against
    /// its residual.
    pub fn refined(&self, l: &Band, b: &[f64]) -> Vec<f64> {
        let mut x = l.substitute(b);
        let ax = self.mul(&x);
        let mut r: Vec<f64> = b.iter().zip(&ax).map(|(b, a)| b - a).collect();
        l.substitute_in_place(&mut r);
        for (x, d) in x.iter_mut().zip(r) {
            *x += d;
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solves_a_banded_system() {
        // the 1D Laplacian, a little more on the diagonal, and a little two
        // off it: bandwidth 2
        let n = 50;
        let mut a = Band::new(n, 2);
        for i in 0..n {
            a.add(i, i, 2.1);
            if i > 0 {
                a.add(i, i - 1, -1.0);
            }
            if i > 1 {
                a.add(i, i - 2, 0.05);
            }
        }
        let x: Vec<f64> = (0..n).map(|i| (i as f64 * 0.3).sin()).collect();
        let b = a.mul(&x);
        let got = a.solve(&b).unwrap();
        for (g, w) in got.iter().zip(&x) {
            assert!((g - w).abs() < 1e-12);
        }
    }

    // the dense matrix filled by place, both halves at once
    #[allow(clippy::needless_range_loop)]
    #[test]
    fn solves_a_wide_band_as_a_dense_one() {
        // a band wider than the dot products' eight sums, against the
        // same system solved densely by Gauss
        let (n, b) = (40, 13);
        let mut a = Band::new(n, b);
        let mut dense = vec![vec![0.0; n]; n];
        for i in 0..n {
            for j in i.saturating_sub(b)..=i {
                let v = if i == j {
                    30.0 + i as f64 * 0.1
                } else {
                    ((i * 7 + j * 3) % 11) as f64 / 11.0 - 0.5
                };
                a.add(i, j, v);
                dense[i][j] = v;
                dense[j][i] = v;
            }
        }
        let x: Vec<f64> = (0..n).map(|i| (i as f64 * 0.7).cos()).collect();
        let rhs: Vec<f64> = (0..n)
            .map(|i| (0..n).map(|j| dense[i][j] * x[j]).sum())
            .collect();
        assert_eq!(a.mul(&x).len(), n);
        for (m, r) in a.mul(&x).iter().zip(&rhs) {
            assert!((m - r).abs() < 1e-9);
        }
        let got = a.solve(&rhs).unwrap();
        for (g, w) in got.iter().zip(&x) {
            assert!((g - w).abs() < 1e-10, "{g} {w}");
        }
    }

    #[test]
    fn refuses_what_is_not_positive_definite() {
        let mut a = Band::new(2, 1);
        a.add(0, 0, 1.0);
        a.add(1, 1, 1.0);
        a.add(1, 0, 2.0);
        assert_eq!(a.factor().unwrap_err(), Error::Singular);
    }
}
