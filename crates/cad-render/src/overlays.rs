//! Viewport furniture built on the CPU each frame: datum planes, the origin
//! triad, the sketch grid, dashed outlines, plane picking and the view
//! navigator's layout. Pure functions of the camera and the viewport size,
//! so they are unit-tested without a GPU; the app chooses colours (theme
//! tokens) and states.

use crate::camera::Camera;
use crate::scene::{FillSet, LineSet};
use cad_core::document::OriginPlane;
use cad_theme::Rgba;
use glam::DVec3;

/// Half the side of a standard plane square, mm (the usual size around an
/// empty part).
pub const PLANE_HALF_SIZE: f64 = 50.0;

/// A plane's frame as `[origin, x axis, y axis, normal]`.
pub type Frame = [DVec3; 4];

pub fn frame_of(plane: OriginPlane) -> Frame {
    plane.frame().map(DVec3::from_array)
}

/// The square drawn for a standard plane, corners counter-clockwise in the
/// plane's own axes.
pub fn plane_quad(frame: &Frame, half: f64) -> [DVec3; 4] {
    rect_quad(frame, &[-half, -half, half, half])
}

/// Where a plane is drawn in its own axes, mm from its origin: its
/// corners `[x0, y0, x1, y1]`, x0 < x1 and y0 < y1. A
/// plane nobody sized suits the part ([`fitted_rect`]); one whose corners
/// were dragged keeps where they were left.
pub type PlaneRect = [f64; 4];

/// The standard square round a plane's origin: every plane's size before
/// planes took their part's, and still the smallest a
/// plane nobody sized is drawn at.
pub const STANDARD_RECT: PlaneRect = [
    -PLANE_HALF_SIZE,
    -PLANE_HALF_SIZE,
    PLANE_HALF_SIZE,
    PLANE_HALF_SIZE,
];

/// A plane's rectangle in the world: corners counter-clockwise in its own
/// axes from (x0, y0), [`plane_quad`]'s order.
pub fn rect_quad(frame: &Frame, r: &PlaneRect) -> [DVec3; 4] {
    let [o, x, y, _] = *frame;
    let at = |u: f64, v: f64| o + x * u + y * v;
    [
        at(r[0], r[1]),
        at(r[2], r[1]),
        at(r[2], r[3]),
        at(r[0], r[3]),
    ]
}

/// How far a plane sized to its part reaches past the part, of the part's
/// larger side seen in the plane.
const FIT_MARGIN: f64 = 0.05;

/// The rectangle a plane nobody sized is drawn at: round
/// the part's box (`bounds`, world mm) seen along the plane's normal, a
/// margin over, and round the standard square at its origin, so a small
/// part's planes are as they always were and a part metres tall has
/// planes that cover it, sized to the model.
pub fn fitted_rect(frame: &Frame, bounds: Option<(DVec3, DVec3)>) -> PlaneRect {
    let r = STANDARD_RECT;
    let Some((lo, hi)) = bounds.filter(|(lo, hi)| lo.is_finite() && hi.is_finite()) else {
        return r;
    };
    let [o, x, y, _] = *frame;
    let (mut u, mut v) = ([f64::MAX, f64::MIN], [f64::MAX, f64::MIN]);
    for k in 0..8 {
        let p = DVec3::new(
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        ) - o;
        u = [u[0].min(p.dot(x)), u[1].max(p.dot(x))];
        v = [v[0].min(p.dot(y)), v[1].max(p.dot(y))];
    }
    let m = FIT_MARGIN * (u[1] - u[0]).max(v[1] - v[0]);
    [
        r[0].min(u[0] - m),
        r[1].min(v[0] - m),
        r[2].max(u[1] + m),
        r[3].max(v[1] + m),
    ]
}

/// The corner of `r` opposite corner `k` ([`rect_quad`]'s order), in the
/// plane's axes: what stays put while corner `k` is dragged.
pub fn opposite_corner(r: &PlaneRect, k: usize) -> [f64; 2] {
    match k % 4 {
        0 => [r[2], r[3]],
        1 => [r[0], r[3]],
        2 => [r[0], r[1]],
        _ => [r[2], r[1]],
    }
}

/// A plane's rectangle with a corner dragged to `to` (its axes, mm), the
/// opposite corner `fixed` where it was, as a plane resizes by
/// a corner: at least `min` across each way, growing from
/// `fixed` toward the pointer; dragged past `fixed`, it flips over it.
/// With the corner it is dragged by now ([`rect_quad`]'s order).
pub fn rect_dragged(fixed: [f64; 2], to: [f64; 2], min: f64) -> (PlaneRect, usize) {
    let side = |f: f64, t: f64| {
        let t = if (t - f).abs() < min {
            if t >= f { f + min } else { f - min }
        } else {
            t
        };
        (f.min(t), f.max(t), t > f)
    };
    let (x0, x1, right) = side(fixed[0], to[0]);
    let (y0, y1, up) = side(fixed[1], to[1]);
    let corner = match (right, up) {
        (false, false) => 0,
        (true, false) => 1,
        (true, true) => 2,
        (false, true) => 3,
    };
    ([x0, y0, x1, y1], corner)
}

