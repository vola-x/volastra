//! Symmetric positive definite systems on a B-spline surface's control
//! net, `dim` unknowns a control point, solved by Cholesky in nested
//! dissection order.
//!
//! The first solve of a trimmed fill holds each tangent sample's
//! derivative across by its part along the face's normal, and pulls its
//! part across the side, in the plane, towards the boundary's own length: x, y and z are tied together there, by the normal.
//! Ordered point by point, x, y and z of each together, the band holding
//! them is three times as wide as [`crate::band`]'s for one of them, 27
//! times the work. Nested dissection cuts the net in two by a strip of
//! points as wide as the degree, each half again, and so on: each half's
//! points are eliminated before the strip's, and fill in only the strips
//! round them. Each strip is factored dense ("multifrontal": a strip's
//! front holds its own unknowns and those of the strips round its half,
//! which take what eliminating it leaves). Factoring then costs about the
//! dense factor of the largest strip, the net's width times the degree, x
//! y and z together, not the net's area times the band squared.
//!
//! The two halves of a cut are factored on threads of their own.

use std::ops::Range;

use crate::Error;
use crate::band::Sink;
use crate::share::{runs, side_by_side};

/// A front holding no more points than this is eliminated whole, not cut.
const LEAF: usize = 48;

/// How many unknowns a net has before several right-hand sides are solved side
/// by side: fewer, and starting the threads costs what they save.
const SOLVED_APART: usize = 400;

/// Cuts this many levels deep or shallower factor their two halves on
/// threads of their own (up to 2^this at once).
const THREADED: usize = 3;

/// A symmetric matrix on the points of an `nu` by `nv` net, `dim`
/// unknowns a point, coupling only points at most `reach` apart each way
/// (a B-spline net's: its degree). Unknown `k` of point (i, j) is
/// `(i * nv + j) * dim + k`.
#[derive(Debug, Clone)]
pub struct Net {
    nu: usize,
    nv: usize,
    dim: usize,
    reach: usize,
    /// The block between point `a` and the point at offset `o` from it
    /// (`offset`), `dim` by `dim`, row-major: `blocks[(a * spread + o) *
    /// dim² ..]`, `spread` the (2 reach + 1)² offsets. Both of each pair's
    /// blocks are kept, each the other's transpose.
    blocks: Vec<f64>,
}

impl Net {
    pub fn new(nu: usize, nv: usize, dim: usize, reach: usize) -> Self {
        let spread = (2 * reach + 1) * (2 * reach + 1);
        Self {
            nu,
            nv,
            dim,
            reach,
            blocks: vec![0.0; nu * nv * spread * dim * dim],
        }
    }

    pub fn order(&self) -> usize {
        self.nu * self.nv * self.dim
    }

    /// The point (i, j)'s index.
    pub fn point(&self, i: usize, j: usize) -> usize {
        i * self.nv + j
    }

    fn spread(&self) -> usize {
        (2 * self.reach + 1) * (2 * self.reach + 1)
    }

    /// Where point `b` lies among point `a`'s offsets, if within reach.
    fn offset(&self, a: usize, b: usize) -> Option<usize> {
        let (ia, ja) = ((a / self.nv) as isize, (a % self.nv) as isize);
        let (ib, jb) = ((b / self.nv) as isize, (b % self.nv) as isize);
        let r = self.reach as isize;
        let (di, dj) = (ib - ia, jb - ja);
        (di.abs() <= r && dj.abs() <= r).then(|| ((di + r) * (2 * r + 1) + dj + r) as usize)
    }

    fn block_mut(&mut self, a: usize, b: usize) -> &mut [f64] {
        let o = self
            .offset(a, b)
            .expect("an entry between points out of each other's reach");
        let d2 = self.dim * self.dim;
        let at = (a * self.spread() + o) * d2;
        &mut self.blocks[at..at + d2]
    }

