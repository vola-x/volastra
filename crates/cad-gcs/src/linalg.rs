//! The factorisations the solver and the diagnosis need, dense for small
//! systems and sparse for large ones, all orthogonal (QR), so a rank is
//! read within rounding of the Jacobian itself, never of its square.
//!
//! - [`InOrder`]: Householder QR of Jᵀ taking its columns (the rows of J)
//!   in a given order and skipping each one the earlier ones already span:
//!   the rank, which rows are dependent (in that order: the order of
//!   blame), each one's exact distance from the earlier rows, what each
//!   dependent row is made of, and the span's complement. Dense: for a
//!   component of a few hundred unknowns.
//! - [`Givens`]: row-by-row Givens QR (George and Heath) of a sparse
//!   matrix, the columns in a fill-reducing order: R as sparse as the
//!   sketch for chains and meshes of curves, where the Q of Jᵀ fills in
//!   (the row space of a chain has no local orthonormal basis). Used for
//!   the solver's steps on large components (Jᵀ, so RᵀR = JJᵀ + μ) and the
//!   rank of large components (J, rows in the order of blame).

use std::cell::RefCell;
use std::rc::Rc;

/// A sparse vector: (index, value), indices increasing.
pub(crate) type SparseVec = Vec<(u32, f64)>;

pub(crate) fn norm(v: &[(u32, f64)]) -> f64 {
    v.iter().map(|x| x.1 * x.1).sum::<f64>().sqrt()
}

/// Householder QR of Jᵀ, its columns in order, each dependent one skipped.
pub(crate) struct InOrder {
    pub n: usize,
    /// The reflectors, dense over `n`, each `v` with `beta`: `H = I - beta v vᵀ`;
    /// reflector k acts on entries `k..n`.
    v: Vec<Vec<f64>>,
    beta: Vec<f64>,
    /// For each accepted column: its R column (entries `0..=k`).
    r: Vec<Vec<f64>>,
    /// For each column in the order given: `Some(k)` its place among the
    /// accepted, `None` dependent.
    pub place: Vec<Option<usize>>,
    /// Each column's distance from the span of those before it, over its
    /// own length.
    pub distance: Vec<f64>,
    /// For each dependent column: its R part (`Qᵀ a` over the accepted).
    dependent_r: Vec<Option<Vec<f64>>>,
}

impl InOrder {
    /// `cols` are J's rows (sparse over `n` unknowns), in the order of
    /// blame; a column whose distance from the earlier accepted ones is at
    /// most `tol` of its length is dependent.
    pub fn new(cols: &[&[(u32, f64)]], n: usize, tol: f64) -> InOrder {
        let mut q = InOrder {
            n,
            v: vec![],
            beta: vec![],
            r: vec![],
            place: vec![],
            distance: vec![],
            dependent_r: vec![],
        };
        let mut x = vec![0.0; n];
        for col in cols {
            x.iter_mut().for_each(|e| *e = 0.0);
            for &(i, val) in col.iter() {
                x[i as usize] += val;
            }
            let len = x.iter().map(|e| e * e).sum::<f64>().sqrt();
            q.apply_t(&mut x);
            let k = q.v.len();
            let tail = x[k..].iter().map(|e| e * e).sum::<f64>().sqrt();
            let rel = if len > 0.0 { tail / len } else { 0.0 };
            q.distance.push(rel);
            if len == 0.0 || rel <= tol || k >= n {
                q.place.push(None);
                q.dependent_r.push(Some(x[..k].to_vec()));
                continue;
            }
            // the reflector taking x[k..] onto its first entry
            let alpha = if x[k] >= 0.0 { -tail } else { tail };
            let mut v = vec![0.0; n];
            v[k] = x[k] - alpha;
            v[k + 1..n].copy_from_slice(&x[k + 1..n]);
            let vv: f64 = v[k..].iter().map(|e| e * e).sum();
            let beta = if vv > 0.0 { 2.0 / vv } else { 0.0 };
            let mut rc = x[..k].to_vec();
            rc.push(alpha);
            q.v.push(v);
            q.beta.push(beta);
            q.r.push(rc);
            q.place.push(Some(k));
            q.dependent_r.push(None);
        }
        q
    }

    pub fn rank(&self) -> usize {
        self.v.len()
    }

    /// `x = Qᵀ x` over the reflectors so far.
    pub fn apply_t(&self, x: &mut [f64]) {
        for (k, (v, beta)) in self.v.iter().zip(&self.beta).enumerate() {
            let s: f64 = v[k..].iter().zip(&x[k..]).map(|(a, b)| a * b).sum();
            if s != 0.0 {
                let f = beta * s;
                for (xi, vi) in x[k..].iter_mut().zip(&v[k..]) {
                    *xi -= f * vi;
                }
            }
        }
    }

    /// `x = Q x`.
    pub fn apply(&self, x: &mut [f64]) {
        for (k, (v, beta)) in self.v.iter().zip(&self.beta).enumerate().rev() {
            let s: f64 = v[k..].iter().zip(&x[k..]).map(|(a, b)| a * b).sum();
            if s != 0.0 {
                let f = beta * s;
                for (xi, vi) in x[k..].iter_mut().zip(&v[k..]) {
                    *xi -= f * vi;
                }
            }
        }
    }

