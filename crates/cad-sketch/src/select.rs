//! Select Chain: the curves joined end to end with one,
//! as Select Chain and a double-click take them. Ends join
//! where they meet (a coincident relation holds them there once solved);
//! the chain goes through every branch, and keeps to the curve's kind of
//! line: a construction line touching a profile is not part of it, nor
//! a spline's control polygon.

use crate::geometry as g;
use crate::model::SketchModel;
use cad_protocol::sketch::{GeoId, Geometry, PointPos};

/// Ends closer than this (mm) meet.
const MEET: f64 = 1e-6;

/// What a sketch taken whole by another is (its row, ⌘ and a click on a curve
/// of it): the curves and points it draws, its construction only where it has
/// nothing else.
pub fn whole(model: &SketchModel) -> Vec<GeoId> {
    let legs = model.control_legs();
    let drawn = || {
        model
            .state
            .geometry
            .iter()
            .filter(|g| !model.is_internal(g.id) && !g.geometry.is_dot())
            .filter(|g| !legs.contains_key(&g.id))
    };
    let profile = drawn().any(|g| !g.construction);
    drawn()
        .filter(|g| !profile || !g.construction)
        .map(|g| g.id)
        .collect()
}

/// The curves joined end to end with `start`, `start` first, then in the
/// order they were reached. A circle (no ends) is a chain of its own; a
/// point or a curve not of the sketch's own is none.
pub fn chain(model: &SketchModel, start: GeoId) -> Vec<GeoId> {
    let Some(first) = model.geometry(start).filter(|_| start.0 >= 0) else {
        return vec![];
    };
    if matches!(first.geometry, Geometry::Point { .. }) {
        return vec![];
    }
    let construction = first.construction;
    let ends = |geo: GeoId| -> Option<[[f64; 2]; 2]> {
        let item = model.geometry(geo)?;
        Some([
            g::point_of(&item.geometry, PointPos::Start)?,
            g::point_of(&item.geometry, PointPos::End)?,
        ])
    };
    let curves: Vec<GeoId> = model
        .state
        .geometry
        .iter()
        .filter(|i| i.construction == construction && !model.is_internal(i.id))
        .filter(|i| !matches!(i.geometry, Geometry::Point { .. } | Geometry::Circle { .. }))
        .map(|i| i.id)
        .collect();
    let mut out = vec![start];
    let mut k = 0;
    while k < out.len() {
        if let Some(here) = ends(out[k]) {
            for geo in &curves {
                if out.contains(geo) {
                    continue;
                }
                let Some(there) = ends(*geo) else { continue };
                let meets = here
                    .iter()
                    .any(|a| there.iter().any(|b| g::distance(*a, *b) < MEET));
                if meets {
                    out.push(*geo);
                }
            }
        }
        k += 1;
    }
    out
}

/// The run a click on `start` stands for where a tool takes curves one by one
/// (Alt and a click in a box of curves): [`chain`]'s curves, in order along it,
/// only so far as exactly one carries on from each end. A branch ends it, for
/// which way it goes is not for a click on one curve to say.
pub fn run(model: &SketchModel, start: GeoId) -> Vec<GeoId> {
    let Some(first) = model.geometry(start).filter(|_| start.0 >= 0) else {
        return vec![];
    };
    if matches!(first.geometry, Geometry::Point { .. }) {
        return vec![];
    }
    let construction = first.construction;
    let ends = |geo: GeoId| -> Option<[[f64; 2]; 2]> {
        let item = model.geometry(geo)?;
        Some([
            g::point_of(&item.geometry, PointPos::Start)?,
            g::point_of(&item.geometry, PointPos::End)?,
        ])
    };
    let curves: Vec<GeoId> = model
        .state
        .geometry
        .iter()
        .filter(|i| i.construction == construction && !model.is_internal(i.id))
        .filter(|i| !matches!(i.geometry, Geometry::Point { .. } | Geometry::Circle { .. }))
        .map(|i| i.id)
        .collect();
    let next = |from: GeoId, at: [f64; 2], so_far: &[GeoId]| -> Option<(GeoId, [f64; 2])> {
        let meeting: Vec<(GeoId, [f64; 2])> = curves
            .iter()
            .filter(|c| **c != from)
            .filter_map(|c| {
                let [a, b] = ends(*c)?;
                if g::distance(a, at) < MEET {
                    Some((*c, b))
                } else if g::distance(b, at) < MEET {
                    Some((*c, a))
                } else {
                    None
                }
            })
            .collect();
        match meeting.as_slice() {
            [(c, far)] if !so_far.contains(c) => Some((*c, *far)),
            _ => None,
        }
    };
    let mut out = vec![start];
    let Some([head, tail]) = ends(start) else {
        return out;
    };
    let (mut from, mut at) = (start, tail);
    while let Some((c, far)) = next(from, at, &out) {
        out.push(c);
        (from, at) = (c, far);
    }
    let (mut from, mut at) = (start, head);
    while let Some((c, far)) = next(from, at, &out) {
        out.insert(0, c);
        (from, at) = (c, far);
    }
    out
}