fn f32x3(p: DVec3) -> [f32; 3] {
    p.as_vec3().to_array()
}

pub fn quad_fill(quad: &[DVec3; 4], color: Rgba) -> FillSet {
    let [a, b, c, d] = quad.map(f32x3);
    FillSet {
        triangles: vec![[a, b, c], [a, c, d]],
        color,
        on_top: false,
    }
}

/// The quad's outline, solid or dashed. `dash` is `(on, off)` in world
/// units; derive it from the camera's units per pixel for a screen-constant
/// pattern.
pub fn quad_outline(
    quad: &[DVec3; 4],
    color: Rgba,
    width_px: f32,
    dash: Option<(f64, f64)>,
) -> LineSet {
    let mut set = LineSet::new(width_px);
    for i in 0..4 {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        match dash {
            None => set.push(f32x3(a), f32x3(b), color),
            Some((on, off)) => dashed(&mut set, a, b, on, off, color),
        }
    }
    set
}

fn dashed(set: &mut LineSet, a: DVec3, b: DVec3, on: f64, off: f64, color: Rgba) {
    let length = (b - a).length();
    if length <= 0.0 || on <= 0.0 {
        return;
    }
    let dir = (b - a) / length;
    let mut t = 0.0;
    // Bounded so a degenerate zoom cannot produce millions of dashes.
    let mut budget = 2000;
    while t < length && budget > 0 {
        let end = (t + on).min(length);
        set.push(f32x3(a + dir * t), f32x3(a + dir * end), color);
        t = end + off.max(0.0);
        budget -= 1;
    }
}

/// X, Y and Z from the origin, `length` world units each.
pub fn axis_triad(length: f64, colors: [Rgba; 3], width_px: f32) -> LineSet {
    let mut set = LineSet::new(width_px);
    for (axis, color) in [DVec3::X, DVec3::Y, DVec3::Z].into_iter().zip(colors) {
        set.push([0.0; 3], f32x3(axis * length), color);
    }
    set
}

/// The nearest plane under a pixel, if any: casts the pixel's ray and tests
/// it against each quad.
pub fn pick_plane<T: Copy>(
    camera: &Camera,
    px: f64,
    py: f64,
    width: f64,
    height: f64,
    planes: &[(T, [DVec3; 4])],
) -> Option<T> {
    pick_plane_hit(camera, px, py, width, height, planes).map(|(id, _)| id)
}

/// [`pick_plane`] with the distance along the cursor ray, to compare with
/// solids under the cursor.
pub fn pick_plane_hit<T: Copy>(
    camera: &Camera,
    px: f64,
    py: f64,
    width: f64,
    height: f64,
    planes: &[(T, [DVec3; 4])],
) -> Option<(T, f64)> {
    let (origin, dir) = camera.ray(px, py, width, height);
    let mut best: Option<(f64, T)> = None;
    for (id, quad) in planes {
        let normal = (quad[1] - quad[0]).cross(quad[3] - quad[0]);
        let denom = dir.dot(normal);
        if denom.abs() < 1e-12 {
            continue;
        }
        let t = (quad[0] - origin).dot(normal) / denom;
        let hit = origin + dir * t;
        if inside_quad(hit, quad, normal) && best.is_none_or(|(bt, _)| t < bt) {
            best = Some((t, *id));
        }
    }
    best.map(|(t, id)| (id, t))
}

fn inside_quad(p: DVec3, quad: &[DVec3; 4], normal: DVec3) -> bool {
    (0..4).all(|i| {
        let edge = quad[(i + 1) % 4] - quad[i];
        edge.cross(p - quad[i]).dot(normal) >= -1e-9
    })
}

/// Grid spacing in mm for a zoom level: the smallest of 1, 2, 5 times a
/// power of ten that is at least `min_px` pixels on screen.
pub fn grid_spacing(units_per_pixel: f64, min_px: f64) -> f64 {
    let target = units_per_pixel * min_px;
    let mut step = 10f64.powf(target.log10().floor());
    for k in [1.0, 2.0, 5.0, 10.0] {
        if step * k >= target {
            step *= k;
            break;
        }
    }
    step
}

