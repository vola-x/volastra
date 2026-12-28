//! Guide curves and points (stage 3): curves and points
//! inside the hole that the fill passes through.
//!
//! Each point of a guide is placed in the parameter square where the fill
//! without guides comes nearest it, so the guides keep the fill's own
//! parametrisation, and held there through the solve and the fairing as a
//! side's point held in position is. A point the fill does not reach
//! inside its boundary is left out (the face does not go there), and so
//! is one whose nearest place is within reach of a point of a side held
//! in position, or that lies within reach of one itself: there the side
//! holds the fill already, and two places in the square for one point
//! would crease it. Where a guide is missed, the knots are made finer
//! there, as where a side is.
//!
//! Relaxed ([`crate::Options::relax_within`]), the guides are springs
//! instead: the fill is solved with each point pulling on it by the stretch
//! of guide it stands for ([`springs`]), the springs as soft as keeps every
//! guide within the distance asked ([`rest_within`]), and where it comes to
//! rest is held from then on ([`relaxed`]), so nothing after (finer knots,
//! fairing, the lighter net) pulls it on to the guides. Guides that cannot
//! all be met smoothly (passing near each other but not through, ending
//! short of a side) are met as nearly as the springs and the plate between
//! them allow, never pinching it.

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::bspline::Surface;
use crate::fair::Keep;

/// A guide: its points in order along it, or the one point it is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Guide {
    pub points: Vec<DVec3>,
}

/// How close the fill came to a guide: the largest distance from its
/// points inside the boundary to the surface, mm; none where no point of
/// it is inside.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GuideReport {
    pub gap: Option<f64>,
}

/// A point of a guide, placed in the square.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placed {
    pub guide: usize,
    pub uv: DVec2,
    /// Where the fill is held at `uv`: the guide's own point, or, where the
    /// guides are relaxed ([`relaxed`]), where the fill came to rest near it.
    pub point: DVec3,
    /// The guide's own point, which the report measures the fill from.
    pub wanted: DVec3,
    /// How much of its guide the point stands for, mm: half the way to the
    /// points either side along it; none for a guide that is one point, which
    /// stands for [`POINT_STRETCH`] of the hole's size ([`springs`]).
    pub stretch: Option<f64>,
    /// Held as a spring of this stiffness rather than as hard as a side's
    /// point (the solve that finds where relaxed guides let the fill rest,
    /// [`relaxed`]); none, held hard.
    pub soft: Option<f64>,
}

/// The share of the hole's size a guide that is one point pulls as hard as,
/// where the guides are relaxed: as a curve that long would.
pub(crate) const POINT_STRETCH: f64 = 0.25;

/// The guides' points as springs pulling the fill near them, for the solve that finds where relaxed
/// guides let it rest: each `strength` times the stretch of guide it stands for over the hole's
/// `size` cubed. The plate's energy counts no length, a guide's gap squared along its length counts
/// three, so the share of the hole the fill comes to rest from a guide is the same whatever the
/// part's size, the spans of the net and the guide's points.
pub(crate) fn springs(placed: &[Placed], strength: f64, size: f64) -> Vec<Placed> {
    let scale = strength / size.max(1e-9).powi(3);
    placed
        .iter()
        .map(|g| Placed {
            soft: Some(scale * g.stretch.unwrap_or(POINT_STRETCH * size)),
            ..*g
        })
        .collect()
}

/// The springs' strengths [`rest_within`] searches between, as powers of ten
/// ([`springs`]): at the softest a guide hardly moves the fill, at the
/// hardest it is held as hard as a side's point is.
const SOFTEST: f64 = 0.0;
const HARDEST: f64 = 8.0;

/// Halvings of the search between them: the strength to within 2%, the
/// distance a guide comes to with it.
const HALVINGS: usize = 10;

/// What the search aims below the distance asked, so the fairing and the
/// lighter net after, which keep each guide as near as the solve did to 5%
/// ([`no_worse`]), still keep it within.
const MARGIN: f64 = 0.95;

