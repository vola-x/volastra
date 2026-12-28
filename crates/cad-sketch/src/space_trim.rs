//! Trim in a 3D sketch: Power Trim
//! on the Curves' curves (and a 3D Sketch's), crossings found where the view
//! sees them, so curves that meet in space and curves that only cross as the
//! view looks along them both trim.
//!
//! The sketch's Trim (`edit::trim_at`) works out what goes on the lens, the
//! sketch as the view sees it; here each plan is carried onto the curves where
//! they are: every place it cuts at is found on the true curve where the view
//! sees it (`space::on_shape_at`), and the curve kept is the true curve's piece
//! between them (a line's, an arc's on its circle, a B-spline's own piece, the
//! shape it was). An end cut where another curve really passes through it in
//! space is held there (Coincident at that curve's end, else Point on Curve); one
//! where they only cross as seen is held to nothing, as nothing is there. What
//! held the end that went goes, as on a plane.

use crate::edit::{self, TrimPlan};
use crate::model::SketchModel;
use crate::space::{Lens, on_shape_at, shape_of};
use crate::spline::{Nurbs, Nurbs3};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Point2, Point3, PointPos, SketchOp,
    SketchState, SpaceShape, pending_geo,
};
use std::collections::BTreeSet;

/// How near in space a cut end and the curve crossing it are to meet there.
const MEET: f64 = 1e-5;

