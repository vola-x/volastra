//! A sketch's curves found by where they lie, for asking of one more curve
//! whether it is drawn already ([`same_curve`]) without reading every curve
//! there: Project Geometry on a whole part asks it of thousands.

use crate::geometry::{point_of, same_curve};
use cad_protocol::sketch::{Geometry, Point2, PointPos};
use std::collections::HashMap;

/// The side of the squares the plane is cut into, millimetres: far above
/// any tolerance asked with, far below what a sketch draws apart.
const CELL: f64 = 1e-3;

type Cell = (i64, i64);

/// Curves and points of a sketch, by where they are.
pub struct Drawn {
    tol: f64,
    curves: HashMap<Cell, Vec<Geometry>>,
    ends: HashMap<Cell, Vec<Point2>>,
}

impl Drawn {
    /// `geometry`, told apart to within `tol`.
    pub fn of<'a>(geometry: impl IntoIterator<Item = &'a Geometry>, tol: f64) -> Self {
        let mut out = Drawn {
            tol,
            curves: HashMap::new(),
            ends: HashMap::new(),
        };
        for g in geometry {
            out.add(g);
        }
        out
    }

    pub fn add(&mut self, g: &Geometry) {
        self.curves
            .entry(cell(anchor(g)))
            .or_default()
            .push(g.clone());
        for p in ends_of(g) {
            self.ends.entry(cell(p)).or_default().push(p);
        }
    }

    /// Whether `g` is there already, whichever way round it runs.
    pub fn has(&self, g: &Geometry) -> bool {
        self.near(anchor(g))
            .filter_map(|c| self.curves.get(&c))
            .flatten()
            .any(|there| same_curve(there, g, self.tol))
    }

    /// Whether a curve there starts or ends at `p`, or a point is there.
    pub fn ends_at(&self, p: Point2) -> bool {
        self.near(p)
            .filter_map(|c| self.ends.get(&c))
            .flatten()
            .any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) <= self.tol)
    }

    /// The squares anything within the tolerance of `p` is in: one, or those
    /// beside it where `p` is at an edge of its own.
    fn near(&self, p: Point2) -> impl Iterator<Item = Cell> + use<> {
        let low = cell([p[0] - self.tol, p[1] - self.tol]);
        let high = cell([p[0] + self.tol, p[1] + self.tol]);
        (low.0..=high.0).flat_map(move |x| (low.1..=high.1).map(move |y| (x, y)))
    }
}

fn cell(p: Point2) -> Cell {
    ((p[0] / CELL).floor() as i64, (p[1] / CELL).floor() as i64)
}

/// A place two of the same curve share whichever way round they run: a
/// point itself, the middle of a curve's ends, a round one's centre.
fn anchor(g: &Geometry) -> Point2 {
    match g {
        Geometry::Point { at } => *at,
        Geometry::Circle { center, .. }
        | Geometry::Arc { center, .. }
        | Geometry::Ellipse { center, .. }
        | Geometry::EllipticalArc { center, .. } => *center,
        Geometry::Line { start, end } => middle(*start, *end),
        Geometry::BSpline { poles, .. } => match (poles.first(), poles.last()) {
            (Some(a), Some(b)) => middle(*a, *b),
            _ => [0.0, 0.0],
        },
    }
}

fn middle(a: Point2, b: Point2) -> Point2 {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// Where a curve starts and ends, and where a point is: none of a whole
/// circle or ellipse, which end nowhere.
fn ends_of(g: &Geometry) -> impl Iterator<Item = Point2> {
    let whole = matches!(g, Geometry::Circle { .. } | Geometry::Ellipse { .. });
    [PointPos::Start, PointPos::End]
        .into_iter()
        .filter(move |_| !whole)
        .filter_map(|pos| point_of(g, pos))
        .collect::<Vec<_>>()
        .into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: Point2, b: Point2) -> Geometry {
        Geometry::Line { start: a, end: b }
    }

    /// A curve is found either way round, across the edge of a square, and
    /// not where it differs by more than the tolerance; its ends are found.
    #[test]
    fn a_curve_is_found_by_where_it_lies() {
        let there = [
            line([0.0, 0.0], [10.0, 0.0]),
            Geometry::Circle {
                center: [3.0, 3.0],
                radius: 1.0,
            },
            Geometry::Point { at: [-2.0, 5.0] },
        ];
        let drawn = Drawn::of(&there, 1e-6);
        for g in &there {
            assert!(drawn.has(g), "{g:?}");
        }
        assert!(drawn.has(&line([10.0, 0.0], [0.0, 0.0])), "run backwards");
        // its middle a hair the other side of a square's edge
        assert!(drawn.has(&line([-4e-7, -4e-7], [10.0, -4e-7])));
        assert!(!drawn.has(&line([0.0, 0.0], [10.0, 1e-5])));
        // the same middle and another length
        assert!(!drawn.has(&line([1.0, 0.0], [9.0, 0.0])));
        assert!(!drawn.has(&Geometry::Circle {
            center: [3.0, 3.0],
            radius: 2.0,
        }));
        assert!(drawn.ends_at([10.0, 3e-7]));
        assert!(drawn.ends_at([-2.0, 5.0]));
        assert!(!drawn.ends_at([5.0, 0.0]), "its middle is no end");
        assert!(!drawn.ends_at([3.0, 3.0]), "a circle ends nowhere");
    }
}