/// The guides' points held where the fill rests with them as springs as soft
/// as keeps every one of the `count` guides within `within` mm
/// (Relax's distance): `rest` solves the fill with the
/// springs given. Guides that cannot all come within it (two passing a
/// little apart where they cross) are met as nearly as they allow: the
/// softest springs that come within a twentieth more than the hardest do. A
/// dozen solves on the knots the fill starts on, each one linear solve.
pub(crate) fn rest_within(
    placed: &[Placed],
    count: usize,
    within: f64,
    size: f64,
    rest: &mut dyn FnMut(&[Placed]) -> Result<Surface, crate::Error>,
) -> Result<Vec<Placed>, crate::Error> {
    let worst = |s: &Surface| {
        reported(s, count, placed)
            .iter()
            .filter_map(|r| r.gap)
            .fold(0.0, f64::max)
    };
    let mut at = |power: f64| rest(&springs(placed, 10f64.powf(power), size));
    let hardest = at(HARDEST)?;
    let aim = (MARGIN * within.abs()).max(1.05 * worst(&hardest));
    let softest = at(SOFTEST)?;
    if worst(&softest) <= aim {
        return Ok(relaxed(placed, &softest));
    }
    let (mut lo, mut hi, mut best) = (SOFTEST, HARDEST, hardest);
    for _ in 0..HALVINGS {
        let mid = (lo + hi) / 2.0;
        let s = at(mid)?;
        if worst(&s) <= aim {
            hi = mid;
            best = s;
        } else {
            lo = mid;
        }
    }
    Ok(relaxed(placed, &best))
}

/// The guides' points held where `rested`, the fill solved with them as
/// springs ([`springs`]), passes at their places: the solve and the fairing
/// after it then keep that shape, never pulled on to the guides themselves.
pub(crate) fn relaxed(placed: &[Placed], rested: &Surface) -> Vec<Placed> {
    placed
        .iter()
        .map(|g| Placed {
            point: rested.point(g.uv.x, g.uv.y),
            soft: None,
            ..*g
        })
        .collect()
}

/// Grid points each way where a guide point's place is first looked for,
/// before Newton's method takes it the rest of the way.
const GRID: usize = 24;

/// How far a guide point lies from the fill without guides, at most, as a
/// share of the hole's size, for its nearest point to be its place: past
/// it the guide is somewhere else altogether.
const FAR: f64 = 10.0;

/// The guides' points placed on `surface` (the fill without them): each
/// at its nearest point, kept where that is `inside` the boundary and no
/// nearer than `reach` to any of the `held` points. `size` is the hole's.
pub(crate) fn place(
    surface: &Surface,
    guides: &[Guide],
    inside: &dyn Fn(DVec2) -> bool,
    held: &[DVec3],
    reach: f64,
    size: f64,
) -> Vec<Placed> {
    // the grid's points that lie inside, and where they are
    let mut grid: Vec<(DVec2, DVec3)> = Vec::new();
    for i in 0..=GRID {
        for j in 0..=GRID {
            let uv = DVec2::new(i as f64 / GRID as f64, j as f64 / GRID as f64);
            if inside(uv) {
                grid.push((uv, surface.point(uv.x, uv.y)));
            }
        }
    }
    let mut out = Vec::new();
    for (g, guide) in guides.iter().enumerate() {
        let mut last: Option<DVec2> = None;
        let stretches = stretches(&guide.points);
        for (&point, &stretch) in guide.points.iter().zip(&stretches) {
            if held.iter().any(|h| h.distance(point) < reach) {
                continue;
            }
            // from the last point's place, else the grid's nearest; the
            // grid's too where the last's went astray
            let from_grid = || {
                grid.iter()
                    .min_by(|a, b| a.1.distance(point).total_cmp(&b.1.distance(point)))
                    .map(|&(uv, _)| crate::trim::nearest(surface, uv, point))
            };
            let mut found = last.map(|uv| crate::trim::nearest(surface, uv, point));
            if let Some(grid_found) = from_grid()
                && found.is_none_or(|f| f.1 > grid_found.1 * (1.0 + 1e-9) + 1e-9)
            {
                found = Some(grid_found);
            }
            let Some((uv, distance)) = found else {
                continue;
            };
            if distance > FAR * size || !inside(uv) {
                last = None;
                continue;
            }
            // its nearest place the boundary a side holds (a point beside a
            // tube, level with its rim, comes nearest the rim): the fill
            // reaches no nearer it inside, and held there too it would drag
            // the fill out after it
            let foot = surface.point(uv.x, uv.y);
            if held.iter().any(|h| h.distance(foot) < reach) {
                last = None;
                continue;
            }
            out.push(Placed {
                guide: g,
                uv,
                point,
                wanted: point,
                stretch,
                soft: None,
            });
            last = Some(uv);
        }
    }
    out
}

