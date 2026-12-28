//! What a sketch's rows say before it is solved, component by component:
//! the rank, the degrees of freedom, the rows that depend on others (in
//! the order of blame), what each is a combination of, and which points
//! and edges can still move. FreeCAD's `GCS::System::diagnose` reads the
//! same from a dense full-pivoting QR of the whole sketch on every solve
//! (GCS.cpp 4789-5720); here each decoupled component is factorised alone,
//! densely when small and sparsely when large, and a component whose rows
//! and parameters have not changed keeps its diagnosis (`session`).
//!
//! **The order of blame.** Rows are taken in a fixed order and a row the
//! earlier ones already span is the dependent one: the engine's own rows
//! first (never blamed), then each relation's rows, relations of more rows
//! first and older first among alike, then what a Fix holds (dropped
//! silently where the rest already holds it). So of a redundant set the
//! row blamed is of the relation with the fewest rows, the newest of
//! those: what FreeCAD's popularity contest picks for a lone group
//! (GCS.cpp 5547-5585), without its dependence on pivot magnitudes.
//!
//! **Tolerances** are relative: a row is dependent when the part of it
//! outside the earlier rows' span is under `DEPENDENT` of its length
//! (FreeCAD's pivot threshold is an absolute 1e-13, which a sketch drawn
//! in metres or in microns reads differently).

use crate::build::{Role, System};
use crate::eqs;
use crate::linalg::{Givens, InOrder, Put, SparseVec, min_degree, norm};
use crate::num::Slots;

/// A row's part outside the earlier rows' span, over its length, below
/// which it is dependent.
pub(crate) const DEPENDENT: f64 = 1e-10;
/// A component of at most this many unknowns is factorised densely.
pub(crate) const DENSE: usize = 200;
/// A direction's part outside the rows' span, over its length, above which
/// it is free.
const FREE: f64 = 1e-8;

/// A component: unknowns (parameters) and the rows over them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Component {
    /// Parameters, increasing.
    pub params: Vec<usize>,
    /// Rows (indices into `System::rows`), in the order of blame.
    pub rows: Vec<usize>,
}

/// One component's diagnosis, its rows and parameters by their places in
/// the component's lists (so it stands while the sketch round it is
/// renumbered).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Diagnosis {
    pub unknowns: usize,
    pub rank: usize,
    /// Rows found dependent that are blamed (a relation's), each with the
    /// rows it is a combination of (itself last).
    pub dependent: Vec<(usize, Vec<usize>)>,
    /// Rows found dependent that are dropped without blame: the engine's
    /// own, and what a Fix holds that the other relations decide (a Fix
    /// holds only the freedom they leave, as FreeCAD's Block does).
    pub dropped: Vec<usize>,
    /// Parameters that can move.
    pub free: Vec<usize>,
    /// For each functional asked about ([`diagnose`]'s `functionals`),
    /// whether it can change.
    pub moves: Vec<bool>,
}

/// The unknowns each row reads, as parameters: the gradient's pattern,
/// widened to a whole B-spline where a parameter on it moves along it.
pub(crate) fn row_params(sys: &System, row: usize) -> Vec<usize> {
    struct Probe<'a> {
        values: &'a [f64],
        read: Vec<usize>,
    }
    impl crate::geom::Read<f64> for Probe<'_> {
        fn get(&mut self, p: usize) -> f64 {
            self.read.push(p);
            self.values[p]
        }
    }
    let mut probe = Probe {
        values: &sys.curves.values,
        read: vec![],
    };
    let eq = &sys.rows[row].eq;
    let _ = eq.residual(&sys.curves, &mut probe);
    let mut read = probe.read;
    let spline_param = match eq {
        eqs::Eq::PointOnSpline { c, .. } | eqs::Eq::SplineFoot { c, .. } => Some(*c),
        // where a cut end lies on its source, which of its poles it reads
        eqs::Eq::OffsetPoint {
            src,
            u: eqs::Scalar::Param(_),
            ..
        } => Some(*src),
        eqs::Eq::Angle {
            c1: crate::geom::CurveRef::Curve(c),
            u1: Some(_),
            ..
        } => Some(*c),
        eqs::Eq::CurvatureOn {
            on: eqs::Bend::Spline(c, _),
            ..
        }
        | eqs::Eq::RateOn {
            on: eqs::Bend::Spline(c, _),
            ..
        } => Some(*c),
        _ => None,
    };
    if let Some(c) = spline_param {
        let curve = &sys.curves.curves[c];
        read.extend(curve.at..curve.at + curve.len);
    }
    if let eqs::Eq::Angle {
        c2: crate::geom::CurveRef::Curve(c),
        u2: Some(_),
        ..
    } = eq
    {
        let curve = &sys.curves.curves[*c];
        read.extend(curve.at..curve.at + curve.len);
    }
    sys.curves.followed(&mut read);
    read.sort_unstable();
    read.dedup();
    read.retain(|p| !sys.fixed[*p]);
    read
}

