//! Editing a curve by its control points: a control
//! point inserted or deleted, the degree raised or lowered. The maths is
//! [`crate::spline::Nurbs`]'s; this rebuilds the sketch around the new
//! curve, as one [`SketchOp::Restore`], so both engines do the same and
//! the curve keeps its id and the relations on it.
//!
//! A curve shown by its control points (`SketchOp::ShowControlPoints`) has
//! them as geometry the engine keeps (FreeCAD's internal geometry, checked
//! on 26.3): a construction circle on each control point, a point on each
//! knot, each held by an `internal_alignment` whose order among the
//! curve's says which. A circle's radius is its control point's weight
//! (FreeCAD's solver holds them equal), so the weights are `other` on the
//! first circle and `equal` from each other circle of the same weight to
//! it, as FreeCAD's `exposeInternalGeometry` adds them: an `equal` between
//! circles of different weights would flatten a rational curve's
//! (an arc's) into a plain one's. A control point that stays where it was
//! keeps its circle and what is on it; one that moves is a new one (what
//! held the old one goes, as FreeCAD's own knot insertion does); a knot
//! likewise.

use crate::model::SketchModel;
use crate::spline::{Nurbs, Nurbs3};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, Point2,
    Point3, PointPos, SketchOp, SketchState, SpaceShape,
};
use std::collections::{HashMap, HashSet};

/// A control point stays when it is no further than this from where it
/// was (mm); a knot when its parameter moves no more than this.
const SAME: f64 = 1e-9;
/// A new leg of the control polygon is an old one, moved, when both its
/// ends are no further than this off the old one's line (mm).
const LINE: f64 = 1e-7;

/// The curve's control points' circles and knots' points, each in order.
pub fn handles(state: &SketchState, curve: GeoId) -> (Vec<GeoId>, Vec<GeoId>) {
    let mut poles = Vec::new();
    let mut knots = Vec::new();
    for c in &state.constraints {
        if c.kind != ConstraintKind::InternalAlignment || c.second.map(|s| s.geo) != Some(curve) {
            continue;
        }
        if c.first.pos == PointPos::Mid {
            poles.push(c.first.geo);
        } else {
            knots.push(c.first.geo);
        }
    }
    (poles, knots)
}

/// The control point the leg `leg` of a control polygon is held to at
/// `pos`, its start or its end: the point a click there picks, since a
/// leg's ends are not picked (`items::pickable_points`).
pub fn leg_end_pole(state: &SketchState, leg: GeoId, pos: PointPos) -> Option<GeoId> {
    let pole = |geo: GeoId| {
        state.constraints.iter().any(|c| {
            c.kind == ConstraintKind::InternalAlignment
                && c.first.geo == geo
                && c.first.pos == PointPos::Mid
        })
    };
    state.constraints.iter().find_map(|c| {
        let second = c.second.filter(|_| c.kind == ConstraintKind::Coincident)?;
        [(c.first, second), (second, c.first)]
            .into_iter()
            .find(|(a, b)| a.geo == leg && a.pos == pos && b.pos == PointPos::Mid && pole(b.geo))
            .map(|(_, b)| b.geo)
    })
}

/// The legs of the curves' control polygons: each a
/// construction line held end to end, by coincident relations, to the
/// centres of two control points of one curve next to each other, as
/// Show Control Points makes it. By its line: its curve, and its place
/// (between control points `k` and `k + 1`). Two passes over the
/// relations.
pub fn legs(state: &SketchState) -> HashMap<GeoId, (GeoId, usize)> {
    let mut pole: HashMap<GeoId, (GeoId, usize)> = HashMap::new();
    let mut count: HashMap<GeoId, usize> = HashMap::new();
    for c in &state.constraints {
        if c.kind == ConstraintKind::InternalAlignment
            && c.first.pos == PointPos::Mid
            && let Some(curve) = c.second.map(|s| s.geo)
        {
            let k = count.entry(curve).or_default();
            pole.insert(c.first.geo, (curve, *k));
            *k += 1;
        }
    }
    if pole.is_empty() {
        return HashMap::new();
    }
    let mut ends: HashMap<GeoId, [Option<(GeoId, usize)>; 2]> = HashMap::new();
    for c in &state.constraints {
        let Some(second) = c.second.filter(|_| c.kind == ConstraintKind::Coincident) else {
            continue;
        };
        for (a, b) in [(c.first, second), (second, c.first)] {
            let slot = match a.pos {
                PointPos::Start => 0,
                PointPos::End => 1,
                _ => continue,
            };
            if b.pos == PointPos::Mid
                && let Some(p) = pole.get(&b.geo)
            {
                ends.entry(a.geo).or_default()[slot] = Some(*p);
            }
        }
    }
    ends.into_iter()
        .filter_map(|(line, [start, end])| {
            let ((c1, k1), (c2, k2)) = (start?, end?);
            let item = state.geometry.get(usize::try_from(line.0).ok()?)?;
            (c1 == c2
                && k1.abs_diff(k2) == 1
                && item.construction
                && matches!(item.geometry, Geometry::Line { .. }))
            .then_some((line, (c1, k1.min(k2))))
        })
        .collect()
}

/// Everything that is part of a curve, by the curve it goes with: its
/// control points' circles, its knots' points, an ellipse's axes, the
/// legs of its control polygon. Once for all of them: [`legs`]' two passes
/// over the relations and one more.
pub fn owners(state: &SketchState) -> HashMap<GeoId, GeoId> {
    let mut out: HashMap<GeoId, GeoId> = state
        .constraints
        .iter()
        .filter(|c| c.kind == ConstraintKind::InternalAlignment)
        .filter_map(|c| Some((c.first.geo, c.second?.geo)))
        .collect();
    out.extend(
        legs(state)
            .into_iter()
            .map(|(leg, (curve, _))| (leg, curve)),
    );
    out
}