/// How far a 3D sketch's curves run on from one ([`space_run`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceRun {
    /// End to end while exactly one carries on from each end, round any
    /// corner: it ends at a fork, which way it goes not being for a click to
    /// say (Alt and a click; [`run`] on a plane).
    ToFork,
    /// Every curve joined to it end to end, through forks (Alt and a click
    /// again; [`chain`] on a plane).
    Joined,
}

/// The curves of a 3D sketch (or Freeform's Curves) run on from curve
/// `start` end to end where they are, as `how` says. Only curves `takes`
/// lets in (not construction, not hidden); points are no curves. Indices
/// into `shapes`, `start` among them, first where it runs to a fork, the
/// run in order along it.
pub fn space_run(
    shapes: &[cad_protocol::sketch::SpaceShape],
    start: usize,
    how: SpaceRun,
    takes: impl Fn(usize) -> bool,
) -> Vec<usize> {
    type V = [f64; 3];
    let sub = |a: V, b: V| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let len = |a: V| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let unit = |a: V| {
        let l = len(a);
        if l > 0.0 {
            [a[0] / l, a[1] / l, a[2] / l]
        } else {
            [0.0; 3]
        }
    };
    // each curve's two ends and the way it leaves each, outward
    let ends: Vec<Option<[(V, V); 2]>> = shapes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if i != start && !takes(i) {
                return None;
            }
            // the ways out exact, from the control points at each end (a line
            // or an arc as the spline it is), where they part; else sampled
            let poles = match s.as_spline() {
                cad_protocol::sketch::SpaceShape::Line { start, end } => vec![start, end],
                cad_protocol::sketch::SpaceShape::BSpline { poles, .. } => poles,
                _ => vec![],
            };
            let way = |at: V, from: &mut dyn Iterator<Item = &V>| {
                from.map(|q| sub(at, *q)).find(|d| len(*d) > 1e-9).map(unit)
            };
            let p = crate::fit::along(s, 16)?;
            let n = p.len();
            if n < 2 {
                return None;
            }
            let first = poles
                .first()
                .and_then(|a| way(*a, &mut poles.iter().skip(1)))
                .unwrap_or_else(|| unit(sub(p[0], p[1])));
            let last = poles
                .last()
                .and_then(|b| way(*b, &mut poles.iter().rev().skip(1)))
                .unwrap_or_else(|| unit(sub(p[n - 1], p[n - 2])));
            Some([(p[0], first), (p[n - 1], last)])
        })
        .collect();
    let Some(Some(_)) = ends.get(start) else {
        return vec![start];
    };
    const NEAR: f64 = 1e-4;
    // the curves (and which of their ends) meeting curve `c`'s end `k`
    let meeting = |c: usize, k: usize| -> Vec<(usize, usize)> {
        let Some(Some(e)) = ends.get(c) else {
            return vec![];
        };
        let (at, _) = e[k];
        ends.iter()
            .enumerate()
            .filter(|(o, _)| *o != c)
            .filter_map(|(o, f)| Some((o, (*f)?)))
            .flat_map(|(o, f)| {
                (0..2)
                    .filter(move |j| len(sub(f[*j].0, at)) <= NEAR)
                    .map(move |j| (o, j))
            })
            .collect()
    };
    if how == SpaceRun::Joined {
        let mut run = vec![start];
        let mut todo = vec![start];
        while let Some(c) = todo.pop() {
            for k in 0..2 {
                for (o, _) in meeting(c, k) {
                    if !run.contains(&o) {
                        run.push(o);
                        todo.push(o);
                    }
                }
            }
        }
        return run;
    }
    let mut run = vec![start];
    for k in [1, 0] {
        let (mut c, mut end) = (start, k);
        loop {
            let next = meeting(c, end);
            let [(o, j)] = next.as_slice() else { break };
            if run.contains(o) {
                break;
            }
            if k == 1 {
                run.push(*o);
            } else {
                run.insert(0, *o);
            }
            (c, end) = (*o, 1 - *j);
        }
    }
    run
}

