//! A curve the user drew is never met by a solve as a curve of no size: a
//! line of no length, a circle or an arc of no radius (or less), an arc of
//! no sweep, an ellipse of no minor radius, a B-spline whose control
//! points are on one place. Such a solve is
//! no solution: the relations that make the curve collapse conflict, and
//! the sketch stays as drawn, as with any conflict.
//!
//! A plain solve takes the least change of every parameter, which can
//! take a radius through nothing to the other side where turning the curve
//! would do (an arc's end moved far): so first the solve is tried again
//! from where the sketch is drawn with what collapsed held at its size,
//! wherever the relations leave it free, and only where that fails too is
//! it a conflict.
//!
//! Which relations: the component diagnosed where it is drawn with each
//! collapsed curve's size held first (a row the engine's own, never
//! blamed), a relation found dependent on a size decides that size, and
//! it is named with the rest of its group. Horizontal and Vertical on one
//! line, a line's ends made coincident, a length or a radius of nothing
//! (or a radius below it), Equal to a curve of no size: each is its own
//! group. Where the diagnosis there finds none (relations that decide a
//! size only where the curve has collapsed), the relations that hold the
//! curve are named.
//!
//! FreeCAD meets such relations with the curve collapsed and reports the
//! sketch solved (planegcs knows no size of a curve: `GCS::System::solve`,
//! `Sketch::solve`), and the sketch's shape then fails (OCCT refuses an
//! edge of no length).

use crate::build::{Role, Row, System};
use crate::diagnose::{self, Component};
use crate::eqs::{self, Eq, Scalar};
use crate::geom::{Kind, Point};
use crate::solve::{self, MET, Outcome, Problem};
use std::f64::consts::TAU;

/// An arc's sweep from its angles: a whole turn where the angles are a
/// turn apart, to rounding (an arc closed on itself is no collapse).
fn span(a0: f64, a1: f64) -> f64 {
    let s = (a1 - a0).rem_euclid(TAU);
    if s < 1e-9 && (a1 - a0).abs() > 1.0 {
        TAU
    } else {
        s
    }
}

/// What can collapse of a curve, measured (mm): its size (a line's length,
/// a radius, a minor radius, a B-spline's control points' spread) and,
/// for an arc, its length along the curve. None for a point.
fn measures(kind: &Kind, x: &[f64]) -> Option<(f64, Option<f64>)> {
    Some(match kind {
        Kind::Point => return None,
        Kind::Line => ((x[2] - x[0]).hypot(x[3] - x[1]), None),
        Kind::Circle => (x[2], None),
        Kind::Arc => (x[2], Some(x[2] * span(x[3], x[4]))),
        Kind::Ellipse => (x[4], None),
        Kind::EllipticalArc => (x[4], Some(x[4] * span(x[5], x[6]))),
        Kind::BSpline(s) => {
            let mut far = 0.0f64;
            for i in 1..s.poles {
                far = far.max((x[2 * i] - x[0]).hypot(x[2 * i + 1] - x[1]));
            }
            (far, None)
        }
    })
}

/// Below this a curve's measure is nothing: the solver's own tolerance
/// and the rounding where the curve is, far from the origin.
fn nothing(x: &[f64]) -> f64 {
    let far = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    1e-9 + 64.0 * f64::EPSILON * far
}

/// What collapsed of curve `c` from `before` to `after` (each the system's
/// values): its size, its sweep, both or neither.
fn what(sys: &System, c: usize, before: &[f64], after: &[f64]) -> (bool, bool) {
    let curve = &sys.curves.curves[c];
    let range = curve.at..curve.at + curve.len;
    let (x0, x1) = (&before[range.clone()], &after[range]);
    let (Some((s0, a0)), Some((s1, a1))) = (measures(&curve.kind, x0), measures(&curve.kind, x1))
    else {
        return (false, false);
    };
    let tiny = nothing(x0).max(nothing(x1));
    let gone = |was: f64, now: f64| was > 10.0 * tiny && now <= tiny;
    let size = gone(s0, s1);
    let sweep = matches!((a0, a1), (Some(w), Some(n)) if gone(w, n));
    (size, sweep)
}

/// The curves the parameters `params` are of that `start` has drawn with
/// a size and the system's values have collapsed.
pub(crate) fn collapsed(sys: &System, params: &[usize], start: &[f64]) -> Vec<usize> {
    let mut curves: Vec<usize> = params
        .iter()
        .map(|&p| sys.owner[p])
        .filter(|&c| c != usize::MAX)
        .collect();
    curves.dedup();
    curves
        .into_iter()
        .filter(|&c| {
            let (size, sweep) = what(sys, c, start, &sys.curves.values);
            size || sweep
        })
        .collect()
}