/// `curves`, each with all that is part of it ([`owners`]). What is itself
/// part of a curve counts for nothing given by itself: a curve is taken
/// whole or not at all.
pub fn whole(state: &SketchState, curves: &[GeoId]) -> HashSet<GeoId> {
    if curves.is_empty() {
        return HashSet::new();
    }
    let owners = owners(state);
    let mut out: HashSet<GeoId> = curves
        .iter()
        .copied()
        .filter(|g| !owners.contains_key(g))
        .collect();
    let parts: Vec<GeoId> = owners
        .into_iter()
        .filter(|(_, curve)| out.contains(curve))
        .map(|(part, _)| part)
        .collect();
    out.extend(parts);
    out
}

/// The curve a control point's circle belongs to, and which control point
/// it is.
pub fn pole_of(state: &SketchState, circle: GeoId) -> Option<(GeoId, usize)> {
    let curve = state.constraints.iter().find_map(|c| {
        (c.kind == ConstraintKind::InternalAlignment
            && c.first.geo == circle
            && c.first.pos == PointPos::Mid)
            .then(|| c.second.map(|s| s.geo))
            .flatten()
    })?;
    let (poles, _) = handles(state, curve);
    Some((curve, poles.iter().position(|g| *g == circle)?))
}

/// A curve shown by its control points and all that is part of it (its
/// control points' circles, its knots' points, the legs of its control
/// polygon), from the curve or any of those; `geo` alone for anything
/// else. They move together: none is a snap for another's point.
pub fn family(state: &SketchState, geo: GeoId) -> Vec<GeoId> {
    let legs = legs(state);
    let owner = state.constraints.iter().find_map(|c| {
        (c.kind == ConstraintKind::InternalAlignment && c.first.geo == geo)
            .then(|| c.second.map(|s| s.geo))
            .flatten()
    });
    let curve = legs.get(&geo).map(|(c, _)| *c).or(owner).unwrap_or(geo);
    let (poles, knots) = handles(state, curve);
    if poles.is_empty() && knots.is_empty() {
        return vec![geo];
    }
    let mut out = vec![curve];
    out.extend(poles);
    out.extend(knots);
    out.extend(
        legs.iter()
            .filter(|(_, (c, _))| *c == curve)
            .map(|(leg, _)| *leg),
    );
    out
}

fn constraint(kind: ConstraintKind, first: GeoRef, second: Option<GeoRef>) -> Constraint {
    Constraint {
        id: ConstraintId(0),
        kind,
        first,
        second,
        third: None,
        value: None,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    }
}

fn refs_mut(c: &mut Constraint) -> impl Iterator<Item = &mut GeoRef> {
    [Some(&mut c.first), c.second.as_mut(), c.third.as_mut()]
        .into_iter()
        .flatten()
}

fn refs(c: &Constraint) -> impl Iterator<Item = &GeoRef> {
    [Some(&c.first), c.second.as_ref(), c.third.as_ref()]
        .into_iter()
        .flatten()
}

/// The sketch with curve `geo` replaced by `new`, its control points' and
/// knots' geometry rebuilt to match (when it shows them). `None` when
/// `geo` is not a B-spline of the sketch.
pub fn reshape(state: &SketchState, geo: GeoId, new: &Nurbs) -> Option<SketchState> {
    reshape_mapped(state, geo, new).map(|(out, _)| out)
}

