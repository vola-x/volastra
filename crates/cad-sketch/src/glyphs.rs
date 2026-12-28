//! Where relation glyphs go. Each non-dimensional constraint gets a small
//! badge next to the entities it ties (the relation display); badges
//! on the same entity stack along it. Coincidences between points that sit
//! together are marked `subtle`: the shared point already says it, so the
//! view shows them only when one of their entities is selected or hovered.
//! A sketch pattern's ties have one glyph between them, on its first copy.

use crate::geometry as g;
use crate::model::SketchModel;
use cad_protocol::sketch::{
    ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, Point2, PointPos,
};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub constraint: ConstraintId,
    pub kind: ConstraintKind,
    /// Anchor on the geometry, sketch coordinates.
    pub at: Point2,
    /// Unit direction to stack along (the entity's direction).
    pub along: Point2,
    /// Unit direction to push the badge off the entity.
    pub away: Point2,
    /// Position in the stack on this anchor, from 0.
    pub slot: usize,
    pub subtle: bool,
    /// A hold on the model, one relation for all the locks holding a curve
    /// or point (On Edge, On Intersection, Pierce), `constraint` the first
    /// of them (`SketchModel::holds`): which, worked out once for them all.
    pub held: Option<crate::model::Hold>,
}

fn line(model: &SketchModel, r: &GeoRef) -> Option<(Point2, Point2)> {
    match model.geometry(r.geo)?.geometry {
        Geometry::Line { start, end } if r.pos == PointPos::None => Some((start, end)),
        _ => None,
    }
}

