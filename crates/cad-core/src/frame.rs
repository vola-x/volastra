//! Where a move, a turn or a scale stands and which way its axes go
//! (Pivot and Orientation): the pivot
//! among the boxes of what it takes, and the axes of a plane and of a line.
//!
//! Written once, here, for the engine that builds with them
//! (`cad_features::bodyops`, `resolve`) and the app that shows them
//! before the engine has built (the bodies' Move/Copy and Scale preview,
//! `move_preview`; the Curves' Move, Rotate, Scale and Duplicate,
//! `transform_frame`), so what is previewed is what is built: each was
//! written in both, and the pivot a third time.
//!
//! Points and vectors are `[x, y, z]`, mm, as the engine and the protocol
//! have them. The arithmetic is the engine's as it was, to the bit: what a
//! feature saved before builds to does not change.

use cad_words::core::frame as words;
use serde::{Deserialize, Serialize};

type V3 = [f64; 3];

/// Where a turn or a scale stands among the things it takes (bodies, a
/// body's faces and edges, the Curves' curves and points): the middle of
/// the box round them all, the average of each one's box's middle, or the
/// middle of the last one's (the active one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pivot {
    #[default]
    Bbox,
    Median,
    Active,
}

impl Pivot {
    pub const ALL: [Pivot; 3] = [Pivot::Bbox, Pivot::Median, Pivot::Active];

    /// As a tool's call and a command name it.
    pub fn word(self) -> &'static str {
        match self {
            Pivot::Bbox => "bbox",
            Pivot::Median => "median",
            Pivot::Active => "active",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.word() == word)
    }

    /// As a panel shows it.
    pub fn label(self) -> &'static str {
        self.label_msg().text()
    }

    /// Its label as a message, to go into a sentence and follow the language.
    pub fn label_msg(self) -> cad_words::Msg {
        match self {
            Pivot::Bbox => words::BBOX,
            Pivot::Median => words::MEDIAN,
            Pivot::Active => words::ACTIVE,
        }
    }

    /// The one after it, as a key goes round them.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// The point it stands at among `boxes` (each thing's low and high
    /// corner, in the order picked, the last the active one's); none where
    /// there is no box to stand among.
    pub fn among(self, boxes: &[(V3, V3)]) -> Option<V3> {
        let middle = |(lo, hi): (V3, V3)| {
            [
                (lo[0] + hi[0]) / 2.0,
                (lo[1] + hi[1]) / 2.0,
                (lo[2] + hi[2]) / 2.0,
            ]
        };
        let last = boxes.last().copied()?;
        Some(match self {
            Pivot::Active => middle(last),
            Pivot::Median => {
                let n = boxes.len() as f64;
                let sum = boxes
                    .iter()
                    .map(|b| middle(*b))
                    .fold([0.0; 3], |a, m| [a[0] + m[0], a[1] + m[1], a[2] + m[2]]);
                [sum[0] / n, sum[1] / n, sum[2] / n]
            }
            Pivot::Bbox => middle(boxes.iter().fold(last, |(lo, hi), (l, h)| {
                (
                    [lo[0].min(l[0]), lo[1].min(l[1]), lo[2].min(l[2])],
                    [hi[0].max(h[0]), hi[1].max(h[1]), hi[2].max(h[2])],
                )
            })),
        })
    }
}

