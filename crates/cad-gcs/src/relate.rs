//! Relating: a relation the user adds between what they picked. What was
//! picked first stays put; the rest turns or slides, every curve keeping
//! its shape (a line its length, a circle its radius, an arc its radius
//! and its sweep, an ellipse its axes, a B-spline its control polygon)
//! where it can, and grows or shrinks only where no such move meets the
//! relation (Equal between two lengths). Where what was picked first
//! cannot stay (what it is related to is fixed or dimensioned), the next
//! pick stays instead, then none.
//!
//! **An end moves alone.** A pick that is a curve's end (a line's, an
//! arc's, an elliptical arc's or an open B-spline's start or end) moves
//! alone, as dragging it does, and so does every end a coincidence
//! already joins to it: the curve's other end stays where it is. A line
//! stretches and turns about it; an arc keeps its centre and radius where
//! the end reaches what it is related to along its circle (its sweep
//! changes), else they change by the least change; a B-spline moves its
//! end control point alone. So closing a profile moves the end that closes
//! it and nothing joined to its curve's other end. Where moving the end
//! alone cannot meet the relation (a line made tangent where it meets an
//! arc held, its other end off the tangent) or would collapse the curve,
//! the curve moves whole as above. A pick that is not an end (an edge, a
//! centre, a sketch point, a line's middle) moves its curve whole.
//!
//! The plain solve, FreeCAD's included, takes the least change of the
//! parameters from where the sketch is drawn, which moves both curves and
//! meets a large turn partly by changing lengths: Perpendicular on two
//! free lines of 33 and 31 mm, 13.5 degrees apart, left them 23 and 1.3 mm
//! on FreeCAD (its row scaled by the lengths as built, which shrinking
//! lowers; the engine's is the angle).
//!
//! **Stages.** For each component an added relation reaches and leaves
//! unmet, in turn: the curve picked first held, then the next picked, ...,
//! then none; at each, first the picked ends that move alone (an arc
//! keeping its circle, then not), then every curve whole. A stage's rows,
//! in the order of blame: the component's own (relations, the engine's,
//! what a Fix holds), then the hold (each of the held curve's parameters
//! where it is, and the other end of each curve whose end moves alone),
//! then a row per curve's shape, the picks' first (none for a curve whose
//! end moves alone). Diagnosed where the sketch is drawn, a hold the
//! relations decide otherwise and a shape they decide otherwise (an
//! Equal's second length) are dependent: left out of the solve, never
//! contradicted. The rest is solved with minimum-norm steps, the least
//! change of what is left free (a line turned about its middle). A stage
//! counts when every relation is met and its hold is, no curve collapsed.
//! Taken: the first that counts and moves ends alone or keeps every shape;
//! else the one that lets go of fewest shapes, the earliest of those, so
//! what was picked first stays wherever a length changes anyway.
//!
//! **Far apart, or square.** A curve whose whole move is large, or that the
//! relation asks to turn a quarter from exactly where it is drawn, is where a
//! step of the full system goes wrong: the least squares settles part way, or
//! a line's direction has no first-order way round. Where a stage that moves
//! curves whole does not solve, what moves is first placed as one rigid body
//! (its shift and turn the only unknowns, with what the relations solve for
//! that no curve owns, [`rigid_place`]), and the stage solved from there.
//!
//! The session solves the sketch again where relating left it, for the
//! verdict; a component no stage meets is left to that solve as drawn.

use crate::build::{Input, Ref, Role, Row, System, Target};
use crate::diagnose::{self, Component};
use crate::eqs::{self, Eq, Scalar};
use crate::geom::{Kind, Point};
use crate::session::REDUNDANT;
use crate::solve::{self, MET, Outcome, Problem};
use cad_protocol::sketch::{ConstraintKind, PointPos};
use std::collections::HashMap;

/// A shape whose row is off by less than this, relative to what it keeps,
/// is kept.
const KEPT: f64 = 1e-8;

/// A row of relating's own (a hold, a shape), no relation's.
const OWN: usize = usize::MAX;

/// A curve's end: the curve, and whether it is its end (else its start).
type End = (usize, bool);

