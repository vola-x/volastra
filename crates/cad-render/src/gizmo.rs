//! The transform gizmo: an arrow along each
//! of three axes in the navigator's colours, a small square for each
//! plane between two of them, a circle at the centre that moves in the
//! screen's plane, and a ring about each axis to turn. One component
//! every tool shares: the tool says which handles show, where and along
//! what; this says which handle the pointer is on, how a drag of it moves
//! (a shift or a turn, from the ray under the pointer), and what to draw,
//! in the view's pixels (the overlay paints it, over everything). It is
//! the same size on screen at any zoom. A circle round the centre, square
//! to the view, scales the same every way (Freeform's Curves). GPUI-free.

use crate::camera::{Camera, Projection};
use crate::manipulator::{axis_param, plane_point, view_plane_point};
use cad_theme::Rgba;
use glam::DVec3;

/// Centre to an arrow's tip, logical pixels.
pub const ARROW_PX: f64 = 124.0;
/// Where an arrow's shaft starts: clear of the centre circle.
pub const ARROW_FROM_PX: f64 = 18.0;
/// An arrow's head: its length and half its width.
pub const HEAD_PX: f64 = 20.0;
pub const HEAD_HALF_PX: f64 = 6.5;
/// A plane's square, from and to along each of its two axes.
pub const PLANE_FROM_PX: f64 = 32.0;
pub const PLANE_TO_PX: f64 = 52.0;
/// The centre circle's radius.
pub const CENTRE_PX: f64 = 10.0;
/// A ring's radius.
pub const RING_PX: f64 = 104.0;
/// The scale circle's radius, and its knobs' half width.
pub const SCALE_PX: f64 = 78.0;
pub const KNOB_PX: f64 = 4.5;
/// How near a line the pointer takes it.
pub const GRAB_PX: f64 = 7.0;
/// What a turn rounds to while snapping, degrees.
pub const ANGLE_STEP: f64 = 1.0;
/// What a drag rounds to as it goes, smooth to the eye: hundredths of a
/// millimetre, a degree or a factor (it went in steps of the zoom's, 5
/// mm and the like; those are Cmd's now).
pub const FINE: f64 = 0.01;
const RING_STEPS: usize = 96;

/// A part of the gizmo, by the axis it goes with (0, 1, 2 of `Gizmo::axes`):
/// an arrow along it, the square of the plane square to it, the ring
/// about it; the centre circle; the scale circle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    Arrow(usize),
    Plane(usize),
    Centre,
    Ring(usize),
    Scale,
}

impl Handle {
    /// The axis it goes with.
    pub fn axis(self) -> Option<usize> {
        match self {
            Handle::Arrow(i) | Handle::Plane(i) | Handle::Ring(i) => Some(i),
            Handle::Centre | Handle::Scale => None,
        }
    }
}

/// Where the gizmo is and which of its handles show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gizmo {
    pub centre: DVec3,
    /// Unit, square to each other (the part's X, Y, Z, or a frame).
    pub axes: [DVec3; 3],
    pub arrows: [bool; 3],
    /// Square `i` is in the plane square to axis `i`.
    pub planes: [bool; 3],
    /// The centre circle: a move in the screen's plane.
    pub free: bool,
    pub rings: [bool; 3],
    /// The scale circle: the same every way, about the centre.
    pub scale: bool,
}

impl Gizmo {
    /// Moving (the move gizmo): the three arrows, the three
    /// planes' squares and the centre.
    pub fn translate(centre: DVec3, axes: [DVec3; 3]) -> Self {
        Self {
            centre,
            axes,
            arrows: [true; 3],
            planes: [true; 3],
            free: true,
            rings: [false; 3],
            scale: false,
        }
    }

    /// Scaling: the scale circle, about `centre`.
    pub fn scaling(centre: DVec3, axes: [DVec3; 3]) -> Self {
        Self {
            centre,
            axes,
            arrows: [false; 3],
            planes: [false; 3],
            free: false,
            rings: [false; 3],
            scale: true,
        }
    }

    /// Turning: the rings asked for, about `centre`.
    pub fn rotate(centre: DVec3, axes: [DVec3; 3], rings: [bool; 3]) -> Self {
        Self {
            centre,
            axes,
            arrows: [false; 3],
            planes: [false; 3],
            free: false,
            rings,
            scale: false,
        }
    }

    /// One arrow along `dir` (axis 2; 0 and 1 any two square to it).
    pub fn arrow(centre: DVec3, dir: DVec3) -> Self {
        Self {
            centre,
            axes: frame_along(dir),
            arrows: [false, false, true],
            planes: [false; 3],
            free: false,
            rings: [false; 3],
            scale: false,
        }
    }

    /// The part's X, Y and Z.
    pub const WORLD: [DVec3; 3] = [DVec3::X, DVec3::Y, DVec3::Z];

    fn plane_axes(&self, i: usize) -> (DVec3, DVec3) {
        (self.axes[(i + 1) % 3], self.axes[(i + 2) % 3])
    }
}

/// Two axes square to `dir` and to each other, then `dir`: a right-handed
/// frame along it.
pub fn frame_along(dir: DVec3) -> [DVec3; 3] {
    let n = dir.normalize_or(DVec3::Z);
    let (u, v) = n.any_orthonormal_pair();
    [u, v, n]
}

/// World units per logical pixel at `at`: what keeps the gizmo one size
/// on screen (deeper is larger in perspective).
pub fn units_per_px(camera: &Camera, at: DVec3, h: f64) -> f64 {
    let upp = camera.units_per_pixel(h);
    match camera.projection {
        Projection::Orthographic => upp,
        Projection::Perspective { .. } => {
            let depth = (camera.eye() - at).dot(camera.direction());
            upp * (depth / camera.distance.max(1e-9)).max(1e-3)
        }
    }
}