    /// What dependent column `j` is made of: the coefficients of the
    /// accepted columns (by their place) that give it.
    pub fn combination(&self, j: usize) -> Option<Vec<f64>> {
        let b = self.dependent_r.get(j)?.as_ref()?;
        let k = b.len();
        // R_BB c = b, R_BB upper triangular: column i is self.r[i]
        let mut c = b.clone();
        for i in (0..k).rev() {
            let d = self.r[i][i];
            if d == 0.0 {
                c[i] = 0.0;
                continue;
            }
            c[i] /= d;
            let ci = c[i];
            for (row, cr) in c.iter_mut().enumerate().take(i) {
                *cr -= self.r[i][row] * ci;
            }
        }
        Some(c)
    }

    /// The part of `f` (dense over `n`) outside the accepted columns' span,
    /// as a fraction of `f`'s length.
    pub fn outside(&self, f: &[f64]) -> f64 {
        let len = f.iter().map(|e| e * e).sum::<f64>().sqrt();
        if len == 0.0 {
            return 0.0;
        }
        let mut x = f.to_vec();
        self.apply_t(&mut x);
        let k = self.rank();
        x[k..].iter().map(|e| e * e).sum::<f64>().sqrt() / len
    }

    /// The minimum-norm `dx` with `J_B dx = b` (`b` over the accepted rows,
    /// in their order): `Q_B R_BB⁻ᵀ b`.
    pub fn min_norm(&self, b: &[f64]) -> Vec<f64> {
        let k = self.rank();
        // R_BBᵀ y = b: forward
        let mut y = vec![0.0; self.n];
        for i in 0..k {
            let mut s = b[i];
            for (j, yj) in y.iter().enumerate().take(i) {
                s -= self.r[i][j] * yj;
            }
            let d = self.r[i][i];
            y[i] = if d != 0.0 { s / d } else { 0.0 };
        }
        self.apply(&mut y);
        y
    }
}

/// Solves `a x = b` for symmetric positive definite `a` (dense, by rows),
/// `None` when it is not.
#[cfg(test)]
pub(crate) fn cholesky_solve(a: Vec<f64>, n: usize, b: Vec<f64>) -> Option<Vec<f64>> {
    let l = cholesky(a, n)?;
    Some(cholesky_apply(&l, n, b))
}

/// The Cholesky factor of `a` (n by n, row-major), in its lower triangle;
/// `None` where `a` is not positive definite.
pub(crate) fn cholesky(mut a: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    for k in 0..n {
        let mut d = a[k * n + k];
        for p in 0..k {
            d -= a[k * n + p] * a[k * n + p];
        }
        if d.is_nan() || d <= 0.0 || !d.is_finite() {
            return None;
        }
        let d = d.sqrt();
        a[k * n + k] = d;
        for i in k + 1..n {
            let mut s = a[i * n + k];
            for p in 0..k {
                s -= a[i * n + p] * a[k * n + p];
            }
            a[i * n + k] = s / d;
        }
    }
    Some(a)
}

/// `(L Lᵀ)⁻¹ b` for a factor [`cholesky`] made.
pub(crate) fn cholesky_apply(a: &[f64], n: usize, mut b: Vec<f64>) -> Vec<f64> {
    for i in 0..n {
        let mut s = b[i];
        for p in 0..i {
            s -= a[i * n + p] * b[p];
        }
        b[i] = s / a[i * n + i];
    }
    for i in (0..n).rev() {
        let mut s = b[i];
        for p in i + 1..n {
            s -= a[p * n + i] * b[p];
        }
        b[i] = s / a[i * n + i];
    }
    b
}

/// Row-by-row Givens QR (George and Heath): R, upper triangular in the
/// columns' order, one sparse row per pivot column.
pub(crate) struct Givens {
    /// By pivot position: the row, over positions (increasing).
    pub rows: Vec<Option<SparseVec>>,
    scratch: SparseVec,
}

/// What became of a row put into R.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Put {
    /// A new row of R, at this pivot position.
    New(usize),
    /// Nothing of it left beyond what R spans: its remnant's length over
    /// its own.
    Spanned(f64),
}

impl Givens {
    pub fn new(cols: usize) -> Givens {
        Givens {
            rows: vec![None; cols],
            scratch: vec![],
        }
    }