/// The decoupled components of `sys`'s unknowns, through the rows (rows
/// in the order of blame within each), and each row's parameters.
pub(crate) fn components(sys: &System) -> (Vec<Component>, Vec<Vec<usize>>) {
    components_tied(sys, false)
}

/// [`components`], with each curve's unknowns in one component besides
/// when `curves` (relating keeps each curve's shape, which ties them).
pub(crate) fn components_tied(sys: &System, curves: bool) -> (Vec<Component>, Vec<Vec<usize>>) {
    let n = sys.curves.values.len();
    let mut root: Vec<usize> = (0..n).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    let reads: Vec<Vec<usize>> = (0..sys.rows.len()).map(|r| row_params(sys, r)).collect();
    let tied: Vec<Vec<usize>> = if curves {
        sys.curves
            .curves
            .iter()
            .map(|c| (c.at..c.at + c.len).filter(|&p| !sys.fixed[p]).collect())
            .collect()
    } else {
        vec![]
    };
    for read in reads.iter().chain(&tied) {
        for w in read.windows(2) {
            let (a, b) = (find(&mut root, w[0]), find(&mut root, w[1]));
            if a != b {
                root[a.max(b)] = a.min(b);
            }
        }
    }
    let mut index: Vec<usize> = vec![usize::MAX; n];
    let mut comps: Vec<Component> = vec![];
    for p in 0..n {
        if sys.fixed[p] {
            continue;
        }
        let r = find(&mut root, p);
        if index[r] == usize::MAX {
            index[r] = comps.len();
            comps.push(Component::default());
        }
        comps[index[r]].params.push(p);
    }
    let order = blame_order(sys);
    for r in order {
        if let Some(&p) = reads[r].first() {
            let c = index[find(&mut root, p)];
            comps[c].rows.push(r);
        }
    }
    (comps, reads)
}

/// Every row, in the order of blame.
pub(crate) fn blame_order(sys: &System) -> Vec<usize> {
    let rels = sys.rows.iter().map(|r| r.rel + 1).max().unwrap_or(0);
    let mut count = vec![0usize; rels];
    for r in &sys.rows {
        count[r.rel] += 1;
    }
    let mut keyed: Vec<((u8, usize, usize), usize)> = sys
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let key = match r.role {
                Role::Internal => (0u8, 0usize, r.rel),
                Role::User => (1, usize::MAX - count[r.rel], r.rel),
                Role::Hold => (2, 0, r.rel),
            };
            (key, i)
        })
        .collect();
    keyed.sort_unstable();
    keyed.into_iter().map(|(_, i)| i).collect()
}

/// The gradient of `rows` over a component's parameters (by their place
/// in `params`), at the system's values.
pub(crate) fn gradients(sys: &System, params: &[usize], rows: &[usize]) -> Vec<SparseVec> {
    let mut unknown_of = crate::linalg::Places::new(sys.curves.values.len());
    for (k, &p) in params.iter().enumerate() {
        unknown_of.put(p, k as u32);
    }
    let mut slots = Slots::default();
    let mut out = vec![];
    rows.iter()
        .map(|&r| {
            eqs::gradient(
                &sys.rows[r].eq,
                &sys.curves,
                &unknown_of,
                &mut slots,
                &mut out,
            );
            out.clone()
        })
        .collect()
}