/// Towards the eye from `at` (unit).
fn toward_eye(camera: &Camera, at: DVec3) -> DVec3 {
    match camera.projection {
        Projection::Orthographic => camera.direction(),
        Projection::Perspective { .. } => (camera.eye() - at).normalize_or(camera.direction()),
    }
}

/// The step a length drag rounds to for the zoom (`units_per_px` at the
/// target): 0.1, 0.5, 1, 5, 10 ... mm, about six pixels' worth. The
/// feature handles', shared.
pub fn length_step(units_per_px: f64) -> f64 {
    let want = units_per_px * 6.0;
    let (mut step, mut five) = (0.1, true);
    while step < want {
        step *= if five { 5.0 } else { 2.0 };
        five = !five;
    }
    step
}

/// `v` rounded to `step` (none for 0).
pub fn snap(v: f64, step: f64) -> f64 {
    if step > 0.0 {
        let s = (v / step).round() * step;
        // no "-0" in a field
        if s == 0.0 { 0.0 } else { s }
    } else {
        v
    }
}

type Px = [f64; 2];

fn project(camera: &Camera, p: DVec3, w: f64, h: f64) -> Option<Px> {
    camera.project(p, w, h).map(|(x, y)| [x, y])
}

fn sub(a: Px, b: Px) -> Px {
    [a[0] - b[0], a[1] - b[1]]
}

fn len(a: Px) -> f64 {
    a[0].hypot(a[1])
}

fn segment_distance(p: Px, a: Px, b: Px) -> f64 {
    let ab = sub(b, a);
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 < 1e-12 {
        0.0
    } else {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0)
    };
    len(sub(p, [a[0] + ab[0] * t, a[1] + ab[1] * t]))
}

fn inside(p: Px, poly: &[Px]) -> bool {
    // a convex polygon either way round: p on the same side of every edge
    let mut sign = 0.0;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let c = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        if c.abs() < 1e-12 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    sign != 0.0
}

/// An arrow as drawn: from its shaft's start to its tip, the head's
/// triangle, and how strongly it shows (an arrow pointing at the eye
/// fades, then goes: it could not be dragged).
struct ArrowPx {
    from: Px,
    neck: Px,
    tip: Px,
    head: [Px; 3],
    shown: f32,
}

/// A ring as drawn: its points round, each with whether it is on the
/// near side.
struct RingPx {
    points: Vec<(Px, bool)>,
}

/// The gizmo as the view shows it now.
struct Laid {
    centre: Px,
    arrows: [Option<ArrowPx>; 3],
    planes: [Option<([Px; 4], f32)>; 3],
    rings: [Option<RingPx>; 3],
}

impl Gizmo {
    fn lay(&self, camera: &Camera, w: f64, h: f64) -> Option<Laid> {
        let c = self.centre;
        let centre = project(camera, c, w, h)?;
        let s = units_per_px(camera, c, h);
        let eye = toward_eye(camera, c);
        let at = |p: DVec3| project(camera, p, w, h);
        let mut arrows: [Option<ArrowPx>; 3] = [None, None, None];
        let mut planes: [Option<([Px; 4], f32)>; 3] = [None, None, None];
        let mut rings: [Option<RingPx>; 3] = [None, None, None];
        for i in 0..3 {
            let a = self.axes[i];
            if self.arrows[i] {
                let facing = a.dot(eye).abs();
                // pointing within about 10 degrees of the eye: gone
                if facing < 0.985
                    && let (Some(from), Some(neck), Some(tip)) = (
                        at(c + a * ARROW_FROM_PX * s),
                        at(c + a * (ARROW_PX - HEAD_PX) * s),
                        at(c + a * ARROW_PX * s),
                    )
                {
                    let along = sub(tip, from);
                    let l = len(along).max(1e-9);
                    let t = [along[0] / l, along[1] / l];
                    let side = [-t[1] * HEAD_HALF_PX, t[0] * HEAD_HALF_PX];
                    arrows[i] = Some(ArrowPx {
                        from,
                        neck,
                        tip,
                        head: [
                            tip,
                            [neck[0] + side[0], neck[1] + side[1]],
                            [neck[0] - side[0], neck[1] - side[1]],
                        ],
                        shown: ((0.985 - facing) / 0.085).clamp(0.3, 1.0) as f32,
                    });
                }
            }
            if self.planes[i] {
                let facing = a.dot(eye).abs();
                // seen edge-on: gone
                if facing > 0.12 {
                    let (u, v) = self.plane_axes(i);
                    let corner = |p: f64, q: f64| at(c + (u * p + v * q) * s);
                    let (f, t) = (PLANE_FROM_PX, PLANE_TO_PX);
                    if let (Some(p0), Some(p1), Some(p2), Some(p3)) =
                        (corner(f, f), corner(t, f), corner(t, t), corner(f, t))
                    {
                        let shown = ((facing - 0.12) / 0.18).clamp(0.3, 1.0) as f32;
                        planes[i] = Some(([p0, p1, p2, p3], shown));
                    }
                }
            }
            if self.rings[i] {
                // in the plane square to its own axis, whatever the others
                // (a section's gimbal: Turn's axis leans with Tilt)
                let (u, _) = self.plane_axes(i);
                let u = (u - a * u.dot(a))
                    .try_normalize()
                    .unwrap_or(a.any_orthonormal_vector());
                let v = a.cross(u);
                let points: Option<Vec<(Px, bool)>> = (0..=RING_STEPS)
                    .map(|k| {
                        let th = std::f64::consts::TAU * k as f64 / RING_STEPS as f64;
                        let off = (u * th.cos() + v * th.sin()) * RING_PX * s;
                        at(c + off).map(|p| (p, off.dot(eye) >= -1e-9 * s))
                    })
                    .collect();
                rings[i] = points.map(|points| RingPx { points });
            }
        }
        Some(Laid {
            centre,
            arrows,
            planes,
            rings,
        })
    }