    /// Adds `m` (`dim` by `dim`, row-major) to the block between points `a`
    /// and `b` and its transpose to the one between `b` and `a`; `a` = `b`
    /// takes it once, and it must then be symmetric.
    pub fn add_block(&mut self, a: usize, b: usize, m: &[f64]) {
        let dim = self.dim;
        let block = self.block_mut(a, b);
        for (x, y) in block.iter_mut().zip(m) {
            *x += y;
        }
        if a != b {
            let block = self.block_mut(b, a);
            for r in 0..dim {
                for c in 0..dim {
                    block[r * dim + c] += m[c * dim + r];
                }
            }
        }
    }

    /// Adds `v` between every unknown of point `a` and the same one of
    /// point `b`: an energy that weighs x, y and z alike and apart.
    pub fn add_each(&mut self, a: usize, b: usize, v: f64) {
        let dim = self.dim;
        let block = self.block_mut(a, b);
        for k in 0..dim {
            block[k * dim + k] += v;
        }
        if a != b {
            let block = self.block_mut(b, a);
            for k in 0..dim {
                block[k * dim + k] += v;
            }
        }
    }

    /// Adds `w` (`dim` by `dim`, symmetric) weighing the vector `row x`
    /// over |row|², so that `w` alone says how hard it pulls: `row` lists
    /// the points it touches and their coefficients, the same for each of
    /// a point's unknowns, so that `row x` is a vector of `dim` (a
    /// derivative of the surface, say). The right-hand side's part, where
    /// it is pulled, is the caller's. Returns |row|², none for a row of
    /// nothing.
    pub fn hold(&mut self, row: &[(usize, f64)], w: &[f64]) -> Option<f64> {
        let norm2 = row.iter().map(|(_, v)| v * v).sum::<f64>();
        if norm2 < 1e-24 {
            return None;
        }
        let mut m = vec![0.0; self.dim * self.dim];
        for (ra, &(a, va)) in row.iter().enumerate() {
            for &(b, vb) in &row[..=ra] {
                let s = va * vb / norm2;
                for (x, y) in m.iter_mut().zip(w) {
                    *x = s * y;
                }
                self.add_block(a, b, &m);
            }
        }
        Some(norm2)
    }

    /// Adds `w mu[ai][bi] mv[aj][bj]` between each two of the `n` by `n`
    /// points from (i0, j0) on, point (i0 + ai, j0 + aj) and point (i0 +
    /// bi, j0 + bj), each ordered pair once (`mu` and `mv` `n` by `n`,
    /// row-major, symmetric; one unknown a point, `n` at most `reach` + 1).
    /// A tensor-product surface's rows over one span, each its basis along
    /// u times its basis along v: the outer products of a point's two
    /// bases, or for a span's points weighed alike their sums along each
    /// way, the sum of their rows' outer products being the Kronecker
    /// product of those. As [`Net::hold`] each row at a time, but without
    /// finding each entry's place twice (`light`'s fits: most of a refit's
    /// time).
    pub fn add_kron(&mut self, i0: usize, j0: usize, n: usize, mu: &[f64], mv: &[f64], w: f64) {
        let whole = 0..self.nu;
        self.rows_mut(&[whole])[0].add_kron(i0, j0, n, mu, mv, w);
    }

    /// The net's rows of points in `runs`, one after another from the first:
    /// each a thread's own to add to.
    pub(crate) fn rows_mut(&mut self, runs: &[Range<usize>]) -> Vec<Rows<'_>> {
        assert_eq!(self.dim, 1, "a net of other than one unknown a point");
        let (nv, reach, spread) = (self.nv, self.reach, self.spread());
        let mut rest = &mut self.blocks[..];
        runs.iter()
            .map(|run| {
                let (blocks, after) =
                    std::mem::take(&mut rest).split_at_mut(run.len() * nv * spread);
                rest = after;
                Rows {
                    rows: run.clone(),
                    nv,
                    reach,
                    blocks,
                }
            })
            .collect()
    }
}

/// Some rows of a [`Net`]'s points, one unknown a point: one thread's share
/// of an assembly. What each adds to an entry is added in the order one
/// thread alone would.
pub(crate) struct Rows<'a> {
    rows: Range<usize>,
    nv: usize,
    reach: usize,
    blocks: &'a mut [f64],
}

