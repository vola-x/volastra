//! Turns snaps into constraints: automatic relations.
//! A tool collects the snap for each point it placed, and when it commits,
//! these functions produce the constraints to append to the same batch.

use crate::geometry;
use crate::model::SketchModel;
use crate::snap::{Snap, SnapKind};
use cad_protocol::sketch::{
    ConstraintKind, GeoId, GeoRef, Geometry, Point2, PointPos, SketchOp, SketchState,
};

/// Maximum deviation from horizontal/vertical, in degrees, that still gets a
/// Horizontal/Vertical constraint.
pub const AXIS_TOLERANCE_DEG: f64 = 2.0;

pub fn at(geo: GeoId, pos: PointPos) -> GeoRef {
    GeoRef { geo, pos }
}

pub fn edge(geo: GeoId) -> GeoRef {
    GeoRef {
        geo,
        pos: PointPos::None,
    }
}

/// The origin as a point reference (FreeCAD: start of the horizontal axis).
pub fn origin() -> GeoRef {
    at(GeoId::H_AXIS, PointPos::Start)
}

/// A driving constraint op.
pub fn constraint(kind: ConstraintKind, refs: &[GeoRef], value: Option<f64>) -> SketchOp {
    SketchOp::AddConstraint {
        kind,
        first: refs[0],
        second: refs.get(1).copied(),
        third: refs.get(2).copied(),
        value,
        driving: true,
        picked_first: None,
    }
}

/// The relation a snap stands for, as the kind a glyph shows, before the
/// geometry exists (for the "will be added" badge).
pub fn snap_relation(model: &SketchModel, snap: &Snap) -> Option<ConstraintKind> {
    match snap.kind {
        SnapKind::Point {
            geo,
            pos: PointPos::Mid,
        } if matches!(
            model.geometry(geo).map(|g| &g.geometry),
            Some(Geometry::Line { .. })
        ) =>
        {
            Some(ConstraintKind::Midpoint)
        }
        SnapKind::Point { .. } | SnapKind::Origin => Some(ConstraintKind::Coincident),
        SnapKind::OnCurve { .. } | SnapKind::Quadrant { .. } => Some(ConstraintKind::PointOnCurve),
        _ => None,
    }
}

/// Constraints for one placed point `me` of new geometry at a snap.
pub fn for_point(model: &SketchModel, me: GeoRef, snap: &Snap) -> Vec<SketchOp> {
    // a text's curves take no relations: a point
    // snapped to one only lands there
    let on = match snap.kind {
        SnapKind::Point { geo, .. }
        | SnapKind::OnCurve { geo }
        | SnapKind::Quadrant { geo, .. } => Some(geo),
        _ => None,
    };
    if on.is_some_and(|g| model.is_untaken(g)) {
        return vec![];
    }
    match snap.kind {
        SnapKind::Point {
            geo,
            pos: PointPos::Mid,
        } if matches!(
            model.geometry(geo).map(|g| &g.geometry),
            Some(Geometry::Line { .. })
        ) =>
        {
            // A line's midpoint is not a point of its own: the new point
            // sits at the middle of the line.
            vec![constraint(ConstraintKind::Midpoint, &[me, edge(geo)], None)]
        }
        SnapKind::Point { geo, pos } => {
            vec![constraint(
                ConstraintKind::Coincident,
                &[me, at(geo, pos)],
                None,
            )]
        }
        SnapKind::Origin => vec![constraint(
            ConstraintKind::Coincident,
            &[me, origin()],
            None,
        )],
        SnapKind::OnCurve { geo } => {
            vec![constraint(
                ConstraintKind::PointOnCurve,
                &[me, edge(geo)],
                None,
            )]
        }
        // On the curve, and plumb over or level with its centre.
        SnapKind::Quadrant { geo, at: q } => {
            let axis = if q.plumb() {
                ConstraintKind::Vertical
            } else {
                ConstraintKind::Horizontal
            };
            vec![
                constraint(ConstraintKind::PointOnCurve, &[me, edge(geo)], None),
                constraint(axis, &[me, at(geo, PointPos::Mid)], None),
            ]
        }
        SnapKind::Align | SnapKind::Grid | SnapKind::Free => vec![],
    }
}

/// The existing point a snap landed on, as a reference: an end, a centre,
/// a sketch point or the origin. A line's midpoint is no point of its own
/// (FreeCAD has no such vertex), nor is a quadrant.
pub fn snapped_point(model: &SketchModel, snap: &Snap) -> Option<GeoRef> {
    match snap.kind {
        SnapKind::Point {
            geo,
            pos: PointPos::Mid,
        } if matches!(
            model.geometry(geo).map(|g| &g.geometry),
            Some(Geometry::Line { .. })
        ) =>
        {
            None
        }
        SnapKind::Point { geo, pos } => Some(at(geo, pos)),
        SnapKind::Origin => Some(origin()),
        _ => None,
    }
}