    /// The handle under the pointer `(px, py)`, if any: the centre, then a
    /// plane's square, then the nearest arrow, then the nearest ring (its
    /// near side before its far one).
    pub fn hit(&self, camera: &Camera, w: f64, h: f64, px: f64, py: f64) -> Option<Handle> {
        let laid = self.lay(camera, w, h)?;
        let p = [px, py];
        if self.free && len(sub(p, laid.centre)) <= CENTRE_PX + 3.0 {
            return Some(Handle::Centre);
        }
        for (i, plane) in laid.planes.iter().enumerate() {
            if let Some((quad, _)) = plane
                && inside(p, quad)
            {
                return Some(Handle::Plane(i));
            }
        }
        if self.scale && (len(sub(p, laid.centre)) - SCALE_PX).abs() <= GRAB_PX {
            return Some(Handle::Scale);
        }
        let mut best: Option<(f64, Handle)> = None;
        for (i, arrow) in laid.arrows.iter().enumerate() {
            let Some(a) = arrow else { continue };
            let d = if inside(p, &a.head) {
                0.0
            } else {
                segment_distance(p, a.from, a.tip)
            };
            if d <= GRAB_PX && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, Handle::Arrow(i)));
            }
        }
        if best.is_some() {
            return best.map(|(_, h)| h);
        }
        for (i, ring) in laid.rings.iter().enumerate() {
            let Some(r) = ring else { continue };
            for w in r.points.windows(2) {
                let ((a, near), (b, _)) = (w[0], w[1]);
                // the near side wins where the two cross
                let d = segment_distance(p, a, b) + if near { 0.0 } else { 1.5 };
                if d <= GRAB_PX && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, Handle::Ring(i)));
                }
            }
        }
        best.map(|(_, h)| h)
    }

    /// Where the gizmo's centre is on screen.
    pub fn centre_px(&self, camera: &Camera, w: f64, h: f64) -> Option<(f64, f64)> {
        camera.project(self.centre, w, h)
    }

    /// A pixel well on `handle`, if it shows: two thirds along an arrow's
    /// shaft, a square's middle, the centre, a ring's near side where it
    /// stands furthest out. What a script points at (the harness's
    /// `{"gizmo": "arrow-x"}`).
    pub fn handle_px(&self, handle: Handle, camera: &Camera, w: f64, h: f64) -> Option<(f64, f64)> {
        let laid = self.lay(camera, w, h)?;
        let p = match handle {
            Handle::Centre => self.free.then_some(laid.centre)?,
            Handle::Scale => self
                .scale
                .then_some([laid.centre[0] + SCALE_PX, laid.centre[1]])?,
            Handle::Arrow(i) => {
                let a = laid.arrows.get(i)?.as_ref()?;
                let k = 0.66;
                [
                    a.from[0] + (a.neck[0] - a.from[0]) * k,
                    a.from[1] + (a.neck[1] - a.from[1]) * k,
                ]
            }
            Handle::Plane(i) => {
                let (q, _) = laid.planes.get(i)?.as_ref()?;
                [
                    q.iter().map(|p| p[0]).sum::<f64>() / 4.0,
                    q.iter().map(|p| p[1]).sum::<f64>() / 4.0,
                ]
            }
            Handle::Ring(i) => {
                // where its near side stands out furthest; the two ends
                // of a ring seen at a slant stand out as far, so the
                // rightmost of those, whichever way the ring was sampled
                let r = laid.rings.get(i)?.as_ref()?;
                let near: Vec<Px> = r
                    .points
                    .iter()
                    .filter(|(_, n)| *n)
                    .map(|(p, _)| *p)
                    .collect();
                let out = |p: &Px| len(sub(*p, laid.centre));
                let far = near.iter().map(out).fold(0.0, f64::max);
                near.into_iter()
                    .filter(|p| out(p) >= far * 0.9)
                    .max_by(|a, b| a[0].total_cmp(&b[0]).then(b[1].total_cmp(&a[1])))?
            }
        };
        Some((p[0], p[1]))
    }
}

/// How a drag of a handle moves, from where it began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// Moved by this (world units): along an arrow, in a plane, or in
    /// the screen's plane.
    Shift(DVec3),
    /// Turned this far about the ring's axis, degrees, right-handed;
    /// counted on past half a turn.
    Turn(f64),
    /// Scaled by this, about the centre: how much further from it the
    /// pointer is than where it took hold.
    Scale(f64),
    /// Scaled along some of the axes alone, about the centre: each axis's
    /// factor, 1 along the rest (a drag begun by `GizmoDrag::stretch`).
    Stretch([f64; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    Along(f64),
    Point(DVec3),
    Angle {
        from: DVec3,
        last: f64,
    },
    /// How far from the centre it took hold, in the screen's plane.
    Out(f64),
    /// How far from the centre it took hold along the axes `along`
    /// (`GizmoDrag::stretch_measure`).
    Stretch {
        along: [bool; 3],
        from: f64,
    },
}

/// A handle being dragged: the gizmo as it was when the drag began (the
/// axis line, plane or ring the pointer is followed on stays put while
/// the gizmo moves with what it moves), and where on it the pointer took
/// hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoDrag {
    pub handle: Handle,
    pub centre: DVec3,
    pub axes: [DVec3; 3],
    grab: Grab,
}

