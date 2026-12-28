//! A copy of the model's geometry in a sketch (Project Geometry's), held to
//! what it is a copy of by relations (the engine's `holds`), with its ends
//! made free to slide along it: a whole edge
//! projected is then cut back by dragging an end inward to the stretch
//! wanted, or carried on past its end along the line or circle it lies on.
//! The engine and the mock kernel free an end as a drag of it begins, in
//! the drag's own undo step; the app holds it again where it is dropped on
//! the end it came from.
//!
//! An end is free when nothing of the sketch is attached to it: no relation
//! but its hold names it, and no other curve of the sketch ends where it is
//! (a chain of edges projected stays joined). Lines, on a plane and in a 3D
//! sketch, and arcs on a plane; a spline (every round edge in a 3D sketch)
//! is held pole for pole and keeps its ends.
//!
//! Each end freed adds one to the sketch's degrees of freedom, with nothing
//! redundant:
//! - a line's end held by Coincident to its edge's end is held on the edge
//!   instead (Point on Curve: on the line, past its ends too);
//! - an arc is held by its two ends and its centre along the chord's
//!   bisector. One end freed, it is held by its centre and its other end;
//!   both, by its centre and its radius (Equal).

use crate::autoconstrain::constraint;
use crate::model::SketchModel;
use cad_protocol::sketch::{
    Constraint, ConstraintKind as K, GeoId, GeoRef, Geometry, Point2, Point3, PointPos, SketchOp,
    SketchState, SpaceShape,
};

/// The ops that free `end` of a copy held to the model to slide along what it
/// is a copy of; None when it is no end of such a copy, something of the
/// sketch is attached to it, or it is not of a kind that slides.
pub fn free_end(state: &SketchState, end: GeoRef) -> Option<Vec<SketchOp>> {
    let own = own_geometry(state, end)?;
    let (h, x) = hold_at(state, end)?;
    let others = state
        .constraints
        .iter()
        .enumerate()
        .any(|(i, c)| i != h && names(c, end));
    if others || joined(state, end) {
        return None;
    }
    let ext = external_geometry(state, x.geo)?;
    if !copy_of(state, end, x.geo) {
        return None;
    }
    match (own, ext) {
        (Geometry::Line { .. }, Geometry::Line { .. }) => Some(vec![
            delete(h),
            constraint(K::PointOnCurve, &[end, edge(x.geo)], None),
        ]),
        (Geometry::Arc { .. }, Geometry::Arc { .. }) if state.space.is_none() => {
            let mid = at(end.geo, PointPos::Mid);
            let ext_mid = at(x.geo, PointPos::Mid);
            if let Some(b) = find(state, |c| {
                matches!(c.kind, K::DistanceX | K::DistanceY) && pair(c, mid, ext_mid)
            }) {
                // as projected: its centre held as it is, its other end kept
                let mut out = vec![];
                for i in descending(h, b) {
                    out.push(delete(i));
                }
                out.push(constraint(K::Coincident, &[mid, ext_mid], None));
                return Some(out);
            }
            // its other end freed before: its radius held as its edge's
            centre_held(state, end.geo, x.geo)?;
            Some(vec![
                delete(h),
                constraint(K::Equal, &[edge(end.geo), edge(x.geo)], None),
            ])
        }
        _ => None,
    }
}

/// [`free_end`], applied to `state`: whether `end` was freed.
pub fn free(state: &mut SketchState, end: GeoRef) -> bool {
    let Some(ops) = free_end(state, end) else {
        return false;
    };
    let mut journal = crate::ops::NoJournal;
    let mut bind = |_: &mut SketchState, _: cad_protocol::sketch::ConstraintId, _| Ok(());
    let mut ctx = crate::ops::Ctx {
        journal: &mut journal,
        expression: &mut bind,
        links: crate::ops::Refusal::NotBuilt(cad_words::Text::verbatim("links")),
        picked: vec![],
        plane: None,
    };
    crate::ops::apply(state, ops, &mut ctx).is_ok()
}

/// The edge of the model a freed `end` slides along: what a drop on it adds
/// nothing to.
pub fn held_on(state: &SketchState, end: GeoRef) -> Option<GeoId> {
    own_geometry(state, end)?;
    let on = |c: &Constraint| -> Option<GeoId> {
        let x = if c.first == end { c.second? } else { c.first };
        (c.kind == K::PointOnCurve
            && (c.first == end || c.second == Some(end))
            && x.pos == PointPos::None
            && x.geo.is_external())
        .then_some(x.geo)
    };
    if let Some(g) = state.constraints.iter().find_map(on) {
        return Some(g);
    }
    // an arc's end: on the circle its centre and its other end or its
    // radius hold it to
    if hold_at(state, end).is_some() {
        return None;
    }
    state.constraints.iter().find_map(|c| {
        let x = if c.first.geo == end.geo {
            c.second?
        } else {
            c.first
        };
        (x.geo.is_external() && centre_held(state, end.geo, x.geo).is_some()).then_some(x.geo)
    })
}