impl Rows<'_> {
    /// [`Net::add_kron`]'s part in these rows.
    pub fn add_kron(&mut self, i0: usize, j0: usize, n: usize, mu: &[f64], mv: &[f64], w: f64) {
        assert!(n <= self.reach + 1, "a patch out of reach");
        let (r, side) = (self.reach, 2 * self.reach + 1);
        let spread = side * side;
        for ai in 0..n {
            if !self.rows.contains(&(i0 + ai)) {
                continue;
            }
            for aj in 0..n {
                let base = ((i0 + ai - self.rows.start) * self.nv + j0 + aj) * spread + r - aj;
                for bi in 0..n {
                    let m = w * mu[ai * n + bi];
                    if m == 0.0 {
                        continue;
                    }
                    let row = base + (bi + r - ai) * side;
                    for (x, y) in self.blocks[row..row + n].iter_mut().zip(&mv[aj * n..]) {
                        *x += m * y;
                    }
                }
            }
        }
    }
}

impl Net {
    /// Adds `w` weighing the number `Σ q_a · x_a` over `norm2`: a row whose
    /// coefficient on each point it touches (each once) is a vector of
    /// three, not one number for all of a point's unknowns (a normal's
    /// part of one derivative less a direction's part of another, say).
    pub fn hold_vectors(&mut self, row: &[(usize, [f64; 3])], w: f64, norm2: f64) {
        assert_eq!(
            self.dim, 3,
            "a row of vectors on a net of other than three unknowns a point"
        );
        let mut m = [0.0; 9];
        for (ra, &(a, qa)) in row.iter().enumerate() {
            for &(b, qb) in &row[..=ra] {
                for (k, x) in m.iter_mut().enumerate() {
                    *x = w * qa[k / 3] * qb[k % 3] / norm2;
                }
                self.add_block(a, b, &m);
            }
        }
    }

    pub fn dim(&self) -> usize {
        self.dim
    }

    /// The mean of the first unknown's diagonal entries: the scale
    /// penalties are weighed against.
    pub fn mean_diagonal(&self) -> f64 {
        let spread = self.spread();
        let centre = spread / 2;
        let d2 = self.dim * self.dim;
        let n = self.nu * self.nv;
        (0..n)
            .map(|a| self.blocks[(a * spread + centre) * d2])
            .sum::<f64>()
            / n.max(1) as f64
    }

    pub fn mul(&self, x: &[f64]) -> Vec<f64> {
        let (dim, r) = (self.dim, self.reach as isize);
        let spread = self.spread();
        let d2 = dim * dim;
        let mut y = vec![0.0; self.order()];
        for i in 0..self.nu {
            for j in 0..self.nv {
                let a = self.point(i, j);
                for di in -r..=r {
                    let ib = i as isize + di;
                    if ib < 0 || ib >= self.nu as isize {
                        continue;
                    }
                    for dj in -r..=r {
                        let jb = j as isize + dj;
                        if jb < 0 || jb >= self.nv as isize {
                            continue;
                        }
                        let b = self.point(ib as usize, jb as usize);
                        let o = ((di + r) * (2 * r + 1) + dj + r) as usize;
                        let block = &self.blocks[(a * spread + o) * d2..][..d2];
                        for ka in 0..dim {
                            let mut s = 0.0;
                            for kb in 0..dim {
                                s += block[ka * dim + kb] * x[b * dim + kb];
                            }
                            y[a * dim + ka] += s;
                        }
                    }
                }
            }
        }
        y
    }

    /// The Cholesky factor, in nested dissection order.
    pub fn factor(&self) -> Result<Factor, Error> {
        let whole = Rect {
            i0: 0,
            i1: self.nu,
            j0: 0,
            j1: self.nv,
        };
        let (root, update) = self.factor_rect(whole, 0)?;
        debug_assert!(update.is_empty(), "the whole net leaves nothing to update");
        Ok(Factor {
            dim: self.dim,
            root,
        })
    }