impl GizmoDrag {
    /// Takes hold of `handle` with the pointer's ray (`origin`, `dir`);
    /// `None` when the ray gives nothing to go by (along the arrow).
    pub fn begin(g: &Gizmo, handle: Handle, origin: DVec3, dir: DVec3) -> Option<Self> {
        let mut d = Self {
            handle,
            centre: g.centre,
            axes: g.axes,
            grab: Grab::Along(0.0),
        };
        d.grab = match handle {
            Handle::Arrow(i) => Grab::Along(axis_param(origin, dir, g.centre, g.axes[i])?),
            Handle::Plane(_) | Handle::Centre => Grab::Point(d.point(origin, dir)),
            Handle::Ring(_) => Grab::Angle {
                from: d.ring_vector(origin, dir)?,
                last: 0.0,
            },
            Handle::Scale => {
                let out = (d.point(origin, dir) - g.centre).length();
                if out < 1e-12 {
                    return None;
                }
                Grab::Out(out)
            }
        };
        Some(d)
    }

    /// Takes hold to scale along the axes `along` alone with the pointer's
    /// ray (X, Y or Z in Scale, Shift and one for the other
    /// two): the line of one, the plane of two, the
    /// screen's plane for all three. `None` where the ray gives nothing to
    /// go by, or meets them at the centre.
    pub fn stretch(g: &Gizmo, along: [bool; 3], origin: DVec3, dir: DVec3) -> Option<Self> {
        let handle = match along.iter().filter(|a| **a).count() {
            1 => Handle::Arrow(along.iter().position(|a| *a)?),
            2 => Handle::Plane(along.iter().position(|a| !*a)?),
            _ => Handle::Scale,
        };
        let mut d = Self {
            handle,
            centre: g.centre,
            axes: g.axes,
            grab: Grab::Along(0.0),
        };
        let from = d.stretch_measure(along, origin, dir)?;
        if from.abs() < 1e-9 {
            return None;
        }
        d.grab = Grab::Stretch { along, from };
        Some(d)
    }

    /// How far from the centre the ray's point is along the axes `along`:
    /// signed along one, the distance in the plane of two or in the
    /// screen's plane.
    fn stretch_measure(&self, along: [bool; 3], origin: DVec3, dir: DVec3) -> Option<f64> {
        if let Handle::Arrow(i) = self.handle {
            return axis_param(origin, dir, self.centre, self.axes[i]);
        }
        let v = self.point(origin, dir) - self.centre;
        if self.handle == Handle::Scale {
            return Some(v.length());
        }
        let v: DVec3 = (0..3)
            .filter(|k| along[*k])
            .map(|k| self.axes[k] * v.dot(self.axes[k]))
            .sum();
        Some(v.length())
    }

    /// Where the ray meets what a plane's square or the centre moves in.
    fn point(&self, origin: DVec3, dir: DVec3) -> DVec3 {
        match self.handle {
            Handle::Plane(i) => {
                let n = self.axes[i];
                plane_point(origin, dir, self.centre, n)
                    .unwrap_or_else(|| view_plane_point(origin, dir, self.centre, Some(n)))
            }
            _ => view_plane_point(origin, dir, self.centre, None),
        }
    }

    /// From the centre towards where the ray meets the ring's plane
    /// (seen edge-on: the ray's point nearest the centre), in that plane,
    /// unit.
    fn ring_vector(&self, origin: DVec3, dir: DVec3) -> Option<DVec3> {
        let axis = self.axes[self.handle.axis()?];
        let denom = dir.dot(axis);
        let hit = if denom.abs() > 1e-6 {
            origin + dir * ((self.centre - origin).dot(axis) / denom)
        } else {
            origin + dir * (self.centre - origin).dot(dir) / dir.length_squared()
        };
        let v = hit - self.centre;
        (v - axis * v.dot(axis)).try_normalize()
    }

    /// How far the drag has moved with the pointer's ray now; `None`
    /// where the ray gives nothing (along an arrow).
    pub fn motion(&mut self, origin: DVec3, dir: DVec3) -> Option<Motion> {
        match self.grab {
            Grab::Along(t0) => {
                let i = self.handle.axis()?;
                let t = axis_param(origin, dir, self.centre, self.axes[i])?;
                Some(Motion::Shift(self.axes[i] * (t - t0)))
            }
            Grab::Point(p0) => Some(Motion::Shift(self.point(origin, dir) - p0)),
            Grab::Angle { from, last } => {
                let axis = self.axes[self.handle.axis()?];
                let v = self.ring_vector(origin, dir)?;
                let raw = from.cross(v).dot(axis).atan2(from.dot(v)).to_degrees();
                let angle = raw + 360.0 * ((last - raw) / 360.0).round();
                self.grab = Grab::Angle { from, last: angle };
                Some(Motion::Turn(angle))
            }
            Grab::Out(from) => Some(Motion::Scale(
                (self.point(origin, dir) - self.centre).length() / from,
            )),
            Grab::Stretch { along, from } => {
                let k = self.stretch_measure(along, origin, dir)? / from;
                Some(Motion::Stretch(along.map(|a| if a { k } else { 1.0 })))
            }
        }
    }

    /// The angle a ring's drag is at, degrees (0 for any other).
    pub fn turned(&self) -> f64 {
        match self.grab {
            Grab::Angle { last, .. } => last,
            _ => 0.0,
        }
    }
}

/// What the gizmo is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// Each axis's colour (the navigator's X, Y, Z).
    pub axes: [Rgba; 3],
    /// The handle under the pointer or dragged (the handles' yellow).
    pub hot: Rgba,
    /// The centre circle.
    pub free: Rgba,
    /// Under each line, so it reads over a light face.
    pub halo: Rgba,
}