/// [`reshape`], with where each curve of the sketch went: by its old place,
/// its new id, if it stays (a control point's circle that moved does not).
pub fn reshape_mapped(
    state: &SketchState,
    geo: GeoId,
    new: &Nurbs,
) -> Option<(SketchState, Vec<Option<GeoId>>)> {
    let old = Nurbs::of(&state.geometry.get(usize::try_from(geo.0).ok()?)?.geometry)?;
    let (old_poles, old_knots) = handles(state, geo);
    let shown = !old_poles.is_empty();
    let mut out = state.clone();
    out.geometry[geo.0 as usize].geometry = new.geometry();
    if !shown {
        let same = (0..state.geometry.len())
            .map(|i| Some(GeoId(i as i32)))
            .collect();
        return Some((out, same));
    }
    // Which old control point and knot each new one is, where it stayed.
    let mut used = vec![false; old.poles.len()];
    let pole_from: Vec<Option<usize>> = new
        .poles
        .iter()
        .map(|p| {
            let i = (0..old.poles.len())
                .find(|&i| !used[i] && crate::geometry::distance(old.poles[i], *p) <= SAME)?;
            used[i] = true;
            Some(i)
        })
        .collect();
    let (old_values, new_values) = (old.knots(), new.knots());
    let mut used = vec![false; old_values.len()];
    let knot_from: Vec<Option<usize>> = new_values
        .iter()
        .map(|k| {
            let i =
                (0..old_values.len()).find(|&i| !used[i] && (old_values[i] - k).abs() <= SAME)?;
            used[i] = true;
            Some(i)
        })
        .collect();
    let kept_poles: Vec<GeoId> = pole_from
        .iter()
        .flatten()
        .filter_map(|i| old_poles.get(*i).copied())
        .collect();
    let kept_knots: Vec<GeoId> = knot_from
        .iter()
        .flatten()
        .filter_map(|i| old_knots.get(*i).copied())
        .collect();
    let mut gone: Vec<GeoId> = old_poles
        .iter()
        .chain(&old_knots)
        .filter(|g| !kept_poles.contains(g) && !kept_knots.contains(g))
        .copied()
        .collect();
    // The control polygon's legs: a leg goes on where the
    // new polygon has one along its line, the same way (an end's, as a
    // control point is inserted, keeps its direction), with what is on
    // it, held again to the new control points (below); the others go,
    // and new ones join the neighbours left without.
    let mut old_legs: Vec<(GeoId, usize)> = legs(state)
        .into_iter()
        .filter(|(_, (c, _))| *c == geo)
        .map(|(leg, (_, k))| (leg, k))
        .collect();
    old_legs.sort_by_key(|(_, k)| *k);
    let along = |k_old: usize, k_new: usize| -> Option<f64> {
        let (a, b) = (old.poles[k_old], old.poles[k_old + 1]);
        let (p, q) = (new.poles[k_new], new.poles[k_new + 1]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        let off = |r: Point2| ((r[0] - a[0]) * d[1] - (r[1] - a[1]) * d[0]).abs() / len;
        let same_way = (q[0] - p[0]) * d[0] + (q[1] - p[1]) * d[1] > 0.0;
        (len > SAME && off(p) <= LINE && off(q) <= LINE && same_way).then(|| {
            let mid = |x: Point2, y: Point2| [(x[0] + y[0]) / 2.0, (x[1] + y[1]) / 2.0];
            crate::geometry::distance(mid(a, b), mid(p, q))
        })
    };
    let mut taken = vec![false; old_legs.len()];
    let mut kept_legs: Vec<(GeoId, usize)> = Vec::new();
    for k in 0..new.poles.len().saturating_sub(1) {
        let best = (0..old_legs.len())
            .filter(|i| !taken[*i])
            .filter_map(|i| along(old_legs[i].1, k).map(|d| (i, d)))
            .min_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, _)) = best {
            taken[i] = true;
            kept_legs.push((old_legs[i].0, k));
        }
    }
    for (i, (leg, _)) in old_legs.iter().enumerate() {
        if !taken[i] {
            gone.push(*leg);
        }
    }
    let leg_ids: Vec<GeoId> = old_legs.iter().map(|(l, _)| *l).collect();
    // what held a leg to its control points: made again below
    let holds = |c: &Constraint| {
        c.kind == ConstraintKind::Coincident
            && refs(c).any(|r| leg_ids.contains(&r.geo))
            && refs(c).any(|r| r.pos == PointPos::Mid && old_poles.contains(&r.geo))
    };
    out.constraints.retain(|c| !holds(c));
    let handle = |g: &GeoId| old_poles.contains(g) || old_knots.contains(g);
    // The curve's own holds on its handles are made again below, in the
    // new order; what is on what goes, goes.
    out.constraints.retain(|c| {
        let internal = c.kind == ConstraintKind::InternalAlignment
            && c.second.map(|s| s.geo) == Some(geo)
            || matches!(c.kind, ConstraintKind::Equal | ConstraintKind::Other)
                && refs(c).all(|r| handle(&r.geo));
        !internal && !refs(c).any(|r| gone.contains(&r.geo))
    });
    // Renumber what stays, then add the new handles at the end.
    let mut remap: Vec<Option<GeoId>> = vec![None; out.geometry.len()];
    let mut geometry: Vec<GeometryItem> = Vec::new();
    for (i, item) in out.geometry.iter().enumerate() {
        if gone.contains(&item.id) {
            continue;
        }
        let id = GeoId(geometry.len() as i32);
        remap[i] = Some(id);
        geometry.push(GeometryItem { id, ..item.clone() });
    }
    // each entity's geometry goes where it does
    crate::ops::renumber_entities(&mut out, |g| {
        usize::try_from(g.0)
            .ok()
            .and_then(|i| remap.get(i).copied().flatten())
    });
    let moved = |g: GeoId| -> GeoId {
        if g.0 >= 0 {
            remap.get(g.0 as usize).copied().flatten().unwrap_or(g)
        } else {
            g
        }
    };
    for c in &mut out.constraints {
        for r in refs_mut(c) {
            r.geo = moved(r.geo);
        }
    }
    // the user's weight on the first circle, if it had one (FreeCAD adds
    // it to a plain curve's)
    let weighted = state.constraints.iter().any(|c| {
        c.kind == ConstraintKind::Other && c.second.is_none() && old_poles.contains(&c.first.geo)
    });
    let add = |geometry: &mut Vec<GeometryItem>, g: Geometry| {
        let id = GeoId(geometry.len() as i32);
        geometry.push(GeometryItem {
            id,
            geometry: g,
            construction: true,
        });
        id
    };
    let curve = moved(geo);
    let pole_ids: Vec<GeoId> = new
        .poles
        .iter()
        .zip(&pole_from)
        .zip(&new.weights)
        .map(|((p, from), w)| match from.and_then(|i| old_poles.get(i)) {
            Some(g) => moved(*g),
            None => add(
                &mut geometry,
                Geometry::Circle {
                    center: *p,
                    radius: *w,
                },
            ),
        })
        .collect();
    let knot_ids: Vec<GeoId> = new_values
        .iter()
        .zip(&knot_from)
        .map(|(k, from)| {
            let at: Point2 = new.point(*k);
            match from.and_then(|i| old_knots.get(i)) {
                Some(g) => {
                    let id = moved(*g);
                    geometry[id.0 as usize].geometry = Geometry::Point { at };
                    id
                }
                None => add(&mut geometry, Geometry::Point { at }),
            }
        })
        .collect();
    let on_curve = Some(GeoRef {
        geo: curve,
        pos: PointPos::None,
    });
    let mid = |geo| GeoRef {
        geo,
        pos: PointPos::Mid,
    };
    let edge = |geo| GeoRef {
        geo,
        pos: PointPos::None,
    };
    for (k, g) in pole_ids.iter().enumerate() {
        out.constraints.push(constraint(
            ConstraintKind::InternalAlignment,
            mid(*g),
            on_curve,
        ));
        let w = new.weights[k];
        if !weighted {
            continue;
        }
        if k == 0 {
            let mut weight = constraint(ConstraintKind::Other, edge(*g), None);
            weight.value = Some(w);
            out.constraints.push(weight);
        } else if (w - new.weights[0]).abs() <= 1e-9 * w.abs().max(1.0) {
            out.constraints.push(constraint(
                ConstraintKind::Equal,
                edge(*g),
                Some(edge(pole_ids[0])),
            ));
        }
    }
    for g in knot_ids {
        out.constraints.push(constraint(
            ConstraintKind::InternalAlignment,
            GeoRef {
                geo: g,
                pos: PointPos::Start,
            },
            on_curve,
        ));
    }
    // a leg along each pair of neighbours: one kept, moved onto them, else
    // a new one; each held to them
    for k in 0..pole_ids.len().saturating_sub(1) {
        let line = Geometry::Line {
            start: new.poles[k],
            end: new.poles[k + 1],
        };
        let leg = match kept_legs.iter().find(|(_, at)| *at == k) {
            Some((leg, _)) => {
                let leg = moved(*leg);
                geometry[leg.0 as usize].geometry = line;
                leg
            }
            None => add(&mut geometry, line),
        };
        for (pos, pole) in [
            (PointPos::Start, pole_ids[k]),
            (PointPos::End, pole_ids[k + 1]),
        ] {
            out.constraints.push(constraint(
                ConstraintKind::Coincident,
                GeoRef { geo: leg, pos },
                Some(mid(pole)),
            ));
        }
    }
    for (i, c) in out.constraints.iter_mut().enumerate() {
        c.id = ConstraintId(i as u32);
    }
    out.geometry = geometry;
    Some((out, remap))
}

