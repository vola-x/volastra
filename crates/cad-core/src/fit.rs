//! What points sampled on a curve or a surface truly are, within a
//! tolerance: a line or a circle; a plane, a sphere or a cylinder about a
//! given axis. Geometry stored as a spline is often one of these: a chamfer
//! or a fillet along a revolved face, a knit, an imported part. Where only
//! the form matters, as for a mate's entities, it is taken as what it is
//! (a real part's rim, a circle to the eye and to a
//! micrometre, could not be mated Concentric, as its edge was a B-spline).
//!
//! Each fit goes through a few points spread over the samples and then holds
//! every sample to it: an exact form passes to rounding, anything else fails
//! by far more than the tolerance.

use glam::DVec3;

/// How far a sample may lie off the form fitted and still be on it: a
/// hundred-thousandth of the samples' size, at least a ten-thousandth of a
/// micrometre and at most a micrometre (mm). A spline approximating a circle
/// is within a ten-millionth of it; anything that is not one is off by much
/// more than this.
pub fn tolerance(points: &[DVec3]) -> f64 {
    let Some(first) = points.first() else {
        return 1e-7;
    };
    let (lo, hi) = points
        .iter()
        .fold((*first, *first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    ((hi - lo).length() * 1e-5).clamp(1e-7, 1e-3)
}

/// The sample farthest from `from`.
fn farthest(points: &[DVec3], from: impl Fn(DVec3) -> f64) -> Option<DVec3> {
    points
        .iter()
        .copied()
        .max_by(|a, b| from(*a).total_cmp(&from(*b)))
}

/// Distance of `p` from the line through `o` along unit `d`.
fn off_line(p: DVec3, o: DVec3, d: DVec3) -> f64 {
    let v = p - o;
    (v - d * v.dot(d)).length()
}

/// The line the points lie on (a point on it, its unit direction from the
/// first sample towards the farthest), if they all do.
pub fn line(points: &[DVec3], tol: f64) -> Option<(DVec3, DVec3)> {
    let a = *points.first()?;
    let b = farthest(points, |p| (p - a).length())?;
    let d = (b - a).normalize_or_zero();
    if d == DVec3::ZERO {
        return None;
    }
    points
        .iter()
        .all(|p| off_line(*p, a, d) <= tol)
        .then_some((a, d))
}

/// The plane through three points, if they are not on one line: a point on
/// it and its unit normal.
fn plane_of(a: DVec3, b: DVec3, c: DVec3) -> Option<DVec3> {
    let n = (b - a).cross(c - a);
    (n.length() > 1e-12).then(|| n.normalize())
}

/// Three samples spread as far apart as they go: the first, the farthest
/// from it, and the farthest from the line through those two.
fn spread(points: &[DVec3]) -> Option<(DVec3, DVec3, DVec3)> {
    let a = *points.first()?;
    let b = farthest(points, |p| (p - a).length())?;
    let d = (b - a).normalize_or_zero();
    let c = farthest(points, |p| off_line(p, a, d))?;
    Some((a, b, c))
}

/// The plane the points lie on (a point on it and its unit normal), if they
/// all do and are not all on one line.
pub fn plane(points: &[DVec3], tol: f64) -> Option<(DVec3, DVec3)> {
    let (a, b, c) = spread(points)?;
    let n = plane_of(a, b, c)?;
    points
        .iter()
        .all(|p| (*p - a).dot(n).abs() <= tol)
        .then_some((a, n))
}

/// The centre of the circle through three points not on one line.
fn circumcentre(a: DVec3, b: DVec3, c: DVec3) -> DVec3 {
    let (ab, ac) = (b - a, c - a);
    let w = ab.cross(ac);
    let ww = w.length_squared();
    a + (w.cross(ab) * ac.length_squared() + ac.cross(w) * ab.length_squared()) / (2.0 * ww)
}

/// The circle the points lie on (its centre, the unit normal of its plane,
/// its radius), if they all do: a whole circle or an arc of one.
pub fn circle(points: &[DVec3], tol: f64) -> Option<(DVec3, DVec3, f64)> {
    let (a, b, c) = spread(points)?;
    let n = plane_of(a, b, c)?;
    let centre = circumcentre(a, b, c);
    let r = (a - centre).length();
    let on = points.iter().all(|p| {
        let v = *p - centre;
        v.dot(n).abs() <= tol && (v.length() - r).abs() <= tol
    });
    on.then_some((centre, n, r))
}

/// The sphere the points lie on (its centre and radius), if they all do and
/// are not all on one plane.
pub fn sphere(points: &[DVec3], tol: f64) -> Option<(DVec3, f64)> {
    let (a, b, c) = spread(points)?;
    let n = plane_of(a, b, c)?;
    let d = farthest(points, |p| (p - a).dot(n).abs())?;
    if (d - a).dot(n).abs() <= tol {
        return None;
    }
    // the centre: equally far from all four, |x - p|² = |x - a|² for b, c, d
    let rows = [b - a, c - a, d - a];
    let rhs = [
        (b.length_squared() - a.length_squared()) / 2.0,
        (c.length_squared() - a.length_squared()) / 2.0,
        (d.length_squared() - a.length_squared()) / 2.0,
    ];
    let m = glam::DMat3::from_cols(rows[0], rows[1], rows[2]).transpose();
    if m.determinant().abs() < 1e-12 {
        return None;
    }
    let centre = m.inverse() * DVec3::from_array(rhs);
    let r = (a - centre).length();
    points
        .iter()
        .all(|p| ((*p - centre).length() - r).abs() <= tol)
        .then_some((centre, r))
}

/// The radius of the cylinder about the axis through `origin` along `axis`
/// the points lie on, if they all do (at one distance from the axis, and not
/// all on one plane square to it: that is a disc or a ring).
pub fn cylinder_about(points: &[DVec3], origin: DVec3, axis: DVec3, tol: f64) -> Option<f64> {
    let d = axis.normalize_or_zero();
    if d == DVec3::ZERO {
        return None;
    }
    let first = *points.first()?;
    let r = off_line(first, origin, d);
    let along = |p: DVec3| (p - origin).dot(d);
    let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
        (lo.min(along(*p)), hi.max(along(*p)))
    });
    let round = points
        .iter()
        .all(|p| (off_line(*p, origin, d) - r).abs() <= tol);
    (round && hi - lo > tol && r > tol).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arc(centre: DVec3, n: DVec3, r: f64, from: f64, to: f64, k: usize) -> Vec<DVec3> {
        let (u, v) = n.normalize().any_orthonormal_pair();
        (0..k)
            .map(|i| {
                let t = from + (to - from) * i as f64 / (k - 1) as f64;
                centre + (u * t.cos() + v * t.sin()) * r
            })
            .collect()
    }

    /// A circle, whole or a short arc of one, at an angle and far from the
    /// origin, is found as itself; a spline that is nearly one, a micrometre
    /// out of round, is not; three points on a line make no circle.
    #[test]
    fn circles_are_found_and_near_ones_are_not() {
        let c = DVec3::new(1200.0, -340.0, 75.0);
        let n = DVec3::new(0.3, -0.5, 0.8).normalize();
        for (from, to) in [(0.0, std::f64::consts::TAU), (0.4, 0.9)] {
            let pts = arc(c, n, 42.0, from, to, 33);
            let (centre, normal, r) = circle(&pts, tolerance(&pts)).expect("a circle");
            assert!((centre - c).length() < 1e-9, "{centre}");
            assert!(normal.cross(n).length() < 1e-9);
            assert!((r - 42.0).abs() < 1e-9);
            assert!(line(&pts, tolerance(&pts)).is_none());
        }
        // a wobble of 2 µm a few times round: not a circle
        let wobbly: Vec<DVec3> = arc(c, n, 42.0, 0.0, std::f64::consts::TAU, 33)
            .into_iter()
            .enumerate()
            .map(|(i, p)| p + (p - c).normalize() * 0.002 * (i as f64 * 0.9).sin())
            .collect();
        assert!(circle(&wobbly, tolerance(&wobbly)).is_none());
        let straight: Vec<DVec3> = (0..9).map(|i| DVec3::new(i as f64, 2.0, 3.0)).collect();
        assert!(circle(&straight, 1e-6).is_none());
        let (o, d) = line(&straight, 1e-6).expect("a line");
        assert_eq!(o, straight[0]);
        assert!((d - DVec3::X).length() < 1e-12);
    }

    /// A plane's grid is a plane, a sphere's patch a sphere and a cylinder's
    /// a cylinder about its axis; a cylinder is no plane, a plane no sphere,
    /// and a disc square to the axis no cylinder.
    #[test]
    fn surfaces_are_found_as_what_they_are() {
        let n = DVec3::new(0.2, 0.9, -0.4).normalize();
        let (u, v) = n.any_orthonormal_pair();
        let o = DVec3::new(-80.0, 30.0, 500.0);
        let grid = |f: &dyn Fn(f64, f64) -> DVec3| -> Vec<DVec3> {
            (0..7)
                .flat_map(|i| (0..7).map(move |j| (i as f64 / 6.0, j as f64 / 6.0)))
                .map(|(s, t)| f(s, t))
                .collect()
        };
        let flat = grid(&|s, t| o + u * (s * 40.0) + v * (t * 25.0));
        let (p, m) = plane(&flat, tolerance(&flat)).expect("a plane");
        assert!((p - o).dot(n).abs() < 1e-9 && m.cross(n).length() < 1e-9);
        assert!(sphere(&flat, tolerance(&flat)).is_none());
        let ball = grid(&|s, t| {
            let (a, b) = (s * 1.2, 0.3 + t * 0.8);
            o + (u * (a.cos() * b.sin()) + v * (a.sin() * b.sin()) + n * b.cos()) * 15.0
        });
        let (c, r) = sphere(&ball, tolerance(&ball)).expect("a sphere");
        assert!((c - o).length() < 1e-8 && (r - 15.0).abs() < 1e-8);
        assert!(plane(&ball, tolerance(&ball)).is_none());
        let tube = grid(&|s, t| {
            let a = s * 2.0;
            o + (u * a.cos() + v * a.sin()) * 9.0 + n * (t * 30.0)
        });
        assert!(plane(&tube, tolerance(&tube)).is_none());
        let r = cylinder_about(&tube, o + n * 4.0, n, tolerance(&tube)).expect("a cylinder");
        assert!((r - 9.0).abs() < 1e-9);
        assert!(cylinder_about(&tube, o + u, n, tolerance(&tube)).is_none());
        let disc = grid(&|s, t| o + (u * (s * 2.0).cos() + v * (s * 2.0).sin()) * 9.0 * t);
        assert!(cylinder_about(&disc, o, n, 1e-6).is_none());
    }
}