fn sub(a: Point3, b: Point3) -> Point3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn far(a: Point3, b: Point3) -> f64 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// The batch that trims each of `trims` (a curve and where it was clicked or
/// stroked, on the lens) in a 3D sketch `truth`, which `seen` is as `lens`
/// sees it: starts with an `OnPlane`. Nothing where none of them trims.
pub fn trim_ops(
    truth: &SketchState,
    seen: &SketchModel,
    lens: &Lens,
    trims: &[(GeoId, Point2)],
) -> Vec<SketchOp> {
    let Some(space) = truth.space.as_deref() else {
        return vec![];
    };
    let mut trims = trims.to_vec();
    trims.sort_by_key(|t| std::cmp::Reverse(t.0));
    trims.dedup_by_key(|t| t.0);
    let mut deleted: Vec<GeoId> = vec![];
    let mut dropped: BTreeSet<ConstraintId> = BTreeSet::new();
    let mut shapes: Vec<SketchOp> = vec![];
    let mut late: Vec<SketchOp> = vec![];
    let mut drawn: Vec<SketchOp> = vec![];
    // the curves of a join a trim changed, and a piece it split off, by the
    // join they were in
    let mut rejoin: Vec<(u32, GeoId)> = vec![];
    let join_of = |geo: GeoId| {
        usize::try_from(geo.0)
            .ok()
            .and_then(|i| space.joined.get(i))
            .copied()
            .filter(|n| *n != 0)
    };
    let mut added = 0usize;
    let constraints = &truth.constraints;
    // what holds `end` of `geo` (and a line's length, which a cut changes)
    let at_end = |geo: GeoId, end: PointPos| -> Vec<&Constraint> {
        let line = matches!(own(space, geo), Some(SpaceShape::Line { .. }));
        constraints
            .iter()
            .filter(|c| {
                refs(c).any(|r| r.geo == geo && r.pos == end)
                    || (line
                        && c.kind == ConstraintKind::Distance
                        && c.second.is_none()
                        && c.first.geo == geo)
            })
            .collect()
    };
    for (geo, at) in trims {
        let Some(t) = edit::trim_at(seen, geo, at) else {
            continue;
        };
        let Some(shape) = own(space, geo) else {
            continue;
        };
        let construction = truth
            .geometry
            .iter()
            .find(|g| g.id == geo)
            .is_some_and(|g| g.construction);
        // a whole circle cut twice opens into the arc that stays, however the view sees it
        if let SpaceShape::WholeCircle { .. } = shape {
            match opened(seen, lens, shape, geo, &t.plan) {
                Some(Opened::Gone) => deleted.push(geo),
                Some(Opened::Arc {
                    arc,
                    start_by,
                    end_by,
                }) => {
                    for (pos, by) in [(PointPos::Start, start_by), (PointPos::End, end_by)] {
                        if let Some(p) = end_of(&arc, pos) {
                            late.extend(hold(truth, lens, GeoRef { geo, pos }, p, by));
                        }
                    }
                    shapes.push(SketchOp::SetSpace { geo, shape: arc });
                }
                None => {}
            }
            continue;
        }
        match t.plan {
            TrimPlan::Delete => deleted.push(geo),
            TrimPlan::Shorten { end, to, by } => {
                let (from, upto) = match end {
                    PointPos::Start => (Some(to), None),
                    _ => (None, Some(to)),
                };
                let Some(kept) = piece(shape, lens, from, upto) else {
                    continue;
                };
                dropped.extend(at_end(geo, end).into_iter().map(|c| c.id));
                if let Some(p) = end_of(&kept, end) {
                    late.extend(hold(truth, lens, GeoRef { geo, pos: end }, p, by));
                }
                shapes.push(SketchOp::SetSpace { geo, shape: kept });
                if let Some(n) = join_of(geo) {
                    rejoin.push((n, geo));
                }
            }
            TrimPlan::Split {
                first,
                first_by,
                second,
                second_by,
            } => {
                let (Some(a), Some(b)) = (
                    piece(shape, lens, None, Some(first)),
                    piece(shape, lens, Some(second), None),
                ) else {
                    continue;
                };
                let new = pending_geo(added);
                added += 1;
                // what held the old end holds the new piece's end
                for c in at_end(geo, PointPos::End) {
                    dropped.insert(c.id);
                    if refs(c).any(|r| r.geo == geo && r.pos == PointPos::End) {
                        let to_new = |r: GeoRef| match r {
                            GeoRef {
                                geo: g,
                                pos: PointPos::End,
                            } if g == geo => GeoRef {
                                geo: new,
                                pos: r.pos,
                            },
                            r => r,
                        };
                        late.push(SketchOp::AddConstraint {
                            kind: c.kind,
                            first: to_new(c.first),
                            second: c.second.map(to_new),
                            third: c.third.map(to_new),
                            value: c.value,
                            driving: c.driving,
                            picked_first: None,
                        });
                    }
                }
                if let Some(p) = end_of(&a, PointPos::End) {
                    late.extend(hold(
                        truth,
                        lens,
                        GeoRef {
                            geo,
                            pos: PointPos::End,
                        },
                        p,
                        first_by,
                    ));
                }
                if let Some(p) = end_of(&b, PointPos::Start) {
                    late.extend(hold(
                        truth,
                        lens,
                        GeoRef {
                            geo: new,
                            pos: PointPos::Start,
                        },
                        p,
                        second_by,
                    ));
                }
                shapes.push(SketchOp::SetSpace { geo, shape: a });
                shapes.push(SketchOp::AddSpace {
                    shape: b,
                    construction,
                });
                // and is in its join, which parts where they no longer meet
                if let Some(n) = join_of(geo) {
                    rejoin.push((n, geo));
                    rejoin.push((n, new));
                }
                // the new piece was drawn where its curve was
                if let Some(normal) = space.drawn_on(geo) {
                    drawn.push(SketchOp::Drawn {
                        geos: vec![new],
                        normal: Some(normal),
                    });
                }
            }
            TrimPlan::Seam {
                start,
                start_by,
                end,
                end_by,
            } => {
                let Some(kept) = piece(shape, lens, Some(start), Some(end)) else {
                    continue;
                };
                for pos in [PointPos::Start, PointPos::End] {
                    dropped.extend(at_end(geo, pos).into_iter().map(|c| c.id));
                }
                for (pos, by) in [(PointPos::Start, start_by), (PointPos::End, end_by)] {
                    if let Some(p) = end_of(&kept, pos) {
                        late.extend(hold(truth, lens, GeoRef { geo, pos }, p, by));
                    }
                }
                shapes.push(SketchOp::SetSpace { geo, shape: kept });
            }
            // a 3D sketch has no whole circle or ellipse to open
            TrimPlan::Open { .. } => {}
        }
    }
    if deleted.is_empty() && shapes.is_empty() {
        return vec![];
    }
    // a curve deleted takes what is on it, and nothing names it after
    let gone = |c: &Constraint| refs(c).any(|r| deleted.contains(&r.geo));
    let mut ops = vec![SketchOp::OnPlane { plane: None }];
    // the relations first, the last first (each renumbers those after it),
    // then the curves deleted, the last first, then what is changed and
    // added, named as it is once those have gone
    ops.extend(
        constraints
            .iter()
            .filter(|c| dropped.contains(&c.id) && !gone(c))
            .rev()
            .map(|c| SketchOp::DeleteConstraint { constraint: c.id }),
    );
    deleted.sort_by_key(|g| std::cmp::Reverse(*g));
    ops.extend(deleted.iter().map(|g| SketchOp::DeleteGeometry { geo: *g }));
    let renamed = |g: GeoId| -> Option<GeoId> {
        if g.0 < 0 {
            return Some(g);
        }
        if deleted.contains(&g) {
            return None;
        }
        Some(GeoId(
            g.0 - deleted.iter().filter(|d| d.0 < g.0).count() as i32,
        ))
    };
    for op in shapes {
        match op {
            SketchOp::SetSpace { geo, shape } => {
                if let Some(geo) = renamed(geo) {
                    ops.push(SketchOp::SetSpace { geo, shape });
                }
            }
            other => ops.push(other),
        }
    }
    for op in late {
        let SketchOp::AddConstraint {
            kind,
            first,
            second,
            third,
            value,
            driving,
            picked_first,
        } = op
        else {
            continue;
        };
        let r = |r: GeoRef| renamed(r.geo).map(|geo| GeoRef { geo, pos: r.pos });
        let (Some(first), Some(second), Some(third)) = (
            r(first),
            second.map(r).map_or(Some(None), |x| x.map(Some)),
            third.map(r).map_or(Some(None), |x| x.map(Some)),
        ) else {
            continue;
        };
        ops.push(SketchOp::AddConstraint {
            kind,
            first,
            second,
            third,
            value,
            driving,
            picked_first,
        });
    }
    ops.extend(drawn);
    // each join a trim changed, again on what is left: one curve where its
    // curves still meet end to end, else the runs they make
    let mut numbers: Vec<u32> = rejoin.iter().map(|(n, _)| *n).collect();
    numbers.dedup();
    for n in numbers {
        let geos: Vec<GeoId> = rejoin
            .iter()
            .filter(|(m, _)| *m == n)
            .filter_map(|(_, g)| {
                if g.as_pending_geo().is_some() {
                    Some(*g)
                } else {
                    renamed(*g)
                }
            })
            .collect();
        if !geos.is_empty() {
            ops.push(SketchOp::Join { geos });
        }
    }
    ops
}