/// A 3D sketch's curve `geo` changed by its control points where it is in
/// space: a control point inserted or deleted,
/// the degree raised or lowered, so an insert or a raise keeps the curve's
/// shape exactly, never moving it, and a delete or a lower comes
/// as near it in space as on a plane. `change` is the plane's maths
/// ([`Nurbs`]'), made to each pair of the curve's coordinates: each is linear
/// in the control points, its weights and knots coming of the curve's weights
/// and knots alone, so both pairs come to the same and together they are the
/// curve changed in space (refused where they do not). The sketch is rebuilt
/// round it as [`reshape`] rebuilds a plane's, each handle where its control
/// point or knot now is. `truth` is the sketch as the engine holds it (its
/// `geometry` the top view); the answer is the same, where each curve of
/// `truth` went (as [`reshape_mapped`]'s), and how far the curve moved (mm).
pub fn reshape_in_space(
    truth: &SketchState,
    geo: GeoId,
    change: impl Fn(&Nurbs) -> Option<Nurbs>,
) -> Option<(SketchState, Vec<Option<GeoId>>, f64)> {
    let seen = |pick: &dyn Fn(&Point3) -> Point2| seen_in_space(truth, geo, pick);
    let xy = change(&seen(&|p| [p[0], p[1]])?)?;
    let z = change(&seen(&|p| [p[2], 0.0])?)?;
    rebuilt_in_space(truth, geo, xy, z)
}

/// A 3D sketch's curve `geo` put in place of by the Bezier on `poles`, in
/// space (Edit Bridge): the sketch rebuilt round it
/// as [`reshape_in_space`] rebuilds it, the curve keeping its id and the
/// relations on it.
pub fn replace_in_space(
    truth: &SketchState,
    geo: GeoId,
    poles: &[Point3],
) -> Option<(SketchState, Vec<Option<GeoId>>, f64)> {
    let n = poles.len().checked_sub(1).filter(|n| *n >= 1)?;
    let flat: Vec<f64> = std::iter::repeat_n(0.0, n + 1)
        .chain(std::iter::repeat_n(1.0, n + 1))
        .collect();
    let curve = |pick: &dyn Fn(&Point3) -> Point2| Nurbs {
        degree: n,
        poles: poles.iter().map(pick).collect(),
        weights: vec![1.0; n + 1],
        flat: flat.clone(),
    };
    rebuilt_in_space(
        truth,
        geo,
        curve(&|p| [p[0], p[1]]),
        curve(&|p| [p[2], 0.0]),
    )
}

/// A 3D sketch's B-spline `geo` seen through `pick`, as a curve on a plane.
fn seen_in_space(
    truth: &SketchState,
    geo: GeoId,
    pick: &dyn Fn(&Point3) -> Point2,
) -> Option<Nurbs> {
    let space = truth.space.as_deref()?;
    let Some(SpaceShape::BSpline {
        poles,
        weights,
        knots,
        multiplicities,
        degree,
    }) = space.geometry.get(usize::try_from(geo.0).ok()?)
    else {
        return None;
    };
    Nurbs::of(&Geometry::BSpline {
        poles: poles.iter().map(pick).collect(),
        weights: weights.clone(),
        knots: knots.clone(),
        multiplicities: multiplicities.clone(),
        degree: *degree,
        periodic: false,
    })
}