/// The relation holding arc `g`'s centre on external `e`'s: Coincident of the
/// centres, which the sketch keeps as Concentric of the curves.
fn centre_held(state: &SketchState, g: GeoId, e: GeoId) -> Option<usize> {
    find(state, |c| {
        (c.kind == K::Coincident && pair(c, at(g, PointPos::Mid), at(e, PointPos::Mid)))
            || (c.kind == K::Concentric && pair(c, edge(g), edge(e)))
    })
}

/// The ops that hold a freed `end` again on `x`, an end of the edge it slides
/// along: as it was projected, when it is dropped there.
pub fn hold_again(state: &SketchState, end: GeoRef, x: GeoRef) -> Option<Vec<SketchOp>> {
    let own = own_geometry(state, end)?;
    if held_on(state, end) != Some(x.geo) || !matches!(x.pos, PointPos::Start | PointPos::End) {
        return None;
    }
    let ext = external_geometry(state, x.geo)?;
    let hold = constraint(K::Coincident, &[end, x], None);
    match (own, ext) {
        (Geometry::Line { .. }, Geometry::Line { .. }) => {
            let i = find(state, |c| {
                c.kind == K::PointOnCurve && pair(c, end, edge(x.geo))
            })?;
            Some(vec![delete(i), hold])
        }
        (Geometry::Arc { .. }, Geometry::Arc { .. }) => {
            let mid = at(end.geo, PointPos::Mid);
            let ext_mid = at(x.geo, PointPos::Mid);
            // both were free: its centre and this end hold it
            if let Some(q) = find(state, |c| {
                c.kind == K::Equal && pair(c, edge(end.geo), edge(x.geo))
            }) {
                return Some(vec![delete(q), hold]);
            }
            // the other end held: as projected, its centre along the bisector
            let m = centre_held(state, end.geo, x.geo)?;
            let a = crate::geometry::point_of(ext, PointPos::Start)?;
            let b = crate::geometry::point_of(ext, PointPos::End)?;
            let along = if (b[1] - a[1]).abs() >= (b[0] - a[0]).abs() {
                K::DistanceX
            } else {
                K::DistanceY
            };
            Some(vec![
                delete(m),
                hold,
                constraint(along, &[mid, ext_mid], Some(0.0)),
            ])
        }
        _ => None,
    }
}

/// What a freed `end` dropped on a snap takes of the snap's relations `ops`
/// (`autoconstrain::for_point`'s): one to the edge it slides along (the
/// external, or the model's edge drawn under the sketch where it is the same
/// curve) stands in for its hold, or is none where the hold says it already
/// (on the edge), so nothing is redundant. Worked out on the sketch as the
/// engine has it once the drag began, the end freed.
pub fn on_drop(model: &SketchModel, end: GeoRef, ops: Vec<SketchOp>) -> Vec<SketchOp> {
    let mut freed = model.state.clone();
    if held_on(&freed, end).is_none() && !free(&mut freed, end) {
        // held at its edge's end still (joined to another curve there, or of
        // a kind that does not slide), it did not move: a relation to the
        // model or an axis, which do not move either, holds nothing more (the
        // edge, or another edge meeting it there), where one to a curve of
        // the sketch brings that curve to it
        if hold_at(&freed, end).is_none() {
            return ops;
        }
        return ops
            .into_iter()
            .filter(|op| {
                !matches!(op, SketchOp::AddConstraint {
                    first,
                    second: Some(s),
                    ..
                } if *first == end && (s.geo.is_external() || s.geo.is_axis()))
            })
            .collect();
    }
    let Some(ext) = held_on(&freed, end) else {
        return ops;
    };
    let mut out = vec![];
    for op in ops {
        let SketchOp::AddConstraint {
            kind,
            first,
            second: Some(x),
            third: None,
            value,
            driving,
            picked_first,
        } = op.clone()
        else {
            out.push(op);
            continue;
        };
        let found = match kind {
            K::Coincident => end_of_external(model, &freed, x, ext),
            _ => as_external(model, &freed, x, ext),
        };
        let Some(x) = found.filter(|_| first == end) else {
            out.push(op);
            continue;
        };
        let op = SketchOp::AddConstraint {
            kind,
            first,
            second: Some(x),
            third: None,
            value,
            driving,
            picked_first,
        };
        match kind {
            // on the edge it is held on already
            K::PointOnCurve => {}
            // back on the end it came from: held there as projected
            K::Coincident if x.pos != PointPos::Mid => {
                out.extend(hold_again(&freed, end, x).unwrap_or_default())
            }
            // the middle of the line it is on: held there
            K::Midpoint => match find(&freed, |c| {
                c.kind == K::PointOnCurve && pair(c, end, edge(ext))
            }) {
                Some(i) => {
                    out.push(delete(i));
                    out.push(op);
                }
                None => out.push(op),
            },
            _ => out.push(op),
        }
    }
    out
}