/// What a trim leaves of a whole circle.
enum Opened {
    Gone,
    /// The arc that stays, from where `start_by` cut it round to where
    /// `end_by` did.
    Arc {
        arc: SpaceShape,
        start_by: GeoId,
        end_by: GeoId,
    },
}

/// What `plan` (worked out on the lens) leaves of whole circle `shape`: seen
/// square on it is the lens's circle, which opens (`Open`) into the arc
/// counter-clockwise there; seen aslant it is the closed spline it looks like,
/// running round as the circle does from its seam, which loses the piece
/// across its seam (`Seam`) or between two cuts (`Split`), both leaving one
/// arc of it.
fn opened(
    seen: &SketchModel,
    lens: &Lens,
    shape: &SpaceShape,
    geo: GeoId,
    plan: &TrimPlan,
) -> Option<Opened> {
    let SpaceShape::WholeCircle { center, normal, .. } = shape else {
        return None;
    };
    let on = |q: Point2| on_shape_at(shape, lens, q);
    let arc = |start: Point3, end: Point3, normal: Point3| SpaceShape::Arc {
        start,
        center: *center,
        end,
        normal,
    };
    Some(match *plan {
        TrimPlan::Delete => Opened::Gone,
        TrimPlan::Open { from, to, by } => {
            let cad_protocol::sketch::Geometry::Circle { center: c, radius } =
                seen.geometry(geo)?.geometry
            else {
                return None;
            };
            let at = |a: f64| [c[0] + radius * a.cos(), c[1] + radius * a.sin()];
            // counter-clockwise on the lens is the circle's way round where it
            // faces the viewer, else the other way
            let n = lens.frame[3];
            let toward = normal[0] * n[0] + normal[1] * n[1] + normal[2] * n[2] >= 0.0;
            let way = if toward { *normal } else { normal.map(|x| -x) };
            Opened::Arc {
                arc: arc(on(at(from))?, on(at(to))?, way),
                start_by: by.0,
                end_by: by.1,
            }
        }
        TrimPlan::Seam {
            start,
            start_by,
            end,
            end_by,
        } => Opened::Arc {
            arc: arc(on(start)?, on(end)?, *normal),
            start_by,
            end_by,
        },
        // the piece between goes: what stays runs on from the second round
        // through its seam to the first
        TrimPlan::Split {
            first,
            first_by,
            second,
            second_by,
        } => Opened::Arc {
            arc: arc(on(second)?, on(first)?, *normal),
            start_by: second_by,
            end_by: first_by,
        },
        TrimPlan::Shorten { .. } => return None,
    })
}