    /// Factors the points of `rect`: its two halves (on threads of their
    /// own near the top), then the strip between them. Returns the strip's
    /// factor and what eliminating all of `rect` leaves on the points round
    /// it, by `Node::bnd`.
    fn factor_rect(&self, rect: Rect, depth: usize) -> Result<(Node, Vec<f64>), Error> {
        let (own, halves) = rect.cut(self.reach);
        let mut children = Vec::new();
        let mut updates = Vec::new();
        if let Some((a, b)) = halves {
            let (left, right) = if depth < THREADED {
                std::thread::scope(|s| {
                    let left = s.spawn(|| self.factor_rect(a, depth + 1));
                    let right = self.factor_rect(b, depth + 1);
                    (left.join().expect("a factor thread panicked"), right)
                })
            } else {
                (
                    self.factor_rect(a, depth + 1),
                    self.factor_rect(b, depth + 1),
                )
            };
            for (node, update) in [left?, right?] {
                children.push(node);
                updates.push(update);
            }
        }
        let own: Vec<usize> = own.points().map(|(i, j)| self.point(i, j)).collect();
        let bnd: Vec<usize> = rect
            .halo(self.reach, self.nu, self.nv)
            .map(|(i, j)| self.point(i, j))
            .collect();
        let dim = self.dim;
        let (m_own, m_bnd) = (own.len() * dim, bnd.len() * dim);
        let f = m_own + m_bnd;
        // where each point of the front sits in it
        let mut pos = vec![u32::MAX; self.nu * self.nv];
        for (k, &a) in own.iter().chain(&bnd).enumerate() {
            pos[a] = k as u32;
        }
        let mut front = vec![0.0; f * f];
        // the matrix's own rows: own points against own and round points
        // (round points against each other wait for the strip they are in)
        let spread = self.spread();
        let d2 = dim * dim;
        for &a in &own {
            let pa = pos[a] as usize;
            let (i, j) = (a / self.nv, a % self.nv);
            let r = self.reach;
            for ib in i.saturating_sub(r)..(i + r + 1).min(self.nu) {
                for jb in j.saturating_sub(r)..(j + r + 1).min(self.nv) {
                    let b = self.point(ib, jb);
                    let pb = pos[b];
                    if pb == u32::MAX {
                        continue;
                    }
                    let pb = pb as usize;
                    let o = (ib + r - i) * (2 * r + 1) + jb + r - j;
                    let block = &self.blocks[(a * spread + o) * d2..][..d2];
                    let round = pb * dim >= m_own;
                    for ka in 0..dim {
                        for kb in 0..dim {
                            let v = block[ka * dim + kb];
                            front[(pa * dim + ka) * f + pb * dim + kb] += v;
                            if round {
                                front[(pb * dim + kb) * f + pa * dim + ka] += v;
                            }
                        }
                    }
                }
            }
        }
        // what the halves' elimination left on their round points
        for (child, update) in children.iter().zip(&updates) {
            let cf = child.bnd.len() * dim;
            let at: Vec<usize> = child
                .bnd
                .iter()
                .flat_map(|&b| (0..dim).map(move |k| (b, k)))
                .map(|(b, k)| pos[b] as usize * dim + k)
                .collect();
            for (x, &px) in at.iter().enumerate() {
                let row = &update[x * cf..(x + 1) * cf];
                let out = &mut front[px * f..(px + 1) * f];
                for (&py, v) in at.iter().zip(row) {
                    out[py] += v;
                }
            }
        }
        drop(updates);
        partial_cholesky(&mut front, f, m_own, depth < THREADED)?;
        // the factor's columns, own unknowns', kept; what the round points
        // take, their Schur complement, handed up
        let mut l = vec![0.0; f * m_own];
        for (r, row) in l.chunks_exact_mut(m_own).enumerate() {
            row.copy_from_slice(&front[r * f..r * f + m_own]);
        }
        let mut update = vec![0.0; m_bnd * m_bnd];
        for r in 0..m_bnd {
            let src = &front[(m_own + r) * f + m_own..(m_own + r + 1) * f];
            update[r * m_bnd..(r + 1) * m_bnd].copy_from_slice(src);
        }
        // the lower triangle was worked out; the parent reads it whole
        for r in 0..m_bnd {
            for c in r + 1..m_bnd {
                update[r * m_bnd + c] = update[c * m_bnd + r];
            }
        }
        Ok((
            Node {
                own,
                bnd,
                children,
                l,
            },
            update,
        ))
    }
}