/// The sketch rebuilt round curve `geo` of a 3D sketch, now `xy` seen from
/// above and `z` its heights (each pair of its coordinates as a curve on a
/// plane, alike but for their control points).
fn rebuilt_in_space(
    truth: &SketchState,
    geo: GeoId,
    xy: Nurbs,
    z: Nurbs,
) -> Option<(SketchState, Vec<Option<GeoId>>, f64)> {
    let space = truth.space.as_deref()?;
    let i = usize::try_from(geo.0).ok()?;
    let Some(SpaceShape::BSpline {
        poles,
        weights,
        knots,
        multiplicities,
        degree,
    }) = space.geometry.get(i)
    else {
        return None;
    };
    let was_shape = Nurbs3::new(poles, weights, knots, multiplicities, *degree)?;
    let seen = |pick: &dyn Fn(&Point3) -> Point2| seen_in_space(truth, geo, pick);
    let alike = |a: &[f64], b: &[f64]| {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(a, b)| (a - b).abs() <= 1e-9 * a.abs().max(1.0))
    };
    if xy.degree != z.degree || !alike(&xy.flat, &z.flat) || !alike(&xy.weights, &z.weights) {
        return None;
    }
    let poles3: Vec<Point3> = xy
        .poles
        .iter()
        .zip(&z.poles)
        .map(|(p, h)| [p[0], p[1], h[0]])
        .collect();
    // Which control point is which is told on the curve seen along a
    // direction no control leg of a drawn curve lies on, as near to sure as
    // can be: straight down, two control points one above the other would be
    // taken for each other.
    let aslant = |p: &Point3| [p[0] + SKEW[0] * p[2], p[1] + SKEW[1] * p[2]];
    let mut leaning = truth.clone();
    leaning.geometry[i].geometry = seen(&aslant)?.geometry();
    let new_leaning = Nurbs {
        degree: xy.degree,
        poles: poles3.iter().map(aslant).collect(),
        weights: xy.weights.clone(),
        flat: xy.flat.clone(),
    };
    let (out, remap) = reshape_mapped(&leaning, geo, &new_leaning)?;
    let curve = remap.get(i).copied().flatten()?;
    // where each of the new list was in the old one
    let mut was: Vec<Option<usize>> = vec![None; out.geometry.len()];
    for (old, new) in remap.iter().enumerate() {
        if let Some(n) = new.and_then(|n| usize::try_from(n.0).ok())
            && n < was.len()
        {
            was[n] = Some(old);
        }
    }
    let mut shapes: Vec<Option<SpaceShape>> = was
        .iter()
        .map(|w| w.and_then(|w| space.geometry.get(w).cloned()))
        .collect();
    let mut put = |g: GeoId, shape: SpaceShape| {
        if let Some(slot) = usize::try_from(g.0).ok().and_then(|g| shapes.get_mut(g)) {
            *slot = Some(shape);
        }
    };
    let Geometry::BSpline {
        knots,
        multiplicities,
        weights,
        ..
    } = xy.geometry()
    else {
        return None;
    };
    let moved = strays(
        &was_shape,
        &Nurbs3::new(&poles3, &weights, &knots, &multiplicities, xy.degree as u32)?,
    );
    put(
        curve,
        SpaceShape::BSpline {
            poles: poles3.clone(),
            weights: weights.clone(),
            knots,
            multiplicities,
            degree: xy.degree as u32,
        },
    );
    // its handles where its control points and knots are now, in space
    let (pole_ids, knot_ids) = handles(&out, curve);
    for (k, g) in pole_ids.iter().enumerate() {
        put(
            *g,
            SpaceShape::Circle {
                center: poles3[k],
                radius: weights[k],
            },
        );
    }
    for (g, k) in knot_ids.iter().zip(xy.knots()) {
        let ([x, y], [h, _]) = (xy.point(k), z.point(k));
        put(*g, SpaceShape::Point { at: [x, y, h] });
    }
    for (leg, (c, k)) in legs(&out) {
        if c == curve && k + 1 < poles3.len() {
            put(
                leg,
                SpaceShape::Line {
                    start: poles3[k],
                    end: poles3[k + 1],
                },
            );
        }
    }
    // every curve is one kept or a handle placed above: none is guessed at
    let shapes: Vec<SpaceShape> = shapes.into_iter().collect::<Option<_>>()?;
    let mut held = space.clone();
    held.relations = Vec::new();
    // each curve that stays keeps its join and the plane it was drawn on
    if !space.joined.is_empty() {
        held.joined = was
            .iter()
            .map(|w| w.and_then(|w| space.joined.get(w).copied()).unwrap_or(0))
            .collect();
    }
    if !space.drawn.is_empty() {
        held.drawn = was
            .iter()
            .map(|w| w.and_then(|w| space.drawn.get(w).copied().flatten()))
            .collect();
    }
    let mut out = out;
    for (item, shape) in out.geometry.iter_mut().zip(&shapes) {
        item.geometry = shape.top();
    }
    held.geometry = shapes;
    out.space = Some(Box::new(held));
    Some((out, remap, moved))
}

/// The direction [`reshape_in_space`] tells control points apart along: the
/// view's x and y moved by these times the height.
const SKEW: [f64; 2] = [0.4137, 0.2963];