/// How much of a guide through `points` each stands for, mm
/// ([`Placed::stretch`]): none for a guide that is one point.
pub(crate) fn stretches(points: &[DVec3]) -> Vec<Option<f64>> {
    let n = points.len();
    if n < 2 {
        return vec![None; n];
    }
    (0..n)
        .map(|k| {
            let before = if k > 0 {
                points[k].distance(points[k - 1])
            } else {
                0.0
            };
            let after = if k + 1 < n {
                points[k].distance(points[k + 1])
            } else {
                0.0
            };
            Some((before + after) / 2.0)
        })
        .collect()
}

/// How close `surface` came to each of `count` guides by their placed
/// points, measured where each point's nearest point is (fairing may slide
/// the surface along itself), and where in the square the points out of
/// `tolerance` lie.
pub(crate) fn measured(
    surface: &Surface,
    count: usize,
    placed: &[Placed],
    tolerance: f64,
) -> (Vec<GuideReport>, Vec<DVec2>) {
    let mut gaps: Vec<Option<f64>> = vec![None; count];
    let mut misses = Vec::new();
    for g in placed {
        let (_, d) = crate::trim::nearest(surface, g.uv, g.point);
        gaps[g.guide] = Some(gaps[g.guide].map_or(d, |x: f64| x.max(d)));
        if d > tolerance {
            misses.push(g.uv);
        }
    }
    (
        gaps.into_iter().map(|gap| GuideReport { gap }).collect(),
        misses,
    )
}

/// How close `surface` came to each of `count` guides, from the guides' own
/// points: what the report says. The same as [`measured`]'s unless the guides
/// were relaxed, when the fill is held where it rested instead.
pub(crate) fn reported(surface: &Surface, count: usize, placed: &[Placed]) -> Vec<GuideReport> {
    let mut gaps: Vec<Option<f64>> = vec![None; count];
    for g in placed {
        let (_, d) = crate::trim::nearest(surface, g.uv, g.wanted);
        gaps[g.guide] = Some(gaps[g.guide].map_or(d, |x: f64| x.max(d)));
    }
    gaps.into_iter().map(|gap| GuideReport { gap }).collect()
}

/// Whether each placed point of a guide is within `tolerance`.
pub(crate) fn met(reports: &[GuideReport], tolerance: f64) -> bool {
    reports.iter().all(|r| r.gap.is_none_or(|g| g <= tolerance))
}

/// Whether `after` passes each guide within `tolerance`, or at least as
/// near as `before` did.
pub(crate) fn no_worse(after: &[GuideReport], before: &[GuideReport], tolerance: f64) -> bool {
    after.iter().zip(before).all(|(a, b)| match (a.gap, b.gap) {
        (Some(x), Some(y)) => x <= tolerance || x <= 1.05 * y,
        (Some(x), None) => x <= tolerance,
        (None, _) => true,
    })
}

/// Whether `after` passes further from a guide than `before` did: more
/// than twice as far and out of `tolerance`.
pub(crate) fn further(after: &[GuideReport], before: &[GuideReport], tolerance: f64) -> bool {
    after.iter().zip(before).any(|(a, b)| {
        a.gap
            .is_some_and(|g| g > (2.0 * b.gap.unwrap_or(0.0)).max(tolerance))
    })
}