pub fn layout(model: &SketchModel) -> Vec<Glyph> {
    let mut out: Vec<Glyph> = vec![];
    let mut spots = Spots::default();
    // Badges sit on the outer side of their entity, away from the middle
    // of the profile it belongs to, so they do not crowd its inside.
    let centres = profile_centres(model);
    let mut push = |c: ConstraintId, kind, at: Point2, along: Point2, subtle: bool, geo: GeoId| {
        let slot = spots.slot(at);
        let mut away = g::perp(along);
        let (centre, reach) = centres.get(&geo).copied().unwrap_or(([0.0, 0.0], 0.0));
        // turned to the outside only where it is clearly outside: a point
        // level with the middle (two of a hexagon's corners) or a line
        // through it has no outside, and its badge flicked from side to
        // side with the last digits of each solve as it was dragged
        let off = g::sub(at, centre);
        if g::dot(away, off) < -(LEVEL * g::distance(at, centre) + SIDE_MARGIN * reach) {
            away = g::scale(away, -1.0);
        }
        out.push(Glyph {
            constraint: c,
            kind,
            at,
            along,
            away,
            slot,
            subtle,
            held: None,
        });
    };
    for c in &model.state.constraints {
        if c.kind.is_dimensional()
            || model.is_lock(c)
            || model.is_internal_constraint(c)
            || matches!(
                c.kind,
                // a pattern's ties: one on every copy of every curve,
                // listed in the panel, not drawn
                ConstraintKind::InternalAlignment | ConstraintKind::Other | ConstraintKind::Pattern
            )
        {
            continue;
        }
        let refs: Vec<GeoRef> = [Some(c.first), c.second, c.third]
            .into_iter()
            .flatten()
            .collect();
        // a point on a curve: one glyph, on the point
        // its Coincident; one on the curve too stacked every point's on one
        // spot of it (a polygon's six in a row by its circle)
        if c.kind == ConstraintKind::PointOnCurve
            && let Some(r) = refs.iter().find(|r| r.pos != PointPos::None)
            && let Some(p) = model.point(r.geo, r.pos)
        {
            push(c.id, c.kind, p, [1.0, 0.0], false, r.geo);
            continue;
        }
        match c.kind {
            ConstraintKind::Coincident => {
                if let Some(p) = model.point(c.first.geo, c.first.pos) {
                    let together = c
                        .second
                        .and_then(|s| model.point(s.geo, s.pos))
                        .is_some_and(|q| g::distance(p, q) < SPOT);
                    push(c.id, c.kind, p, [1.0, 0.0], together, c.first.geo);
                }
            }
            ConstraintKind::Midpoint => {
                if let Some(p) = model.point(c.first.geo, c.first.pos) {
                    push(c.id, c.kind, p, [1.0, 0.0], false, c.first.geo);
                }
            }
            // end to end: one glyph where they meet
            ConstraintKind::Tangent | ConstraintKind::Curvature | ConstraintKind::Flow
                if c.first.pos != PointPos::None =>
            {
                if let Some(p) = model.point(c.first.geo, c.first.pos) {
                    push(c.id, c.kind, p, [1.0, 0.0], false, c.first.geo);
                }
            }
            // along their edges: where they touch
            ConstraintKind::Tangent => {
                if let Some(s) = c.second
                    && let Some(p) = touch_point(model, c.first.geo, s.geo)
                {
                    push(c.id, c.kind, p, [1.0, 0.0], false, c.first.geo);
                }
            }
            // on top of the first curve
            ConstraintKind::Concentric => {
                if let Some(
                    Geometry::Circle { center, radius } | Geometry::Arc { center, radius, .. },
                ) = model.geometry(c.first.geo).map(|g| &g.geometry)
                {
                    let at = g::add(*center, [0.0, *radius]);
                    push(c.id, c.kind, at, [1.0, 0.0], false, c.first.geo);
                }
            }
            ConstraintKind::Symmetric if refs.last().is_some_and(|r| r.pos != PointPos::None) => {
                // about a point: the glyph sits on that point
                let r = refs.last().unwrap();
                if let Some(p) = model.point(r.geo, r.pos) {
                    push(c.id, c.kind, p, [1.0, 0.0], false, r.geo);
                }
            }
            _ => {
                // symmetric about a line: on the two ends only
                // (a mirror's many would stack on its line)
                let skip_axis = c.kind == ConstraintKind::Symmetric;
                let n = refs.len();
                for (i, r) in refs.iter().enumerate() {
                    if skip_axis && i + 1 == n {
                        continue;
                    }
                    if let Some((a, b)) = line(model, r) {
                        let dir = g::normalize(g::sub(b, a)).unwrap_or([1.0, 0.0]);
                        push(c.id, c.kind, g::midpoint(a, b), dir, false, r.geo);
                    } else if r.pos != PointPos::None
                        && let Some(p) = model.point(r.geo, r.pos)
                    {
                        push(c.id, c.kind, p, [1.0, 0.0], false, r.geo);
                    } else if let Some(p) = curve_spot(model, r.geo) {
                        push(c.id, c.kind, p, [1.0, 0.0], false, r.geo);
                    }
                }
            }
        }
    }
    // What is held on the model, where it crosses the plane or projected:
    // one glyph a curve or point, on it, for all the locks holding it (a
    // projection's too); marked below, once `push` is done with
    let held = model.holds();
    for (geo, locks) in held {
        let Some(&first) = locks.first() else {
            continue;
        };
        let kind = model
            .constraint(first)
            .map_or(ConstraintKind::Coincident, |c| c.kind);
        match model.geometry(*geo).map(|i| &i.geometry) {
            Some(Geometry::Line { start, end }) => {
                let dir = g::normalize(g::sub(*end, *start)).unwrap_or([1.0, 0.0]);
                push(first, kind, g::midpoint(*start, *end), dir, false, *geo);
            }
            Some(Geometry::Point { at }) => push(first, kind, *at, [1.0, 0.0], false, *geo),
            _ => {
                if let Some(p) = curve_spot(model, *geo) {
                    push(first, kind, p, [1.0, 0.0], false, *geo);
                }
            }
        }
    }
    // A pattern: one glyph for all its ties, on its first
    // copy (which carries no relations of its own, so nothing else is
    // there), else by the middle of its step; a double-click opens it in
    // its pane again
    for (step, tie) in crate::tools::pattern::steps(model) {
        let first: Vec<_> = model
            .state
            .constraints
            .iter()
            .filter(|c| {
                c.kind == ConstraintKind::Pattern
                    && c.third.map(|t| t.geo) == Some(step)
                    && c.value.is_some_and(|v| v.abs().round() == 1.0)
            })
            .filter_map(|c| model.geometry(c.second?.geo))
            .collect();
        if let Some([lo, hi]) = crate::model::bounds_of(first) {
            push(
                tie,
                ConstraintKind::Pattern,
                g::midpoint(lo, hi),
                [1.0, 0.0],
                false,
                step,
            );
            continue;
        }
        match model.geometry(step).map(|i| &i.geometry) {
            Some(Geometry::Line { start, end }) => {
                let dir = g::normalize(g::sub(*end, *start)).unwrap_or([1.0, 0.0]);
                push(
                    tie,
                    ConstraintKind::Pattern,
                    g::midpoint(*start, *end),
                    dir,
                    false,
                    step,
                );
            }
            Some(Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            }) => {
                let a = 0.5 * (start_angle + end_angle);
                let p = [center[0] + radius * a.cos(), center[1] + radius * a.sin()];
                push(
                    tie,
                    ConstraintKind::Pattern,
                    p,
                    [-a.sin(), a.cos()],
                    false,
                    step,
                );
            }
            _ => {}
        }
    }
    let kinds: HashMap<ConstraintId, crate::model::Hold> = held
        .iter()
        .filter_map(|(geo, locks)| Some((*locks.first()?, model.hold_kind(*geo, locks))))
        .collect();
    for g in &mut out {
        g.held = kinds.get(&g.constraint).copied();
    }
    out
}