/// How far `new` strays from `old`, in space: the largest distance from a
/// point of it to `old`'s polyline (mm), as [`Nurbs::deviation`] on a plane.
fn strays(old: &Nurbs3, new: &Nurbs3) -> f64 {
    let along = |c: &Nurbs3, n: usize| {
        let (a, b) = c.range();
        (0..=n)
            .map(|i| c.at(a + (b - a) * i as f64 / n as f64))
            .collect::<Vec<Point3>>()
    };
    let line = along(old, 400);
    along(new, 200)
        .into_iter()
        .map(|q| {
            line.windows(2)
                .map(|w| off_segment(q, w[0], w[1]))
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max)
}

fn off_segment(q: Point3, a: Point3, b: Point3) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let r = [q[0] - a[0], q[1] - a[1], q[2] - a[2]];
    let len2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    let t = if len2 > 0.0 {
        ((r[0] * d[0] + r[1] * d[1] + r[2] * d[2]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let e = [r[0] - t * d[0], r[1] - t * d[1], r[2] - t * d[2]];
    (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt()
}

/// The op that puts a 3D sketch's `state`, as the engine holds it
/// ([`reshape_in_space`]'s), in place of the sketch, its curves where they
/// are in space with it.
pub fn restore_in_space(state: SketchState) -> SketchOp {
    SketchOp::Restore {
        geometry: state.geometry,
        constraints: state.constraints,
        external: Some(state.external_links),
        space: state.space,
        entities: Some(state.entities),
        templates: Some(state.templates),
    }
}

/// The op that puts `state` in place of the sketch (the engines' Restore,
/// which keeps every curve's id where its kind stays).
pub fn restore(state: SketchState) -> SketchOp {
    SketchOp::Restore {
        geometry: state.geometry,
        constraints: state.constraints,
        external: None,
        space: None,
        entities: Some(state.entities),
        templates: Some(state.templates),
    }
}

/// What a reshape did to the curve's shape, for the user: nothing, or up
/// to how far it moved (mm).
pub fn moved_by(model: &SketchModel, geo: GeoId, new: &Nurbs) -> f64 {
    model
        .geometry(geo)
        .and_then(|g| Nurbs::of(&g.geometry))
        .map(|old| old.deviation(new))
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spline::by_poles;

    const POLES: [Point2; 5] = [
        [0.0, 0.0],
        [10.0, 20.0],
        [25.0, 25.0],
        [40.0, -5.0],
        [55.0, 10.0],
    ];

    /// A line, then the curve shown by its control points as FreeCAD 26.3
    /// shows it (circles, the weight, knot points), then a dimension on
    /// the second control point's place and a relation on the line.
    fn sketch() -> SketchState {
        let mut s = SketchState::default();
        let mut add = |g: Geometry, construction| {
            let id = GeoId(s.geometry.len() as i32);
            s.geometry.push(GeometryItem {
                id,
                geometry: g,
                construction,
            });
            id
        };
        add(
            Geometry::Line {
                start: [0.0, -20.0],
                end: [50.0, -20.0],
            },
            false,
        );
        let curve = add(by_poles(&POLES).unwrap(), false);
        let poles: Vec<GeoId> = POLES
            .iter()
            .map(|p| {
                add(
                    Geometry::Circle {
                        center: *p,
                        radius: 2.0,
                    },
                    true,
                )
            })
            .collect();
        let knots: Vec<GeoId> = [0.0, 0.5, 1.0]
            .iter()
            .map(|k| {
                add(
                    Geometry::Point {
                        at: Nurbs::of(&by_poles(&POLES).unwrap()).unwrap().point(*k),
                    },
                    true,
                )
            })
            .collect();
        let on = Some(GeoRef {
            geo: curve,
            pos: PointPos::None,
        });
        for (k, g) in poles.iter().enumerate() {
            s.constraints.push(constraint(
                ConstraintKind::InternalAlignment,
                GeoRef {
                    geo: *g,
                    pos: PointPos::Mid,
                },
                on,
            ));
            s.constraints.push(if k == 0 {
                constraint(
                    ConstraintKind::Other,
                    GeoRef {
                        geo: *g,
                        pos: PointPos::None,
                    },
                    None,
                )
            } else {
                constraint(
                    ConstraintKind::Equal,
                    GeoRef {
                        geo: *g,
                        pos: PointPos::None,
                    },
                    Some(GeoRef {
                        geo: poles[0],
                        pos: PointPos::None,
                    }),
                )
            });
        }
        for g in &knots {
            s.constraints.push(constraint(
                ConstraintKind::InternalAlignment,
                GeoRef {
                    geo: *g,
                    pos: PointPos::Start,
                },
                on,
            ));
        }
        let mut dim = constraint(
            ConstraintKind::DistanceX,
            GeoRef {
                geo: GeoId(0),
                pos: PointPos::Start,
            },
            Some(GeoRef {
                geo: poles[1],
                pos: PointPos::Mid,
            }),
        );
        dim.value = Some(10.0);
        s.constraints.push(dim);
        s.constraints.push(constraint(
            ConstraintKind::Horizontal,
            GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            },
            None,
        ));
        s.constraints.push(constraint(
            ConstraintKind::Coincident,
            GeoRef {
                geo: curve,
                pos: PointPos::End,
            },
            Some(GeoRef {
                geo: GeoId(0),
                pos: PointPos::End,
            }),
        ));
        for (i, c) in s.constraints.iter_mut().enumerate() {
            c.id = ConstraintId(i as u32);
        }
        s
    }

    fn circles_on_poles(s: &SketchState, curve: GeoId) {
        let (poles, knots) = handles(s, curve);
        let Some(Geometry::BSpline {
            poles: p, knots: k, ..
        }) = s.geometry.get(curve.0 as usize).map(|g| &g.geometry)
        else {
            panic!("no curve at {curve:?}")
        };
        assert_eq!(poles.len(), p.len(), "a circle per control point");
        assert_eq!(knots.len(), k.len(), "a point per knot");
        for (g, at) in poles.iter().zip(p) {
            match &s.geometry[g.0 as usize].geometry {
                Geometry::Circle { center, .. } => assert_eq!(center, at),
                other => panic!("{other:?}"),
            }
        }
        for (i, item) in s.geometry.iter().enumerate() {
            assert_eq!(item.id, GeoId(i as i32), "ids in order");
        }
        for c in &s.constraints {
            for r in refs(c) {
                assert!(
                    r.geo.0 < 0 || (r.geo.0 as usize) < s.geometry.len(),
                    "{c:?} refers to nothing"
                );
            }
        }
    }

    #[test]
    fn a_control_point_inserted_keeps_the_handles_that_stayed_and_their_relations() {
        let s = sketch();
        let curve = GeoId(1);
        let old = Nurbs::of(&s.geometry[1].geometry).unwrap();
        // on the leg from control point 3 to 4: control points 0, 1 and
        // 4 stay; 2 and 3 give way to three new ones
        let new = old.insert_knot(old.leg_parameter(4, 0.5).unwrap()).unwrap();
        let out = reshape(&s, curve, &new).unwrap();
        circles_on_poles(&out, curve);
        assert_eq!(handles(&out, curve).0.len(), 6);
        assert_eq!(handles(&out, curve).1.len(), 4, "a knot more");
        let dims: Vec<_> = out
            .constraints
            .iter()
            .filter(|c| c.kind == ConstraintKind::DistanceX)
            .collect();
        assert_eq!(
            dims.len(),
            1,
            "the dimension on a control point that stayed"
        );
        let (_, at) = pole_of(&out, dims[0].second.unwrap().geo).unwrap();
        assert_eq!(at, 1);
        assert!(
            out.constraints
                .iter()
                .any(|c| c.kind == ConstraintKind::Coincident && c.first.geo == curve),
            "the end's relation stays"
        );
        // the weight once, an equal per other circle
        assert_eq!(
            out.constraints
                .iter()
                .filter(|c| c.kind == ConstraintKind::Other)
                .count(),
            1
        );
        assert_eq!(
            out.constraints
                .iter()
                .filter(|c| c.kind == ConstraintKind::Equal)
                .count(),
            5
        );
    }

    /// `s` with its curve's control polygon as Show Control Points makes
    /// it: a construction line along each leg, held end to
    /// end to the control points' centres; and a relation on the first.
    fn with_legs(mut s: SketchState, curve: GeoId) -> SketchState {
        let (poles, _) = handles(&s, curve);
        let mid = |geo| GeoRef {
            geo,
            pos: PointPos::Mid,
        };
        for w in poles.windows(2) {
            let centre = |g: GeoId| match s.geometry[g.0 as usize].geometry {
                Geometry::Circle { center, .. } => center,
                _ => unreachable!(),
            };
            let id = GeoId(s.geometry.len() as i32);
            let (start, end) = (centre(w[0]), centre(w[1]));
            s.geometry.push(GeometryItem {
                id,
                geometry: Geometry::Line { start, end },
                construction: true,
            });
            for (pos, pole) in [(PointPos::Start, w[0]), (PointPos::End, w[1])] {
                s.constraints.push(constraint(
                    ConstraintKind::Coincident,
                    GeoRef { geo: id, pos },
                    Some(mid(pole)),
                ));
            }
        }
        let first = *legs(&s).iter().find(|(_, (_, k))| *k == 0).unwrap().0;
        s.constraints.push(constraint(
            ConstraintKind::Parallel,
            GeoRef {
                geo: first,
                pos: PointPos::None,
            },
            Some(GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            }),
        ));
        for (i, c) in s.constraints.iter_mut().enumerate() {
            c.id = ConstraintId(i as u32);
        }
        s
    }

    /// The legs are found as the curve's, each in its
    /// place; a control point inserted keeps a leg between two that stay
    /// next to each other, and what is on it, and joins the new ones.
    #[test]
    fn the_control_polygons_legs_follow_its_control_points() {
        let curve = GeoId(1);
        let s = with_legs(sketch(), curve);
        let found = legs(&s);
        let mut places: Vec<usize> = found
            .values()
            .map(|(c, k)| {
                assert_eq!(*c, curve);
                *k
            })
            .collect();
        places.sort();
        assert_eq!(places, [0, 1, 2, 3]);
        let model = SketchModel::new(s.clone());
        let leg = *found.keys().next().unwrap();
        assert!(model.is_control_leg(leg) && model.is_curve_part(leg));
        assert!(!model.is_control_leg(GeoId(0)), "the sketch's own line");
        let holds = s
            .constraints
            .iter()
            .filter(|c| model.is_internal_constraint(c) && c.kind == ConstraintKind::Coincident)
            .count();
        assert_eq!(holds, 8, "what holds the legs is the curve's");
        // on the leg from control point 3 to 4: 0, 1 and 4 stay
        let old = Nurbs::of(&s.geometry[1].geometry).unwrap();
        let new = old.insert_knot(old.leg_parameter(4, 0.5).unwrap()).unwrap();
        let out = reshape(&s, curve, &new).unwrap();
        circles_on_poles(&out, curve);
        let after = legs(&out);
        assert_eq!(after.len(), new.poles.len() - 1, "a leg between each two");
        let first = after.iter().find(|(_, (_, k))| *k == 0).unwrap().0;
        assert!(
            out.constraints
                .iter()
                .any(|c| c.kind == ConstraintKind::Parallel && c.first.geo == *first),
            "the first leg stayed, and its relation"
        );
        for (leg, (_, k)) in &after {
            let Geometry::Line { start, end } = out.geometry[leg.0 as usize].geometry else {
                panic!("{leg:?}")
            };
            assert_eq!((start, end), (new.poles[*k], new.poles[k + 1]));
        }
        // on the first leg: control point 1 moves along it, and the leg
        // goes on along its line, its relation with it (an end's tangency
        // kept as control points are added)
        let new = old.insert_knot(old.leg_parameter(1, 0.5).unwrap()).unwrap();
        assert_ne!(new.poles[1], old.poles[1], "control point 1 moved");
        let out = reshape(&s, curve, &new).unwrap();
        circles_on_poles(&out, curve);
        let after = legs(&out);
        assert_eq!(after.len(), new.poles.len() - 1);
        let first = after.iter().find(|(_, (_, k))| *k == 0).unwrap().0;
        assert!(
            out.constraints
                .iter()
                .any(|c| c.kind == ConstraintKind::Parallel && c.first.geo == *first),
            "the first leg went on along its line, its relation with it"
        );
        let model = SketchModel::new(out.clone());
        assert_eq!(
            out.constraints
                .iter()
                .filter(|c| model.is_internal_constraint(c) && c.kind == ConstraintKind::Coincident)
                .count(),
            2 * after.len(),
            "each leg held to its two control points, once"
        );
    }

    #[test]
    fn a_control_point_deleted_takes_what_was_on_it() {
        let s = sketch();
        let curve = GeoId(1);
        let old = Nurbs::of(&s.geometry[1].geometry).unwrap();
        let new = old.without_pole(1).unwrap();
        let out = reshape(&s, curve, &new).unwrap();
        circles_on_poles(&out, curve);
        assert_eq!(handles(&out, curve).0.len(), 4);
        assert!(
            !out.constraints
                .iter()
                .any(|c| c.kind == ConstraintKind::DistanceX),
            "the dimension went with its control point"
        );
        assert!(
            out.constraints
                .iter()
                .any(|c| c.kind == ConstraintKind::Horizontal && c.first.geo == GeoId(0)),
            "the rest of the sketch stays"
        );
    }

    #[test]
    fn a_rational_curve_keeps_its_weights_on_its_circles() {
        // a quarter of a circle of radius 10, its control points shown as
        // FreeCAD shows them: each circle's radius its weight, the weight
        // on the first, an equal only from the last (the same weight)
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let arc = Geometry::BSpline {
            poles: vec![[10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            weights: vec![1.0, w, 1.0],
            knots: vec![0.0, 1.0],
            multiplicities: vec![3, 3],
            degree: 2,
            periodic: false,
        };
        let mut s = SketchState::default();
        s.geometry.push(GeometryItem {
            id: GeoId(0),
            geometry: arc.clone(),
            construction: false,
        });
        let edge = |geo| GeoRef {
            geo,
            pos: PointPos::None,
        };
        for (k, (p, r)) in [[10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
            .into_iter()
            .zip([1.0, w, 1.0])
            .enumerate()
        {
            let g = GeoId(k as i32 + 1);
            s.geometry.push(GeometryItem {
                id: g,
                geometry: Geometry::Circle {
                    center: p,
                    radius: r,
                },
                construction: true,
            });
            s.constraints.push(constraint(
                ConstraintKind::InternalAlignment,
                GeoRef {
                    geo: g,
                    pos: PointPos::Mid,
                },
                Some(edge(GeoId(0))),
            ));
        }
        let mut weight = constraint(ConstraintKind::Other, edge(GeoId(1)), None);
        weight.value = Some(1.0);
        s.constraints.push(weight);
        s.constraints.push(constraint(
            ConstraintKind::Equal,
            edge(GeoId(3)),
            Some(edge(GeoId(1))),
        ));
        let old = Nurbs::of(&arc).unwrap();
        for new in [old.insert_knot(0.5).unwrap(), old.elevated().unwrap()] {
            let out = reshape(&s, GeoId(0), &new).unwrap();
            let (poles, _) = handles(&out, GeoId(0));
            let radius = |g: GeoId| match out.geometry[g.0 as usize].geometry {
                Geometry::Circle { radius, .. } => radius,
                _ => panic!("no circle"),
            };
            for (g, w) in poles.iter().zip(&new.weights) {
                assert!(
                    (radius(*g) - w).abs() < 1e-12,
                    "a circle's radius is its weight"
                );
            }
            let weight_of = |g: GeoId| new.weights[poles.iter().position(|p| *p == g).unwrap()];
            let equals: Vec<&Constraint> = out
                .constraints
                .iter()
                .filter(|c| c.kind == ConstraintKind::Equal)
                .collect();
            // only the last control point's weight is the first's
            assert_eq!(equals.len(), 1, "{:?}", new.weights);
            for c in equals {
                let (a, b) = (c.first.geo, c.second.unwrap().geo);
                assert!((weight_of(a) - weight_of(b)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn a_curve_without_its_control_points_shown_just_changes() {
        let mut s = SketchState::default();
        s.geometry.push(GeometryItem {
            id: GeoId(0),
            geometry: by_poles(&POLES).unwrap(),
            construction: false,
        });
        let new = Nurbs::of(&s.geometry[0].geometry)
            .unwrap()
            .elevated()
            .unwrap();
        let out = reshape(&s, GeoId(0), &new).unwrap();
        assert_eq!(out.geometry.len(), 1);
        assert_eq!(out.geometry[0].geometry, new.geometry());
        assert!(reshape(&s, GeoId(3), &new).is_none());
    }

    /// A curve shown by its control points is one family,
    /// found from the curve or any of its circles, knots' points and legs;
    /// a dragged point of any of them moves all of it (never a snap for
    /// it), and whatever is coincident with it, and nothing else.
    #[test]
    fn a_curve_and_its_handles_move_together() {
        use crate::autoconstrain::moving_with;
        let curve = GeoId(1);
        let s = with_legs(sketch(), curve);
        let (poles, knots) = handles(&s, curve);
        let mut all = vec![curve];
        all.extend(&poles);
        all.extend(&knots);
        all.extend(legs(&s).into_keys());
        all.sort_by_key(|g| g.0);
        assert_eq!(all.len(), 1 + 5 + 3 + 4);
        let sorted = |mut v: Vec<GeoId>| {
            v.sort_by_key(|g| g.0);
            v
        };
        for from in &all {
            assert_eq!(sorted(family(&s, *from)), all, "from {from:?}");
        }
        assert_eq!(family(&s, GeoId(0)), [GeoId(0)], "the line is its own");
        let at = |geo, pos| GeoRef { geo, pos };
        // the curve's start: the family alone (the line is on its end)
        assert_eq!(sorted(moving_with(&s, at(curve, PointPos::Start))), all);
        // its end is coincident with the line's: the line goes too
        let mut with_line = all.clone();
        with_line.insert(0, GeoId(0));
        assert_eq!(sorted(moving_with(&s, at(curve, PointPos::End))), with_line);
        // a control point's centre (a leg on it, its circle the curve's)
        assert_eq!(sorted(moving_with(&s, at(poles[2], PointPos::Mid))), all);
        // a leg's end, through the circle it is coincident with (the third
        // leg's: the second control point has a dimension to the line)
        let leg = *legs(&s).iter().find(|(_, (_, k))| *k == 2).unwrap().0;
        assert_eq!(sorted(moving_with(&s, at(leg, PointPos::End))), all);
        // the second control point's centre takes the line too: a
        // dimension ties it there
        let mut dimensioned = all.clone();
        dimensioned.insert(0, GeoId(0));
        assert_eq!(
            sorted(moving_with(&s, at(poles[1], PointPos::Mid))),
            dimensioned
        );
    }
}