/// Diagnoses one component. `functionals` are directions over its
/// parameters (by place) asked whether they can change (a point of a
/// curve, an edge's parameter).
pub(crate) fn diagnose(sys: &System, comp: &Component, functionals: &[SparseVec]) -> Diagnosis {
    let n = comp.params.len();
    let grads = gradients(sys, &comp.params, &comp.rows);
    let mut d = Diagnosis {
        unknowns: n,
        ..Default::default()
    };
    if n <= DENSE {
        let refs: Vec<&[(u32, f64)]> = grads.iter().map(|g| g.as_slice()).collect();
        let qr = InOrder::new(&refs, n, DEPENDENT);
        d.rank = qr.rank();
        // which accepted column each accepted place is
        let accepted: Vec<usize> = qr
            .place
            .iter()
            .enumerate()
            .filter_map(|(j, p)| p.map(|_| j))
            .collect();
        for (j, p) in qr.place.iter().enumerate() {
            if p.is_some() {
                continue;
            }
            let row = comp.rows[j];
            if sys.rows[row].role != Role::User {
                d.dropped.push(j);
                continue;
            }
            let c = qr.combination(j).unwrap_or_default();
            let len = norm(&grads[j]).max(1e-300);
            let mut group: Vec<usize> = c
                .iter()
                .enumerate()
                .filter(|(i, ci)| ci.abs() * norm(&grads[accepted[*i]]) > 1e-9 * len)
                .map(|(i, _)| accepted[i])
                .collect();
            group.push(j);
            d.dependent.push((j, group));
        }
        if d.rank == n {
            // fully defined: nothing moves
            d.moves = vec![false; functionals.len()];
            return d;
        }
        let mut dense = vec![0.0; n];
        for (k, _) in comp.params.iter().enumerate() {
            dense.iter_mut().for_each(|x| *x = 0.0);
            dense[k] = 1.0;
            if qr.outside(&dense) > FREE {
                d.free.push(k);
            }
        }
        for f in functionals {
            dense.iter_mut().for_each(|x| *x = 0.0);
            for &(i, v) in f {
                dense[i as usize] += v;
            }
            d.moves.push(qr.outside(&dense) > FREE);
        }
        return d;
    }
    // large: rows by Givens in the order of blame, the parameters in a
    // fill-reducing order
    let order = min_degree(&grads, n);
    let mut pos = vec![0u32; n];
    for (i, &c) in order.iter().enumerate() {
        pos[c] = i as u32;
    }
    let permute = |g: &SparseVec| -> SparseVec {
        let mut h: SparseVec = g.iter().map(|&(c, v)| (pos[c as usize], v)).collect();
        h.sort_unstable_by_key(|x| x.0);
        h
    };
    let mut r = Givens::new(n);
    let mut accepted: Vec<usize> = vec![];
    for (j, g) in grads.iter().enumerate() {
        let row = comp.rows[j];
        match r.put(permute(g), 1e-7, 1e-9) {
            Put::New(_) => accepted.push(j),
            Put::Spanned(rem) => {
                // a remnant below rounding is dependent; one in between is
                // settled exactly on the rows round it
                let dependent = rem <= 1e-12 || local_dependent(&grads, &accepted, j, n);
                if !dependent {
                    // independent after all: kept, the same as accepted
                    let _ = r.put(permute(g), 0.0, 0.0);
                    accepted.push(j);
                    continue;
                }
                if sys.rows[row].role != Role::User {
                    d.dropped.push(j);
                    continue;
                }
                let mut group = local_group(&grads, &accepted, j, n);
                group.push(j);
                d.dependent.push((j, group));
            }
        }
    }
    d.rank = r.rank();
    if d.rank == n {
        d.moves = vec![false; functionals.len()];
        return d;
    }
    // null vectors: the free positions random, the pivots solved
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    };
    let samples: Vec<Vec<f64>> = (0..3)
        .map(|_| {
            let mut x = vec![0.0; n];
            for (j, row) in r.rows.iter().enumerate() {
                if row.is_none() {
                    x[j] = random();
                }
            }
            r.null(&mut x);
            x
        })
        .collect();
    let scale: Vec<f64> = samples
        .iter()
        .map(|x| x.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-300))
        .collect();
    let moves = |f: &[(u32, f64)]| -> bool {
        let len = norm(f);
        if len == 0.0 {
            return false;
        }
        samples.iter().zip(&scale).any(|(x, s)| {
            let v: f64 = f
                .iter()
                .map(|&(i, c)| c * x[pos[i as usize] as usize])
                .sum();
            v.abs() > 1e-10 * len * s
        })
    };
    for k in 0..n {
        if moves(&[(k as u32, 1.0)]) {
            d.free.push(k);
        }
    }
    for f in functionals {
        d.moves.push(moves(f));
    }
    d
}