/// The rows that hold what collapsed of curve `c` where it is drawn (the
/// system's values now): its length, radius or minor radius, its sweep.
fn held(sys: &System, c: usize, start: &[f64], solved: &[f64]) -> Vec<Eq> {
    let curve = &sys.curves.curves[c];
    let at = curve.at;
    let v = &sys.curves.values;
    let (size, sweep) = what(sys, c, start, solved);
    let mut out = vec![];
    match curve.kind {
        Kind::Line if size => out.push(Eq::P2PDistance {
            p1: Point::Params(at),
            p2: Point::Params(at + 2),
            d: Scalar::Fixed((v[at + 2] - v[at]).hypot(v[at + 3] - v[at + 1])),
        }),
        Kind::Circle | Kind::Arc | Kind::Ellipse | Kind::EllipticalArc => {
            let (radius, angles) = match curve.kind {
                Kind::Circle | Kind::Arc => (at + 2, at + 3),
                _ => (at + 4, at + 5),
            };
            if size {
                out.push(Eq::Equal {
                    a: Scalar::Param(radius),
                    b: Scalar::Fixed(v[radius]),
                    ratio: 1.0,
                });
            }
            if sweep {
                out.push(Eq::Difference {
                    a: Scalar::Param(angles),
                    b: Scalar::Param(angles + 1),
                    d: v[angles + 1] - v[angles],
                });
            }
        }
        _ => {}
    }
    out
}

/// `comp` solved again from where it is drawn (the system's values) with
/// what collapsed of `curves` (`solved` where the plain solve took them)
/// held at its size, wherever the relations leave that free: whether it
/// meets every relation with no curve collapsed (left there; else put back
/// as drawn).
pub(crate) fn kept(sys: &mut System, comp: &Component, curves: &[usize], solved: &[f64]) -> bool {
    let start = sys.curves.values.clone();
    let first = sys.rows.len();
    for &c in curves {
        for eq in held(sys, c, &start, solved) {
            sys.rows.push(Row {
                eq,
                rel: usize::MAX,
                role: Role::Hold,
            });
        }
    }
    let with = Component {
        params: comp.params.clone(),
        rows: comp
            .rows
            .iter()
            .copied()
            .chain(first..sys.rows.len())
            .collect(),
    };
    // a size the relations decide is dropped, as what a Fix holds is
    let d = diagnose::diagnose(sys, &with, &[]);
    let mut skip = vec![false; with.rows.len()];
    for &j in d.dropped.iter().chain(d.dependent.iter().map(|(j, _)| j)) {
        skip[j] = true;
    }
    let rows: Vec<usize> = with
        .rows
        .iter()
        .enumerate()
        .filter(|(j, _)| !skip[*j])
        .map(|(_, &r)| r)
        .collect();
    let pb = Problem::new(sys, &with.params, &rows);
    let ok = solve::solve(sys, &pb) == Outcome::Solved
        && solve::bounded(sys, &with.params, &rows)
        && comp
            .rows
            .iter()
            .all(|&r| eqs::value_of(&sys.rows[r].eq, &sys.curves).abs() <= 10.0 * MET)
        && collapsed(sys, &comp.params, &start).is_empty();
    sys.rows.truncate(first);
    if !ok {
        for &p in &comp.params {
            sys.curves.values[p] = start[p];
        }
        sys.curves.carry();
    }
    ok
}

/// The relations that collapse `curves` of `comp`: the system's values are
/// the sketch as drawn, `solved` where the solve took them.
pub(crate) fn blamed(
    sys: &mut System,
    comp: &Component,
    curves: &[usize],
    solved: &[f64],
) -> Vec<usize> {
    let start = sys.curves.values.clone();
    let first = sys.rows.len();
    for &c in curves {
        for eq in held(sys, c, &start, solved) {
            sys.rows.push(Row {
                eq,
                rel: usize::MAX,
                role: Role::Internal,
            });
        }
    }
    let sizes = sys.rows.len() - first;
    let with = Component {
        params: comp.params.clone(),
        rows: (first..first + sizes)
            .chain(comp.rows.iter().copied())
            .collect(),
    };
    let d = diagnose::diagnose(sys, &with, &[]);
    let mut rels: Vec<usize> = vec![];
    for (_, group) in &d.dependent {
        if group.iter().any(|&j| j < sizes) {
            rels.extend(
                group
                    .iter()
                    .filter(|&&j| j >= sizes)
                    .map(|&j| &sys.rows[with.rows[j]])
                    .filter(|r| r.role == Role::User)
                    .map(|r| r.rel),
            );
        }
    }
    sys.rows.truncate(first);
    if rels.is_empty() {
        // what holds the curves
        let mut params: Vec<usize> = vec![];
        for &c in curves {
            let curve = &sys.curves.curves[c];
            params.extend(curve.at..curve.at + curve.len);
        }
        for &r in &comp.rows {
            let row = &sys.rows[r];
            if row.role == Role::User
                && diagnose::row_params(sys, r)
                    .iter()
                    .any(|p| params.contains(p))
            {
                rels.push(row.rel);
            }
        }
    }
    rels.sort_unstable();
    rels.dedup();
    rels
}