impl Sink for Net {
    /// x, y and z alike: an energy on each of them apart (the plate).
    fn add(&mut self, r: usize, c: usize, v: f64) {
        self.add_each(r, c, v);
    }
}

/// The dot product of `x` and `y`, in eight sums kept apart (as
/// `crate::band`'s).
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

/// Eliminates the first `m` unknowns of the dense symmetric `f` by `f`
/// front (row-major, its lower triangle read): its rows become the
/// factor's (the first `m` columns of each), and the rest of its lower
/// triangle the Schur complement on the other unknowns. By rows, each
/// entry a dot product of two rows' beginnings, over memory in order; the
/// rows below the first `m` each on their own once those are done, on
/// threads when `threads`.
fn partial_cholesky(a: &mut [f64], f: usize, m: usize, threads: bool) -> Result<(), Error> {
    for i in 0..m {
        let (done, rest) = a.split_at_mut(i * f);
        let row = &mut rest[..f];
        for j in 0..i {
            let lj = &done[j * f..j * f + j + 1];
            let s = row[j] - dot(&row[..j], &lj[..j]);
            row[j] = s / lj[j];
        }
        let s = row[i] - dot(&row[..i], &row[..i]);
        if s <= 0.0 || !s.is_finite() {
            return Err(Error::Singular);
        }
        row[i] = s.sqrt();
    }
    if m == f {
        return Ok(());
    }
    let (top, below) = a.split_at_mut(m * f);
    let top: &[f64] = top;
    // each row below: its first m entries the factor's, then its entries
    // from m up to the diagonal the complement's, from rows above it
    // already done; two passes, so that every row's factor part is there
    // before any complement entry reads it
    let rows = f - m;
    let work = |rows_chunk: &mut [f64], first: usize| {
        for (k, row) in rows_chunk.chunks_exact_mut(f).enumerate() {
            let _ = first + k;
            for j in 0..m {
                let lj = &top[j * f..j * f + j + 1];
                let s = row[j] - dot(&row[..j], &lj[..j]);
                row[j] = s / lj[j];
            }
        }
    };
    let chunks = if threads { 8.min(rows) } else { 1 };
    let per = rows.div_ceil(chunks.max(1));
    if chunks > 1 {
        std::thread::scope(|s| {
            for (c, chunk) in below.chunks_mut(per * f).enumerate() {
                s.spawn(move || work(chunk, c * per));
            }
        });
    } else {
        work(below, 0);
    }
    // the complement's lower triangle: row r against rows up to it
    let below_ro: &[f64] = below;
    let mut out = vec![0.0; rows * rows];
    let fill = |out_chunk: &mut [f64], first: usize| {
        for (k, o) in out_chunk.chunks_exact_mut(rows).enumerate() {
            let r = first + k;
            let lr = &below_ro[r * f..r * f + m];
            for (c, oc) in o.iter_mut().enumerate().take(r + 1) {
                let lc = &below_ro[c * f..c * f + m];
                *oc = below_ro[r * f + m + c] - dot(lr, lc);
            }
        }
    };
    if chunks > 1 {
        // rows grow longer down the triangle: smaller chunks below
        std::thread::scope(|s| {
            let mut rest: &mut [f64] = &mut out;
            let mut first = 0;
            for c in 0..chunks {
                // equal shares of the triangle's area
                let end =
                    ((rows as f64) * ((c + 1) as f64 / chunks as f64).sqrt()).round() as usize;
                let end = end.clamp(first, rows);
                let (chunk, tail) = rest.split_at_mut((end - first) * rows);
                rest = tail;
                let start = first;
                s.spawn(move || fill(chunk, start));
                first = end;
            }
        });
    } else {
        fill(&mut out, 0);
    }
    for r in 0..rows {
        let dst = &mut below[r * f + m..r * f + m + r + 1];
        dst.copy_from_slice(&out[r * rows..r * rows + r + 1]);
    }
    Ok(())
}

/// A rectangle of the net's points, [i0, i1) by [j0, j1).
#[derive(Debug, Clone, Copy)]
struct Rect {
    i0: usize,
    i1: usize,
    j0: usize,
    j1: usize,
}