/// A new curve drawn through a point the cursor snapped to (a circle's
/// radius, an arc's third point): that point on the curve.
pub fn through_point(model: &SketchModel, curve: GeoId, snap: &Snap) -> Vec<SketchOp> {
    snapped_point(model, snap)
        .map(|p| {
            vec![constraint(
                ConstraintKind::PointOnCurve,
                &[p, edge(curve)],
                None,
            )]
        })
        .unwrap_or_default()
}

/// Horizontal or Vertical if the segment `a -> b` is (nearly) axis-aligned.
pub fn axis_of(a: Point2, b: Point2) -> Option<ConstraintKind> {
    if geometry::distance(a, b) < 1e-9 {
        return None;
    }
    let deg = geometry::angle(a, b).to_degrees().abs();
    let tol = AXIS_TOLERANCE_DEG;
    if deg <= tol || (180.0 - deg) <= tol {
        Some(ConstraintKind::Horizontal)
    } else if (90.0 - deg).abs() <= tol {
        Some(ConstraintKind::Vertical)
    } else {
        None
    }
}

/// Horizontal / Vertical for a line from `a` to `b`, if it is close enough.
pub fn for_line(geo: GeoId, a: Point2, b: Point2) -> Vec<SketchOp> {
    axis_of(a, b)
        .map(|kind| vec![constraint(kind, &[edge(geo)], None)])
        .unwrap_or_default()
}