/// A 3D sketch's curves (or Freeform's Curves) of the same kind and size
/// as curve `start`, as [`alike`] is on a plane: a line by its length and
/// direction (parallel), an arc or a whole circle by its radius, a spline
/// by its length along it. Only curves `takes` lets in; `start` first; a
/// point or a control point's handle, none.
pub fn space_alike(
    shapes: &[cad_protocol::sketch::SpaceShape],
    start: usize,
    takes: impl Fn(usize) -> bool,
) -> Vec<usize> {
    use cad_protocol::sketch::SpaceShape as S;
    type V = [f64; 3];
    let sub = |a: V, b: V| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let len = |a: V| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-6_f64.max(1e-9 * a.abs().max(b.abs()));
    let along = |s: &S| -> f64 {
        crate::fit::along(s, 64)
            .map(|p| p.windows(2).map(|w| len(sub(w[1], w[0]))).sum())
            .unwrap_or(0.0)
    };
    let parallel = |a: V, b: V| {
        let (la, lb) = (len(a), len(b));
        if la == 0.0 || lb == 0.0 {
            return false;
        }
        let c = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        len(c) / (la * lb) <= 1e-9
    };
    let Some(first) = shapes.get(start) else {
        return vec![];
    };
    let is_alike = |b: &S| match (first, b) {
        (S::Line { start: a0, end: a1 }, S::Line { start: b0, end: b1 }) => {
            let (u, v) = (sub(*a1, *a0), sub(*b1, *b0));
            same(len(u), len(v)) && parallel(u, v)
        }
        (
            S::Arc {
                start: a,
                center: c,
                ..
            },
            S::Arc {
                start: b,
                center: d,
                ..
            },
        )
        | (
            S::WholeCircle {
                start: a,
                center: c,
                ..
            },
            S::WholeCircle {
                start: b,
                center: d,
                ..
            },
        ) => same(len(sub(*a, *c)), len(sub(*b, *d))),
        (S::BSpline { .. }, S::BSpline { .. }) => same(along(first), along(b)),
        _ => false,
    };
    if matches!(first, S::Point { .. } | S::Circle { .. } | S::Face) {
        return vec![];
    }
    let mut out = vec![start];
    for (i, s) in shapes.iter().enumerate() {
        if i != start && takes(i) && is_alike(s) {
            out.push(i);
        }
    }
    out
}

