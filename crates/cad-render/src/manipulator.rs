//! Drag handles in the view (a yellow dot): an arrow along a
//! direction from an anchor, whose tip the user drags. The math to turn a
//! cursor ray into a distance along the arrow or a point in a plane, and
//! the arrow's lines.

use crate::scene::LineSet;
use cad_theme::Rgba;
use glam::DVec3;

/// Signed distance along `axis` (unit) from `anchor` of the point on that
/// line closest to the ray `origin` + t `dir`. `None` when the ray runs
/// along the axis, where any distance fits equally badly.
pub fn axis_param(origin: DVec3, dir: DVec3, anchor: DVec3, axis: DVec3) -> Option<f64> {
    // Closest points between two lines: minimise |(anchor + s axis) - (origin + t dir)|.
    let w = anchor - origin;
    let (a, b, c) = (axis.dot(axis), axis.dot(dir), dir.dot(dir));
    let (d, e) = (axis.dot(w), dir.dot(w));
    let denom = a * c - b * b;
    if denom.abs() < 1e-9 * a * c {
        return None;
    }
    Some((b * e - c * d) / denom)
}

/// Where the ray `origin` + t `dir` meets the plane through `anchor` with
/// `normal`. `None` when the ray runs nearly along the plane (within about
/// 12 degrees: seen edge-on, a pixel would move the point far), where
/// [`view_plane_point`] does better.
pub fn plane_point(origin: DVec3, dir: DVec3, anchor: DVec3, normal: DVec3) -> Option<DVec3> {
    let n = normal.normalize_or_zero();
    let d = dir.normalize_or_zero();
    let denom = n.dot(d);
    if denom.abs() < 0.2 {
        return None;
    }
    Some(origin + d * (n.dot(anchor - origin) / denom))
}

/// Where the ray `origin` + t `dir` meets the plane through `anchor`
/// facing it (the screen's plane there): a drag that follows the pointer
/// exactly. With `keep_in` (a plane's normal), the point is then moved
/// into the plane through `anchor` with that normal: a plane seen edge-on
/// still takes the pointer's motion along the line it shows as.
pub fn view_plane_point(origin: DVec3, dir: DVec3, anchor: DVec3, keep_in: Option<DVec3>) -> DVec3 {
    let d = dir.normalize_or_zero();
    let p = origin + d * d.dot(anchor - origin);
    match keep_in.map(DVec3::normalize_or_zero) {
        Some(n) if n.length_squared() > 0.0 => p - n * n.dot(p - anchor),
        _ => p,
    }
}

/// The arrow from `anchor` to `anchor + axis * length`, with a head of
/// `head` world units at the tip, drawn in the plane facing the camera
/// (`view_dir`). A zero length draws just the head, pointing along `axis`.
pub fn arrow(
    anchor: DVec3,
    axis: DVec3,
    length: f64,
    head: f64,
    view_dir: DVec3,
    color: Rgba,
    width_px: f32,
) -> LineSet {
    let mut out = LineSet::new(width_px);
    out.on_top = true;
    let f = |p: DVec3| p.as_vec3().to_array();
    let tip = anchor + axis * length;
    if length.abs() > 1e-12 {
        out.push(f(anchor), f(tip), color);
    }
    let side = {
        let s = axis.cross(view_dir);
        if s.length_squared() < 1e-12 {
            axis.any_orthonormal_vector()
        } else {
            s.normalize()
        }
    };
    // The head points the way the arrow grows: away from the anchor.
    let sign = if length < 0.0 { -1.0 } else { 1.0 };
    let back = -axis * head * sign;
    out.push(f(tip), f(tip + back + side * head * 0.5), color);
    out.push(f(tip), f(tip + back - side * head * 0.5), color);
    out
}