    /// Rotates `g` (over positions, increasing) into R. A remnant shorter
    /// than `tol` of `g` is spanned (a tolerance of 0 keeps every remnant
    /// but an exact zero); a leading entry under `tiny` of the remnant's
    /// length is rounding and is dropped rather than made a pivot.
    pub fn put(&mut self, mut g: SparseVec, tol: f64, tiny: f64) -> Put {
        let len0 = norm(&g);
        if len0 == 0.0 {
            return Put::Spanned(0.0);
        }
        // the rows a spanned row turned, put back: R stays the factor of
        // the rows it took
        let mut undo: Vec<(usize, SparseVec)> = vec![];
        let restore = |rows: &mut Vec<Option<SparseVec>>, undo: Vec<(usize, SparseVec)>| {
            for (lead, old) in undo.into_iter().rev() {
                rows[lead] = Some(old);
            }
        };
        loop {
            let Some(&(lead, x)) = g.first() else {
                restore(&mut self.rows, undo);
                return Put::Spanned(0.0);
            };
            let lead = lead as usize;
            match self.rows[lead].take() {
                None => {
                    let len = norm(&g);
                    if len <= tol * len0 {
                        restore(&mut self.rows, undo);
                        return Put::Spanned(len / len0);
                    }
                    if x.abs() <= tiny * len {
                        g.remove(0);
                        continue;
                    }
                    self.rows[lead] = Some(g);
                    return Put::New(lead);
                }
                Some(mut r) => {
                    if tol > 0.0 {
                        undo.push((lead, r.clone()));
                    }
                    let a = r[0].1;
                    let h = a.hypot(x);
                    let (c, s) = (a / h, x / h);
                    // r' = c r + s g; g' = -s r + c g, g' at lead is 0
                    self.scratch.clear();
                    let mut gi = 0;
                    let mut ri = 0;
                    let mut rnew: SparseVec = Vec::with_capacity(r.len() + g.len());
                    while ri < r.len() || gi < g.len() {
                        let (col, rv, gv) = match (r.get(ri), g.get(gi)) {
                            (Some(&(rc, rv)), Some(&(gc, gv))) if rc == gc => {
                                ri += 1;
                                gi += 1;
                                (rc, rv, gv)
                            }
                            (Some(&(rc, rv)), Some(&(gc, _))) if rc < gc => {
                                ri += 1;
                                (rc, rv, 0.0)
                            }
                            (Some(_), Some(&(gc, gv))) => {
                                gi += 1;
                                (gc, 0.0, gv)
                            }
                            (Some(&(rc, rv)), None) => {
                                ri += 1;
                                (rc, rv, 0.0)
                            }
                            (None, Some(&(gc, gv))) => {
                                gi += 1;
                                (gc, 0.0, gv)
                            }
                            (None, None) => unreachable!(),
                        };
                        let nr = c * rv + s * gv;
                        let ng = -s * rv + c * gv;
                        if col as usize == lead {
                            rnew.push((col, h));
                            continue;
                        }
                        if nr != 0.0 {
                            rnew.push((col, nr));
                        }
                        if ng != 0.0 {
                            self.scratch.push((col, ng));
                        }
                    }
                    r = rnew;
                    self.rows[lead] = Some(r);
                    std::mem::swap(&mut g, &mut self.scratch);
                }
            }
        }
    }

    /// A null vector of R: `free` the values of the free positions, the
    /// pivots solved so that `R x = 0`.
    pub fn null(&self, free: &mut [f64]) {
        for j in (0..self.rows.len()).rev() {
            if let Some(r) = &self.rows[j] {
                let mut s = 0.0;
                for &(c, v) in &r[1..] {
                    s -= v * free[c as usize];
                }
                free[j] = s / r[0].1;
            }
        }
    }

    pub fn rank(&self) -> usize {
        self.rows.iter().filter(|r| r.is_some()).count()
    }
}

/// A fill-reducing order of a sparse matrix's columns, by greedy minimum
/// degree on the graph of columns that share a row (exact degrees, sets
/// kept sorted): for a sketch's chains and meshes, what keeps R thin.
pub(crate) fn min_degree(rows: &[SparseVec], ncols: usize) -> Vec<usize> {
    let mut adj: Vec<Vec<u32>> = vec![vec![]; ncols];
    for r in rows {
        for (a, &(i, _)) in r.iter().enumerate() {
            for &(j, _) in &r[a + 1..] {
                adj[i as usize].push(j);
                adj[j as usize].push(i);
            }
        }
    }
    for a in &mut adj {
        a.sort_unstable();
        a.dedup();
    }
    let mut done = vec![false; ncols];
    let mut order = Vec::with_capacity(ncols);
    let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(usize, usize)>> = (0..ncols)
        .map(|i| std::cmp::Reverse((adj[i].len(), i)))
        .collect();
    while let Some(std::cmp::Reverse((deg, v))) = heap.pop() {
        if done[v] || deg != adj[v].len() {
            continue;
        }
        done[v] = true;
        order.push(v);
        let nb = std::mem::take(&mut adj[v]);
        for &u in &nb {
            let u = u as usize;
            // u loses v and gains v's other neighbours (the fill)
            let mut merged: Vec<u32> = Vec::with_capacity(adj[u].len() + nb.len());
            let (a, b) = (&adj[u], &nb);
            let (mut i, mut j) = (0, 0);
            while i < a.len() || j < b.len() {
                let x = match (a.get(i), b.get(j)) {
                    (Some(&x), Some(&y)) if x == y => {
                        i += 1;
                        j += 1;
                        x
                    }
                    (Some(&x), Some(&y)) if x < y => {
                        i += 1;
                        x
                    }
                    (Some(_), Some(&y)) => {
                        j += 1;
                        y
                    }
                    (Some(&x), None) => {
                        i += 1;
                        x
                    }
                    (None, Some(&y)) => {
                        j += 1;
                        y
                    }
                    (None, None) => break,
                };
                if x as usize != v && x as usize != u && !done[x as usize] {
                    merged.push(x);
                }
            }
            adj[u] = merged;
            heap.push(std::cmp::Reverse((adj[u].len(), u)));
        }
    }
    order
}