/// `x` as external `ext` it stands for: itself, or the model's edge drawn
/// under the sketch (an underlay curve a snap lands on) where it is the same
/// curve, its ends matched by where they are.
fn as_external(model: &SketchModel, state: &SketchState, x: GeoRef, ext: GeoId) -> Option<GeoRef> {
    if x.geo == ext {
        return Some(x);
    }
    crate::model::underlay_index(x.geo)?;
    let u = &model.geometry(x.geo)?.geometry;
    let e = external_geometry(state, ext)?;
    if !crate::geometry::same_curve(u, e, 1e-6) {
        return None;
    }
    let pos = match x.pos {
        PointPos::Start | PointPos::End => {
            let p = crate::geometry::point_of(u, x.pos)?;
            [PointPos::Start, PointPos::End].into_iter().find(|q| {
                crate::geometry::point_of(e, *q)
                    .is_some_and(|r| crate::geometry::distance(p, r) <= 1e-6)
            })?
        }
        pos => pos,
    };
    Some(GeoRef { geo: ext, pos })
}

/// Point `x` as an end of external `ext` where it is one: the model's
/// vertex there, whichever of its edges a snap took it from.
fn end_of_external(
    model: &SketchModel,
    state: &SketchState,
    x: GeoRef,
    ext: GeoId,
) -> Option<GeoRef> {
    if !matches!(x.pos, PointPos::Start | PointPos::End) || !x.geo.is_external() {
        return None;
    }
    let p = model.point(x.geo, x.pos)?;
    let e = external_geometry(state, ext)?;
    [PointPos::Start, PointPos::End]
        .into_iter()
        .find(|q| {
            crate::geometry::point_of(e, *q)
                .is_some_and(|r| crate::geometry::distance(p, r) <= 1e-6)
        })
        .map(|pos| GeoRef { geo: ext, pos })
}