impl Rect {
    fn len(&self) -> usize {
        (self.i1 - self.i0) * (self.j1 - self.j0)
    }

    fn points(self) -> impl Iterator<Item = (usize, usize)> {
        (self.i0..self.i1).flat_map(move |i| (self.j0..self.j1).map(move |j| (i, j)))
    }

    /// The strip that cuts this rectangle in two across its longer side,
    /// `reach` points wide so that no point of one half reaches the other,
    /// and the two halves; the whole rectangle and none when it is small
    /// or too narrow to cut.
    fn cut(self, reach: usize) -> (Rect, Option<(Rect, Rect)>) {
        let (h, w) = (self.i1 - self.i0, self.j1 - self.j0);
        if self.len() <= LEAF || h.max(w) < 2 * reach + 3 {
            return (self, None);
        }
        if h >= w {
            let mid = self.i0 + (h - reach) / 2;
            let strip = Rect {
                i0: mid,
                i1: mid + reach,
                ..self
            };
            let a = Rect { i1: mid, ..self };
            let b = Rect {
                i0: mid + reach,
                ..self
            };
            (strip, Some((a, b)))
        } else {
            let mid = self.j0 + (w - reach) / 2;
            let strip = Rect {
                j0: mid,
                j1: mid + reach,
                ..self
            };
            let a = Rect { j1: mid, ..self };
            let b = Rect {
                j0: mid + reach,
                ..self
            };
            (strip, Some((a, b)))
        }
    }

    /// The points within `reach` of this rectangle and outside it, on an
    /// `nu` by `nv` net: those of the strips round it, which its
    /// elimination fills in.
    fn halo(self, reach: usize, nu: usize, nv: usize) -> impl Iterator<Item = (usize, usize)> {
        let (i0, i1) = (self.i0.saturating_sub(reach), (self.i1 + reach).min(nu));
        let (j0, j1) = (self.j0.saturating_sub(reach), (self.j1 + reach).min(nv));
        (i0..i1).flat_map(move |i| {
            (j0..j1).filter_map(move |j| {
                let inside = (self.i0..self.i1).contains(&i) && (self.j0..self.j1).contains(&j);
                (!inside).then_some((i, j))
            })
        })
    }
}

/// One strip's (or leaf's) part of the factor: its points, the points
/// round it its elimination fills in, the halves cut off by it, and the
/// factor's rows for its own unknowns then the round ones, over its own
/// unknowns' columns (`(own + bnd) dim` rows of `own dim`, row-major).
#[derive(Debug)]
struct Node {
    own: Vec<usize>,
    bnd: Vec<usize>,
    children: Vec<Node>,
    l: Vec<f64>,
}

/// A [`Net`]'s Cholesky factor.
#[derive(Debug)]
pub struct Factor {
    dim: usize,
    root: Node,
}

impl Factor {
    /// Solves L Lᵀ x = `x` in place.
    pub fn substitute_in_place(&self, x: &mut [f64]) {
        forward(&self.root, self.dim, x);
        backward(&self.root, self.dim, x);
    }

    /// The solution of `net` x = `b` by this, `net`'s factor, refined once
    /// against its residual (the penalties' large weights cost digits).
    pub fn solve(&self, net: &Net, b: &[f64]) -> Vec<f64> {
        let mut x = b.to_vec();
        self.substitute_in_place(&mut x);
        let ax = net.mul(&x);
        let mut r: Vec<f64> = b.iter().zip(&ax).map(|(b, a)| b - a).collect();
        self.substitute_in_place(&mut r);
        for (x, d) in x.iter_mut().zip(r) {
            *x += d;
        }
        x
    }

    /// [`Factor::solve`] of each of `rhs` (x, y and z, say), side by side.
    pub fn solve_each(&self, net: &Net, rhs: &[Vec<f64>]) -> Vec<Vec<f64>> {
        let least = if net.order() < SOLVED_APART {
            rhs.len()
        } else {
            1
        };
        let solved = side_by_side(runs(rhs.len(), least), |run| -> Vec<Vec<f64>> {
            rhs[run].iter().map(|b| self.solve(net, b)).collect()
        });
        solved.concat()
    }
}