/// Minor and major grid lines covering the visible part of a sketch plane,
/// major every fifth line. Empty when the plane is seen edge-on.
pub fn sketch_grid(
    frame: &Frame,
    camera: &Camera,
    width: f64,
    height: f64,
    colors: (Rgba, Rgba),
    min_px: f64,
) -> (LineSet, LineSet) {
    let [o, x, y, n] = *frame;
    let mut minor = LineSet::new(1.0);
    let mut major = LineSet::new(1.0);
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for (px, py) in [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)] {
        let Some(hit) = camera.pick_plane(px, py, width, height, o, n) else {
            return (minor, major);
        };
        let uv = [(hit - o).dot(x), (hit - o).dot(y)];
        for i in 0..2 {
            lo[i] = lo[i].min(uv[i]);
            hi[i] = hi[i].max(uv[i]);
        }
    }
    let step = grid_spacing(camera.units_per_pixel(height), min_px);
    let at = |u: f64, v: f64| f32x3(o + x * u + y * v);
    for axis in 0..2 {
        let first = (lo[axis] / step).floor() as i64;
        let last = (hi[axis] / step).ceil() as i64;
        if last - first > 2000 {
            continue;
        }
        let other = 1 - axis;
        for k in first..=last {
            let c = k as f64 * step;
            let (a, b) = if axis == 0 {
                (at(c, lo[other]), at(c, hi[other]))
            } else {
                (at(lo[other], c), at(hi[other], c))
            };
            if k % 5 == 0 {
                major.push(a, b, colors.1);
            } else {
                minor.push(a, b, colors.0);
            }
        }
    }
    (minor, major)
}

/// One ball of the view navigator: the positive or negative end of a world
/// axis, placed in a unit disc (x right, y down) as the camera sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigatorBall {
    /// 0 X, 1 Y, 2 Z.
    pub axis: usize,
    pub positive: bool,
    pub x: f64,
    pub y: f64,
    /// Towards the viewer is positive; draw back to front.
    pub depth: f64,
}