/// What fairing keeps of a placed point: the point, held along the normal
/// as a side's point held in position is ([`Keep`]).
pub(crate) fn kept(g: &Placed) -> Keep {
    Keep {
        at: (g.uv.x, g.uv.y),
        point: g.point,
        normal: None,
        tangency: 0.0,
        bend: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, Side, fill_through};

    /// A side from `a` to `b`, straight, 33 points, held in position.
    fn line(a: DVec3, b: DVec3) -> Side {
        Side {
            points: (0..=32).map(|k| a.lerp(b, k as f64 / 32.0)).collect(),
            normals: None,
            beside: None,
            curvature: None,
            params: None,
            knots: None,
            degree: None,
            contact: false,
        }
    }

    /// A flat square 40 across, as four sides, or as five (the bottom in
    /// two): the four-sided path, or the trimmed one.
    fn square(five: bool) -> Vec<Side> {
        let c = [
            DVec3::new(-20.0, -20.0, 0.0),
            DVec3::new(20.0, -20.0, 0.0),
            DVec3::new(20.0, 20.0, 0.0),
            DVec3::new(-20.0, 20.0, 0.0),
        ];
        let mut sides: Vec<Side> = (0..4).map(|k| line(c[k], c[(k + 1) % 4])).collect();
        if five {
            let m = (c[0] + c[1]) / 2.0;
            sides.splice(0..1, [line(c[0], m), line(m, c[1])]);
        }
        sides
    }

    fn point(p: DVec3) -> Guide {
        Guide { points: vec![p] }
    }

    #[test]
    fn a_fill_passes_through_a_guide_point_on_either_path() {
        // A flat square with a point 10 above its middle,
        // four-sided and trimmed: the fill passes through it, its sides as
        // they were
        let top = DVec3::new(0.0, 0.0, 10.0);
        for five in [false, true] {
            let fill = fill_through(&square(five), &[point(top)], &Options::default()).unwrap();
            let r = &fill.report;
            assert_eq!(r.guides.len(), 1);
            assert!(r.guides[0].gap.is_some_and(|g| g < 1e-4), "{:?}", r.guides);
            assert!(r.sides.iter().all(|s| s.gap < 1e-4), "{:?}", r.sides);
            let (_, d) = crate::trim::nearest(&fill.surface, DVec2::splat(0.5), top);
            assert!(d < 1e-4, "{d}");
        }
    }

    #[test]
    fn a_fill_passes_along_a_guide_curve_and_leaves_out_what_it_cannot_reach() {
        // an arc across the square from edge to edge, 8 above its middle,
        // and a point far outside it: the fill passes along the arc, and
        // the point is none of its business (no gap)
        let r = (400.0 + 64.0) / 16.0;
        let centre = DVec3::new(0.0, 0.0, 8.0 - r);
        let half = 20.0_f64.atan2(r - 8.0);
        let arc: Vec<DVec3> = (0..=64)
            .map(|k| {
                let t = -half + 2.0 * half * k as f64 / 64.0;
                centre + DVec3::new(r * t.sin(), 0.0, r * t.cos())
            })
            .collect();
        let guides = [
            Guide {
                points: arc.clone(),
            },
            point(DVec3::new(100.0, 0.0, 0.0)),
        ];
        let fill = fill_through(&square(false), &guides, &Options::default()).unwrap();
        let report = &fill.report;
        assert!(
            report.guides[0].gap.is_some_and(|g| g < 1e-4),
            "{:?}",
            report.guides
        );
        assert_eq!(report.guides[1].gap, None);
        for q in &arc[8..57] {
            let (_, d) = crate::trim::nearest(&fill.surface, DVec2::splat(0.5), *q);
            assert!(d < 1e-3, "{q} {d}");
        }
    }

    #[test]
    fn a_guide_with_no_points_is_refused() {
        assert!(matches!(
            fill_through(
                &square(false),
                &[Guide { points: vec![] }],
                &Options::default()
            ),
            Err(crate::Error::GuidePoints(0))
        ));
    }
}