/// Where a glyph sits on a curve related whole that is not a line: a circle at
/// its upper right (clear of Concentric's, on its top), an arc or a spline at
/// its middle, an ellipse at its centre (Equal between two circles showed no
/// glyph).
fn curve_spot(model: &SketchModel, geo: GeoId) -> Option<Point2> {
    match &model.geometry(geo)?.geometry {
        Geometry::Circle { center, radius } => {
            let d = std::f64::consts::FRAC_1_SQRT_2 * radius;
            Some([center[0] + d, center[1] + d])
        }
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let mid =
                start_angle + (end_angle - start_angle).rem_euclid(std::f64::consts::TAU) / 2.0;
            Some([
                center[0] + radius * mid.cos(),
                center[1] + radius * mid.sin(),
            ])
        }
        spline @ Geometry::BSpline { .. } => {
            let points = crate::spline::points(spline);
            points.get(points.len() / 2).copied()
        }
        Geometry::Ellipse { center, .. } | Geometry::EllipticalArc { center, .. } => Some(*center),
        _ => None,
    }
}

/// Where two tangent curves touch (a line and a round curve: the curve's
/// point nearest the line; two round curves: on the line of centres).
fn touch_point(model: &SketchModel, a: GeoId, b: GeoId) -> Option<Point2> {
    // an axis as the line it is
    let shape = |geo: GeoId| crate::relations::shape(model, geo);
    let round = |geo: GeoId| match shape(geo) {
        Some(Geometry::Circle { center, radius } | Geometry::Arc { center, radius, .. }) => {
            Some((*center, *radius))
        }
        _ => None,
    };
    let straight = |geo: GeoId| match shape(geo) {
        Some(Geometry::Line { start, end }) => Some((*start, *end)),
        _ => None,
    };
    match (straight(a), straight(b), round(a), round(b)) {
        (Some((s, e)), _, _, Some((c, _))) | (_, Some((s, e)), Some((c, _)), _) => {
            Some(g::project_on_line(c, s, e))
        }
        (_, _, Some((c1, r1)), Some((c2, _))) => {
            let d = g::normalize(g::sub(c2, c1))?;
            Some(g::add(c1, g::scale(d, r1)))
        }
        // an axis and a spline or an ellipse: the curve's point nearest the
        // axis (its samples lie too far apart to find where they come nearest)
        (Some((s, e)), None, _, _) if a.is_axis() => nearest_to_line(shape(b)?, s, e),
        (None, Some((s, e)), _, _) if b.is_axis() => nearest_to_line(shape(a)?, s, e),
        // two splines or ellipses: where they come nearest
        _ => crate::edit::touch_between(shape(a)?, shape(b)?),
    }
}