/// A turning handle (a revolve's): the arc `points` from
/// where it starts to its tip, with a head of `head` world units at the
/// tip pointing the way it turns, in the plane facing the camera.
pub fn turn(points: &[DVec3], head: f64, view_dir: DVec3, color: Rgba, width_px: f32) -> LineSet {
    let mut out = LineSet::new(width_px);
    out.on_top = true;
    let f = |p: DVec3| p.as_vec3().to_array();
    for w in points.windows(2) {
        out.push(f(w[0]), f(w[1]), color);
    }
    if let [.., a, tip] = points {
        let along = (*tip - *a).normalize_or_zero();
        if along.length_squared() > 0.0 {
            let side = {
                let s = along.cross(view_dir);
                if s.length_squared() < 1e-12 {
                    along.any_orthonormal_vector()
                } else {
                    s.normalize()
                }
            };
            let back = -along * head;
            out.push(f(*tip), f(*tip + back + side * head * 0.5), color);
            out.push(f(*tip), f(*tip + back - side * head * 0.5), color);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_meets_a_plane_unless_it_grazes_it() {
        // the plane y = 10, a ray down -y from (3, 50, 4): it meets at (3, 10, 4)
        let p = plane_point(
            DVec3::new(3.0, 50.0, 4.0),
            DVec3::new(0.0, -2.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
            DVec3::Y,
        )
        .unwrap();
        assert!((p - DVec3::new(3.0, 10.0, 4.0)).length() < 1e-12);
        // a ray along the plane: none
        assert!(plane_point(DVec3::ZERO, DVec3::X, DVec3::Y * 10.0, DVec3::Y).is_none());
        // then the screen's plane: the pointer's point beside the anchor,
        // brought into the plane (the plane y = 10 seen edge-on from +x)
        let p = view_plane_point(
            DVec3::new(100.0, 25.0, 7.0),
            DVec3::new(-1.0, 0.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
            Some(DVec3::Y),
        );
        assert!((p - DVec3::new(0.0, 10.0, 7.0)).length() < 1e-12);
        let free = view_plane_point(
            DVec3::new(100.0, 25.0, 7.0),
            DVec3::new(-1.0, 0.0, 0.0),
            DVec3::new(0.0, 10.0, 0.0),
            None,
        );
        assert!((free - DVec3::new(0.0, 25.0, 7.0)).length() < 1e-12);
    }

    #[test]
    fn a_ray_crossing_the_axis_gives_the_crossing_distance() {
        // Axis up the z axis; a ray along -y through (0, 5, 7).
        let t = axis_param(
            DVec3::new(0.0, 5.0, 7.0),
            DVec3::new(0.0, -1.0, 0.0),
            DVec3::ZERO,
            DVec3::Z,
        )
        .unwrap();
        assert!((t - 7.0).abs() < 1e-12);
        // Below the anchor is negative.
        let t = axis_param(
            DVec3::new(3.0, 0.0, -2.0),
            DVec3::X * -1.0,
            DVec3::ZERO,
            DVec3::Z,
        )
        .unwrap();
        assert!((t + 2.0).abs() < 1e-12);
        // Skew rays: the closest point.
        let t = axis_param(
            DVec3::new(1.0, -10.0, 4.0),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 0.0, 1.0),
            DVec3::Z,
        )
        .unwrap();
        assert!((t - 3.0).abs() < 1e-12);
        assert!(axis_param(DVec3::ZERO, DVec3::Z, DVec3::X, DVec3::Z).is_none());
    }

    #[test]
    fn the_arrow_points_away_from_the_anchor() {
        let up = arrow(
            DVec3::ZERO,
            DVec3::Z,
            10.0,
            1.0,
            DVec3::Y,
            Rgba::rgb(1.0, 1.0, 1.0),
            2.0,
        );
        assert_eq!(up.segments.len(), 3);
        assert!(up.segments[1][1][2] < 10.0, "head strokes go back down");
        let down = arrow(
            DVec3::ZERO,
            DVec3::Z,
            -10.0,
            1.0,
            DVec3::Y,
            Rgba::rgb(1.0, 1.0, 1.0),
            2.0,
        );
        assert!(down.segments[1][1][2] > -10.0, "head strokes go back up");
    }
}