/// Moves `sys`'s geometry where relating takes each component the
/// relations `added` (places in `input`) reach; `picks` are the
/// references picked, the first first. Whether it moved anything.
pub(crate) fn relate(sys: &mut System, input: &Input, added: &[usize], picks: &[Ref]) -> bool {
    if !sys.malformed.is_empty() {
        return false;
    }
    // a part of an entity picked is the entity, which its base point moves
    let bases: HashMap<usize, usize> = input.carried.iter().map(|c| (c.curve, c.base)).collect();
    let picks: Vec<Ref> = picks
        .iter()
        .map(|r| match r.target {
            Target::Curve(c) if bases.contains_key(&c) => Ref {
                target: Target::Curve(bases[&c]),
                pos: PointPos::Start,
            },
            _ => *r,
        })
        .collect();
    let picks = picks.as_slice();
    // each curve one with itself: its shape holds it so
    let (comps, _) = diagnose::components_tied(sys, true);
    let joined = joins(sys, input, added);
    let mut moved = false;
    for comp in &comps {
        if !comp.rows.iter().any(|&r| added.contains(&sys.rows[r].rel)) {
            continue;
        }
        let met = comp
            .rows
            .iter()
            .all(|&r| eqs::value_of(&sys.rows[r].eq, &sys.curves).abs() <= MET);
        if met {
            continue;
        }
        if let Some(values) = component(sys, comp, picks, &joined, added) {
            for (&p, v) in comp.params.iter().zip(values) {
                sys.curves.values[p] = v;
            }
            sys.curves.carry();
            moved = true;
        }
    }
    moved
}

/// The curves whose parameters a component solves for, in order.
fn curves_of(sys: &System, comp: &Component) -> Vec<usize> {
    let mut out: Vec<usize> = comp
        .params
        .iter()
        .map(|&p| sys.owner[p])
        .filter(|&c| c != usize::MAX)
        .collect();
    out.dedup();
    out
}

/// The end a reference names, where it is an end that can move alone: a
/// line's, an arc's, an elliptical arc's or an open B-spline's start or
/// end (a sketch point's start is the point itself, a circle has none).
fn end_of(sys: &System, r: &Ref) -> Option<End> {
    let Target::Curve(c) = r.target else {
        return None;
    };
    let end = match r.pos {
        PointPos::Start => false,
        PointPos::End => true,
        _ => return None,
    };
    match &sys.curves.curves.get(c)?.kind {
        Kind::Line | Kind::Arc | Kind::EllipticalArc => Some((c, end)),
        Kind::BSpline(s) if !s.periodic => Some((c, end)),
        _ => None,
    }
}

/// Per curve end, the ends coincidences already make one place with it
/// (a chain's joint, through a sketch point too), itself among them, in
/// order: an end that moves alone takes them with it. Not through the
/// relations `added`: what they put an end on is what it moves to, and
/// the ends joined there already stay (a joint of the first pick's, held;
/// holding them again cost a 5,000-line outline 2.5 times the time).
fn joins(sys: &System, input: &Input, added: &[usize]) -> HashMap<End, Vec<End>> {
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    let mut index: HashMap<Ref, usize> = HashMap::new();
    let mut root: Vec<usize> = vec![];
    for (k, rel) in input.relations.iter().enumerate() {
        if !rel.active || rel.kind != ConstraintKind::Coincident || added.contains(&k) {
            continue;
        }
        let Some(second) = rel.second else {
            continue;
        };
        if rel.first.pos == PointPos::None || second.pos == PointPos::None {
            continue;
        }
        let mut id = |r: Ref| {
            *index.entry(r).or_insert_with(|| {
                root.push(root.len());
                root.len() - 1
            })
        };
        let (i, j) = (id(rel.first), id(second));
        let (a, b) = (find(&mut root, i), find(&mut root, j));
        if a != b {
            root[a.max(b)] = a.min(b);
        }
    }
    let mut classes: HashMap<usize, Vec<End>> = HashMap::new();
    for (r, &i) in &index {
        if let Some(e) = end_of(sys, r) {
            classes.entry(find(&mut root, i)).or_default().push(e);
        }
    }
    let mut out: HashMap<End, Vec<End>> = HashMap::new();
    for (_, mut ends) in classes {
        ends.sort_unstable();
        ends.dedup();
        for &e in &ends {
            out.insert(e, ends.clone());
        }
    }
    out
}