/// The sketch's own curve `geo`.
fn own(space: &cad_protocol::sketch::Space, geo: GeoId) -> Option<&SpaceShape> {
    usize::try_from(geo.0)
        .ok()
        .and_then(|i| space.geometry.get(i))
        .filter(|s| !matches!(s, SpaceShape::Face | SpaceShape::Circle { .. }))
}

fn refs(c: &Constraint) -> impl Iterator<Item = GeoRef> + '_ {
    std::iter::once(c.first).chain(c.second).chain(c.third)
}

/// Where a curve starts or ends.
fn end_of(shape: &SpaceShape, end: PointPos) -> Option<Point3> {
    let points = match shape {
        SpaceShape::Line { start, end } => vec![*start, *end],
        SpaceShape::Arc { start, end, .. } => vec![*start, *end],
        SpaceShape::BSpline { poles, .. } => vec![*poles.first()?, *poles.last()?],
        _ => return None,
    };
    match end {
        PointPos::Start => points.first().copied(),
        PointPos::End => points.last().copied(),
        _ => None,
    }
}

/// End `end` (at `p`) of a curve cut where `by` crosses it, held there when
/// `by` really passes through `p` in space: Coincident at `by`'s end where `p`
/// is one, else Point on Curve; nothing where they only cross as seen.
fn hold(truth: &SketchState, lens: &Lens, end: GeoRef, p: Point3, by: GeoId) -> Option<SketchOp> {
    let shape = shape_of(truth, by)?;
    if matches!(shape, SpaceShape::Face | SpaceShape::Circle { .. }) {
        return None;
    }
    let q = on_shape_at(shape, lens, lens.to_sketch(p))?;
    if far(p, q) > MEET {
        return None;
    }
    let second = [PointPos::Start, PointPos::End]
        .into_iter()
        .find(|pos| end_of(shape, *pos).is_some_and(|e| far(e, p) <= MEET))
        .map_or(
            (
                ConstraintKind::PointOnCurve,
                GeoRef {
                    geo: by,
                    pos: PointPos::None,
                },
            ),
            |pos| (ConstraintKind::Coincident, GeoRef { geo: by, pos }),
        );
    Some(SketchOp::AddConstraint {
        kind: second.0,
        first: end,
        second: Some(second.1),
        third: None,
        value: None,
        driving: true,
        picked_first: None,
    })
}