/// `J Jᵀ` with `mu` of each row on its diagonal (J's rows, `n` columns)
/// factored by sparse Cholesky in
/// a fill-reducing order of J's rows ([`min_degree`]): CSparse's
/// up-looking method (Davis, *Direct Methods for Sparse Linear Systems*,
/// `cs_etree`, `cs_ereach`, `cs_chol`). The normal equations of a sketch
/// are as sparse as its relations: a loop of a thousand lines is a cycle,
/// its factor a band and a corner, made in time and space linear in it
/// (a Givens QR of `[Jᵀ; √mu I]` cascaded every row of the damping
/// through the corner: quadratic).
pub(crate) struct SparseCholesky {
    shape: Rc<Structure>,
    /// L by columns (from `shape.lp`), the diagonal first in each.
    li: Vec<usize>,
    lx: Vec<f64>,
}

/// What of a factor depends only on which entries `Jᵀ` has: the order, where
/// each product of two entries goes, and where L has entries. A solve's steps
/// factor one pattern over and over, and finding all this was five sixths of
/// each, so a thread keeps the last few it made.
struct Structure {
    /// `Jᵀ`'s entries, each column's count before its rows.
    pattern: Vec<u32>,
    m: usize,
    /// The new order: `old[k]` is J's row at place k; `new` the inverse.
    old: Vec<usize>,
    new: Vec<usize>,
    /// The upper triangle of the permuted matrix by columns, where in it each
    /// product goes (in the order the columns give them), and its diagonal.
    cp: Vec<usize>,
    ci: Vec<u32>,
    slot: Vec<u32>,
    diagonal: Vec<u32>,
    /// Row k of L's columns before k, in an order to solve in.
    rp: Vec<usize>,
    ri: Vec<u32>,
    /// Where each column of L starts.
    lp: Vec<usize>,
}

/// How many structures a thread keeps: a solve's own, one of the rows a step
/// back onto the relations takes, and as many again for the solve round it.
const STRUCTURES: usize = 4;

thread_local! {
    static KEPT: RefCell<Vec<Rc<Structure>>> = const { RefCell::new(vec![]) };
}

impl Structure {
    /// That of `jt`, kept or made; the last used is kept longest.
    fn of(jt: &[SparseVec], m: usize) -> Rc<Structure> {
        let mut pattern = Vec::with_capacity(jt.iter().map(|c| c.len() + 1).sum());
        for col in jt {
            pattern.push(col.len() as u32);
            pattern.extend(col.iter().map(|e| e.0));
        }
        KEPT.with_borrow_mut(|kept| {
            let found = kept.iter().position(|s| s.m == m && s.pattern == pattern);
            let shape = match found {
                Some(i) => kept.remove(i),
                None => Rc::new(Structure::made(jt, m, pattern)),
            };
            kept.truncate(STRUCTURES - 1);
            kept.insert(0, shape.clone());
            shape
        })
    }

    fn made(jt: &[SparseVec], m: usize, pattern: Vec<u32>) -> Structure {
        const NONE: usize = usize::MAX;
        let old = min_degree(jt, m);
        let mut new = vec![0usize; m];
        for (k, &o) in old.iter().enumerate() {
            new[o] = k;
        }
        // C's entries by column and row, each with the product it takes
        let mut entries: Vec<(u32, u32, u32)> = Vec::new();
        for col in jt {
            for (a, &(ra, _)) in col.iter().enumerate() {
                for &(rb, _) in &col[a..] {
                    let (ia, ib) = (new[ra as usize] as u32, new[rb as usize] as u32);
                    entries.push((ia.max(ib), ia.min(ib), entries.len() as u32));
                }
            }
        }
        let products = entries.len();
        for k in 0..m as u32 {
            entries.push((k, k, entries.len() as u32));
        }
        entries.sort_unstable();
        let mut cp = vec![0usize; m + 1];
        let mut ci: Vec<u32> = Vec::with_capacity(entries.len());
        let mut slot = vec![0u32; entries.len()];
        let mut last = None;
        for (k, i, product) in entries {
            if last != Some((k, i)) {
                ci.push(i);
                cp[k as usize + 1] += 1;
                last = Some((k, i));
            }
            slot[product as usize] = ci.len() as u32 - 1;
        }
        let diagonal = slot.split_off(products);
        for k in 0..m {
            cp[k + 1] += cp[k];
        }
        // the elimination tree
        let mut parent = vec![NONE; m];
        let mut ancestor = vec![NONE; m];
        for k in 0..m {
            for &start in &ci[cp[k]..cp[k + 1]] {
                let mut i = start as usize;
                while i != NONE && i < k {
                    let next = ancestor[i];
                    ancestor[i] = k;
                    if next == NONE {
                        parent[i] = k;
                    }
                    i = next;
                }
            }
        }
        // row k's pattern of L (columns < k), in an order to solve in, and
        // from them the columns' counts
        let mut mark = vec![NONE; m];
        let mut stack = vec![0usize; m];
        let mut path = vec![0usize; m];
        let mut count = vec![1usize; m];
        let mut rp = vec![0usize; m + 1];
        let mut ri: Vec<u32> = vec![];
        for k in 0..m {
            let mut top = m;
            mark[k] = k;
            for &start in &ci[cp[k]..cp[k + 1]] {
                let mut i = start as usize;
                let mut len = 0;
                while mark[i] != k {
                    path[len] = i;
                    len += 1;
                    mark[i] = k;
                    i = parent[i];
                    if i == NONE {
                        break;
                    }
                }
                while len > 0 {
                    len -= 1;
                    top -= 1;
                    stack[top] = path[len];
                }
            }
            for &i in &stack[top..m] {
                count[i] += 1;
                ri.push(i as u32);
            }
            rp[k + 1] = ri.len();
        }
        let mut lp = vec![0usize; m + 1];
        for k in 0..m {
            lp[k + 1] = lp[k] + count[k];
        }
        Structure {
            pattern,
            m,
            old,
            new,
            cp,
            ci,
            slot,
            diagonal,
            rp,
            ri,
            lp,
        }
    }
}