/// One thing to paint, in the view's logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Line {
        points: Vec<[f64; 2]>,
        width: f64,
        color: Rgba,
    },
    Shape {
        points: Vec<[f64; 2]>,
        fill: Rgba,
    },
    Circle {
        at: [f64; 2],
        radius: f64,
        fill: Option<Rgba>,
        outline: Option<(f64, Rgba)>,
    },
}

fn fade(c: Rgba, k: f32) -> Rgba {
    c.with_alpha(c.a * k)
}

impl Gizmo {
    /// What to paint, back to front: `hover` lit; while `drag` runs its
    /// handle lit and the rest faint, with the line it moves along or the
    /// angle it has turned through.
    pub fn marks(
        &self,
        camera: &Camera,
        w: f64,
        h: f64,
        style: &Style,
        hover: Option<Handle>,
        drag: Option<&GizmoDrag>,
    ) -> Vec<Mark> {
        let Some(laid) = self.lay(camera, w, h) else {
            return vec![];
        };
        let mut out = Vec::new();
        let hot =
            |h: Handle| drag.map(|d| d.handle) == Some(h) || (drag.is_none() && hover == Some(h));
        // while dragging, the rest stand back
        let calm = |h: Handle| if drag.is_some() && !hot(h) { 0.22 } else { 1.0 };
        let color = |h: Handle, axis: usize| {
            if hot(h) {
                style.hot
            } else {
                fade(style.axes[axis], calm(h))
            }
        };
        let line = |out: &mut Vec<Mark>, points: Vec<Px>, width: f64, color: Rgba| {
            if color.a > 0.3 {
                out.push(Mark::Line {
                    points: points.clone(),
                    width: width + 2.0,
                    color: fade(style.halo, color.a),
                });
            }
            out.push(Mark::Line {
                points,
                width,
                color,
            });
        };

        // the line an arrow's drag follows, through where it began
        if let Some(d) = drag
            && let Handle::Arrow(i) = d.handle
        {
            let s = units_per_px(camera, d.centre, h);
            let reach = (w + h) * s;
            let a = d.axes[i];
            if let (Some(p), Some(q)) = (
                project(camera, d.centre - a * reach, w, h),
                project(camera, d.centre + a * reach, w, h),
            ) {
                out.push(Mark::Line {
                    points: vec![p, q],
                    width: 1.2,
                    color: fade(style.axes[i], 0.6),
                });
            }
        }

        // the rings' far sides first
        for (i, ring) in laid.rings.iter().enumerate() {
            let Some(r) = ring else { continue };
            let handle = Handle::Ring(i);
            for run in runs(&r.points, false) {
                out.push(Mark::Line {
                    points: run,
                    width: 1.5,
                    color: fade(color(handle, i), 0.4),
                });
            }
        }
        // a ring being dragged: the angle turned through, from where it
        // was taken
        if let Some(d) = drag
            && let Handle::Ring(i) = d.handle
            && let Grab::Angle { from, last } = d.grab
        {
            let axis = d.axes[i];
            let s = units_per_px(camera, self.centre, h);
            let steps = ((last.abs() / 3.0).ceil() as usize).clamp(1, 360);
            let mut fan = vec![laid.centre];
            for k in 0..=steps {
                let a = (last * k as f64 / steps as f64).to_radians();
                let p = glam::DQuat::from_axis_angle(axis, a) * from;
                if let Some(q) = project(camera, self.centre + p * RING_PX * s, w, h) {
                    fan.push(q);
                }
            }
            let ends = [fan.get(1).copied(), fan.last().copied()];
            out.push(Mark::Shape {
                points: fan,
                fill: fade(style.hot, 0.18),
            });
            for end in ends.into_iter().flatten() {
                out.push(Mark::Line {
                    points: vec![laid.centre, end],
                    width: 1.2,
                    color: fade(style.hot, 0.8),
                });
            }
        }
        // the planes' squares
        for (i, plane) in laid.planes.iter().enumerate() {
            let Some((quad, shown)) = plane else { continue };
            let handle = Handle::Plane(i);
            let c = color(handle, i);
            out.push(Mark::Shape {
                points: quad.to_vec(),
                fill: fade(c, 0.45 * shown),
            });
            let mut ring = quad.to_vec();
            ring.push(quad[0]);
            out.push(Mark::Line {
                points: ring,
                width: if hot(handle) { 2.0 } else { 1.4 },
                color: fade(c, *shown),
            });
        }
        // the arrows, farthest first
        let eye = toward_eye(camera, self.centre);
        let mut order: Vec<usize> = (0..3).filter(|i| laid.arrows[*i].is_some()).collect();
        order.sort_by(|a, b| {
            self.axes[*a]
                .dot(eye)
                .partial_cmp(&self.axes[*b].dot(eye))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for i in order {
            let Some(a) = &laid.arrows[i] else { continue };
            let handle = Handle::Arrow(i);
            let c = fade(color(handle, i), a.shown);
            line(
                &mut out,
                vec![a.from, a.neck],
                if hot(handle) { 3.5 } else { 2.5 },
                c,
            );
            out.push(Mark::Shape {
                points: a.head.to_vec(),
                fill: c,
            });
        }
        // the rings' near sides
        for (i, ring) in laid.rings.iter().enumerate() {
            let Some(r) = ring else { continue };
            let handle = Handle::Ring(i);
            let width = if hot(handle) { 3.5 } else { 2.5 };
            for run in runs(&r.points, true) {
                line(&mut out, run, width, color(handle, i));
            }
        }
        // the scale circle, square to the view, a knob at each quarter
        if self.scale {
            let handle = Handle::Scale;
            let c = if hot(handle) {
                style.hot
            } else {
                fade(style.free, calm(handle))
            };
            out.push(Mark::Circle {
                at: laid.centre,
                radius: SCALE_PX,
                fill: None,
                outline: Some((if hot(handle) { 3.0 } else { 2.0 }, c)),
            });
            for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                let (x, y) = (
                    laid.centre[0] + dx * SCALE_PX,
                    laid.centre[1] + dy * SCALE_PX,
                );
                let k = KNOB_PX;
                out.push(Mark::Shape {
                    points: vec![
                        [x - k, y - k],
                        [x + k, y - k],
                        [x + k, y + k],
                        [x - k, y + k],
                    ],
                    fill: c,
                });
            }
        }
        // the centre
        if self.free {
            let handle = Handle::Centre;
            let c = if hot(handle) {
                style.hot
            } else {
                fade(style.free, calm(handle))
            };
            out.push(Mark::Circle {
                at: laid.centre,
                radius: CENTRE_PX,
                fill: Some(fade(c, if hot(handle) { 0.35 } else { 0.12 })),
                outline: Some((if hot(handle) { 2.5 } else { 2.0 }, c)),
            });
        } else if self.scale
            || laid.rings.iter().any(Option::is_some)
            || laid.arrows.iter().any(Option::is_some)
        {
            // where it turns about or moves from: a dot
            out.push(Mark::Circle {
                at: laid.centre,
                radius: 3.0,
                fill: Some(style.free),
                outline: None,
            });
        }
        out
    }
}

/// The stretches of a ring on one side (`near` or far), each a line.
fn runs(points: &[(Px, bool)], near: bool) -> Vec<Vec<Px>> {
    let mut out: Vec<Vec<Px>> = Vec::new();
    let mut cur: Vec<Px> = Vec::new();
    for w in points.windows(2) {
        let ((a, na), (b, nb)) = (w[0], w[1]);
        if na == near || nb == near {
            if cur.is_empty() {
                cur.push(a);
            }
            cur.push(b);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::StandardView;

    const W: f64 = 1600.0;
    const H: f64 = 900.0;

    fn iso() -> Camera {
        let mut c = Camera::default();
        c.set_view(StandardView::Isometric);
        c.target = DVec3::ZERO;
        c.distance = 300.0;
        c
    }

    fn px(c: &Camera, p: DVec3) -> (f64, f64) {
        c.project(p, W, H).unwrap()
    }

    /// The pixel `k` pixels out from the centre along the screen image of
    /// `axis`.
    fn along(c: &Camera, g: &Gizmo, axis: DVec3, k: f64) -> (f64, f64) {
        let o = px(c, g.centre);
        let t = px(c, g.centre + axis);
        let (dx, dy) = (t.0 - o.0, t.1 - o.1);
        let l = dx.hypot(dy);
        (o.0 + dx / l * k, o.1 + dy / l * k)
    }

    #[test]
    fn the_pointer_finds_each_handle() {
        let c = iso();
        let g = Gizmo::translate(DVec3::new(10.0, -5.0, 3.0), Gizmo::WORLD);
        let (cx, cy) = px(&c, g.centre);
        assert_eq!(g.hit(&c, W, H, cx + 2.0, cy - 2.0), Some(Handle::Centre));
        for (i, a) in Gizmo::WORLD.into_iter().enumerate() {
            // down the shaft, and on the head
            let (x, y) = along(&c, &g, a, 60.0);
            assert_eq!(g.hit(&c, W, H, x, y), Some(Handle::Arrow(i)), "{i}");
            let s = units_per_px(&c, g.centre, H);
            let (x, y) = px(&c, g.centre + a * (ARROW_PX - 4.0) * s);
            assert_eq!(g.hit(&c, W, H, x, y), Some(Handle::Arrow(i)), "{i} head");
            // the middle of the plane's square square to it
            let (u, v) = g.plane_axes(i);
            let m = (PLANE_FROM_PX + PLANE_TO_PX) / 2.0;
            let (x, y) = px(&c, g.centre + (u + v) * m * s);
            assert_eq!(g.hit(&c, W, H, x, y), Some(Handle::Plane(i)), "{i} plane");
        }
        assert_eq!(g.hit(&c, W, H, cx + 300.0, cy + 300.0), None);
    }

    #[test]
    fn each_handle_has_a_pixel_that_finds_it() {
        let c = iso();
        let g = Gizmo::translate(DVec3::new(3.0, 2.0, 1.0), Gizmo::WORLD);
        let mut all = vec![Handle::Centre];
        for i in 0..3 {
            all.extend([Handle::Arrow(i), Handle::Plane(i)]);
        }
        for h in all {
            let (x, y) = g.handle_px(h, &c, W, H).unwrap();
            assert_eq!(g.hit(&c, W, H, x, y), Some(h), "{h:?}");
        }
        let g = Gizmo::rotate(DVec3::ZERO, Gizmo::WORLD, [true; 3]);
        for i in 0..3 {
            let (x, y) = g.handle_px(Handle::Ring(i), &c, W, H).unwrap();
            assert_eq!(g.hit(&c, W, H, x, y), Some(Handle::Ring(i)), "ring {i}");
        }
        assert!(g.handle_px(Handle::Centre, &c, W, H).is_none());
    }

    #[test]
    fn a_stretch_scales_along_its_axes_alone_by_how_much_further_it_is() {
        let c = iso();
        let g = Gizmo::scaling(DVec3::new(4.0, 1.0, -2.0), Gizmo::WORLD);
        let ray = |p: DVec3| {
            let (x, y) = px(&c, p);
            c.ray(x, y, W, H)
        };
        // along X: from 2 out to 5 out along it
        let (o, d) = ray(g.centre + DVec3::X * 2.0);
        let mut drag = GizmoDrag::stretch(&g, [true, false, false], o, d).unwrap();
        assert_eq!(drag.handle, Handle::Arrow(0));
        let (o, d) = ray(g.centre + DVec3::X * 5.0);
        let Some(Motion::Stretch(k)) = drag.motion(o, d) else {
            panic!()
        };
        assert!(
            (k[0] - 2.5).abs() < 1e-6 && k[1] == 1.0 && k[2] == 1.0,
            "{k:?}"
        );
        // through the centre: turned inside out
        let (o, d) = ray(g.centre - DVec3::X * 2.0);
        let Some(Motion::Stretch(k)) = drag.motion(o, d) else {
            panic!()
        };
        assert!((k[0] + 1.0).abs() < 1e-6, "{k:?}");
        // Y and Z together, in the plane square to X: as far again
        let (o, d) = ray(g.centre + DVec3::new(0.0, 1.0, 1.0));
        let mut drag = GizmoDrag::stretch(&g, [false, true, true], o, d).unwrap();
        assert_eq!(drag.handle, Handle::Plane(0));
        let (o, d) = ray(g.centre + DVec3::new(0.0, 2.0, 2.0));
        let Some(Motion::Stretch(k)) = drag.motion(o, d) else {
            panic!()
        };
        assert!(
            k[0] == 1.0 && (k[1] - 2.0).abs() < 1e-6 && k[1] == k[2],
            "{k:?}"
        );
        // taken at the centre: nothing to go by
        let (o, d) = ray(g.centre);
        assert!(GizmoDrag::stretch(&g, [true, false, false], o, d).is_none());
    }

    #[test]
    fn the_scale_circle_scales_by_how_much_further_out_it_is_dragged() {
        let c = iso();
        let g = Gizmo::scaling(DVec3::new(4.0, 1.0, -2.0), Gizmo::WORLD);
        let (x, y) = g.handle_px(Handle::Scale, &c, W, H).unwrap();
        assert_eq!(g.hit(&c, W, H, x, y), Some(Handle::Scale));
        let (cx, cy) = px(&c, g.centre);
        assert_eq!(g.hit(&c, W, H, cx, cy), None);
        let ray = |x: f64, y: f64| c.ray(x, y, W, H);
        let (o, d) = ray(x, y);
        let mut drag = GizmoDrag::begin(&g, Handle::Scale, o, d).unwrap();
        // half as far out again, along the screen
        let (o, d) = ray(cx + (x - cx) * 1.5, cy + (y - cy) * 1.5);
        let Some(Motion::Scale(k)) = drag.motion(o, d) else {
            panic!()
        };
        assert!((k - 1.5).abs() < 1e-3, "{k}");
        // drawn as a circle with its four knobs
        let style = Style {
            axes: [Rgba::default(); 3],
            hot: Rgba::default(),
            free: Rgba::default(),
            halo: Rgba::default(),
        };
        let marks = g.marks(&c, W, H, &style, None, None);
        assert!(
            marks
                .iter()
                .any(|m| matches!(m, Mark::Circle { radius, .. } if *radius == SCALE_PX))
        );
        assert_eq!(
            marks
                .iter()
                .filter(|m| matches!(m, Mark::Shape { points, .. } if points.len() == 4))
                .count(),
            4
        );
    }

    #[test]
    fn it_is_one_size_on_screen_at_any_zoom() {
        let mut c = iso();
        let g = Gizmo::translate(DVec3::ZERO, Gizmo::WORLD);
        let reach = |c: &Camera| {
            let s = units_per_px(c, g.centre, H);
            let (a, b) = (px(c, g.centre), px(c, g.centre + DVec3::Z * ARROW_PX * s));
            (a.0 - b.0).hypot(a.1 - b.1)
        };
        let before = reach(&c);
        c.distance *= 7.0;
        assert!((reach(&c) - before).abs() < 1e-6);
        // Z straight up the screen in an isometric view: its full length
        assert!((before - ARROW_PX * (1.0 - (c.direction().z).powi(2)).sqrt()).abs() < 1e-6);
        // in perspective, near or far
        c.projection = Projection::Perspective { fov_deg: 40.0 };
        let g2 = Gizmo::translate(DVec3::new(0.0, 0.0, 400.0), Gizmo::WORLD);
        let s = units_per_px(&c, g2.centre, H);
        let o = px(&c, g2.centre);
        let t = px(&c, g2.centre + c.basis().1 * 50.0 * s);
        assert!(((o.1 - t.1) - 50.0).abs() < 1.0, "{o:?} {t:?}");
    }

    #[test]
    fn an_arrow_at_the_eye_goes() {
        let mut c = iso();
        c.set_view(StandardView::Top);
        let g = Gizmo::translate(DVec3::ZERO, Gizmo::WORLD);
        let laid = g.lay(&c, W, H).unwrap();
        assert!(laid.arrows[2].is_none(), "Z points at the eye");
        assert!(laid.arrows[0].is_some() && laid.arrows[1].is_some());
        // and the planes seen edge-on with it
        assert!(laid.planes[0].is_none() && laid.planes[1].is_none());
        assert!(laid.planes[2].is_some());
    }

    #[test]
    fn an_arrow_drags_along_its_axis() {
        let c = iso();
        let g = Gizmo::translate(DVec3::new(5.0, 5.0, 0.0), Gizmo::WORLD);
        let s = units_per_px(&c, g.centre, H);
        let (x0, y0) = along(&c, &g, DVec3::X, 70.0);
        let (o, d) = c.ray(x0, y0, W, H);
        let mut drag = GizmoDrag::begin(&g, Handle::Arrow(0), o, d).unwrap();
        // 40 px further out along X's image, and a little off it
        let (x1, y1) = along(&c, &g, DVec3::X, 110.0);
        let (o, d) = c.ray(x1, y1, W, H);
        let Some(Motion::Shift(v)) = drag.motion(o, d) else {
            panic!()
        };
        assert!(v.y.abs() < 1e-9 && v.z.abs() < 1e-9);
        // 40 px of X's image is longer in the world: X is foreshortened
        let image = {
            let (a, b) = (px(&c, g.centre), px(&c, g.centre + DVec3::X));
            (a.0 - b.0).hypot(a.1 - b.1)
        };
        assert!((v.x - 40.0 / image).abs() < 0.05 * 40.0 / image, "{v} {s}");
    }

    #[test]
    fn a_square_drags_in_its_plane_and_the_centre_with_the_pointer() {
        let c = iso();
        let g = Gizmo::translate(DVec3::ZERO, Gizmo::WORLD);
        let s = units_per_px(&c, g.centre, H);
        let m = (PLANE_FROM_PX + PLANE_TO_PX) / 2.0;
        let (x, y) = px(&c, (DVec3::X + DVec3::Y) * m * s);
        let (o, d) = c.ray(x, y, W, H);
        let mut drag = GizmoDrag::begin(&g, Handle::Plane(2), o, d).unwrap();
        let (o, d) = c.ray(x + 30.0, y - 12.0, W, H);
        let Some(Motion::Shift(v)) = drag.motion(o, d) else {
            panic!()
        };
        assert!(v.z.abs() < 1e-9 && v.length() > 1.0, "in XY: {v}");
        // the centre: the point under the pointer stays under it
        let (cx, cy) = px(&c, g.centre);
        let (o, d) = c.ray(cx, cy, W, H);
        let mut drag = GizmoDrag::begin(&g, Handle::Centre, o, d).unwrap();
        let (o, d) = c.ray(cx + 25.0, cy + 40.0, W, H);
        let Some(Motion::Shift(v)) = drag.motion(o, d) else {
            panic!()
        };
        let moved = px(&c, g.centre + v);
        assert!((moved.0 - cx - 25.0).abs() < 1e-6 && (moved.1 - cy - 40.0).abs() < 1e-6);
    }

    #[test]
    fn a_ring_turns_on_past_half_a_turn() {
        let mut c = iso();
        c.set_view(StandardView::Top);
        let g = Gizmo::rotate(DVec3::ZERO, Gizmo::WORLD, [false, false, true]);
        let s = units_per_px(&c, g.centre, H);
        let at = |deg: f64| {
            let a = deg.to_radians();
            px(&c, DVec3::new(a.cos(), a.sin(), 0.0) * RING_PX * s)
        };
        let (x, y) = at(0.0);
        assert_eq!(g.hit(&c, W, H, x, y), Some(Handle::Ring(2)));
        let (o, d) = c.ray(x, y, W, H);
        let mut drag = GizmoDrag::begin(&g, Handle::Ring(2), o, d).unwrap();
        let mut angle = 0.0;
        for deg in [45.0, 90.0, 150.0, 200.0, 270.0] {
            let (x, y) = at(deg);
            let (o, d) = c.ray(x, y, W, H);
            let Some(Motion::Turn(a)) = drag.motion(o, d) else {
                panic!()
            };
            angle = a;
        }
        assert!((angle - 270.0).abs() < 1e-6, "{angle}");
        assert!((drag.turned() - 270.0).abs() < 1e-6);
    }

    #[test]
    fn steps_follow_the_zoom() {
        assert_eq!(length_step(0.01), 0.1);
        assert_eq!(length_step(0.1), 1.0);
        assert_eq!(length_step(1.0), 10.0);
        assert_eq!(snap(12.34, 0.5), 12.5);
        assert_eq!(snap(-0.2, 1.0), 0.0);
        assert_eq!(snap(1.234, 0.0), 1.234);
    }

    #[test]
    fn it_draws_what_shows_and_lights_the_hovered_handle() {
        let c = iso();
        let style = Style {
            axes: [
                Rgba::rgb(1.0, 0.0, 0.0),
                Rgba::rgb(0.0, 1.0, 0.0),
                Rgba::rgb(0.0, 0.0, 1.0),
            ],
            hot: Rgba::rgb(1.0, 1.0, 0.0),
            free: Rgba::rgb(1.0, 1.0, 1.0),
            halo: Rgba::rgb(0.0, 0.0, 0.0).with_alpha(0.5),
        };
        let g = Gizmo::translate(DVec3::ZERO, Gizmo::WORLD);
        let marks = g.marks(&c, W, H, &style, Some(Handle::Arrow(1)), None);
        let heads: Vec<&Rgba> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Shape { points, fill } if points.len() == 3 => Some(fill),
                _ => None,
            })
            .collect();
        assert_eq!(heads.len(), 3);
        assert!(
            heads.contains(&&style.hot),
            "the hovered arrow in the hot colour"
        );
        assert!(marks.iter().any(|m| matches!(m, Mark::Circle { .. })));
        // a ring gizmo draws no arrows; a drag of a ring its angle
        let g = Gizmo::rotate(DVec3::ZERO, Gizmo::WORLD, [true; 3]);
        let marks = g.marks(&c, W, H, &style, None, None);
        assert!(!marks.iter().any(|m| matches!(m, Mark::Shape { .. })));
        assert!(
            marks
                .iter()
                .filter(|m| matches!(m, Mark::Line { .. }))
                .count()
                >= 6
        );
    }
}