/// The ends that move alone at a stage holding `hold`: each end picked of
/// a curve of the component (`curves`) not held, and the ends joined to it
/// there. A curve both of whose ends would move is none of them: it moves
/// whole.
fn moving(
    sys: &System,
    curves: &[usize],
    picks: &[Ref],
    joined: &HashMap<End, Vec<End>>,
    hold: Option<usize>,
) -> Vec<End> {
    let free = |c: usize| Some(c) != hold && curves.contains(&c);
    let mut out: Vec<End> = vec![];
    for e in picks.iter().filter_map(|r| end_of(sys, r)) {
        if !free(e.0) {
            continue;
        }
        let with = joined
            .get(&e)
            .map_or(std::slice::from_ref(&e), |v| v.as_slice());
        for &x in with {
            if free(x.0) && !out.contains(&x) {
                out.push(x);
            }
        }
    }
    let both: Vec<usize> = out
        .iter()
        .filter(|&&(c, end)| out.contains(&(c, !end)))
        .map(|e| e.0)
        .collect();
    out.retain(|e| !both.contains(&e.0));
    out
}

/// One component's stages: the values of its parameters where the one
/// taken leaves them, or `None` where none meets its relations.
fn component(
    sys: &mut System,
    comp: &Component,
    picks: &[Ref],
    joined: &HashMap<End, Vec<End>>,
    added: &[usize],
) -> Option<Vec<f64>> {
    let curves = curves_of(sys, comp);
    // the curves picked, in the order picked (an axis or an external is
    // where it is whatever)
    let mut picked: Vec<usize> = vec![];
    for r in picks {
        if let Target::Curve(c) = r.target
            && curves.contains(&c)
            && !picked.contains(&c)
        {
            picked.push(c);
        }
    }
    let order: Vec<usize> = picked
        .iter()
        .copied()
        .chain(curves.iter().copied().filter(|c| !picked.contains(c)))
        .collect();
    let shapes: Vec<Eq> = order.iter().flat_map(|&c| shape(sys, c)).collect();
    let x0: Vec<f64> = comp.params.iter().map(|&p| sys.curves.values[p]).collect();
    let back = |sys: &mut System| {
        for (&p, v) in comp.params.iter().zip(&x0) {
            sys.curves.values[p] = *v;
        }
        sys.curves.carry();
    };
    let mut best: Option<(usize, Vec<f64>)> = None;
    for hold in picked.iter().map(|&c| Some(c)).chain([None]) {
        let holds = held(sys, hold);
        // the picked ends move alone where that meets the relations: an arc keeping its circle,
        // then not; whatever other shapes the relations then change (an
        // Equal's other length grows with the line stretched)
        let ends = moving(sys, &curves, picks, joined, hold);
        if !ends.is_empty() {
            let alone: Vec<Eq> = order
                .iter()
                .filter(|&&c| !ends.iter().any(|e| e.0 == c))
                .flat_map(|&c| shape(sys, c))
                .collect();
            let round = ends.iter().any(|&(c, _)| {
                matches!(sys.curves.curves[c].kind, Kind::Arc | Kind::EllipticalArc)
            });
            for circle in [true, false] {
                if circle && !round {
                    continue;
                }
                let mut rows = holds.clone();
                for &(c, end) in &ends {
                    rows.extend(end_holds(sys, c, end, circle));
                }
                let got = stage(sys, comp, &rows, &alone);
                let fair = got.is_some() && kept_size(sys, &ends, &x0, comp);
                back(sys);
                if let Some((_, values)) = got.filter(|_| fair) {
                    return Some(values);
                }
            }
        }
        let mut got = stage(sys, comp, &holds, &shapes);
        back(sys);
        if got.is_none() && rigid_place(sys, comp, hold, added) {
            got = stage(sys, comp, &holds, &shapes);
            back(sys);
        }
        let Some((broken, values)) = got else {
            continue;
        };
        if broken == 0 {
            return Some(values);
        }
        if best.as_ref().is_none_or(|(b, _)| broken < *b) {
            best = Some((broken, values));
        }
    }
    if best.is_some() {
        return best.map(|(_, v)| v);
    }
    // what no shape lets them meet (a curve's bend asked of one kept whole):
    // the rest placed as one body, then whatever must change of their shapes,
    // the least of it
    for hold in picked.iter().map(|&c| Some(c)).chain([None]) {
        let holds = held(sys, hold);
        if rigid_place(sys, comp, hold, added) {
            let got = stage(sys, comp, &holds, &[]);
            back(sys);
            if let Some((_, values)) = got {
                return Some(values);
            }
        }
    }
    None
}