impl SparseCholesky {
    /// `None` where `J Jᵀ + mu I` is not positive definite (numerically).
    pub fn new(j: &[SparseVec], n: usize, mu: &dyn Fn(usize) -> f64) -> Option<SparseCholesky> {
        SparseCholesky::of(&transposed(j, n), j.len(), mu, &mut |_, _| false)
    }

    /// The same of `Jᵀ` (for each unknown, the rows it is in), `m` rows. A
    /// row whose pivot `late` says is too small to divide by (the row, its
    /// pivot) is left out: its row and column those of the identity.
    fn of(
        jt: &[SparseVec],
        m: usize,
        mu: &dyn Fn(usize) -> f64,
        late: &mut dyn FnMut(usize, f64) -> bool,
    ) -> Option<SparseCholesky> {
        let shape = Structure::of(jt, m);
        let Structure {
            old,
            slot,
            diagonal,
            cp,
            ci,
            rp,
            ri,
            lp,
            ..
        } = &*shape;
        // C's values, each product where the structure says it goes
        let mut cx = vec![0.0f64; ci.len()];
        let mut at = slot.iter();
        for col in jt {
            for (a, &(_, xa)) in col.iter().enumerate() {
                for (&(_, xb), &to) in col[a..].iter().zip(at.by_ref()) {
                    cx[to as usize] += xa * xb;
                }
            }
        }
        for (k, &to) in diagonal.iter().enumerate() {
            cx[to as usize] += mu(old[k]);
        }
        let mut li = vec![0usize; lp[m]];
        let mut lx = vec![0.0f64; lp[m]];
        let mut next: Vec<usize> = lp[..m].to_vec();
        let mut x = vec![0.0f64; m];
        let mut out = vec![false; m];
        for k in 0..m {
            for p in cp[k]..cp[k + 1] {
                x[ci[p] as usize] = cx[p];
            }
            let mut d = x[k];
            x[k] = 0.0;
            let row = &ri[rp[k]..rp[k + 1]];
            for &i in row {
                let i = i as usize;
                let lki = if out[i] { 0.0 } else { x[i] / lx[lp[i]] };
                x[i] = 0.0;
                let (from, to) = (lp[i] + 1, next[i]);
                for (&at, l) in li[from..to].iter().zip(&lx[from..to]) {
                    x[at] -= l * lki;
                }
                d -= lki * lki;
                next[i] += 1;
                li[to] = k;
                lx[to] = lki;
            }
            if late(old[k], d) {
                // nothing of it left in its own row either
                for &i in row {
                    lx[next[i as usize] - 1] = 0.0;
                }
                out[k] = true;
                d = 1.0;
            }
            if d.is_nan() || d <= 0.0 || !d.is_finite() {
                return None;
            }
            let p = next[k];
            next[k] += 1;
            li[p] = k;
            lx[p] = d.sqrt();
        }
        Some(SparseCholesky { shape, li, lx })
    }

    /// `(J Jᵀ + mu I)⁻¹ b`.
    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        let m = self.shape.old.len();
        let mut y: Vec<f64> = (0..m).map(|k| b[self.shape.old[k]]).collect();
        // L y = b, by columns
        for k in 0..m {
            y[k] /= self.lx[self.shape.lp[k]];
            let yk = y[k];
            for p in self.shape.lp[k] + 1..self.shape.lp[k + 1] {
                y[self.li[p]] -= self.lx[p] * yk;
            }
        }
        // Lᵀ x = y
        for k in (0..m).rev() {
            let mut s = y[k];
            for p in self.shape.lp[k] + 1..self.shape.lp[k + 1] {
                s -= self.lx[p] * y[self.li[p]];
            }
            y[k] = s / self.lx[self.shape.lp[k]];
        }
        (0..m).map(|i| y[self.shape.new[i]]).collect()
    }
}

