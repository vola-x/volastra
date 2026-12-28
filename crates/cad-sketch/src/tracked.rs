//! A sketch's state with what its relations say of each curve worked out
//! once: whether a curve is a control point's circle, a leg of a control
//! polygon, held on the model, and by what.
//!
//! Each of those was asked of the whole list of relations, for every curve
//! or every relation, at every pointer move and every frame: their square,
//! 16 s a frame at a thousand projected edges. Here they are worked out in a
//! few passes the first time one is asked, and dropped by any write to the
//! state: reading goes through `Deref`, writing through `DerefMut`, so no
//! writer has to remember it.

use crate::geometry;
use cad_protocol::sketch::{ConstraintId, GeoId, Geometry, Point2, SketchState};
use std::collections::{HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

/// What the relations of one state say of its curves.
#[derive(Debug, Default)]
pub(crate) struct Index {
    /// Where each relation is in the state's list.
    pub relations: HashMap<ConstraintId, usize>,
    /// Curves the engine keeps for another ([`crate::model::SketchModel::is_internal`]).
    pub internal: HashSet<GeoId>,
    /// Ellipses' axes, each with its ellipse.
    pub axes: HashMap<GeoId, GeoId>,
    /// The circles of control points.
    pub poles: HashSet<GeoId>,
    /// The legs of control polygons ([`crate::control_points::legs`]).
    pub legs: HashMap<GeoId, (GeoId, usize)>,
    /// The rounds of offsets their distance has used up.
    pub absorbed: HashSet<GeoId>,
    /// The parts of texts and templates put down that nothing is made to
    /// ([`crate::model::SketchModel::is_untaken`]).
    pub untaken: HashSet<GeoId>,
    /// The relations that hold projected geometry to the model.
    pub locks: HashSet<ConstraintId>,
    /// Those of them that hold it where the model crosses the plane.
    pub crossings: HashSet<ConstraintId>,
    /// What of the sketch is held on the model, each with its locks.
    pub holds: Vec<(GeoId, Vec<ConstraintId>)>,
    /// By what is held: which of [`Self::holds`] is its.
    pub first_of: HashMap<GeoId, usize>,
    /// By a lock: which of [`Self::holds`] it is one of.
    pub held_by: HashMap<ConstraintId, usize>,
    /// The curves a relation in conflict is on.
    pub conflicting: HashSet<GeoId>,
}

/// The straight lines of a sketch, found by the line they lie on.
#[derive(Debug, Default)]
pub(crate) struct Lines {
    /// How many, and the furthest any of their ends is from the origin.
    pub count: usize,
    pub size: f64,
    /// Each line's ends in the sketch's order, by its way and its distance
    /// from the origin, both rounded.
    on: HashMap<(i64, i64), Vec<Ends>>,
}

/// A line's place in the sketch, and where its two ends are.
type Ends = (usize, Point2, Point2);

/// How many ways a line can run, half a turn of them.
const WAYS: i64 = 1 << 20;

impl Lines {
    fn of(state: &SketchState) -> Self {
        let lines = || {
            state
                .geometry
                .iter()
                .filter_map(|item| match item.geometry {
                    Geometry::Line { start, end } => Some((start, end)),
                    _ => None,
                })
        };
        let mut out = Self {
            count: lines().count(),
            size: lines()
                .map(|(a, b)| geometry::length(a).max(geometry::length(b)))
                .fold(0.0, f64::max),
            on: HashMap::new(),
        };
        for (k, (a, b)) in lines().enumerate() {
            if let Some(along) = geometry::normalize(geometry::sub(b, a)) {
                let place = out.place(a, along);
                out.on.entry(place).or_default().push((k, a, b));
            }
        }
        out
    }

    /// Where the line through `p` running `along` is kept.
    fn place(&self, p: Point2, along: Point2) -> (i64, i64) {
        let turn = along[1].atan2(along[0]) / std::f64::consts::PI;
        let way = (turn * WAYS as f64).round() as i64;
        // the same line, whichever way round it was drawn
        let unit = if (0..WAYS).contains(&way) { 1.0 } else { -1.0 };
        let off = unit * geometry::cross(along, p) / (1e-5 * (1.0 + self.size));
        (way.rem_euclid(WAYS), off.round() as i64)
    }

    /// The lines that may lie on the one through `p` running `along`, in the
    /// sketch's order: all that do, and any that all but do.
    pub(crate) fn along(&self, p: Point2, along: Point2) -> Vec<(Point2, Point2)> {
        let (way, off) = self.place(p, along);
        let mut out: Vec<(usize, Point2, Point2)> = vec![];
        for turn in -1..=1 {
            let w = way + turn;
            // past half a turn the other way round, so the other side
            let side = if (0..WAYS).contains(&w) { 1 } else { -1 };
            for near in -1..=1 {
                let at = (w.rem_euclid(WAYS), side * (off + near));
                out.extend(self.on.get(&at).into_iter().flatten());
            }
        }
        out.sort_by_key(|(k, ..)| *k);
        out.into_iter().map(|(_, a, b)| (a, b)).collect()
    }
}

/// A [`SketchState`] and its [`Index`]. Not `Clone`: `state.clone()` is the
/// state's own.
#[derive(Debug, Default)]
pub struct Tracked {
    state: SketchState,
    /// The curves' part, which the locks' reads.
    curves: OnceLock<Index>,
    locks: OnceLock<Index>,
    lines: OnceLock<Lines>,
    bounds: OnceLock<Option<[Point2; 2]>>,
}

impl Tracked {
    pub fn new(state: SketchState) -> Self {
        Self {
            state,
            ..Self::default()
        }
    }

    pub fn into_inner(self) -> SketchState {
        self.state
    }

    /// The index's curves (`internal`, `axes`, `poles`, `legs`, `absorbed`,
    /// `untaken`, `conflicting`), by `make` the first time.
    pub(crate) fn curves(&self, make: impl FnOnce(&SketchState) -> Index) -> &Index {
        self.curves.get_or_init(|| make(&self.state))
    }

    /// The index's locks (`locks`, `crossings`, `holds`, `held_by`), by `make`
    /// the first time.
    pub(crate) fn locks(&self, make: impl FnOnce() -> Index) -> &Index {
        self.locks.get_or_init(make)
    }

    /// The bounds of all its geometry: a dimension not placed yet asks which
    /// side of the sketch it is on.
    pub(crate) fn bounds(&self) -> Option<[Point2; 2]> {
        *self
            .bounds
            .get_or_init(|| crate::model::bounds_of(self.geometry.iter().chain(&self.external)))
    }

    /// The sketch's straight lines, by where they lie.
    pub(crate) fn lines(&self) -> &Lines {
        self.lines.get_or_init(|| Lines::of(&self.state))
    }
}

impl Deref for Tracked {
    type Target = SketchState;

    fn deref(&self) -> &SketchState {
        &self.state
    }
}

impl DerefMut for Tracked {
    fn deref_mut(&mut self) -> &mut SketchState {
        self.curves.take();
        self.locks.take();
        self.lines.take();
        self.bounds.take();
        &mut self.state
    }
}

impl From<SketchState> for Tracked {
    fn from(state: SketchState) -> Self {
        Self::new(state)
    }
}

impl PartialEq for Tracked {
    fn eq(&self, other: &Self) -> bool {
        self.state == other.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dimension, dof, glyphs, items, model::SketchModel};
    use cad_protocol::sketch::{Constraint, ConstraintKind, GeoRef, GeometryItem, PointPos};
    use std::time::{Duration, Instant};

    fn line(id: i32, start: Point2, end: Point2) -> GeometryItem {
        GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        }
    }

    fn relation(
        id: u32,
        kind: ConstraintKind,
        first: GeoRef,
        second: Option<GeoRef>,
    ) -> Constraint {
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

    fn at(geo: i32, pos: PointPos) -> GeoRef {
        GeoRef {
            geo: GeoId(geo),
            pos,
        }
    }

    #[test]
    fn a_write_to_the_state_drops_what_was_worked_out() {
        let mut m = SketchModel::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [9.0, 0.0]),
                GeometryItem {
                    id: GeoId(1),
                    geometry: Geometry::Circle {
                        center: [0.0, 0.0],
                        radius: 1.0,
                    },
                    construction: true,
                },
            ],
            ..Default::default()
        });
        assert!(!m.is_internal(GeoId(1)) && !m.is_control_point(GeoId(1)));
        assert_eq!(m.bounds().map(|b| b[1][0]), Some(9.0));
        m.state.constraints.push(relation(
            0,
            ConstraintKind::InternalAlignment,
            at(1, PointPos::Mid),
            Some(at(0, PointPos::None)),
        ));
        assert!(m.is_internal(GeoId(1)) && m.is_control_point(GeoId(1)));
        assert!(m.constraint(ConstraintId(0)).is_some());
        m.state.geometry[0].geometry = Geometry::Line {
            start: [0.0, 0.0],
            end: [20.0, 0.0],
        };
        assert_eq!(m.bounds().map(|b| b[1][0]), Some(20.0));
        // a copy has its own
        let copy = m.clone();
        m.state.constraints.clear();
        assert!(copy.is_internal(GeoId(1)) && !m.is_internal(GeoId(1)));
    }

    #[test]
    fn lines_are_found_along_their_line_whichever_way_they_run() {
        for turn in [0.0f64, 1e-13, -1e-13, 0.3, 1.2, 1.57, 2.9, 3.1] {
            let way = [turn.cos(), turn.sin()];
            let on = |t: f64| {
                [
                    5.0 - 2.0 * way[1] + t * way[0],
                    3.0 + 2.0 * way[0] + t * way[1],
                ]
            };
            let off = |t: f64| {
                let p = on(t);
                [p[0] - 0.5 * way[1], p[1] + 0.5 * way[0]]
            };
            let lines = Lines::of(&SketchState {
                geometry: vec![
                    line(0, on(0.0), on(4.0)),
                    line(1, off(0.0), off(4.0)),
                    line(2, on(9.0), on(6.0)),
                    line(3, on(1.0), off(3.0)),
                ],
                ..Default::default()
            });
            for way in [way, [-way[0], -way[1]]] {
                let found = lines.along(on(-3.0), way);
                assert_eq!(
                    found,
                    vec![(on(0.0), on(4.0)), (on(9.0), on(6.0))],
                    "{turn}"
                );
            }
        }
    }

    /// Five hundred rectangles, each its width dimensioned: what a pointer
    /// move and a frame ask of the sketch, inside the time a click has. Each of
    /// them was that much or more by itself.
    #[test]
    fn a_frame_of_two_thousand_lines_is_well_inside_a_tenth_of_a_second() {
        let mut state = SketchState::default();
        for k in 0..500 {
            let (x, y) = (f64::from(k % 25) * 30.0, f64::from(k / 25) * 20.0);
            let p = [[x, y], [x + 20.0, y], [x + 20.0, y + 10.0], [x, y + 10.0]];
            let g = 4 * k;
            for i in 0..4 {
                state
                    .geometry
                    .push(line(g + i, p[i as usize], p[(i as usize + 1) % 4]));
                state.constraints.push(relation(
                    state.constraints.len() as u32,
                    ConstraintKind::Coincident,
                    at(g + i, PointPos::End),
                    Some(at(g + (i + 1) % 4, PointPos::Start)),
                ));
            }
            for (i, kind) in [
                (0, ConstraintKind::Horizontal),
                (1, ConstraintKind::Vertical),
            ] {
                let id = state.constraints.len() as u32;
                state
                    .constraints
                    .push(relation(id, kind, at(g + i, PointPos::None), None));
            }
            let id = state.constraints.len() as u32;
            let mut width = relation(id, ConstraintKind::Distance, at(g, PointPos::None), None);
            width.value = Some(20.0);
            state.constraints.push(width);
        }
        let model = SketchModel::new(state);
        // the quickest of three: another program's burst is not the sketch's
        let took = (0..3)
            .map(|_| {
                let fresh = model.clone();
                let t = Instant::now();
                assert!(items::hit(&fresh, [10.0, 0.0], 0.5).is_some());
                assert_eq!(dimension::values_at(&fresh, 0.1).len(), 500);
                assert_eq!(dof::classify(&fresh).len(), 2000);
                assert!(!glyphs::layout(&fresh).is_empty());
                assert!(items::pickable_points(&fresh).len() > 2000);
                t.elapsed()
            })
            .min()
            .unwrap();
        assert!(took < Duration::from_millis(50), "{took:?}");
    }

    /// Two thousand edges of the model projected, each held to it by its ends: the glyphs of a frame, one an edge, and what each is.
    /// What each hold was, asked of every relation, was most of it.
    #[test]
    fn a_frame_of_two_thousand_projected_edges_is_well_inside_a_tenth_of_a_second() {
        use cad_protocol::sketch::{ExternalLink, ExternalMode};
        let mut state = SketchState::default();
        for k in 0..2000 {
            let (x, y) = (f64::from(k % 50) * 30.0, f64::from(k / 50) * 20.0);
            let (a, b) = ([x, y], [x + 20.0, y]);
            state.geometry.push(GeometryItem {
                construction: true,
                ..line(k, a, b)
            });
            state.external.push(line(-3 - k, a, b));
            state.external_links.push(ExternalLink {
                object: "Extrude".into(),
                element: cad_core::ids::ElementName(format!("Edge{}", k + 1)),
                mode: match k {
                    0 => ExternalMode::Intersection,
                    _ => ExternalMode::Projection,
                },
                missing: false,
            });
            for pos in [PointPos::Start, PointPos::End] {
                let id = state.constraints.len() as u32;
                state.constraints.push(relation(
                    id,
                    ConstraintKind::Coincident,
                    at(k, pos),
                    Some(at(-3 - k, pos)),
                ));
            }
        }
        let model = SketchModel::new(state);
        let took = (0..3)
            .map(|_| {
                let fresh = model.clone();
                let t = Instant::now();
                let glyphs = glyphs::layout(&fresh);
                let took = t.elapsed();
                assert_eq!(glyphs.len(), 2000);
                assert_eq!(glyphs[0].held, Some(crate::model::Hold::OnIntersection));
                assert_eq!(glyphs[1].held, Some(crate::model::Hold::OnEdge));
                took
            })
            .min()
            .unwrap();
        assert!(took < Duration::from_millis(50), "{took:?}");
    }
}