fn gather(points: &[usize], dim: usize, x: &[f64]) -> Vec<f64> {
    points
        .iter()
        .flat_map(|&a| (0..dim).map(move |k| x[a * dim + k]))
        .collect()
}

/// L y = x for the node's own unknowns, its halves first, and what they
/// take from the round ones.
fn forward(node: &Node, dim: usize, x: &mut [f64]) {
    for child in &node.children {
        forward(child, dim, x);
    }
    let m = node.own.len() * dim;
    let mut y = gather(&node.own, dim, x);
    for i in 0..m {
        let row = &node.l[i * m..i * m + i + 1];
        y[i] = (y[i] - dot(&row[..i], &y[..i])) / row[i];
    }
    for (k, &a) in node.own.iter().enumerate() {
        x[a * dim..a * dim + dim].copy_from_slice(&y[k * dim..k * dim + dim]);
    }
    for (r, &b) in node.bnd.iter().enumerate() {
        for k in 0..dim {
            let row = &node.l[(m + r * dim + k) * m..(m + r * dim + k + 1) * m];
            x[b * dim + k] -= dot(row, &y);
        }
    }
}

/// Lᵀ x = y for the node's own unknowns from the round ones, then its
/// halves.
fn backward(node: &Node, dim: usize, x: &mut [f64]) {
    let m = node.own.len() * dim;
    let mut y = gather(&node.own, dim, x);
    for (r, &b) in node.bnd.iter().enumerate() {
        for k in 0..dim {
            let xb = x[b * dim + k];
            let row = &node.l[(m + r * dim + k) * m..(m + r * dim + k + 1) * m];
            for (yi, v) in y.iter_mut().zip(row) {
                *yi -= v * xb;
            }
        }
    }
    for i in (0..m).rev() {
        let xi = y[i] / node.l[i * m + i];
        y[i] = xi;
        let row = &node.l[i * m..i * m + i];
        for (yk, v) in y[..i].iter_mut().zip(row) {
            *yk -= v * xi;
        }
    }
    for (k, &a) in node.own.iter().enumerate() {
        x[a * dim..a * dim + dim].copy_from_slice(&y[k * dim..k * dim + dim]);
    }
    for child in &node.children {
        backward(child, dim, x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::band::Band;

    /// A plate-like system on a net: each point against those within
    /// reach, more on the diagonal, the same for each unknown, and, for
    /// `dim` 3, a few points whose unknowns are tied by a block.
    fn system(nu: usize, nv: usize, dim: usize, reach: usize) -> Net {
        let mut net = Net::new(nu, nv, dim, reach);
        for i in 0..nu {
            for j in 0..nv {
                let a = net.point(i, j);
                net.add_each(a, a, 40.0 + ((i * 3 + j) % 5) as f64);
                for di in 0..=reach {
                    for dj in 0..=reach {
                        if (di, dj) == (0, 0) || i + di >= nu || j + dj >= nv {
                            continue;
                        }
                        let b = net.point(i + di, j + dj);
                        net.add_each(a, b, -1.0 + ((i + 2 * j + di) % 3) as f64 * 0.3);
                    }
                }
            }
        }
        if dim == 3 {
            let n = glam::DVec3::new(1.0, 2.0, 2.0) / 3.0;
            let w: Vec<f64> = (0..9).map(|k| 50.0 * n[k / 3] * n[k % 3]).collect();
            for i in (0..nu - reach).step_by(3) {
                let j = (2 * i) % (nv - reach);
                let row: Vec<(usize, f64)> = (0..=reach)
                    .flat_map(|di| (0..=reach).map(move |dj| (di, dj)))
                    .map(|(di, dj)| (net.point(i + di, j + dj), 1.0 + (di + dj) as f64))
                    .collect();
                net.hold(&row, &w);
            }
        }
        net
    }

    #[test]
    fn solves_as_a_band_does_one_unknown_a_point() {
        let (nu, nv, reach) = (23, 17, 3);
        let net = system(nu, nv, 1, reach);
        let mut band = Band::new(nu * nv, reach * nv + reach);
        let spread = net.spread();
        for a in 0..nu * nv {
            for b in 0..=a {
                if let Some(o) = net.offset(a, b) {
                    band.add(a, b, net.blocks[a * spread + o]);
                }
            }
        }
        let x: Vec<f64> = (0..nu * nv).map(|k| (k as f64 * 0.37).sin()).collect();
        let b = band.mul(&x);
        assert_eq!(net.mul(&x).len(), b.len());
        for (m, w) in net.mul(&x).iter().zip(&b) {
            assert!((m - w).abs() < 1e-9);
        }
        let got = net.factor().unwrap().solve(&net, &b);
        for (g, w) in got.iter().zip(&x) {
            assert!((g - w).abs() < 1e-10, "{g} {w}");
        }
    }

    #[test]
    fn solves_x_y_and_z_tied_together() {
        let (nu, nv, reach) = (31, 26, 3);
        let net = system(nu, nv, 3, reach);
        let x: Vec<f64> = (0..net.order()).map(|k| (k as f64 * 0.11).cos()).collect();
        let b = net.mul(&x);
        let got = net.factor().unwrap().solve(&net, &b);
        for (g, w) in got.iter().zip(&x) {
            assert!((g - w).abs() < 1e-9, "{g} {w}");
        }
    }

    #[test]
    fn a_kronecker_patch_adds_what_its_rows_do() {
        // a span's rows, each its basis along u times its basis along v,
        // held one at a time, and added at once as the Kronecker product
        // of their unit bases' outer products summed each way (light.rs's
        // fits): the same system
        use crate::bspline::{clamped_uniform, count, ders_basis, find_span};
        let p = 3;
        let (ku, kv) = (clamped_uniform(p, 4), clamped_uniform(p, 3));
        let (nu, nv) = (count(&ku, p), count(&kv, p));
        let (us, vs) = ([0.26, 0.3, 0.4, 0.49], [0.34, 0.45, 0.5, 0.6]);
        let (su, sv) = (find_span(&ku, p, us[0]), find_span(&kv, p, vs[0]));
        let unit = |knots: &[f64], s: usize, t: f64| {
            let b = ders_basis(knots, p, s, t, 0).swap_remove(0);
            let norm = b.iter().map(|x| x * x).sum::<f64>().sqrt();
            b.iter().map(|x| x / norm).collect::<Vec<f64>>()
        };
        let summed = |knots: &[f64], s: usize, at: &[f64]| {
            let mut m = vec![0.0; (p + 1) * (p + 1)];
            for &t in at {
                assert_eq!(find_span(knots, p, t), s, "all in one span");
                let b = unit(knots, s, t);
                for a in 0..=p {
                    for c in 0..=p {
                        m[a * (p + 1) + c] += b[a] * b[c];
                    }
                }
            }
            m
        };
        let (mut rows, mut kron) = (Net::new(nu, nv, 1, p), Net::new(nu, nv, 1, p));
        for &u in &us {
            for &v in &vs {
                let (bu, bv) = (ders_basis(&ku, p, su, u, 0), ders_basis(&kv, p, sv, v, 0));
                let row: Vec<(usize, f64)> = (0..=p)
                    .flat_map(|a| (0..=p).map(move |b| (a, b)))
                    .map(|(a, b)| ((su - p + a) * nv + sv - p + b, bu[0][a] * bv[0][b]))
                    .collect();
                rows.hold(&row, &[2.0]);
            }
        }
        kron.add_kron(
            su - p,
            sv - p,
            p + 1,
            &summed(&ku, su, &us),
            &summed(&kv, sv, &vs),
            2.0,
        );
        let x: Vec<f64> = (0..nu * nv).map(|k| (k as f64 * 0.37).sin()).collect();
        for (a, b) in rows.mul(&x).iter().zip(kron.mul(&x)) {
            assert!((a - b).abs() < 1e-12, "{a} {b}");
        }
    }

    #[test]
    fn refuses_what_is_not_positive_definite() {
        let mut net = Net::new(2, 2, 1, 1);
        for a in 0..4 {
            net.add_each(a, a, 1.0);
        }
        net.add_each(0, 3, 2.0);
        assert_eq!(net.factor().unwrap_err(), Error::Singular);
    }
}