/// `Jᵀ`'s rows: for each of `n` unknowns, the rows of `j` it is in.
fn transposed(j: &[SparseVec], n: usize) -> Vec<SparseVec> {
    let mut jt: Vec<SparseVec> = vec![vec![]; n];
    for (r, row) in j.iter().enumerate() {
        for &(c, x) in row {
            jt[c as usize].push((r as u32, x));
        }
    }
    jt
}

/// How many rows an unknown is in for it to be a hub ([`Bordered`]).
const HUB: usize = 48;
/// The hubs taken out, at most, the ones in most rows first.
const HUBS: usize = 32;

/// `J Jᵀ` with `mu` of each row on its diagonal factored where some
/// unknowns, its hubs, are in many rows: the line a hundred others are
/// mirrored about, equal or parallel to. Every two rows that read one share
/// an entry, so with them `J Jᵀ` is full, ordering it and factoring it
/// cubic: 300 lines mirrored about a free line took a second a drag step. Without them it is as sparse as any sketch's, and they
/// come back as a dense border as wide as they are few.
///
/// A row that reads little but hubs has next to no pivot without them: it
/// goes to the border too, there being no more of those than hubs while the
/// rows are independent.
pub(crate) struct Bordered {
    core: SparseCholesky,
    /// The rows in the border, after the hubs.
    late: Vec<usize>,
    /// The border's columns over the rows, and the core's solution of each.
    b: Vec<Vec<f64>>,
    w: Vec<Vec<f64>>,
    /// The border's own system, factored.
    s: Lu,
}

impl Bordered {
    /// `None` without hubs, or where it cannot be factored so.
    pub fn new(j: &[SparseVec], n: usize, mu: &dyn Fn(usize) -> f64) -> Option<Bordered> {
        let m = j.len();
        let mut jt = transposed(j, n);
        let mut hubs: Vec<usize> = (0..n).filter(|&c| jt[c].len() > HUB).collect();
        if hubs.is_empty() {
            return None;
        }
        hubs.sort_by_key(|&c| std::cmp::Reverse(jt[c].len()));
        hubs.truncate(HUBS);
        let columns: Vec<SparseVec> = hubs.iter().map(|&c| std::mem::take(&mut jt[c])).collect();
        let whole: Vec<f64> = j
            .iter()
            .map(|r| r.iter().map(|e| e.1 * e.1).sum())
            .collect();
        let most = 2 * hubs.len() + 8;
        let mut late: Vec<usize> = vec![];
        let core = SparseCholesky::of(&jt, m, mu, &mut |r, d| {
            let small = d <= 1e-9 * whole[r] && late.len() < most;
            if small {
                late.push(r);
            }
            small
        })?;
        // the border's columns, over every row
        let mut b: Vec<Vec<f64>> = columns
            .iter()
            .map(|c| {
                let mut v = vec![0.0; m];
                for &(r, x) in c {
                    v[r as usize] += x;
                }
                v
            })
            .collect();
        for &r in &late {
            let mut v = vec![0.0; m];
            for &(c, x) in &j[r] {
                for &(q, y) in &jt[c as usize] {
                    v[q as usize] += x * y;
                }
            }
            v[r] += mu(r);
            b.push(v);
        }
        // its own block: a hub's -1, and the late rows' entries
        let (h, k) = (hubs.len(), b.len());
        let mut s = vec![vec![0.0; k]; k];
        for (i, row) in s.iter_mut().enumerate() {
            for (q, x) in row.iter_mut().enumerate() {
                *x = match (i < h, q < h) {
                    (true, true) => -f64::from(u8::from(i == q)),
                    (true, false) => b[i][late[q - h]],
                    (false, _) => b[q][late[i - h]],
                };
            }
        }
        for v in &mut b {
            for &r in &late {
                v[r] = 0.0;
            }
        }
        let w: Vec<Vec<f64>> = b.iter().map(|v| core.solve(v)).collect();
        for (row, v) in s.iter_mut().zip(&b) {
            for (x, w) in row.iter_mut().zip(&w) {
                *x -= v.iter().zip(w).map(|(a, b)| a * b).sum::<f64>();
            }
        }
        Some(Bordered {
            core,
            late,
            b,
            w,
            s: Lu::new(s)?,
        })
    }

    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        let h = self.b.len() - self.late.len();
        let mut inner = b.to_vec();
        for &r in &self.late {
            inner[r] = 0.0;
        }
        let mut y = self.core.solve(&inner);
        let rhs: Vec<f64> = self
            .b
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let own = if i < h { 0.0 } else { b[self.late[i - h]] };
                own - v.iter().zip(&y).map(|(a, b)| a * b).sum::<f64>()
            })
            .collect();
        let z = self.s.solve(rhs);
        for (w, z) in self.w.iter().zip(&z) {
            for (y, w) in y.iter_mut().zip(w) {
                *y -= w * z;
            }
        }
        for (&r, z) in self.late.iter().zip(&z[h..]) {
            y[r] = *z;
        }
        y
    }
}