/// What moves with point `me` when it is dragged, so is never a snap for
/// it: its own geometry; the points coincident with it, however many
/// steps away (three lines at a corner); whatever a relation ties to any
/// of those; and a curve shown by its control points with all of its
/// handles (`control_points::family`). Snapped to, each would add a
/// relation that holds already: a CV curve's end, dragged, found its own
/// knot's point and first control point a pixel behind it, where the
/// last solve had left them, and each drop added a redundant coincident.
pub fn moving_with(state: &SketchState, me: GeoRef) -> Vec<GeoId> {
    let mut points = vec![me];
    let mut i = 0;
    while i < points.len() {
        let p = points[i];
        for c in &state.constraints {
            let Some(second) = c.second.filter(|_| c.kind == ConstraintKind::Coincident) else {
                continue;
            };
            for (a, b) in [(c.first, second), (second, c.first)] {
                if a == p && !points.contains(&b) {
                    points.push(b);
                }
            }
        }
        i += 1;
    }
    let mut tied: Vec<GeoId> = points.iter().map(|p| p.geo).collect();
    for c in &state.constraints {
        let refs = [Some(c.first), c.second, c.third];
        if refs.iter().flatten().any(|r| points.contains(r)) {
            tied.extend(refs.into_iter().flatten().map(|r| r.geo));
        }
    }
    let mut out: Vec<GeoId> = vec![];
    for g in tied {
        for f in crate::control_points::family(state, g) {
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out
}

/// `moving` with every sketch entity any of it is of, whole, and what a
/// relation ties to those: a template dragged by one point carries all its
/// others with it, and snapped to its own (240 lines of one)
/// it was held to itself, a relation nothing could meet.
pub fn with_entities(state: &SketchState, moving: Vec<GeoId>) -> Vec<GeoId> {
    use std::collections::HashSet;
    if state.entities.is_empty() {
        return moving;
    }
    let mut out: HashSet<GeoId> = moving.iter().copied().collect();
    let mut own: HashSet<GeoId> = HashSet::new();
    for e in &state.entities {
        let geos = || {
            std::iter::once(e.base)
                .chain(e.curves.iter().copied())
                .chain(e.points.iter().map(|p| p.geo))
        };
        if geos().any(|g| out.contains(&g)) {
            own.extend(geos());
        }
    }
    for c in &state.constraints {
        let refs = || [Some(c.first), c.second, c.third].into_iter().flatten();
        if refs().any(|r| own.contains(&r.geo)) {
            out.extend(refs().map(|r| r.geo).filter(|g| g.0 >= 0));
        }
    }
    out.extend(own);
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, SketchState};

    #[test]
    fn horizontal_and_vertical_detection() {
        let h = for_line(GeoId(0), [0.0, 0.0], [10.0, 0.1]);
        assert!(matches!(
            h.as_slice(),
            [SketchOp::AddConstraint {
                kind: ConstraintKind::Horizontal,
                ..
            }]
        ));
        let v = for_line(GeoId(0), [0.0, 0.0], [-0.1, -10.0]);
        assert!(matches!(
            v.as_slice(),
            [SketchOp::AddConstraint {
                kind: ConstraintKind::Vertical,
                ..
            }]
        ));
        assert!(for_line(GeoId(0), [0.0, 0.0], [10.0, 10.0]).is_empty());
    }

    #[test]
    fn coincident_from_point_snap_and_midpoint_from_line_mid() {
        let model = SketchModel::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(3),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [2.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        let snap = Snap {
            point: [2.0, 0.0],
            kind: SnapKind::Point {
                geo: GeoId(3),
                pos: PointPos::End,
            },
            guides: Default::default(),
        };
        let ops = for_point(&model, at(GeoId(4), PointPos::Start), &snap);
        assert!(matches!(
            ops.as_slice(),
            [SketchOp::AddConstraint {
                kind: ConstraintKind::Coincident,
                ..
            }]
        ));
        let mid = Snap {
            point: [1.0, 0.0],
            kind: SnapKind::Point {
                geo: GeoId(3),
                pos: PointPos::Mid,
            },
            guides: Default::default(),
        };
        assert_eq!(snap_relation(&model, &mid), Some(ConstraintKind::Midpoint));
        let ops = for_point(&model, at(GeoId(4), PointPos::Start), &mid);
        assert!(matches!(
            ops.as_slice(),
            [SketchOp::AddConstraint {
                kind: ConstraintKind::Midpoint,
                first: GeoRef {
                    geo: GeoId(4),
                    pos: PointPos::Start
                },
                second: Some(GeoRef {
                    geo: GeoId(3),
                    pos: PointPos::None
                }),
                ..
            }]
        ));
    }

    #[test]
    fn a_quadrant_is_on_the_curve_and_level_or_plumb_with_its_centre() {
        use crate::snap::Quadrant;
        let model = SketchModel::default();
        let snap = |at| Snap {
            point: [0.0, 5.0],
            kind: SnapKind::Quadrant { geo: GeoId(2), at },
            guides: Default::default(),
        };
        let me = at(GeoId(4), PointPos::Start);
        let kinds = |q| -> Vec<(ConstraintKind, Option<GeoRef>)> {
            for_point(&model, me, &snap(q))
                .into_iter()
                .filter_map(|op| match op {
                    SketchOp::AddConstraint { kind, second, .. } => Some((kind, second)),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            kinds(Quadrant::Top),
            [
                (ConstraintKind::PointOnCurve, Some(edge(GeoId(2)))),
                (ConstraintKind::Vertical, Some(at(GeoId(2), PointPos::Mid))),
            ]
        );
        assert_eq!(
            kinds(Quadrant::Left)[1],
            (
                ConstraintKind::Horizontal,
                Some(at(GeoId(2), PointPos::Mid))
            )
        );
        assert_eq!(
            snap_relation(&model, &snap(Quadrant::Bottom)),
            Some(ConstraintKind::PointOnCurve)
        );
    }

    /// Three lines at a corner, held by two coincidents
    /// through the middle one's end: the first's end, dragged, moves all
    /// three (the third is tied to it through the second), and a line
    /// apart stays a snap.
    #[test]
    fn a_dragged_point_moves_what_is_coincident_with_it_however_far() {
        use cad_protocol::sketch::{Constraint, ConstraintId};
        let line = |id| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line {
                start: [0.0, 0.0],
                end: [10.0, 0.0],
            },
            construction: false,
        };
        let coincident = |id, first, second| Constraint {
            id: ConstraintId(id),
            kind: ConstraintKind::Coincident,
            first,
            second: Some(second),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let state = SketchState {
            geometry: (0..4).map(line).collect(),
            constraints: vec![
                coincident(
                    0,
                    at(GeoId(0), PointPos::End),
                    at(GeoId(1), PointPos::Start),
                ),
                coincident(
                    1,
                    at(GeoId(1), PointPos::Start),
                    at(GeoId(2), PointPos::Start),
                ),
            ],
            ..Default::default()
        };
        let mut moved = moving_with(&state, at(GeoId(0), PointPos::End));
        moved.sort_by_key(|g| g.0);
        assert_eq!(moved, [GeoId(0), GeoId(1), GeoId(2)]);
        // its other end is tied to nothing: its own line alone
        assert_eq!(
            moving_with(&state, at(GeoId(0), PointPos::Start)),
            [GeoId(0)]
        );
    }
}