/// The sketch's curves of the same kind and size as `start` (⌘, Alt and a
/// click; the model's edges alike are the engine's
/// `shape.related`, held to the same rule): a line by its length and
/// direction (parallel), a circle or an arc by its radius, an ellipse or a
/// piece of one by its radii, a spline by its length along it. Of its own
/// kind of line only, as [`chain`]: construction with construction. `start`
/// first; a point or a curve not of the sketch's own, none.
pub fn alike(model: &SketchModel, start: GeoId) -> Vec<GeoId> {
    let Some(first) = model.geometry(start).filter(|_| start.0 >= 0) else {
        return vec![];
    };
    if matches!(first.geometry, Geometry::Point { .. }) {
        return vec![];
    }
    const SAME: f64 = 1e-6;
    let same = |a: f64, b: f64| (a - b).abs() <= SAME.max(1e-9 * a.abs().max(b.abs()));
    let along = |geo: &Geometry| -> f64 {
        g::polyline(geo)
            .windows(2)
            .map(|w| g::distance(w[0], w[1]))
            .sum()
    };
    let is_alike = |a: &Geometry, b: &Geometry| match (a, b) {
        (Geometry::Line { start: a0, end: a1 }, Geometry::Line { start: b0, end: b1 }) => {
            let (u, v) = (g::sub(*a1, *a0), g::sub(*b1, *b0));
            same(g::length(u), g::length(v))
                && g::normalize(u)
                    .zip(g::normalize(v))
                    .is_some_and(|(u, v)| (g::cross(u, v)).abs() <= 1e-9)
        }
        (Geometry::Circle { radius: r, .. }, Geometry::Circle { radius: q, .. })
        | (Geometry::Arc { radius: r, .. }, Geometry::Arc { radius: q, .. }) => same(*r, *q),
        (
            Geometry::Ellipse {
                major_radius: a1,
                minor_radius: b1,
                ..
            },
            Geometry::Ellipse {
                major_radius: a2,
                minor_radius: b2,
                ..
            },
        )
        | (
            Geometry::EllipticalArc {
                major_radius: a1,
                minor_radius: b1,
                ..
            },
            Geometry::EllipticalArc {
                major_radius: a2,
                minor_radius: b2,
                ..
            },
        ) => same(*a1, *a2) && same(*b1, *b2),
        (Geometry::BSpline { .. }, Geometry::BSpline { .. }) => same(along(a), along(b)),
        _ => false,
    };
    let mut out = vec![start];
    for i in &model.state.geometry {
        if i.id != start
            && i.construction == first.construction
            && !model.is_internal(i.id)
            && is_alike(&first.geometry, &i.geometry)
        {
            out.push(i.id);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, SketchState};

    /// A run goes on through corners in order, and ends at a branch.
    #[test]
    fn a_run_stops_where_a_curve_branches() {
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [10.0, 0.0], [10.0, 10.0]),
                line(2, [10.0, 10.0], [20.0, 10.0]),
                line(3, [20.0, 10.0], [30.0, 10.0]),
                line(4, [20.0, 10.0], [20.0, 20.0]),
            ],
            ..SketchState::default()
        });
        assert_eq!(run(&m, GeoId(1)), [GeoId(0), GeoId(1), GeoId(2)]);
        assert_eq!(run(&m, GeoId(3)), [GeoId(3)], "from the branch's far side");
    }

    /// Alike: one kind and size, lines parallel, construction apart.
    #[test]
    fn alike_curves_are_of_one_kind_and_size() {
        let circle = |id, x: f64, radius, construction| {
            item(
                id,
                Geometry::Circle {
                    center: [x, 0.0],
                    radius,
                },
                construction,
            )
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [0.0, 5.0], [10.0, 5.0]),
                line(2, [20.0, 0.0], [10.0, 0.0]),
                line(3, [0.0, 0.0], [0.0, 10.0]),
                line(4, [0.0, 9.0], [12.0, 9.0]),
                circle(5, 30.0, 4.0, false),
                circle(6, 40.0, 4.0, false),
                circle(7, 50.0, 6.0, false),
                circle(8, 60.0, 4.0, true),
            ],
            ..SketchState::default()
        });
        assert_eq!(
            alike(&m, GeoId(0)),
            [GeoId(0), GeoId(1), GeoId(2)],
            "parallel either way and as long; not square to it, nor longer"
        );
        assert_eq!(alike(&m, GeoId(6)), [GeoId(6), GeoId(5)]);
        assert_eq!(
            alike(&m, GeoId(8)),
            [GeoId(8)],
            "construction with construction"
        );
        assert!(alike(&m, GeoId(99)).is_empty());
    }

    /// A 3D sketch's curves: to the fork round a corner, joined through
    /// it; alike by length and direction, or radius.
    #[test]
    fn a_3d_sketchs_curves_run_to_a_fork_join_through_it_and_are_alike() {
        use cad_protocol::sketch::SpaceShape as S;
        let line = |a: [f64; 3], b: [f64; 3]| S::Line { start: a, end: b };
        let shapes = vec![
            // an L up a corner, then a fork at its top
            line([0.0, 0.0, 0.0], [10.0, 0.0, 0.0]),
            line([10.0, 0.0, 0.0], [10.0, 0.0, 10.0]),
            line([10.0, 0.0, 10.0], [20.0, 0.0, 10.0]),
            line([10.0, 0.0, 10.0], [10.0, 10.0, 10.0]),
            // apart: as long as the first, parallel, and an arc
            line([0.0, 5.0, 0.0], [10.0, 5.0, 0.0]),
            S::Arc {
                start: [30.0, 0.0, 0.0],
                center: [25.0, 0.0, 0.0],
                end: [25.0, 5.0, 0.0],
                normal: [0.0, 0.0, 1.0],
            },
            S::WholeCircle {
                start: [45.0, 0.0, 0.0],
                center: [40.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
            },
        ];
        let all = |_: usize| true;
        assert_eq!(
            space_run(&shapes, 0, SpaceRun::ToFork, all),
            [0, 1],
            "round the corner, not on past the fork"
        );
        let mut joined = space_run(&shapes, 0, SpaceRun::Joined, all);
        joined.sort();
        assert_eq!(joined, [0, 1, 2, 3]);
        assert_eq!(
            space_alike(&shapes, 0, all),
            [0, 2, 4],
            "as long and parallel"
        );
        assert_eq!(
            space_alike(&shapes, 0, |i| i != 4),
            [0, 2],
            "what is not taken, never"
        );
        assert_eq!(
            space_alike(&shapes, 5, all),
            [5],
            "an arc's radius: the circle is no arc"
        );
    }

    fn item(id: i32, geometry: Geometry, construction: bool) -> GeometryItem {
        GeometryItem {
            id: GeoId(id),
            geometry,
            construction,
        }
    }

    fn line(id: i32, start: [f64; 2], end: [f64; 2]) -> GeometryItem {
        item(id, Geometry::Line { start, end }, false)
    }

    #[test]
    fn a_chain_follows_joined_ends_through_arcs_and_branches_only() {
        let m = SketchModel::new(SketchState {
            geometry: vec![
                // an L of two lines and an arc on its end
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [10.0, 0.0], [10.0, 10.0]),
                item(
                    2,
                    Geometry::Arc {
                        center: [5.0, 10.0],
                        radius: 5.0,
                        start_angle: 0.0,
                        end_angle: std::f64::consts::PI,
                    },
                    false,
                ),
                // a branch off the L's corner
                line(3, [10.0, 0.0], [20.0, -5.0]),
                // apart
                line(4, [30.0, 0.0], [40.0, 0.0]),
                // a construction line on the L's start
                item(
                    5,
                    Geometry::Line {
                        start: [0.0, 0.0],
                        end: [0.0, -10.0],
                    },
                    true,
                ),
                item(
                    6,
                    Geometry::Circle {
                        center: [50.0, 0.0],
                        radius: 2.0,
                    },
                    false,
                ),
            ],
            ..Default::default()
        });
        let mut got = chain(&m, GeoId(2));
        got.sort();
        assert_eq!(got, [GeoId(0), GeoId(1), GeoId(2), GeoId(3)]);
        assert_eq!(chain(&m, GeoId(4)), [GeoId(4)]);
        assert_eq!(
            chain(&m, GeoId(5)),
            [GeoId(5)],
            "construction keeps to its own"
        );
        assert_eq!(chain(&m, GeoId(6)), [GeoId(6)], "a circle is its own chain");
        assert!(chain(&m, GeoId(-3)).is_empty(), "the model's: none");
    }
}