/// The earlier accepted rows round row `j`: those reached from its
/// unknowns through shared unknowns, up to a bound.
fn neighbourhood(grads: &[SparseVec], accepted: &[usize], j: usize, n: usize) -> Vec<usize> {
    let mut by_unknown: Vec<Vec<usize>> = vec![vec![]; n];
    for &i in accepted {
        for &(c, _) in &grads[i] {
            by_unknown[c as usize].push(i);
        }
    }
    let mut seen_row = vec![false; grads.len()];
    let mut seen_unknown = vec![false; n];
    let mut queue: std::collections::VecDeque<usize> =
        grads[j].iter().map(|&(c, _)| c as usize).collect();
    for &u in &queue {
        seen_unknown[u] = true;
    }
    let mut rows = vec![];
    while let Some(u) = queue.pop_front() {
        for &i in &by_unknown[u] {
            if seen_row[i] {
                continue;
            }
            seen_row[i] = true;
            rows.push(i);
            if rows.len() > 4 * DENSE {
                rows.sort_unstable();
                return rows;
            }
            for &(c, _) in &grads[i] {
                if !seen_unknown[c as usize] {
                    seen_unknown[c as usize] = true;
                    queue.push_back(c as usize);
                }
            }
        }
    }
    rows.sort_unstable();
    rows
}

/// Row `j`'s distance from the rows round it, exactly (a dense QR of
/// them), over its length.
fn local_qr(grads: &[SparseVec], accepted: &[usize], j: usize, n: usize) -> (InOrder, Vec<usize>) {
    let near = neighbourhood(grads, accepted, j, n);
    // their unknowns, compacted
    let mut unknowns: Vec<u32> = near
        .iter()
        .chain([&j])
        .flat_map(|&i| grads[i].iter().map(|x| x.0))
        .collect();
    unknowns.sort_unstable();
    unknowns.dedup();
    let local = |g: &SparseVec| -> SparseVec {
        g.iter()
            .map(|&(c, v)| (unknowns.binary_search(&c).unwrap_or(0) as u32, v))
            .collect()
    };
    let cols: Vec<SparseVec> = near.iter().chain([&j]).map(|&i| local(&grads[i])).collect();
    let refs: Vec<&[(u32, f64)]> = cols.iter().map(|c| c.as_slice()).collect();
    (InOrder::new(&refs, unknowns.len(), DEPENDENT), near)
}

fn local_dependent(grads: &[SparseVec], accepted: &[usize], j: usize, n: usize) -> bool {
    let (qr, near) = local_qr(grads, accepted, j, n);
    qr.place[near.len()].is_none()
}

/// The earlier rows dependent row `j` is a combination of.
fn local_group(grads: &[SparseVec], accepted: &[usize], j: usize, n: usize) -> Vec<usize> {
    let (qr, near) = local_qr(grads, accepted, j, n);
    let Some(c) = qr.combination(near.len()) else {
        return vec![];
    };
    let acc: Vec<usize> = qr
        .place
        .iter()
        .enumerate()
        .filter_map(|(k, p)| p.map(|_| k))
        .collect();
    let len = norm(&grads[j]).max(1e-300);
    c.iter()
        .enumerate()
        .filter(|(i, ci)| ci.abs() * norm(&grads[near[acc[*i]]]) > 1e-9 * len)
        .map(|(i, _)| near[acc[i]])
        .collect()
}