/// A small dense matrix factored by elimination with row pivoting.
struct Lu {
    a: Vec<Vec<f64>>,
    swaps: Vec<usize>,
}

impl Lu {
    fn new(mut a: Vec<Vec<f64>>) -> Option<Lu> {
        let n = a.len();
        let mut swaps = Vec::with_capacity(n);
        for i in 0..n {
            let pivot = (i..n).max_by(|&x, &y| a[x][i].abs().total_cmp(&a[y][i].abs()))?;
            a.swap(i, pivot);
            swaps.push(pivot);
            let d = a[i][i];
            if d == 0.0 || !d.is_finite() {
                return None;
            }
            let (above, below) = a.split_at_mut(i + 1);
            for row in below {
                let f = row[i] / d;
                row[i] = f;
                for (x, y) in row[i + 1..].iter_mut().zip(&above[i][i + 1..]) {
                    *x -= f * y;
                }
            }
        }
        Some(Lu { a, swaps })
    }

    fn solve(&self, mut b: Vec<f64>) -> Vec<f64> {
        for (i, &p) in self.swaps.iter().enumerate() {
            b.swap(i, p);
        }
        for i in 0..b.len() {
            b[i] -= (0..i).map(|k| self.a[i][k] * b[k]).sum::<f64>();
        }
        for i in (0..b.len()).rev() {
            let s: f64 = (i + 1..b.len()).map(|k| self.a[i][k] * b[k]).sum();
            b[i] = (b[i] - s) / self.a[i][i];
        }
        b
    }
}

/// `NONE` of [`Places`].
const NOWHERE: u32 = u32::MAX;

thread_local! {
    /// [`Places`]' arrays, each all `NOWHERE`.
    static SPARE: std::cell::RefCell<Vec<Vec<u32>>> = const { std::cell::RefCell::new(vec![]) };
}

/// Per parameter of the whole sketch, its unknown in one component,
/// `u32::MAX` for the rest. The array is as long as the sketch and is used
/// again by the next component, cleared where this one wrote: made anew for
/// each, a thousand rectangles took the square of that.
pub(crate) struct Places {
    of: Vec<u32>,
    set: Vec<usize>,
}

impl Places {
    pub fn new(len: usize) -> Places {
        let mut of = SPARE.with(|s| s.borrow_mut().pop()).unwrap_or_default();
        of.resize(len, NOWHERE);
        Places { of, set: vec![] }
    }

    pub fn put(&mut self, param: usize, unknown: u32) {
        self.of[param] = unknown;
        self.set.push(param);
    }
}

impl Drop for Places {
    fn drop(&mut self) {
        for &p in &self.set {
            self.of[p] = NOWHERE;
        }
        let of = std::mem::take(&mut self.of);
        // (a thread that is ending has none to keep)
        let _ = SPARE.try_with(|s| s.borrow_mut().push(of));
    }
}

impl Clone for Places {
    fn clone(&self) -> Places {
        let mut out = Places::new(self.of.len());
        for &p in &self.set {
            out.put(p, self.of[p]);
        }
        out
    }
}

impl std::ops::Deref for Places {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        &self.of
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_order_finds_the_later_of_a_dependent_pair_and_what_it_is_made_of() {
        // rows: e0, e1, e0 + 2 e1, e2
        let rows: Vec<SparseVec> = vec![
            vec![(0, 1.0)],
            vec![(1, 1.0)],
            vec![(0, 1.0), (1, 2.0)],
            vec![(2, 3.0)],
        ];
        let refs: Vec<&[(u32, f64)]> = rows.iter().map(|r| r.as_slice()).collect();
        let q = InOrder::new(&refs, 4, 1e-10);
        assert_eq!(q.rank(), 3);
        assert_eq!(q.place, vec![Some(0), Some(1), None, Some(2)]);
        let c = q.combination(2).unwrap();
        assert!(
            (c[0] - 1.0).abs() < 1e-12 && (c[1] - 2.0).abs() < 1e-12,
            "{c:?}"
        );
        // e3 is outside the span, e0 inside
        let mut f = vec![0.0; 4];
        f[3] = 1.0;
        assert!((q.outside(&f) - 1.0).abs() < 1e-12);
        f[3] = 0.0;
        f[0] = 1.0;
        assert!(q.outside(&f) < 1e-12);
        // minimum norm: x0 + x1 = 2 alone gives (1, 1)
        let rows: Vec<SparseVec> = vec![vec![(0, 1.0), (1, 1.0)]];
        let refs: Vec<&[(u32, f64)]> = rows.iter().map(|r| r.as_slice()).collect();
        let q = InOrder::new(&refs, 2, 1e-10);
        let x = q.min_norm(&[2.0]);
        assert!(
            (x[0] - 1.0).abs() < 1e-12 && (x[1] - 1.0).abs() < 1e-12,
            "{x:?}"
        );
    }