/// The point of `curve` (a spline or an ellipse) nearest the line through
/// `s` and `e` (an axis), as it is drawn.
fn nearest_to_line(curve: &Geometry, s: Point2, e: Point2) -> Option<Point2> {
    let points = match curve {
        Geometry::BSpline { .. } => crate::spline::points(curve),
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            crate::ellipse::points(curve, std::f64::consts::TAU / 64.0)
        }
        _ => return None,
    };
    points.into_iter().min_by(|p, q| {
        let off = |x: Point2| g::distance(x, g::project_on_line(x, s, e));
        off(*p).total_cmp(&off(*q))
    })
}

/// Within this, two curves' ends are the same point: they are of one
/// profile.
const TOUCH: f64 = 1e-6;

/// Badges anchored this close (mm) are on one spot and stack there: two
/// curves' ends that meet differ in a solve's last digits, and rounding
/// them to a grid split them apart now and then, one badge jumping onto
/// the other. A Coincident's two points this close are
/// together (`Glyph::subtle`).
const SPOT: f64 = 1e-4;

/// How far off square to its curve, as the sine of the angle from its
/// profile's middle (about 2°), a badge must be before it turns to the
/// other side: within it, the side `perp(along)` gives.
const LEVEL: f64 = 0.035;

/// And how far past that, as a part of its profile's reach from its
/// middle: a badge on a line whose middle is the profile's has no side.
const SIDE_MARGIN: f64 = 1e-3;

/// The spots badges are anchored on, found again within `SPOT` (in a cell
/// of `CELL` and its neighbours, as `profile_centres` finds ends), and how
/// many are stacked on each so far.
#[derive(Default)]
struct Spots {
    cells: HashMap<(i64, i64), Vec<(Point2, usize)>>,
    stacked: Vec<usize>,
}

impl Spots {
    /// The slot a badge anchored at `at` takes: the next on its spot.
    fn slot(&mut self, at: Point2) -> usize {
        let cell = |x: f64| (x / CELL).floor() as i64;
        let (cx, cy) = (cell(at[0]), cell(at[1]));
        for dx in -1..=1 {
            for dy in -1..=1 {
                let found = self.cells.get(&(cx + dx, cy + dy)).and_then(|near| {
                    near.iter()
                        .find(|(q, _)| g::distance(at, *q) < SPOT)
                        .map(|&(_, k)| k)
                });
                if let Some(k) = found {
                    self.stacked[k] += 1;
                    return self.stacked[k] - 1;
                }
            }
        }
        self.cells
            .entry((cx, cy))
            .or_default()
            .push((at, self.stacked.len()));
        self.stacked.push(1);
        0
    }
}

/// The side of the cells ends are kept in to find each other: far wider
/// than `TOUCH`, so an end looks in its own cell alone unless it is
/// within `TOUCH` of a side.
const CELL: f64 = 1e-3;