/// `value` of parameter `p` shifted by `d` and turned by `angle` about
/// `about`, for each of curve `c`'s parameters, into `out`.
fn move_rigid(
    sys: &System,
    c: usize,
    x0: &[f64],
    d: [f64; 2],
    angle: f64,
    about: [f64; 2],
    out: &mut [f64],
) {
    let curve = &sys.curves.curves[c];
    let at = curve.at;
    let (sin, cos) = angle.sin_cos();
    let mut point = |p: usize| {
        let (x, y) = (x0[p] - about[0], x0[p + 1] - about[1]);
        out[p] = about[0] + d[0] + x * cos - y * sin;
        out[p + 1] = about[1] + d[1] + x * sin + y * cos;
    };
    match &curve.kind {
        Kind::Point | Kind::Circle => point(at),
        Kind::Line => {
            point(at);
            point(at + 2);
        }
        Kind::Arc => {
            point(at);
            out[at + 3] = x0[at + 3] + angle;
            out[at + 4] = x0[at + 4] + angle;
        }
        // by its centre and a focus; its angles are its own
        Kind::Ellipse | Kind::EllipticalArc => {
            point(at);
            point(at + 2);
        }
        Kind::BSpline(s) => {
            for i in 0..s.poles {
                point(at + 2 * i);
            }
        }
    }
}