/// The piece of `shape` from where `lens` sees `from` to where it sees `upto`
/// (`None`: its start, its end), the shape it was there.
fn piece(
    shape: &SpaceShape,
    lens: &Lens,
    from: Option<Point2>,
    upto: Option<Point2>,
) -> Option<SpaceShape> {
    let on = |q: Point2| on_shape_at(shape, lens, q);
    Some(match shape {
        SpaceShape::Line { start, end } => SpaceShape::Line {
            start: from.map_or(Some(*start), on)?,
            end: upto.map_or(Some(*end), on)?,
        },
        SpaceShape::Arc {
            start,
            center,
            end,
            normal,
        } => SpaceShape::Arc {
            start: from.map_or(Some(*start), on)?,
            center: *center,
            end: upto.map_or(Some(*end), on)?,
            normal: *normal,
        },
        SpaceShape::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
        } => {
            let curve = Nurbs3::new(poles, weights, knots, multiplicities, *degree)?;
            let (lo, hi) = curve.range();
            let u0 = from.map_or(Some(lo), |q| seen_at(&curve, lens, q))?;
            let u1 = upto.map_or(Some(hi), |q| seen_at(&curve, lens, q))?;
            spline_between(poles, weights, knots, multiplicities, *degree, u0, u1)?
        }
        _ => return None,
    })
}

/// The parameter of `curve` where `lens` sees it nearest `q`, found along it.
fn seen_at(curve: &Nurbs3, lens: &Lens, q: Point2) -> Option<f64> {
    let near = |u: f64| {
        let s = lens.to_sketch(curve.at(u));
        (s[0] - q[0]).hypot(s[1] - q[1])
    };
    let (lo, hi) = curve.range();
    const SAMPLES: usize = 256;
    let mut best = (lo, f64::INFINITY);
    for i in 0..=SAMPLES {
        let u = lo + (hi - lo) * i as f64 / SAMPLES as f64;
        let d = near(u);
        if d < best.1 {
            best = (u, d);
        }
    }
    let step = (hi - lo) / SAMPLES as f64;
    let (mut a, mut b) = ((best.0 - step).max(lo), (best.0 + step).min(hi));
    for _ in 0..60 {
        let (l, r) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
        if near(l) < near(r) {
            b = r;
        } else {
            a = l;
        }
    }
    Some((a + b) / 2.0)
}

/// A B-spline in space between parameters `u0` and `u1`, exactly: its x and y
/// and its z cut as two plane curves of the same knots and weights (a cut is
/// linear in the homogeneous poles, so the two come out alike).
fn spline_between(
    poles: &[Point3],
    weights: &[f64],
    knots: &[f64],
    multiplicities: &[u32],
    degree: u32,
    u0: f64,
    u1: f64,
) -> Option<SpaceShape> {
    let flat: Vec<f64> = knots
        .iter()
        .zip(multiplicities)
        .flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize))
        .collect();
    let weights: Vec<f64> = (0..poles.len())
        .map(|i| weights.get(i).copied().unwrap_or(1.0))
        .collect();
    let plane = |pick: &dyn Fn(&Point3) -> Point2| Nurbs {
        degree: degree as usize,
        poles: poles.iter().map(pick).collect(),
        weights: weights.clone(),
        flat: flat.clone(),
    };
    let xy = plane(&|p| [p[0], p[1]]).between(u0, u1)?;
    let z = plane(&|p| [p[2], 0.0]).between(u0, u1)?;
    if xy.poles.len() != z.poles.len() {
        return None;
    }
    let poles: Vec<Point3> = xy
        .poles
        .iter()
        .zip(&z.poles)
        .map(|(a, b)| [a[0], a[1], b[0]])
        .collect();
    let cad_protocol::sketch::Geometry::BSpline {
        weights,
        knots,
        multiplicities,
        ..
    } = xy.geometry()
    else {
        return None;
    };
    // a plain curve keeps no weights
    let weights = if weights.iter().all(|w| (w - 1.0).abs() < 1e-12) {
        vec![]
    } else {
        weights
    };
    Some(SpaceShape::BSpline {
        poles,
        weights,
        knots,
        multiplicities,
        degree,
    })
}