/// The centre of the connected profile each geometry belongs to (lines
/// sharing end points), and how far its ends reach from it, by geometry. Each end is looked for among those
/// in its cell (`CELL`), and in a neighbour's when it is that close to
/// it: asking every pair of curves took 34-43 ms a frame at 1,000 curves.
fn profile_centres(model: &SketchModel) -> HashMap<GeoId, (Point2, f64)> {
    let items = &model.state.geometry;
    let n = items.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], i: usize) -> usize {
        let mut i = i;
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    fn ends(geometry: &Geometry) -> impl Iterator<Item = Point2> + '_ {
        [PointPos::Start, PointPos::End]
            .into_iter()
            .filter_map(|pos| g::point_of(geometry, pos))
    }
    // the ends seen so far by their cell: where, and whose
    let mut cells: HashMap<(i64, i64), Vec<(Point2, usize)>> = HashMap::new();
    let cell = |x: f64| (x / CELL).floor() as i64;
    // the neighbours along one axis worth looking in: -1, 0 and 1, less
    // the sides `x` is not within `TOUCH` of
    let sides = |x: f64, c: i64| {
        let low = x - c as f64 * CELL < TOUCH;
        let high = (c + 1) as f64 * CELL - x < TOUCH;
        (-1..=1).filter(move |d| match d {
            -1 => low,
            1 => high,
            _ => true,
        })
    };
    for (i, item) in items.iter().enumerate() {
        for p in ends(&item.geometry) {
            let (cx, cy) = (cell(p[0]), cell(p[1]));
            for dx in sides(p[0], cx) {
                for dy in sides(p[1], cy) {
                    let Some(near) = cells.get(&(cx + dx, cy + dy)) else {
                        continue;
                    };
                    for &(q, j) in near {
                        if j != i && g::distance(p, q) < TOUCH {
                            let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                            parent[a] = b;
                        }
                    }
                }
            }
            cells.entry((cx, cy)).or_default().push((p, i));
        }
    }
    let mut sums: HashMap<usize, (Point2, f64)> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        let root = find(&mut parent, i);
        for p in ends(&item.geometry) {
            let e = sums.entry(root).or_insert(([0.0, 0.0], 0.0));
            e.0 = g::add(e.0, p);
            e.1 += 1.0;
        }
    }
    let centre_of = |root: usize| {
        let (sum, k) = sums.get(&root).copied().unwrap_or(([0.0, 0.0], 1.0));
        g::scale(sum, 1.0 / k.max(1.0))
    };
    let mut reach: HashMap<usize, f64> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        let root = find(&mut parent, i);
        let centre = centre_of(root);
        for p in ends(&item.geometry) {
            let r = reach.entry(root).or_insert(0.0);
            *r = r.max(g::distance(p, centre));
        }
    }
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let root = find(&mut parent, i);
            let far = reach.get(&root).copied().unwrap_or(0.0);
            (item.id, (centre_of(root), far))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{Constraint, GeoId, GeometryItem, SketchState};

    fn c(id: u32, kind: ConstraintKind, first: GeoRef, second: Option<GeoRef>) -> Constraint {
        Constraint {
            id: ConstraintId(id),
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

    #[test]
    fn badges_stack_on_their_lines_and_coincidences_are_subtle() {
        let edge = |i| GeoRef {
            geo: GeoId(i),
            pos: PointPos::None,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: Geometry::Line {
                        start: [0.0, 0.0],
                        end: [10.0, 0.0],
                    },
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Line {
                        start: [10.0, 0.0],
                        end: [10.0, 5.0],
                    },
                    construction: false,
                },
            ],
            constraints: vec![
                c(0, ConstraintKind::Horizontal, edge(0), None),
                c(1, ConstraintKind::Perpendicular, edge(0), Some(edge(1))),
                c(
                    2,
                    ConstraintKind::Coincident,
                    GeoRef {
                        geo: GeoId(0),
                        pos: PointPos::End,
                    },
                    Some(GeoRef {
                        geo: GeoId(1),
                        pos: PointPos::Start,
                    }),
                ),
            ],
            ..Default::default()
        });
        let glyphs = layout(&m);
        assert_eq!(glyphs.len(), 4, "perpendicular shows on both lines");
        assert_eq!(glyphs[0].at, [5.0, 0.0]);
        assert_eq!(glyphs[1].slot, 1, "stacked after Horizontal");
        assert!(glyphs[3].subtle);
    }

    /// A point on a curve shows once, on the point: a polygon's corners on
    /// its circle stacked six badges in a row by the circle before.
    #[test]
    fn a_point_on_a_curve_shows_on_the_point_alone() {
        let corners: Vec<Point2> = (0..6)
            .map(|k| {
                let a = k as f64 * std::f64::consts::TAU / 6.0;
                [10.0 * a.cos(), 10.0 * a.sin()]
            })
            .collect();
        let mut geometry = vec![GeometryItem {
            id: GeoId(0),
            geometry: Geometry::Circle {
                center: [0.0, 0.0],
                radius: 10.0,
            },
            construction: true,
        }];
        let mut constraints = vec![];
        for (k, at) in corners.iter().enumerate() {
            geometry.push(GeometryItem {
                id: GeoId(k as i32 + 1),
                geometry: Geometry::Point { at: *at },
                construction: false,
            });
            constraints.push(c(
                k as u32,
                ConstraintKind::PointOnCurve,
                GeoRef {
                    geo: GeoId(k as i32 + 1),
                    pos: PointPos::Start,
                },
                Some(GeoRef {
                    geo: GeoId(0),
                    pos: PointPos::None,
                }),
            ));
        }
        let m = SketchModel::new(SketchState {
            geometry,
            constraints,
            ..Default::default()
        });
        let glyphs = layout(&m);
        assert_eq!(glyphs.len(), 6, "{glyphs:?}");
        for (g, at) in glyphs.iter().zip(&corners) {
            assert!(g::distance(g.at, *at) < 1e-9, "{g:?} on its point");
            assert_eq!(g.slot, 0, "nothing stacked");
        }
    }

    /// A corner level with its profile's middle has no outer side: its
    /// badge keeps one side whichever way a solve's last digits put the
    /// corner, and a corner clearly below the middle still has its badge
    /// below (a hexagon's badges flicked from side to side
    /// as it was dragged).
    #[test]
    fn a_badge_level_with_its_profiles_middle_keeps_its_side() {
        let hexagon = |noise: f64| {
            let corners: Vec<Point2> = (0..6)
                .map(|k| {
                    let a = k as f64 * std::f64::consts::TAU / 6.0;
                    let lift = if k == 0 { noise } else { 0.0 };
                    [10.0 * a.cos(), 10.0 * a.sin() + lift]
                })
                .collect();
            let mut geometry = vec![GeometryItem {
                id: GeoId(6),
                geometry: Geometry::Circle {
                    center: [0.0, 0.0],
                    radius: 10.0,
                },
                construction: true,
            }];
            let mut constraints = vec![];
            for k in 0..6 {
                geometry.push(GeometryItem {
                    id: GeoId(k as i32),
                    geometry: Geometry::Line {
                        start: corners[k],
                        end: corners[(k + 1) % 6],
                    },
                    construction: false,
                });
                constraints.push(c(
                    k as u32,
                    ConstraintKind::PointOnCurve,
                    GeoRef {
                        geo: GeoId(k as i32),
                        pos: PointPos::Start,
                    },
                    Some(GeoRef {
                        geo: GeoId(6),
                        pos: PointPos::None,
                    }),
                ));
            }
            layout(&SketchModel::new(SketchState {
                geometry,
                constraints,
                ..Default::default()
            }))
        };
        let (up, down) = (hexagon(1e-9), hexagon(-1e-9));
        assert_eq!(up[0].away, down[0].away, "{:?} {:?}", up[0], down[0]);
        for glyphs in [&up, &down] {
            // the two level corners alike, above; the corner at 240° below
            assert!(
                glyphs[0].away[1] > 0.0 && glyphs[3].away[1] > 0.0,
                "{glyphs:?}"
            );
            assert!(glyphs[4].away[1] < 0.0, "{:?}", glyphs[4]);
        }
    }

    /// Two badges on one spot stack, though their anchors, two curves' ends,
    /// differ in the last digits across where rounding to a grid split them.
    #[test]
    fn badges_a_hair_apart_stack_on_one_spot() {
        let (x0, x1) = (0.5e-4 - 1e-9, 0.5e-4 + 1e-9);
        let end = |geo: i32, pos| GeoRef {
            geo: GeoId(geo),
            pos,
        };
        let m = SketchModel::new(SketchState {
            geometry: vec![
                GeometryItem {
                    id: GeoId(0),
                    geometry: Geometry::Line {
                        start: [-10.0, 0.0],
                        end: [x0, 0.0],
                    },
                    construction: false,
                },
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Line {
                        start: [x1, 0.0],
                        end: [x1, 10.0],
                    },
                    construction: false,
                },
            ],
            constraints: vec![
                c(
                    0,
                    ConstraintKind::Coincident,
                    end(0, PointPos::End),
                    Some(end(1, PointPos::Start)),
                ),
                c(
                    1,
                    ConstraintKind::Midpoint,
                    end(1, PointPos::Start),
                    Some(end(0, PointPos::None)),
                ),
            ],
            ..Default::default()
        });
        let glyphs = layout(&m);
        assert!(glyphs[0].subtle, "together: {glyphs:?}");
        assert_eq!(glyphs[1].slot, 1, "stacked on the one spot: {glyphs:?}");
    }

    /// `n` closed squares of four lines, side by side, each line fixed
    /// horizontal or vertical and its end to the next's start.
    fn squares(n: usize) -> SketchModel {
        let mut geometry = vec![];
        let mut constraints = vec![];
        for k in 0..n {
            let x = k as f64 * 20.0;
            let corners = [[x, 0.0], [x + 10.0, 0.0], [x + 10.0, 10.0], [x, 10.0]];
            for i in 0..4 {
                let id = (4 * k + i) as i32;
                geometry.push(GeometryItem {
                    id: GeoId(id),
                    geometry: Geometry::Line {
                        start: corners[i],
                        end: corners[(i + 1) % 4],
                    },
                    construction: false,
                });
                let kind = if i % 2 == 0 {
                    ConstraintKind::Horizontal
                } else {
                    ConstraintKind::Vertical
                };
                let edge = GeoRef {
                    geo: GeoId(id),
                    pos: PointPos::None,
                };
                constraints.push(c(constraints.len() as u32, kind, edge, None));
                let end = GeoRef {
                    geo: GeoId(id),
                    pos: PointPos::End,
                };
                let next = GeoRef {
                    geo: GeoId((4 * k + (i + 1) % 4) as i32),
                    pos: PointPos::Start,
                };
                constraints.push(c(
                    constraints.len() as u32,
                    ConstraintKind::Coincident,
                    end,
                    Some(next),
                ));
            }
        }
        SketchModel::new(SketchState {
            geometry,
            constraints,
            ..Default::default()
        })
    }

    /// Each badge is pushed off its line away from the middle of the
    /// profile the line is of: outside its own square, not the middle
    /// of every line.
    #[test]
    fn badges_sit_outside_their_own_profile() {
        let glyphs = layout(&squares(3));
        // the second square's bottom line (horizontal, at y 0): down
        let bottom = glyphs
            .iter()
            .find(|g| g.kind == ConstraintKind::Horizontal && g.at == [25.0, 0.0])
            .unwrap();
        assert!(bottom.away[1] < 0.0, "{bottom:?}");
        // its left side (vertical, at x 20): to the left
        let left = glyphs
            .iter()
            .find(|g| g.kind == ConstraintKind::Vertical && g.at == [20.0, 5.0])
            .unwrap();
        assert!(left.away[0] < 0.0, "{left:?}");
        // its right side (at x 30): to the right
        let right = glyphs
            .iter()
            .find(|g| g.kind == ConstraintKind::Vertical && g.at == [30.0, 5.0])
            .unwrap();
        assert!(right.away[0] > 0.0, "{right:?}");
    }

    /// Ends within `TOUCH` of each other join their curves into one
    /// profile, though a cell's side runs between them; ends further
    /// apart do not.
    #[test]
    fn ends_that_meet_across_a_cell_side_are_one_profile() {
        let line = |id, start: Point2, end: Point2| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        // 0 and 1 meet 2e-7 either side of x = CELL; 2 starts 1e-5 off
        let side = CELL;
        let m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [-1.0, 0.0], [side - 1e-7, 0.0]),
                line(1, [side + 1e-7, 0.0], [1.0, 2.0]),
                line(2, [1.0 + 1e-5, 2.0], [3.0, 2.0]),
            ],
            ..Default::default()
        });
        let c = profile_centres(&m);
        assert_eq!(c[&GeoId(0)], c[&GeoId(1)], "one profile");
        assert_ne!(c[&GeoId(1)], c[&GeoId(2)], "apart");
        assert_eq!(c[&GeoId(2)].0, [2.0 + 5e-6, 2.0]);
    }

    /// The layout runs every frame a sketch is open: in time with its
    /// curves, not their square (every pair of curves was asked whether
    /// they touch: 171 ms for these 2,000 curves, 34-43 ms at 1,000; about 1.4 ms after).
    #[test]
    fn a_big_sketch_lays_out_in_a_frame() {
        let m = squares(500);
        let mut best = std::time::Duration::MAX;
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let glyphs = layout(&m);
            best = best.min(t.elapsed());
            assert_eq!(glyphs.len(), 4000);
        }
        assert!(best < std::time::Duration::from_millis(15), "{best:?}");
    }
}