/// The six balls, sorted back to front so the nearer ones draw on top.
pub fn navigator(camera: &Camera) -> Vec<NavigatorBall> {
    let (right, up, back) = camera.basis();
    let mut balls: Vec<NavigatorBall> = (0..3)
        .flat_map(|axis| [true, false].map(move |positive| (axis, positive)))
        .map(|(axis, positive)| {
            let mut v = DVec3::ZERO;
            v[axis] = if positive { 1.0 } else { -1.0 };
            NavigatorBall {
                axis,
                positive,
                x: v.dot(right),
                y: -v.dot(up),
                depth: v.dot(back),
            }
        })
        .collect();
    balls.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    balls
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::StandardView;

    #[test]
    fn standard_plane_quads_lie_in_their_planes() {
        for plane in OriginPlane::ALL {
            let f = frame_of(plane);
            for corner in plane_quad(&f, PLANE_HALF_SIZE) {
                assert!(corner.dot(f[3]).abs() < 1e-9, "{plane:?}");
            }
        }
    }

    /// A plane nobody sized is the standard square round a
    /// small part, and covers a big one seen along its normal, a margin
    /// over, its origin inside; dragging a corner moves that corner only.
    #[test]
    fn planes_suit_their_part_and_resize_by_a_corner() {
        let top = frame_of(OriginPlane::Top);
        assert_eq!(fitted_rect(&top, None), STANDARD_RECT);
        let small = (DVec3::splat(-10.0), DVec3::splat(20.0));
        assert_eq!(fitted_rect(&top, Some(small)), STANDARD_RECT);
        // a part 3 m tall, 1 m wide, standing on the Top plane at +x
        let big = (
            DVec3::new(100.0, -500.0, 0.0),
            DVec3::new(1100.0, 500.0, 3000.0),
        );
        let front = frame_of(OriginPlane::Front);
        let r = fitted_rect(&front, Some(big));
        let quad = rect_quad(&front, &r);
        let (lo, hi) = quad
            .iter()
            .fold((quad[0], quad[0]), |(a, b), p| (a.min(*p), b.max(*p)));
        // the Front plane (x, z) covers it and the origin's square
        assert!(lo.x <= -PLANE_HALF_SIZE && hi.x >= 1100.0, "{r:?}");
        assert!(lo.z <= -PLANE_HALF_SIZE && hi.z >= 3000.0, "{r:?}");
        assert!(hi.z < 3000.0 * 1.1, "a margin, not twice the part: {r:?}");
        for c in quad {
            assert!(c.dot(front[3]).abs() < 1e-9, "in the plane");
        }
        // the Top plane (x, y) is as wide as the part, not as tall
        let r = fitted_rect(&top, Some(big));
        assert!(r[2] >= 1100.0 && r[3] >= 500.0 && r[3] < 1000.0, "{r:?}");

        // corner 2 (x1, y1) dragged out: (x0, y0) stays
        let r = STANDARD_RECT;
        let fixed = opposite_corner(&r, 2);
        assert_eq!(fixed, [-50.0, -50.0]);
        assert_eq!(
            rect_dragged(fixed, [300.0, 120.0], 1.0),
            ([-50.0, -50.0, 300.0, 120.0], 2)
        );
        // past the fixed corner it flips, and is never thinner than min
        assert_eq!(
            rect_dragged(fixed, [-80.0, -49.5], 4.0),
            ([-80.0, -50.0, -50.0, -46.0], 3)
        );
        for k in 0..4 {
            let quad = rect_quad(&top, &r);
            let far = quad[(k + 2) % 4];
            assert_eq!([far.x, far.y], opposite_corner(&r, k), "corner {k}");
        }
    }

    #[test]
    fn picks_the_nearest_plane_under_the_cursor() {
        let camera = Camera::default(); // isometric
        let (w, h) = (1000.0, 800.0);
        let planes: Vec<(OriginPlane, [DVec3; 4])> = OriginPlane::ALL
            .into_iter()
            .map(|p| (p, plane_quad(&frame_of(p), PLANE_HALF_SIZE)))
            .collect();
        // A point on the Top plane in front of the others: (40, -40, 0)
        // is nearer the camera (at +x -y +z) than any other plane there.
        let (x, y) = camera.project(DVec3::new(40.0, -40.0, 0.0), w, h).unwrap();
        assert_eq!(
            pick_plane(&camera, x, y, w, h, &planes),
            Some(OriginPlane::Top)
        );
        let (x, y) = camera.project(DVec3::new(30.0, 0.0, 40.0), w, h).unwrap();
        assert_eq!(
            pick_plane(&camera, x, y, w, h, &planes),
            Some(OriginPlane::Front)
        );
        assert_eq!(pick_plane(&camera, 2.0, 2.0, w, h, &planes), None);
    }

    #[test]
    fn dashes_cover_the_edge_with_gaps() {
        let quad = plane_quad(&frame_of(OriginPlane::Top), 10.0);
        let set = quad_outline(&quad, Rgba::rgb(1.0, 1.0, 1.0), 1.0, Some((3.0, 2.0)));
        // 20 mm sides: dashes at 0, 5, 10, 15 -> 4 per side.
        assert_eq!(set.segments.len(), 16);
        assert_eq!(
            quad_outline(&quad, Rgba::default(), 1.0, None)
                .segments
                .len(),
            4
        );
    }

    #[test]
    fn grid_spacing_steps_one_two_five() {
        assert_eq!(grid_spacing(0.3, 14.0), 5.0); // 4.2 mm -> 5
        assert_eq!(grid_spacing(0.1, 14.0), 2.0); // 1.4 mm -> 2
        assert_eq!(grid_spacing(0.05, 14.0), 1.0); // 0.7 mm -> 1
        assert_eq!(grid_spacing(1.0, 14.0), 20.0);
    }

    #[test]
    fn grid_covers_the_view_face_on_and_vanishes_edge_on() {
        let mut camera = Camera::default();
        camera.set_view(StandardView::Top);
        let frame = frame_of(OriginPlane::Top);
        let colors = (Rgba::default(), Rgba::rgb(1.0, 1.0, 1.0));
        let (minor, major) = sketch_grid(&frame, &camera, 1200.0, 900.0, colors, 14.0);
        assert!(minor.segments.len() > 20 && !major.is_empty());
        let mut side = Camera::default();
        side.set_view(StandardView::Front);
        let (minor, major) = sketch_grid(&frame, &side, 1200.0, 900.0, colors, 14.0);
        assert!(minor.is_empty() && major.is_empty());
    }

    #[test]
    fn navigator_in_front_view() {
        let mut camera = Camera::default();
        camera.set_view(StandardView::Front);
        let balls = navigator(&camera);
        let find = |axis, positive| {
            *balls
                .iter()
                .find(|b| b.axis == axis && b.positive == positive)
                .unwrap()
        };
        let x = find(0, true);
        assert!(
            (x.x - 1.0).abs() < 1e-6 && x.y.abs() < 1e-6,
            "X points right"
        );
        let z = find(2, true);
        assert!((z.y + 1.0).abs() < 1e-6, "Z points up");
        let minus_y = find(1, false);
        assert!(minus_y.depth > 0.99, "-Y faces the viewer in Front");
        assert_eq!(balls.last().unwrap(), &minus_y, "nearest drawn last");
    }
}