/// Solves `a x = b` in place by elimination with pivoting; `None` if singular.
pub(crate) fn solve_dense(a: &mut [Vec<f64>], b: &mut [f64]) -> Option<Vec<f64>> {
    let n = b.len();
    for i in 0..n {
        let pivot = (i..n).max_by(|&x, &y| a[x][i].abs().total_cmp(&a[y][i].abs()))?;
        if a[pivot][i].abs() < 1e-14 {
            return None;
        }
        a.swap(i, pivot);
        b.swap(i, pivot);
        for r in i + 1..n {
            let f = a[r][i] / a[i][i];
            if f != 0.0 {
                // row r less f times the pivot's row i (r is past i)
                let (above, below) = a.split_at_mut(r);
                for (x, y) in below[0][i..n].iter_mut().zip(&above[i][i..n]) {
                    *x -= f * y;
                }
                b[r] -= f * b[i];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let sum: f64 = (i + 1..n).map(|k| a[i][k] * x[k]).sum();
        x[i] = (b[i] - sum) / a[i][i];
    }
    Some(x)
}

/// Places what moves of a component as one rigid body so its relations are
/// met: the unknowns its shift and turn, and what the relations solve for
/// that no curve owns (a point's parameter on a B-spline, a place two curves
/// touch), by Levenberg-Marquardt over those few alone. What moves is every
/// curve but the one held and what the sketch's other relations already tie
/// to it or to what cannot move (a curve's own control points, a joint). Whether
/// it met them; the values are left there if so, and as they were if not.
fn rigid_place(sys: &mut System, comp: &Component, hold: Option<usize>, added: &[usize]) -> bool {
    let curves = curves_of(sys, comp);
    // the curves in groups, by the rows that were there before this relation
    let mut group: Vec<usize> = (0..curves.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let place = |c: usize| curves.iter().position(|x| *x == c);
    let mut pinned: Vec<usize> = vec![];
    for &r in &comp.rows {
        if added.contains(&sys.rows[r].rel) {
            continue;
        }
        let read = crate::diagnose::row_params(sys, r);
        let mut first = None;
        for &p in &read {
            let owner = sys.owner[p];
            if owner == usize::MAX {
                continue;
            }
            let Some(k) = place(owner) else {
                continue;
            };
            let a = root(&mut group, k);
            match first {
                None => first = Some(a),
                Some(b) => group[a] = root(&mut group, b),
            }
        }
        if read.iter().any(|&p| sys.fixed[p]) {
            pinned.extend(first);
        }
    }
    let pinned: Vec<usize> = pinned.iter().map(|&k| root(&mut group, k)).collect();
    let held_group = hold.and_then(place).map(|k| root(&mut group, k));
    let movers: Vec<usize> = (0..curves.len())
        .filter(|&k| {
            let a = root(&mut group, k);
            Some(a) != held_group && !pinned.contains(&a)
        })
        .map(|k| curves[k])
        .collect();
    if movers.is_empty() {
        return false;
    }
    let free: Vec<usize> = comp
        .params
        .iter()
        .copied()
        .filter(|&p| sys.owner[p] == usize::MAX && !sys.fixed[p])
        .collect();
    let x0 = sys.curves.values.clone();
    // about the middle of what moves: a turn then moves it least
    let mut about = [0.0, 0.0];
    let mut count = 0.0;
    for &c in &movers {
        for p in curve_places(sys, c) {
            let q = eqs::place(&sys.curves, p);
            about[0] += q[0];
            about[1] += q[1];
            count += 1.0;
        }
    }
    if count > 0.0 {
        about = [about[0] / count, about[1] / count];
    }
    let n = 3 + free.len();
    let set = |sys: &mut System, y: &[f64]| {
        let mut out = x0.clone();
        for &c in &movers {
            move_rigid(sys, c, &x0, [y[0], y[1]], y[2], about, &mut out);
        }
        for (k, &p) in free.iter().enumerate() {
            out[p] = y[3 + k];
        }
        sys.curves.values = out;
        sys.curves.carry();
    };
    // what a body's move can meet: not a bend it keeps as it is, which the
    // stage then solves from where the two touch
    let rows: Vec<usize> = comp
        .rows
        .iter()
        .copied()
        .filter(|&r| {
            !matches!(
                sys.rows[r].eq,
                Eq::EqualCurvature { .. }
                    | Eq::CurvatureOn { .. }
                    | Eq::EqualRate { .. }
                    | Eq::RateOn { .. }
            )
        })
        .collect();
    let residuals = |sys: &mut System, y: &[f64]| -> Vec<f64> {
        set(sys, y);
        rows.iter()
            .map(|&r| eqs::value_of(&sys.rows[r].eq, &sys.curves))
            .collect()
    };
    let cost = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>();
    let mut met = false;
    // from where it is, then a little turned each way: a line asked to turn
    // a quarter from exactly where it is has no first-order way round
    'starts: for turn in [0.0, 0.02, -0.02] {
        let mut y = vec![0.0; n];
        y[2] = turn;
        for (k, &p) in free.iter().enumerate() {
            y[3 + k] = x0[p];
        }
        let mut r = residuals(sys, &y);
        let mut lambda = 1e-3;
        for _ in 0..80 {
            let c0 = cost(&r);
            if c0.sqrt() <= MET * 10.0 {
                met = true;
                break 'starts;
            }
            // the rows' slopes by small steps: a body's move reads everything
            let mut j = vec![vec![0.0; n]; r.len()];
            for k in 0..n {
                let h = if k == 2 { 1e-7 } else { 1e-6 };
                let mut yh = y.clone();
                yh[k] += h;
                let rh = residuals(sys, &yh);
                for (row, (a, b)) in j.iter_mut().zip(rh.iter().zip(&r)) {
                    row[k] = (a - b) / h;
                }
            }
            let mut ata = vec![vec![0.0; n]; n];
            let mut atr = vec![0.0; n];
            for (row, v) in j.iter().zip(&r) {
                for a in 0..n {
                    atr[a] += row[a] * v;
                    for b in 0..n {
                        ata[a][b] += row[a] * row[b];
                    }
                }
            }
            let mut stepped = false;
            for _ in 0..12 {
                let mut m = ata.clone();
                for (i, line) in m.iter_mut().enumerate() {
                    line[i] += lambda * (1.0 + ata[i][i]);
                }
                let mut b: Vec<f64> = atr.iter().map(|v| -v).collect();
                let Some(d) = solve_dense(&mut m, &mut b) else {
                    lambda *= 10.0;
                    continue;
                };
                let next: Vec<f64> = y.iter().zip(&d).map(|(a, b)| a + b).collect();
                let rn = residuals(sys, &next);
                if rn.iter().all(|v| v.is_finite()) && cost(&rn) < c0 {
                    y = next;
                    r = rn;
                    lambda = (lambda * 0.3).max(1e-12);
                    stepped = true;
                    break;
                }
                lambda *= 10.0;
            }
            if !stepped {
                break;
            }
        }
    }
    if !met {
        sys.curves.values = x0;
    }
    met
}

/// The points a curve is drawn by, for where its middle is.
fn curve_places(sys: &System, c: usize) -> Vec<Point> {
    let curve = &sys.curves.curves[c];
    let at = curve.at;
    match &curve.kind {
        Kind::Point | Kind::Circle | Kind::Arc | Kind::Ellipse | Kind::EllipticalArc => {
            vec![Point::Params(at)]
        }
        Kind::Line => vec![Point::Params(at), Point::Params(at + 2)],
        Kind::BSpline(s) => (0..s.poles).map(|i| Point::Params(at + 2 * i)).collect(),
    }
}

/// How far apart a curve's size may go by an end moving alone before it is
/// no longer that curve with an end moved: past it the curve moves whole.
const STRETCH: f64 = 4.0;

/// The size of a curve that is more than where its ends are (an arc, a piece
/// of an ellipse, a B-spline's control polygon), as `read` has its parameters.
/// A line is what its ends make it, however long.
fn bent_size(sys: &System, c: usize, read: &dyn Fn(usize) -> f64) -> Option<f64> {
    let curve = &sys.curves.curves[c];
    let at = curve.at;
    match &curve.kind {
        Kind::Arc => Some(read(at + 2).abs() * (read(at + 4) - read(at + 3)).abs()),
        Kind::EllipticalArc => Some(read(at + 4).abs() * (read(at + 6) - read(at + 5)).abs()),
        Kind::BSpline(s) => Some(
            (0..s.poles.saturating_sub(1))
                .map(|i| {
                    let (x, y) = (at + 2 * i, at + 2 * i + 2);
                    (read(y) - read(x)).hypot(read(y + 1) - read(x + 1))
                })
                .sum(),
        ),
        _ => None,
    }
}

/// Whether the curves whose ends moved alone are still about their size: a
/// curve bent up to a tenth of itself has met the letter of a relation only.
fn kept_size(sys: &System, ends: &[End], before: &[f64], comp: &Component) -> bool {
    let was = |p: usize| {
        comp.params
            .binary_search(&p)
            .map_or(sys.curves.values[p], |k| before[k])
    };
    let now = |p: usize| sys.curves.values[p];
    ends.iter().all(
        |&(c, _)| match (bent_size(sys, c, &was), bent_size(sys, c, &now)) {
            (Some(x), Some(y)) if x > 1e-9 => y > x / STRETCH && y < x * STRETCH,
            _ => true,
        },
    )
}

/// What holds a curve held: each of its parameters where it is.
fn held(sys: &System, hold: Option<usize>) -> Vec<Eq> {
    let Some(c) = hold else {
        return vec![];
    };
    let curve = &sys.curves.curves[c];
    (curve.at..curve.at + curve.len)
        .filter(|&p| !sys.fixed[p])
        .map(|p| Eq::Hold {
            param: p,
            value: sys.curves.values[p],
        })
        .collect()
}

/// What holds a curve whose end `end` (else its start) moves alone: its
/// other end where it is; with `circle`, an arc's centre and radius too
/// (an elliptical arc's ellipse), so only its sweep changes. A B-spline
/// keeps every control point but that end's, and its weights.
fn end_holds(sys: &System, c: usize, end: bool, circle: bool) -> Vec<Eq> {
    let curve = &sys.curves.curves[c];
    let at = curve.at;
    let v = &sys.curves.values;
    let mut out = vec![];
    let hold = |out: &mut Vec<Eq>, p: usize| {
        if !sys.fixed[p] {
            out.push(Eq::Hold {
                param: p,
                value: v[p],
            });
        }
    };
    // a point the parameters do not hold one for one (an arc's end)
    let point = |out: &mut Vec<Eq>, p: Point| {
        let place = eqs::place(&sys.curves, p);
        for (axis, x) in place.iter().enumerate() {
            out.push(Eq::Equal {
                a: Scalar::coord(p, axis),
                b: Scalar::Fixed(*x),
                ratio: 1.0,
            });
        }
    };
    match &curve.kind {
        Kind::Line => {
            let other = if end { at } else { at + 2 };
            hold(&mut out, other);
            hold(&mut out, other + 1);
        }
        Kind::Arc => {
            point(&mut out, Point::ArcEnd(c, !end));
            if circle {
                (at..at + 3).for_each(|p| hold(&mut out, p));
            }
        }
        Kind::EllipticalArc => {
            point(&mut out, Point::EllipseEnd(c, !end));
            if circle {
                (at..at + 5).for_each(|p| hold(&mut out, p));
            }
        }
        Kind::BSpline(s) => {
            let n = s.poles;
            let moves = if end { n - 1 } else { 0 };
            for i in (0..n).filter(|&i| i != moves) {
                hold(&mut out, at + 2 * i);
                hold(&mut out, at + 2 * i + 1);
            }
            (at + 2 * n..at + 3 * n).for_each(|p| hold(&mut out, p));
        }
        Kind::Point | Kind::Circle | Kind::Ellipse => {}
    }
    out
}

/// A curve's shape as rows that keep it where it is now: a line's length,
/// a circle's radius, an arc's radius and sweep, an ellipse's focal
/// distance and minor radius (its axes), an elliptical arc's sweep too, a
/// B-spline's control polygon (each leg and each pair of legs' span, so
/// it moves as one) and its weights. A point has none.
fn shape(sys: &System, c: usize) -> Vec<Eq> {
    let curve = &sys.curves.curves[c];
    let at = curve.at;
    let v = &sys.curves.values;
    let free = |p: usize| !sys.fixed[p];
    let mut out = vec![];
    let length = |out: &mut Vec<Eq>, a: usize, b: usize| {
        if !(free(a) || free(a + 1) || free(b) || free(b + 1)) {
            return;
        }
        let d = (v[b] - v[a]).hypot(v[b + 1] - v[a + 1]);
        // a curve drawn to a point has no direction to keep
        if d > 1e-9 {
            out.push(Eq::P2PDistance {
                p1: Point::Params(a),
                p2: Point::Params(b),
                d: Scalar::Fixed(d),
            });
        }
    };
    let pin = |out: &mut Vec<Eq>, p: usize| {
        if free(p) {
            out.push(Eq::Equal {
                a: Scalar::Param(p),
                b: Scalar::Fixed(v[p]),
                ratio: 1.0,
            });
        }
    };
    let sweep = |out: &mut Vec<Eq>, a0: usize, a1: usize| {
        if free(a0) || free(a1) {
            out.push(Eq::Difference {
                a: Scalar::Param(a0),
                b: Scalar::Param(a1),
                d: v[a1] - v[a0],
            });
        }
    };
    match &curve.kind {
        // an entity's base point: its size is the entity's
        Kind::Point => {
            let scale = sys.follows.values().find(|f| f.0 == at).and_then(|f| f.1);
            scale.inspect(|&s| pin(&mut out, s));
        }
        Kind::Line => length(&mut out, at, at + 2),
        Kind::Circle => pin(&mut out, at + 2),
        Kind::Arc => {
            pin(&mut out, at + 2);
            sweep(&mut out, at + 3, at + 4);
        }
        Kind::Ellipse | Kind::EllipticalArc => {
            length(&mut out, at, at + 2);
            pin(&mut out, at + 4);
            if matches!(curve.kind, Kind::EllipticalArc) {
                sweep(&mut out, at + 5, at + 6);
            }
        }
        Kind::BSpline(s) => {
            let n = s.poles;
            for i in 0..n.saturating_sub(1) {
                length(&mut out, at + 2 * i, at + 2 * i + 2);
            }
            for i in 0..n.saturating_sub(2) {
                length(&mut out, at + 2 * i, at + 2 * i + 4);
            }
            for i in 0..n {
                pin(&mut out, at + 2 * n + i);
            }
        }
    }
    out
}

/// A shape row's scale: what it keeps (a length, a radius, a sweep).
fn kept(eq: &Eq) -> f64 {
    match eq {
        Eq::P2PDistance {
            d: Scalar::Fixed(d),
            ..
        } => d.abs(),
        Eq::Equal {
            b: Scalar::Fixed(b),
            ..
        } => b.abs(),
        Eq::Difference { d, .. } => d.abs(),
        _ => 0.0,
    }
}

/// One stage, `holds` what it holds (a curve held, the other end of each
/// curve whose end moves alone) and `shapes` the shapes it keeps where it
/// can: how many shapes it lets go of and the component's values there,
/// or `None` where it does not meet every relation and its holds. Leaves
/// `sys`'s rows as they were and its values where the stage solved them.
fn stage(
    sys: &mut System,
    comp: &Component,
    holds: &[Eq],
    shapes: &[Eq],
) -> Option<(usize, Vec<f64>)> {
    let before = sys.rows.len();
    let got = stage_rows(sys, comp, holds, shapes);
    sys.rows.truncate(before);
    got
}

fn stage_rows(
    sys: &mut System,
    comp: &Component,
    holds: &[Eq],
    shapes: &[Eq],
) -> Option<(usize, Vec<f64>)> {
    let mut rows = comp.rows.clone();
    let own = rows.len();
    let push = |sys: &mut System, rows: &mut Vec<usize>, eq: Eq| {
        sys.rows.push(Row {
            eq,
            rel: OWN,
            role: Role::Hold,
        });
        rows.push(sys.rows.len() - 1);
    };
    for eq in holds {
        push(sys, &mut rows, eq.clone());
    }
    let shaped = rows.len();
    for eq in shapes {
        push(sys, &mut rows, eq.clone());
    }
    let stage = Component {
        params: comp.params.clone(),
        rows,
    };
    let d = diagnose::diagnose(sys, &stage, &[]);
    let mut skip = vec![false; stage.rows.len()];
    for (j, _) in &d.dependent {
        skip[*j] = true;
    }
    for &j in &d.dropped {
        skip[j] = true;
    }
    let accepted: Vec<usize> = stage
        .rows
        .iter()
        .enumerate()
        .filter(|(j, _)| !skip[*j])
        .map(|(_, &r)| r)
        .collect();
    let start = sys.curves.values.clone();
    let pb = Problem::new(sys, &stage.params, &accepted);
    if solve::tried(sys, &pb) != Outcome::Solved {
        return None;
    }
    // and from there, the least change of what is left free
    if solve::nearest(sys, &pb, &start) != Outcome::Solved {
        return None;
    }
    // never a curve collapsed
    if !crate::collapse::collapsed(sys, &stage.params, &start).is_empty() {
        return None;
    }
    let value = |sys: &System, j: usize| eqs::value_of(&sys.rows[stage.rows[j]].eq, &sys.curves);
    if accepted
        .iter()
        .any(|&r| eqs::value_of(&sys.rows[r].eq, &sys.curves).abs() > 10.0 * MET)
    {
        return None;
    }
    // every relation met, those the others imply too
    if d.dependent
        .iter()
        .any(|(j, _)| value(sys, *j).abs() >= REDUNDANT)
    {
        return None;
    }
    // and the holds: a part of them the relations decide must be where it
    // was (the curve held is fully defined), else the curve moved
    if d.dropped
        .iter()
        .any(|&j| (own..shaped).contains(&j) && value(sys, j).abs() > 10.0 * MET)
    {
        return None;
    }
    let broken = d
        .dropped
        .iter()
        .filter(|&&j| {
            j >= shaped && value(sys, j).abs() > KEPT * (1.0 + kept(&sys.rows[stage.rows[j]].eq))
        })
        .count();
    Some((
        broken,
        stage.params.iter().map(|&p| sys.curves.values[p]).collect(),
    ))
}