/// Whether the curve `end` is an end of is a copy of external `ext` (a stretch
/// of it): a line on its line whose other end is held to it too (on its end
/// or on it), an arc on its circle. A line of the user's drawn from the
/// model's vertex is not one, and keeps its end where it was held.
fn copy_of(state: &SketchState, end: GeoRef, ext: GeoId) -> bool {
    let (Some(own), Some(e)) = (own_geometry(state, end), external_geometry(state, ext)) else {
        return false;
    };
    let tol = 1e-6;
    let other = GeoRef {
        geo: end.geo,
        pos: if end.pos == PointPos::Start {
            PointPos::End
        } else {
            PointPos::Start
        },
    };
    // the other end held to the edge too: on its end or on it
    let other_held = || {
        state.constraints.iter().any(|c| {
            (c.kind == K::PointOnCurve && pair(c, other, edge(ext)))
                || (c.kind == K::Coincident
                    && [PointPos::Start, PointPos::End]
                        .into_iter()
                        .any(|p| pair(c, other, at(ext, p))))
        })
    };
    // in a 3D sketch, where the curves are in space
    if let Some(space) = state.space.as_deref() {
        let own = usize::try_from(end.geo.0)
            .ok()
            .and_then(|i| space.geometry.get(i));
        let e = usize::try_from(-3 - ext.0)
            .ok()
            .and_then(|i| space.external.get(i));
        let (Some(SpaceShape::Line { start: a, end: b }), Some(SpaceShape::Line { start, end: f })) =
            (own, e)
        else {
            return false;
        };
        let sub = |p: &Point3, q: &Point3| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
        let d = sub(f, start);
        let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let off = |p: &Point3| {
            let q = sub(p, start);
            let x = [
                q[1] * d[2] - q[2] * d[1],
                q[2] * d[0] - q[0] * d[2],
                q[0] * d[1] - q[1] * d[0],
            ];
            (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() / n.max(1e-300)
        };
        return n >= tol && off(a) <= tol * (1.0 + n) && off(b) <= tol * (1.0 + n) && other_held();
    }
    match (own, e) {
        (Geometry::Line { start: a, end: b }, Geometry::Line { start, end: f }) => {
            let d = crate::geometry::sub(*f, *start);
            let n = crate::geometry::length(d);
            let off = |p: &Point2| {
                let q = crate::geometry::sub(*p, *start);
                (q[0] * d[1] - q[1] * d[0]).abs() / n.max(1e-300)
            };
            n >= tol && off(a) <= tol * (1.0 + n) && off(b) <= tol * (1.0 + n) && other_held()
        }
        (
            Geometry::Arc {
                center: c0,
                radius: r0,
                ..
            },
            Geometry::Arc {
                center: c1,
                radius: r1,
                ..
            },
        ) => {
            crate::geometry::distance(*c0, *c1) <= tol * (1.0 + r1)
                && (r0 - r1).abs() <= tol * (1.0 + r1)
        }
        _ => false,
    }
}

/// `end`'s curve, when it is the sketch's own and `end` one of its ends.
fn own_geometry(state: &SketchState, end: GeoRef) -> Option<&Geometry> {
    if !matches!(end.pos, PointPos::Start | PointPos::End) {
        return None;
    }
    let i = usize::try_from(end.geo.0).ok()?;
    state.geometry.get(i).map(|g| &g.geometry)
}

fn external_geometry(state: &SketchState, geo: GeoId) -> Option<&Geometry> {
    if !geo.is_external() {
        return None;
    }
    let i = usize::try_from(-3 - geo.0).ok()?;
    state.external.get(i).map(|g| &g.geometry)
}

/// The relation holding `end` on an end of an external, and that end.
fn hold_at(state: &SketchState, end: GeoRef) -> Option<(usize, GeoRef)> {
    state.constraints.iter().enumerate().find_map(|(i, c)| {
        if c.kind != K::Coincident || c.third.is_some() {
            return None;
        }
        let x = if c.first == end {
            c.second?
        } else if c.second == Some(end) {
            c.first
        } else {
            return None;
        };
        (x.geo.is_external() && matches!(x.pos, PointPos::Start | PointPos::End)).then_some((i, x))
    })
}

/// Whether another curve of the sketch ends where `end` is.
fn joined(state: &SketchState, end: GeoRef) -> bool {
    let me = end.geo.0 as usize;
    if let Some(space) = state.space.as_deref() {
        let Some(p) = space.geometry.get(me).and_then(|s| space_end(s, end.pos)) else {
            return true;
        };
        let near = |q: Point3| {
            let d = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)).sqrt();
            d <= 1e-6 * (1.0 + p.iter().map(|v| v.abs()).fold(0.0, f64::max))
        };
        return space.geometry.iter().enumerate().any(|(i, s)| {
            i != me
                && [PointPos::Start, PointPos::End]
                    .into_iter()
                    .filter_map(|pos| space_end(s, pos))
                    .any(near)
        });
    }
    let Some(p) = state
        .geometry
        .get(me)
        .and_then(|g| crate::geometry::point_of(&g.geometry, end.pos))
    else {
        return true;
    };
    let tol = 1e-6 * (1.0 + p[0].abs().max(p[1].abs()));
    state.geometry.iter().enumerate().any(|(i, g)| {
        i != me
            && [PointPos::Start, PointPos::End]
                .into_iter()
                .filter_map(|pos| crate::geometry::point_of(&g.geometry, pos))
                .any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) <= tol)
    })
}

/// A 3D sketch's curve's end, or its point.
fn space_end(s: &SpaceShape, pos: PointPos) -> Option<Point3> {
    match (s, pos) {
        (SpaceShape::Point { at }, PointPos::Start) => Some(*at),
        (SpaceShape::Line { start, .. } | SpaceShape::Arc { start, .. }, PointPos::Start) => {
            Some(*start)
        }
        (SpaceShape::Line { end, .. } | SpaceShape::Arc { end, .. }, PointPos::End) => Some(*end),
        (SpaceShape::BSpline { poles, .. }, PointPos::Start) => poles.first().copied(),
        (SpaceShape::BSpline { poles, .. }, PointPos::End) => poles.last().copied(),
        _ => None,
    }
}

/// Whether relation `c` names `r`, as any of its references.
fn names(c: &Constraint, r: GeoRef) -> bool {
    c.first == r || c.second == Some(r) || c.third == Some(r)
}

/// Whether relation `c` is between `a` and `b`, either way round.
fn pair(c: &Constraint, a: GeoRef, b: GeoRef) -> bool {
    c.third.is_none()
        && ((c.first == a && c.second == Some(b)) || (c.first == b && c.second == Some(a)))
}

fn find(state: &SketchState, f: impl Fn(&Constraint) -> bool) -> Option<usize> {
    state.constraints.iter().position(f)
}

/// Two relations' places, the later first, so taking out one leaves the
/// other where it was.
fn descending(a: usize, b: usize) -> [usize; 2] {
    if a > b { [a, b] } else { [b, a] }
}

fn delete(i: usize) -> SketchOp {
    SketchOp::DeleteConstraint {
        constraint: cad_protocol::sketch::ConstraintId(i as u32),
    }
}

fn edge(geo: GeoId) -> GeoRef {
    GeoRef {
        geo,
        pos: PointPos::None,
    }
}

fn at(geo: GeoId, pos: PointPos) -> GeoRef {
    GeoRef { geo, pos }
}