    #[test]
    fn givens_spans_a_dependent_row_and_solves() {
        let mut g = Givens::new(3);
        assert_eq!(g.put(vec![(0, 1.0), (1, 1.0)], 1e-12, 1e-14), Put::New(0));
        assert_eq!(g.put(vec![(1, 2.0), (2, 1.0)], 1e-12, 1e-14), Put::New(1));
        let Put::Spanned(_) = g.put(vec![(0, 1.0), (1, 3.0), (2, 1.0)], 1e-12, 1e-14) else {
            panic!("the sum of the two is spanned")
        };
        assert_eq!(g.rank(), 2);
        // a null vector: R x = 0 with x2 free
        let mut x = vec![0.0, 0.0, 1.0];
        g.null(&mut x);
        // x0 + x1 = 0, 2 x1 + x2 = 0
        assert!(
            (x[0] + x[1]).abs() < 1e-12 && (2.0 * x[1] + x[2]).abs() < 1e-12,
            "{x:?}"
        );
    }

    #[test]
    fn cholesky_solves_a_small_system() {
        let a = vec![4.0, 2.0, 2.0, 3.0];
        let x = cholesky_solve(a, 2, vec![2.0, 1.0]).unwrap();
        assert!((4.0 * x[0] + 2.0 * x[1] - 2.0).abs() < 1e-12);
        assert!((2.0 * x[0] + 3.0 * x[1] - 1.0).abs() < 1e-12);
    }

    /// The sparse factor solves what the dense one does: rows of a loop
    /// (each a pair of neighbours, the last back to the first) and a few
    /// dense ones, damped and not.
    #[test]
    fn sparse_cholesky_solves_as_dense_does() {
        let n = 40;
        let mut rows: Vec<SparseVec> = (0..n)
            .map(|i| {
                let mut r = vec![
                    (i as u32, 1.0 + i as f64 * 0.1),
                    (((i + 1) % n) as u32, -0.7),
                ];
                r.sort_by_key(|e| e.0);
                r
            })
            .collect();
        // and one across them, with an unknown of its own (so the rows
        // stay independent: J Jᵀ positive definite undamped)
        let mut across: SparseVec = (0..n as u32).step_by(3).map(|c| (c, 0.3)).collect();
        across.push((n as u32, 1.0));
        rows.push(across);
        let m = rows.len();
        for mu in [0.0, 1e-3] {
            let fac = SparseCholesky::new(&rows, n + 1, &|_| mu).expect("positive definite");
            let b: Vec<f64> = (0..m).map(|i| (i as f64 * 0.37).sin()).collect();
            let x = fac.solve(&b);
            // (J Jᵀ + mu I) x = b
            for (p, rp) in rows.iter().enumerate() {
                let mut s = mu * x[p];
                for (q, rq) in rows.iter().enumerate() {
                    let dot: f64 = rp
                        .iter()
                        .filter_map(|&(c, v)| rq.iter().find(|e| e.0 == c).map(|e| v * e.1))
                        .sum();
                    s += dot * x[q];
                }
                assert!((s - b[p]).abs() < 1e-9, "row {p}: {s} for {}", b[p]);
            }
        }
    }

    #[test]
    fn min_degree_orders_a_chain_from_its_ends() {
        let rows: Vec<SparseVec> = (0..5).map(|i| vec![(i, 1.0), (i + 1, 1.0)]).collect();
        let order = min_degree(&rows, 6);
        assert_eq!(order.len(), 6);
        let mut seen = order.clone();
        seen.sort();
        assert_eq!(seen, (0..6).collect::<Vec<_>>());
    }

    /// A line many others are held to, and rows that read it alone: the same
    /// answer as the dense factor's, with no more in the border than hubs.
    #[test]
    fn hubs_come_back_through_the_border() {
        let n = 204u32;
        let mut rows: Vec<SparseVec> = (0..200u32)
            .map(|i| {
                vec![
                    (i % 4, 1.0 + f64::from(i) * 0.01),
                    (4 + i, 0.5),
                    (4 + (i + 1) % 200, f64::from(i % 3) * 0.2),
                ]
            })
            .collect();
        rows.push(vec![(0, 1.0), (1, 2.0)]);
        rows.push(vec![(2, 1.0)]);
        let b: Vec<f64> = (0..rows.len()).map(|i| (i as f64 * 0.7).sin()).collect();
        let border = Bordered::new(&rows, n as usize, &|_| 1e-12).expect("it has hubs");
        assert_eq!(border.late.len(), 2, "{:?}", border.late);
        let m = rows.len();
        let mut a = vec![0.0; m * m];
        for p in 0..m {
            for q in 0..m {
                for &(c, x) in &rows[p] {
                    for &(d, y) in &rows[q] {
                        if c == d {
                            a[p * m + q] += x * y;
                        }
                    }
                }
            }
            a[p * m + p] += 1e-12;
        }
        let want = cholesky_solve(a, m, b.clone()).expect("positive definite");
        for (x, y) in border.solve(&b).iter().zip(&want) {
            assert!((x - y).abs() < 1e-8 * (1.0 + y.abs()), "{x} {y}");
        }
    }
}