fn unit(v: V3) -> Option<V3> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (n.is_finite() && n > 1e-12).then(|| [v[0] / n, v[1] / n, v[2] / n])
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The X a plane facing `normal` takes when it says none (a standard plane,
/// a flat face): the part's X, but for a plane facing X, whose X is the
/// part's Y, as the standard planes' are (Top and Front X, Right Y).
pub fn plane_x(normal: V3) -> V3 {
    let n = unit(normal).unwrap_or([0.0, 0.0, 1.0]);
    let along = if n[0].abs() > 0.5 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    // square to the normal
    let d = along[0] * n[0] + along[1] * n[1] + along[2] * n[2];
    unit([
        along[0] - d * n[0],
        along[1] - d * n[1],
        along[2] - d * n[2],
    ])
    .unwrap_or(along)
}

/// The X, Y and normal of a plane facing `normal` that says no X of its
/// own: X by [`plane_x`], Y square to both, the normal made unit (the
/// part's Z where it is none).
pub fn plane_axes(normal: V3) -> [V3; 3] {
    let n = unit(normal).unwrap_or([0.0, 0.0, 1.0]);
    let x = plane_x(n);
    [x, cross(n, x), n]
}

/// Axes with X along `d` (unit): Y square to it and to the part's Z (its X
/// where `d` runs nearly along Z), Z square to both.
pub fn axes_along(d: V3) -> [V3; 3] {
    let helper = if d[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let y = cross(helper, d);
    let n = (y[0] * y[0] + y[1] * y[1] + y[2] * y[2]).sqrt();
    let y = y.map(|v| v / n);
    [d, y, cross(d, y)]
}

/// How curves picked as a profile lie, from points along
/// them: the middle of their box, the plane they lie in where they lie in
/// one (`flat`: its origin, their middle's foot on it, and its normal, its
/// largest part positive), and the way an extrude of them goes unasked
/// (`way`, a unit): that normal; for curves in no one plane, the normal of
/// the plane through the two points farthest apart and the one farthest
/// from the line between them, its largest part positive; for one straight
/// line, the part's axis most square to it, Z before Y before X (a line on
/// the Top Plane stands up as a wall). Written once for the engine that
/// builds with it (`cad_features::curves_profile`, its handle) and the
/// app that places the arrow before the engine has built
/// (`tool_bind::profile_frame`), so the arrow goes the way the build does;
/// both ask it through [`curves_lie_drawn`], where the plane the curves were
/// drawn on comes first.
/// `flat`'s arithmetic is the engine's `plane_through` as it was, to the
/// bit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvesLie {
    pub centre: V3,
    pub flat: Option<(V3, V3)>,
    pub way: V3,
}

pub fn curves_lie(points: &[V3]) -> CurvesLie {
    let sub = |a: V3, b: V3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let len = |a: V3| dot(a, a).sqrt();
    let scaled = |a: V3, s: f64| [a[0] * s, a[1] * s, a[2] * s];
    let up = |mut n: V3| {
        let largest = (0..3)
            .max_by(|i, j| n[*i].abs().total_cmp(&n[*j].abs()))
            .unwrap_or(2);
        if n[largest] < 0.0 {
            n = scaled(n, -1.0);
        }
        n
    };
    const Z: V3 = [0.0, 0.0, 1.0];
    let Some(&first) = points.first() else {
        return CurvesLie {
            centre: [0.0; 3],
            flat: None,
            way: Z,
        };
    };
    let mut lo = first;
    let mut hi = first;
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let centre = scaled([lo[0] + hi[0], lo[1] + hi[1], lo[2] + hi[2]], 0.5);
    let size = len(sub(hi, lo));
    let nowhere = CurvesLie {
        centre,
        flat: None,
        way: Z,
    };
    if !size.is_finite() || size < 1e-9 {
        return nowhere;
    }
    // the farthest from the first, then the farthest from the line to it
    let far = |from: &dyn Fn(&V3) -> f64| {
        points
            .iter()
            .copied()
            .max_by(|a, b| from(a).total_cmp(&from(b)))
            .unwrap_or(first)
    };
    let a = far(&|p| len(sub(*p, first)));
    let ab = sub(a, first);
    let b = far(&|p| len(cross(ab, sub(*p, first))));
    let n = cross(ab, sub(b, first));
    let n_len = len(n);
    if n_len <= 1e-9 * size * size {
        // one straight line: the axis most square to it, Z first
        let Some(u) = unit(ab) else {
            return nowhere;
        };
        let axes = [Z, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        let way = axes
            .into_iter()
            .min_by(|p, q| {
                let (dp, dq) = (dot(*p, u).abs(), dot(*q, u).abs());
                // a tie (within a millionth) goes to the earlier
                if (dp - dq).abs() < 1e-6 {
                    std::cmp::Ordering::Less
                } else {
                    dp.total_cmp(&dq)
                }
            })
            .unwrap_or(Z);
        return CurvesLie {
            centre,
            flat: None,
            way,
        };
    }
    let n = up(scaled(n, 1.0 / n_len));
    let tolerance = 1e-6 * size.max(1.0);
    if points
        .iter()
        .any(|p| dot(sub(*p, first), n).abs() > tolerance)
    {
        return CurvesLie {
            centre,
            flat: None,
            way: n,
        };
    }
    let origin = sub(centre, scaled(n, dot(sub(centre, first), n)));
    CurvesLie {
        centre,
        flat: Some((origin, n)),
        way: n,
    }
}

/// [`curves_lie`], with the normal of the plane the curves were drawn on where
/// it is known (an extrude of a line goes square to where it was drawn, not a
/// way of its own). Curves in one plane go along its normal as before. One
/// straight line goes along `drawn` made square to it; curves in no one plane
/// go along `drawn`; each its largest part positive, as a plane's normal is.
/// Where `drawn` runs along the line, or is none, as [`curves_lie`] says.
pub fn curves_lie_drawn(points: &[V3], drawn: Option<V3>) -> CurvesLie {
    let lie = curves_lie(points);
    let Some(d) = drawn.and_then(unit) else {
        return lie;
    };
    if lie.flat.is_some() {
        return lie;
    }
    let way = match straight_way(points) {
        // square to the line, in the plane of the line and `d`
        Some(u) => {
            let k = d[0] * u[0] + d[1] * u[1] + d[2] * u[2];
            match unit([d[0] - k * u[0], d[1] - k * u[1], d[2] - k * u[2]]) {
                Some(w) if k.abs() < 1.0 - 1e-6 => w,
                _ => return lie,
            }
        }
        None => d,
    };
    CurvesLie {
        way: largest_positive(way),
        ..lie
    }
}

/// The way `points` run where they lie on one straight line (a unit, from
/// the first toward the one farthest from it): one line picked, or lines end
/// to end along one; none where they bend, or have no length.
pub fn straight_way(points: &[V3]) -> Option<V3> {
    let &first = points.first()?;
    let far = points
        .iter()
        .copied()
        .fold(first, |b, c| far_of(first, b, c));
    let along = unit([far[0] - first[0], far[1] - first[1], far[2] - first[2]])?;
    let size = len3([far[0] - first[0], far[1] - first[1], far[2] - first[2]]);
    points
        .iter()
        .all(|p| {
            let r = [p[0] - first[0], p[1] - first[1], p[2] - first[2]];
            len3(cross(r, along)) <= 1e-6 * size.max(1.0)
        })
        .then_some(along)
}

/// The normal the curves `drawn` were all drawn on: the
/// first known, where every other known one is parallel to it (either way);
/// none where none is known or two differ. Curves whose plane is not known
/// take no part.
pub fn drawn_together(drawn: impl IntoIterator<Item = Option<V3>>) -> Option<V3> {
    let mut known = drawn.into_iter().flatten();
    let first = known.next()?;
    known.all(|n| parallel(n, first)).then_some(first)
}

/// Whether two directions run the same way or opposite ways (to a millionth).
pub fn parallel(a: V3, b: V3) -> bool {
    match (unit(a), unit(b)) {
        (Some(a), Some(b)) => (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).abs() >= 1.0 - 1e-6,
        _ => false,
    }
}

/// Of `b` and `c`, the one farther from `a`.
fn far_of(a: V3, b: V3, c: V3) -> V3 {
    let d = |p: V3| len3([p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
    if d(c) > d(b) { c } else { b }
}

fn len3(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// `n` turned so its largest part is positive, as [`curves_lie`] fixes a
/// plane's normal.
fn largest_positive(n: V3) -> V3 {
    let largest = (0..3)
        .max_by(|i, j| n[*i].abs().total_cmp(&n[*j].abs()))
        .unwrap_or(2);
    if n[largest] < 0.0 {
        [-n[0], -n[1], -n[2]]
    } else {
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const X: V3 = [1.0, 0.0, 0.0];
    const Y: V3 = [0.0, 1.0, 0.0];
    const Z: V3 = [0.0, 0.0, 1.0];

    // from the app's `transform_frame`, where the axes were worked out too
    #[test]
    fn a_plane_with_no_x_of_its_own_takes_the_standard_planes() {
        assert_eq!(plane_axes(Z), [X, Y, Z]);
        assert_eq!(plane_axes([0.0, -1.0, 0.0]), [X, Z, [0.0, -1.0, 0.0]]);
        assert_eq!(plane_axes(X), [Y, Z, X]);
    }

    // from the app's `feature_move`, where the pivot was worked out too
    #[test]
    fn each_pivot_stands_among_the_boxes() {
        let boxes = [
            ([0.0; 3], [2.0, 2.0, 2.0]),
            ([10.0, 0.0, 0.0], [12.0, 4.0, 2.0]),
        ];
        assert_eq!(Pivot::Bbox.among(&boxes), Some([6.0, 2.0, 1.0]));
        assert_eq!(Pivot::Median.among(&boxes), Some([6.0, 1.5, 1.0]));
        assert_eq!(Pivot::Active.among(&boxes), Some([11.0, 2.0, 1.0]));
        assert_eq!(Pivot::Bbox.among(&[]), None);
    }
}
