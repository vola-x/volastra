use glam::{DMat4, DVec3, Mat4};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Projection {
    Perspective {
        /// Vertical field of view, degrees.
        fov_deg: f64,
    },
    Orthographic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardView {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    Isometric,
}

/// Orbit camera. `target` is the orbit centre; the eye sits at `distance`
/// along the direction given by `yaw` (around world Z) and `pitch` (elevation).
/// World is Z-up, like FreeCAD.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub target: DVec3,
    pub distance: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub projection: Projection,
    pub near: f64,
    pub far: f64,
    /// Up vector used by `look_along`; stays world Z in normal operation.
    pub up: DVec3,
    /// The user's roll, radians, anticlockwise: how far the picture was
    /// turned about the line of sight from upright (Alt+Left and Right, a
    /// roll drag). A turntable's orbit keeps it, so the view stays as
    /// tilted as it was left; a standard view takes it away, turning it
    /// back as the view animates ([`Self::lerp`]). Normal To's own tilt
    /// (`look_along`) is not one: the next orbit stands that upright.
    pub roll: f64,
}

/// A camera's projection for one view size (`Camera::projector`).
#[derive(Clone, Copy, Debug)]
pub struct Projector {
    matrix: DMat4,
    width: f64,
    height: f64,
}

impl Projector {
    /// `Camera::project`'s pixel, the same to the bit.
    pub fn project(&self, p: DVec3) -> Option<(f64, f64)> {
        let clip = self.matrix * p.extend(1.0);
        if clip.w <= 1e-9 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some((
            (ndc.x + 1.0) * 0.5 * self.width,
            (1.0 - ndc.y) * 0.5 * self.height,
        ))
    }
}

impl Default for Camera {
    /// Isometric, orthographic (the usual default), framing the 100 mm
    /// standard planes of an empty part with room around them.
    fn default() -> Self {
        let mut c = Self {
            target: DVec3::ZERO,
            distance: 380.0,
            yaw: 0.0,
            pitch: 0.0,
            projection: Projection::Orthographic,
            near: 0.1,
            far: 10_000.0,
            up: DVec3::Z,
            roll: 0.0,
        };
        c.set_view(StandardView::Isometric);
        c
    }
}

impl StandardView {
    pub const ALL: [StandardView; 7] = [
        StandardView::Isometric,
        StandardView::Front,
        StandardView::Back,
        StandardView::Left,
        StandardView::Right,
        StandardView::Top,
        StandardView::Bottom,
    ];

    /// The name, as the view menu and the HUD show it.
    pub fn name(self) -> &'static str {
        match self {
            StandardView::Front => "Front",
            StandardView::Back => "Back",
            StandardView::Left => "Left",
            StandardView::Right => "Right",
            StandardView::Top => "Top",
            StandardView::Bottom => "Bottom",
            StandardView::Isometric => "Isometric",
        }
    }

    /// `(yaw, pitch)` in radians. Top and Bottom keep yaw at -90 degrees so
    /// X points right and Y up, and stop just short of the pole
    /// so world Z stays a usable up vector.
    pub fn angles(self) -> (f64, f64) {
        use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};
        match self {
            StandardView::Front => (-FRAC_PI_2, 0.0),
            StandardView::Back => (FRAC_PI_2, 0.0),
            StandardView::Right => (0.0, 0.0),
            StandardView::Left => (PI, 0.0),
            StandardView::Top => (-FRAC_PI_2, MAX_PITCH),
            StandardView::Bottom => (-FRAC_PI_2, -MAX_PITCH),
            StandardView::Isometric => (-FRAC_PI_4, 35.264_f64.to_radians()),
        }
    }
}

/// Pitch limit: just short of straight down or up.
pub const MAX_PITCH: f64 = std::f64::consts::FRAC_PI_2 - 1e-4;

/// Where a trackpad's two-finger scroll is, as the platform says
/// (gpui's `TouchPhase`): the fingers touch, move, lift.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollPhase {
    Started,
    Moved,
    Ended,
}

/// Which of a trackpad's scrolls move the view: those made while the
/// fingers are on it. After they lift, macOS goes on sending the flick's
/// momentum as more scrolls, which gpui reports as `Moved` like the
/// fingers' own: the view kept turning after the hand had stopped. Those after an `Ended` are dropped until the fingers
/// touch again. A device that never says when its fingers lift (every
/// scroll `Moved`) is followed throughout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollGesture {
    lifted: bool,
}

impl ScrollGesture {
    /// Whether a scroll in `phase` moves the view.
    pub fn takes(&mut self, phase: ScrollPhase) -> bool {
        match phase {
            ScrollPhase::Started => {
                self.lifted = false;
                true
            }
            ScrollPhase::Moved => !self.lifted,
            ScrollPhase::Ended => {
                self.lifted = true;
                true
            }
        }
    }
}

/// Smooth start and stop for camera moves (cubic ease in-out).
pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Wraps an angle to `(-PI, PI]`.
pub fn wrap_angle(a: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    let w = (a + PI).rem_euclid(TAU) - PI;
    if w <= -PI { w + TAU } else { w }
}

impl Camera {
    pub fn eye(&self) -> DVec3 {
        self.target + self.direction() * self.distance
    }

    /// Unit vector from target to eye.
    pub fn direction(&self) -> DVec3 {
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        DVec3::new(cp * cy, cp * sy, sp).normalize()
    }

    pub fn view_matrix(&self) -> DMat4 {
        DMat4::look_at_rh(self.eye(), self.target, self.up)
    }

    /// Reversed depth: the near plane at 1, the far at 0 (the renderer
    /// clears depth to 0 and keeps the greater), so a 32-bit float's
    /// precision is near even from near to far rather than spent close to
    /// the eye (faces near one another fought).
    pub fn projection_matrix(&self, aspect: f64) -> DMat4 {
        match self.projection {
            Projection::Perspective { fov_deg } => {
                DMat4::perspective_rh(fov_deg.to_radians(), aspect, self.far, self.near)
            }
            Projection::Orthographic => {
                let half_h = self.ortho_half_height();
                let half_w = half_h * aspect;
                DMat4::orthographic_rh(-half_w, half_w, -half_h, half_h, self.far, -self.far)
            }
        }
    }

    /// Half the visible height at the target, in world units. The same for
    /// both projections so toggling perspective keeps the framing.
    pub fn ortho_half_height(&self) -> f64 {
        let fov = match self.projection {
            Projection::Perspective { fov_deg } => fov_deg,
            Projection::Orthographic => 40.0,
        };
        self.distance * (fov.to_radians() * 0.5).tan()
    }

    pub fn view_projection(&self, aspect: f64) -> Mat4 {
        (self.projection_matrix(aspect) * self.view_matrix()).as_mat4()
    }

    /// World units per pixel at the target depth, for pick tolerances and
    /// sketch snapping radii.
    pub fn units_per_pixel(&self, viewport_height_px: f64) -> f64 {
        2.0 * self.ortho_half_height() / viewport_height_px.max(1.0)
    }

    /// Turns the view about world Z by `d_yaw` and up or down by `d_pitch`
    /// (a turntable), the picture as rolled as it was ([`Self::roll`]).
    pub fn orbit(&mut self, d_yaw: f64, d_pitch: f64) {
        self.yaw = wrap_angle(self.yaw + d_yaw);
        self.pitch = (self.pitch + d_pitch).clamp(-MAX_PITCH, MAX_PITCH);
        self.up = self.rolled_up();
    }

    /// The camera stood upright as a turntable keeps it: the same line of
    /// sight, no roll, world Z up; looking straight down or up, the pitch
    /// drawn back to a turntable's limit. What leaving Free orbit for
    /// Turntable does to the view, so the tumble's roll does not stay.
    pub fn upright(&self) -> Camera {
        let mut c = *self;
        c.pitch = c.pitch.clamp(-MAX_PITCH, MAX_PITCH);
        c.roll = 0.0;
        c.up = DVec3::Z;
        c
    }

    /// Up on screen for the view upright, at the camera's yaw and pitch:
    /// world Z square to the line of sight, and looking straight down or
    /// up, where Z says nothing, the way the yaw faces.
    fn upright_up(&self) -> DVec3 {
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        DVec3::new(-sp * cy, -sp * sy, cp).normalize()
    }

    /// Up on screen with the user's roll: upright turned by `roll`; world
    /// Z itself when there is none, as it always was.
    fn rolled_up(&self) -> DVec3 {
        if self.roll == 0.0 {
            return DVec3::Z;
        }
        let upright = self.upright_up();
        let right = (-self.direction()).cross(upright).normalize();
        let (s, c) = self.roll.sin_cos();
        (upright * c + right * s).normalize()
    }

    /// [`Self::orbit`] about `pivot` rather than the target (the view turns
    /// about where the cursor's ray met the model when the turn began): the
    /// whole camera turns about it, about world Z by the yaw and about the
    /// screen's horizontal by the pitch, so the pivot stays where it is on
    /// screen.
    pub fn orbit_about(&mut self, pivot: DVec3, d_yaw: f64, d_pitch: f64) {
        let (yaw, pitch) = (self.yaw, self.pitch);
        self.orbit(d_yaw, d_pitch);
        // as far as it went: the pitch stops short of the poles
        let d_yaw = wrap_angle(self.yaw - yaw);
        let d_pitch = self.pitch - pitch;
        // the pitch turns about the screen's horizontal, which the yaw
        // then carries round
        let across = DVec3::new(yaw.sin(), -yaw.cos(), 0.0);
        let turn = glam::DQuat::from_axis_angle(DVec3::Z, d_yaw)
            * glam::DQuat::from_axis_angle(across, d_pitch);
        self.target = pivot + turn * (self.target - pivot);
    }

    /// Turns the camera freely, as a trackball does (Free
    /// Orbit): about the screen's vertical by `d_across`
    /// radians and its horizontal by `d_up`, signed as [`Self::orbit`]'s
    /// yaw and pitch, about `pivot` (else the target). The up vector turns
    /// with it, so the view goes over the top and stays as tilted as it
    /// was; nothing stands it upright but an animation to a view
    /// ([`Self::lerp`]) or a turntable's orbit.
    pub fn tumble(&mut self, d_across: f64, d_up: f64, pivot: Option<DVec3>) {
        let (right, up, back) = self.basis();
        let turn =
            glam::DQuat::from_axis_angle(up, d_across) * glam::DQuat::from_axis_angle(right, -d_up);
        let back = (turn * back).normalize();
        self.up = (turn * up).normalize();
        self.pitch = back.z.clamp(-1.0, 1.0).asin();
        // looking straight down or up, the yaw says nothing: kept
        if back.x.hypot(back.y) > 1e-12 {
            self.yaw = back.y.atan2(back.x);
        }
        // what it leaves is the roll a turntable or an arrow key goes on
        // from, so switching between them does not jump
        let upright = self.upright_up();
        let right = (-back).cross(upright).normalize();
        self.roll = self.up.dot(right).atan2(self.up.dot(upright));
        if let Some(p) = pivot {
            self.target = p + turn * (self.target - p);
        }
    }

    /// Turns the picture on screen by `angle` radians about the line of
    /// sight, anticlockwise when positive (Alt+Left, a roll):
    /// the up vector turns the other way. It stays through a turntable's
    /// orbit (`roll`) until a standard view.
    pub fn roll(&mut self, angle: f64) {
        let (right, up, _) = self.basis();
        let (s, c) = angle.sin_cos();
        self.up = (up * c + right * s).normalize();
        self.roll = wrap_angle(self.roll + angle);
    }

    /// The camera turned as an arrow key turns it: about
    /// world Z by `d_yaw` and up or down by `d_pitch` as a drag would
    /// ([`Camera::orbit`]), or about the line of sight by `d_roll`
    /// ([`Camera::roll`]), radians.
    pub fn turned(&self, d_yaw: f64, d_pitch: f64, d_roll: f64) -> Camera {
        let mut c = *self;
        if d_yaw != 0.0 || d_pitch != 0.0 {
            c.orbit(d_yaw, d_pitch);
        }
        if d_roll != 0.0 {
            c.roll(d_roll);
        }
        c
    }

    /// Pans by a screen-space delta in pixels.
    pub fn pan(&mut self, dx_px: f64, dy_px: f64, viewport_height_px: f64) {
        let upp = self.units_per_pixel(viewport_height_px);
        let forward = -self.direction();
        let right = forward.cross(self.up).normalize();
        let up = right.cross(forward).normalize();
        self.target += right * (-dx_px * upp) + up * (dy_px * upp);
    }

    /// Multiplicative zoom; `factor > 1` zooms out. Within a tenth of a
    /// micrometre to a hundred kilometres, not the depth range: that held
    /// a part metres tall from being seen whole; the frame's
    /// depth fits what it shows ([`Self::with_depth_for`]).
    pub fn zoom(&mut self, factor: f64) {
        self.distance = (self.distance * factor).clamp(1e-4, 1e8);
    }

    /// This camera with its depth range round `bounds`, what the view
    /// holds: the depth buffer's precision spent on the model, not on a
    /// fixed 0.1 mm to 10 m, where on a part metres tall in perspective
    /// faces centimetres apart fought over which was in front. Nothing in `bounds` is cut off.
    pub fn with_depth_for(&self, bounds: Option<(DVec3, DVec3)>) -> Camera {
        let mut c = *self;
        let Some((lo, hi)) = bounds else {
            return c;
        };
        let centre = (lo + hi) * 0.5;
        let radius = ((hi - lo).length() * 0.5).max(1e-3);
        let d = (self.eye() - centre).length();
        c.far = (d + radius) * 1.05 + 1e-3;
        c.near = ((d - radius) * 0.95).max(c.far * 1e-6);
        c
    }

    /// Follows what is shown scaling by `factor` about `about`: it looks
    /// as it did (a sketch scaled to its first dimension holds still on
    /// screen). The depth range grows with it.
    pub fn scale_about(&mut self, about: DVec3, factor: f64) {
        self.target = about + (self.target - about) * factor;
        self.far = self.far.max(self.far * factor);
        self.zoom(factor);
    }

    pub fn set_view(&mut self, view: StandardView) {
        let (yaw, pitch) = view.angles();
        self.yaw = yaw;
        self.pitch = pitch;
        self.up = DVec3::Z;
        self.roll = 0.0;
    }

    /// A standard view, Top and Bottom turned so `forward` (its part
    /// across the screen) points up the screen: an aircraft's nose up when
    /// it is seen from above. The other views, and a
    /// `forward` along Z, are as `set_view` has them.
    pub fn set_view_facing(&mut self, view: StandardView, forward: DVec3) {
        self.set_view(view);
        let f = DVec3::new(forward.x, forward.y, 0.0);
        if f.length() < 1e-9 {
            return;
        }
        // seen from above, the screen's up is away from the eye's lean;
        // from below, towards it
        self.yaw = match view {
            StandardView::Top => (-f.y).atan2(-f.x),
            StandardView::Bottom => f.y.atan2(f.x),
            _ => return,
        };
    }

    /// The standard view the camera is looking from, within half a degree.
    pub fn standard_view(&self) -> Option<StandardView> {
        let tol = 0.5_f64.to_radians();
        StandardView::ALL.into_iter().find(|v| {
            let (yaw, pitch) = v.angles();
            let polar = pitch.abs() > MAX_PITCH - tol;
            (self.pitch - pitch).abs() < tol
                && self.roll.abs() < tol
                && (polar && self.pitch.abs() > MAX_PITCH - tol
                    || wrap_angle(self.yaw - yaw).abs() < tol)
        })
    }

    /// The camera's orientation as `(yaw, pitch)` of a direction: the
    /// target-to-eye direction for a normal looked at face-on.
    pub fn angles_facing(normal: DVec3) -> (f64, f64) {
        let n = normal.normalize();
        if n.z.abs() > 1.0 - 1e-9 {
            // Straight down or up: keep yaw at -90 degrees like Top.
            return (-std::f64::consts::FRAC_PI_2, MAX_PITCH.copysign(n.z));
        }
        (n.y.atan2(n.x), n.z.clamp(-1.0, 1.0).asin())
    }

    /// Whether the camera looks straight down `normal` (sketch grid,
    /// "face-on").
    pub fn faces(&self, normal: DVec3) -> bool {
        self.direction().dot(normal.normalize()) > 1.0 - 1e-5
    }

    /// Interpolates orientation, target and distance from `a` to `b` at `t`
    /// (already eased), taking the short way round in yaw and roll: a
    /// rolled view turns back upright on its way to a standard view.
    pub fn lerp(a: &Camera, b: &Camera, t: f64) -> Camera {
        let mut c = *b;
        c.yaw = wrap_angle(a.yaw + wrap_angle(b.yaw - a.yaw) * t);
        c.pitch = a.pitch + (b.pitch - a.pitch) * t;
        c.target = a.target.lerp(b.target, t);
        c.distance = a.distance + (b.distance - a.distance) * t;
        c.roll = wrap_angle(a.roll + wrap_angle(b.roll - a.roll) * t);
        c.up = c.rolled_up();
        c
    }

    /// Screen-space basis: (right, up, towards the viewer), world units.
    pub fn basis(&self) -> (DVec3, DVec3, DVec3) {
        let back = self.direction();
        let right = (-back).cross(self.up).normalize();
        let up = right.cross(-back).normalize();
        (right, up, back)
    }

    /// Projects a world point to pixels (origin top left), or `None` when it
    /// is behind the camera.
    pub fn project(&self, p: DVec3, width: f64, height: f64) -> Option<(f64, f64)> {
        self.projector(width, height).project(p)
    }

    /// `project` for many points of one view, its matrices made once:
    /// each `project` makes them again, which picking paid on every edge
    /// end of the part on every pointer move.
    pub fn projector(&self, width: f64, height: f64) -> Projector {
        let aspect = width / height.max(1.0);
        Projector {
            matrix: self.projection_matrix(aspect) * self.view_matrix(),
            width,
            height,
        }
    }

    /// Zooms by `factor` keeping the world point under the pixel fixed
    /// (`factor > 1` zooms out).
    pub fn zoom_at(&mut self, factor: f64, px: f64, py: f64, width: f64, height: f64) {
        let before = self.distance;
        self.zoom(factor);
        let applied = self.distance / before;
        // Move the target towards the cursor by the share the view shrank.
        let (right, up, _) = self.basis();
        let upp_before = 2.0 * before * self.fov_tan() / height.max(1.0);
        let dx = (px - width * 0.5) * upp_before;
        let dy = (height * 0.5 - py) * upp_before;
        self.target += (right * dx + up * dy) * (1.0 - applied);
    }

    fn fov_tan(&self) -> f64 {
        let fov = match self.projection {
            Projection::Perspective { fov_deg } => fov_deg,
            Projection::Orthographic => 40.0,
        };
        (fov.to_radians() * 0.5).tan()
    }

    /// Looks straight down `normal` (sketch mode, "Normal To"). `up_hint` is
    /// the sketch plane's y axis so the sketch reads upright.
    pub fn look_along(&mut self, normal: DVec3, up_hint: DVec3) {
        let n = normal.normalize();
        self.pitch = n.z.clamp(-1.0, 1.0).asin();
        self.yaw = n.y.atan2(n.x);
        self.up = up_hint.normalize();
        self.roll = 0.0;
        // A pure top view has the up vector parallel to the normal: nudge.
        if self.up.cross(n).length() < 1e-6 {
            self.up = DVec3::Y;
        }
    }

    /// Frames an axis-aligned box.
    pub fn fit(&mut self, min: DVec3, max: DVec3) {
        let center = (min + max) * 0.5;
        let radius = ((max - min).length() * 0.5).max(1.0);
        self.target = center;
        let fov = match self.projection {
            Projection::Perspective { fov_deg } => fov_deg,
            Projection::Orthographic => 40.0,
        };
        self.distance = radius / (fov.to_radians() * 0.5).sin() * 1.1;
        // the whole box within the depth range, however large: a model
        // more than about 9 m across lay wholly past the 10 m default and
        // never showed, one of 5 m was cut off behind. A
        // small one leaves the range as it was.
        self.far = self.far.max(2.0 * (self.distance + radius));
    }

    /// Frames `points` as they are seen from here, in a view `aspect` wide
    /// for its height: as near as shows all of them with a little room round
    /// them. [`Self::fit`] frames the ball round a box, whichever way it is
    /// turned, and a long model (a boat) came out small.
    pub fn fit_seen(&mut self, points: &[DVec3], aspect: f64) {
        self.fit_seen_with(points, aspect, [Self::ROOM; 2]);
    }

    /// The room a fit leaves round what it shows, a share of its size: the
    /// view's bars and the navigator lie over its edges.
    pub const ROOM: f64 = 1.12;

    /// As [`Self::fit_seen`], with `room` round them across and up.
    pub fn fit_seen_with(&mut self, points: &[DVec3], aspect: f64, room: [f64; 2]) {
        let (right, up, back) = self.basis();
        let seen = |p: &DVec3| DVec3::new(p.dot(right), p.dot(up), p.dot(back));
        let Some(first) = points.first().map(seen) else {
            return;
        };
        let (lo, hi) = points
            .iter()
            .map(seen)
            .fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let middle = (lo + hi) * 0.5;
        // the depth range, and as small as it goes
        let centre = right * middle.x + up * middle.y + back * middle.z;
        let radius = (hi - lo) * 0.5;
        self.fit(centre - radius, centre + radius);
        let tan = self.fov_tan();
        let perspective = matches!(self.projection, Projection::Perspective { .. });
        self.distance = points.iter().map(seen).fold(1.0 / tan, |distance, p| {
            let c = p - middle;
            let tall = (c.y.abs() * room[1]).max(c.x.abs() * room[0] / aspect.max(0.1));
            // in perspective a point nearer the eye is seen larger
            let nearer = if perspective { c.z } else { 0.0 };
            distance.max(nearer + tall / tan)
        });
    }

    /// Unprojects a pixel to a ray (origin, direction) in world space.
    pub fn ray(&self, px: f64, py: f64, width: f64, height: f64) -> (DVec3, DVec3) {
        let aspect = width / height.max(1.0);
        let inv = (self.projection_matrix(aspect) * self.view_matrix()).inverse();
        let ndc_x = px / width * 2.0 - 1.0;
        let ndc_y = 1.0 - py / height * 2.0;
        // reversed depth: the near plane at 1
        let near = inv.project_point3(DVec3::new(ndc_x, ndc_y, 1.0));
        let far = inv.project_point3(DVec3::new(ndc_x, ndc_y, 0.0));
        (near, (far - near).normalize())
    }

    /// Intersects a pixel ray with the plane through `origin` with `normal`.
    pub fn pick_plane(
        &self,
        px: f64,
        py: f64,
        width: f64,
        height: f64,
        origin: DVec3,
        normal: DVec3,
    ) -> Option<DVec3> {
        let (o, d) = self.ray(px, py, width, height);
        let denom = d.dot(normal);
        if denom.abs() < 1e-9 {
            return None;
        }
        let t = (origin - o).dot(normal) / denom;
        (t >= 0.0).then(|| o + d * t)
    }
}

#[cfg(test)]
mod tests {
    /// Turned about a point off the target, the point stays on its pixel,
    /// in either projection and past the pole's stop; the target moves.
    #[test]
    fn orbiting_about_a_point_keeps_it_on_screen() {
        for projection in [
            Projection::Orthographic,
            Projection::Perspective { fov_deg: 40.0 },
        ] {
            let mut c = Camera {
                projection,
                ..Camera::default()
            };
            let pivot = DVec3::new(30.0, -12.0, 8.0);
            let at = c.project(pivot, 1600.0, 900.0).unwrap();
            for (d_yaw, d_pitch) in [(0.4, -0.3), (-1.1, 0.2), (0.0, 3.0)] {
                c.orbit_about(pivot, d_yaw, d_pitch);
                let now = c.project(pivot, 1600.0, 900.0).unwrap();
                assert!(
                    (now.0 - at.0).abs() < 1e-6 && (now.1 - at.1).abs() < 1e-6,
                    "{projection:?}: {at:?} went to {now:?}"
                );
            }
            assert!(c.target.distance(DVec3::ZERO) > 1.0, "the target moved");
        }
    }

    use super::*;

    /// A flick's momentum, sent after the fingers lift as
    /// more `Moved` scrolls, turns nothing; the next touch does again.
    #[test]
    fn a_flick_stops_when_the_fingers_lift() {
        use ScrollPhase::*;
        let mut g = ScrollGesture::default();
        let taken: Vec<bool> = [Started, Moved, Moved, Ended, Moved, Moved, Started, Moved]
            .into_iter()
            .map(|p| g.takes(p))
            .collect();
        assert_eq!(
            taken,
            [true, true, true, true, false, false, true, true],
            "the momentum after Ended is dropped"
        );
        // a device that never says when it lifts is followed throughout
        let mut g = ScrollGesture::default();
        assert!((0..5).all(|_| g.takes(Moved)));
        // and the camera only turns for what is taken
        let mut c = Camera::default();
        let before = c;
        let mut g = ScrollGesture::default();
        for p in [Started, Moved, Ended] {
            if g.takes(p) {
                c.orbit(0.01, 0.0);
            }
        }
        let after_lift = c;
        for _ in 0..20 {
            if g.takes(Moved) {
                c.orbit(0.01, 0.0);
            }
        }
        assert_ne!(after_lift, before);
        assert_eq!(c, after_lift, "the coasting turned nothing");
    }

    /// An arrow key's turn: about Z as a sideways drag, up
    /// and down as an upward drag, and a roll about the line of sight
    /// that turns the picture without moving the eye.
    #[test]
    fn arrow_turns_orbit_and_roll() {
        let c = Camera::default();
        let k = 15f64.to_radians();
        let left = c.turned(k, 0.0, 0.0);
        assert!((wrap_angle(left.yaw - c.yaw) - k).abs() < 1e-12);
        assert_eq!(left.pitch, c.pitch);
        let up = c.turned(0.0, -k, 0.0);
        assert!((c.pitch - up.pitch - k).abs() < 1e-12);
        // 90 degrees down from Front looks from above, held short of the pole
        let mut front = Camera::default();
        front.set_view(StandardView::Front);
        let top = front.turned(0.0, std::f64::consts::FRAC_PI_2, 0.0);
        assert_eq!(top.pitch, MAX_PITCH);
        // a roll keeps the eye where it is and turns the screen's up
        let rolled = c.turned(0.0, 0.0, k);
        assert!(rolled.eye().distance(c.eye()) < 1e-9);
        let (_, up0, back) = c.basis();
        let (_, up1, back1) = rolled.basis();
        assert!(back.distance(back1) < 1e-12);
        assert!((up0.dot(up1) - k.cos()).abs() < 1e-9);
        // anticlockwise on screen: what was straight up now projects up
        // and to the left of the centre
        let p = c.target + up0 * 10.0;
        let (w, h) = (800.0, 600.0);
        let (x, y) = rolled.project(p, w, h).unwrap();
        assert!(x < w / 2.0 && y < h / 2.0, "({x}, {y})");
        // an orbit keeps the roll; standing it upright (Turntable chosen
        // after Free orbit) takes it off
        let mut again = rolled;
        again.orbit(0.0, 0.0);
        assert!((again.up.dot(up1) - 1.0).abs() < 1e-9, "the roll kept");
        assert_eq!(rolled.upright().up, DVec3::Z);
    }

    #[test]
    fn fit_frames_the_box() {
        let mut c = Camera::default();
        c.fit(DVec3::new(-5.0, -5.0, -5.0), DVec3::new(5.0, 5.0, 5.0));
        assert_eq!(c.target, DVec3::ZERO);
        assert!(c.distance > 8.66);
    }

    /// A box metres across, fitted, lies within the depth
    /// range in either projection; a small one leaves the range alone.
    #[test]
    fn fit_holds_a_large_box_within_the_depth_range() {
        for projection in [
            Projection::Orthographic,
            Projection::Perspective { fov_deg: 40.0 },
        ] {
            let mut c = Camera {
                projection,
                ..Camera::default()
            };
            let (min, max) = (DVec3::ZERO, DVec3::new(12_000.0, 3_000.0, 2_000.0));
            c.fit(min, max);
            let m = c.projection_matrix(16.0 / 9.0) * c.view_matrix();
            for k in 0..8 {
                let p = DVec3::new(
                    if k & 1 == 0 { min.x } else { max.x },
                    if k & 2 == 0 { min.y } else { max.y },
                    if k & 4 == 0 { min.z } else { max.z },
                );
                let clip = m * p.extend(1.0);
                let depth = clip.z / clip.w;
                assert!(
                    (0.0..=1.0).contains(&depth),
                    "{projection:?}: corner {p} at depth {depth}"
                );
            }
        }
        let mut small = Camera::default();
        small.fit(DVec3::splat(-500.0), DVec3::splat(500.0));
        assert_eq!(small.far, Camera::default().far);
    }

    #[test]
    fn plane_pick_hits_sketch_plane() {
        let mut c = Camera::default();
        c.set_view(StandardView::Top);
        c.target = DVec3::ZERO;
        c.distance = 100.0;
        let hit = c
            .pick_plane(400.0, 300.0, 800.0, 600.0, DVec3::ZERO, DVec3::Z)
            .unwrap();
        assert!(hit.length() < 1e-3, "{hit:?}");
    }

    #[test]
    fn names_standard_views_and_custom() {
        let mut c = Camera::default();
        assert_eq!(c.standard_view(), Some(StandardView::Isometric));
        c.set_view(StandardView::Top);
        assert_eq!(c.standard_view(), Some(StandardView::Top));
        c.orbit(0.3, -0.2);
        assert_eq!(c.standard_view(), None);
        c.set_view(StandardView::Left);
        c.yaw += std::f64::consts::TAU;
        assert_eq!(c.standard_view(), Some(StandardView::Left));
    }

    #[test]
    fn faces_standard_plane_normals() {
        let mut c = Camera::default();
        let (yaw, pitch) = Camera::angles_facing(DVec3::new(0.0, -1.0, 0.0));
        c.yaw = yaw;
        c.pitch = pitch;
        assert_eq!(c.standard_view(), Some(StandardView::Front));
        assert!(c.faces(DVec3::new(0.0, -1.0, 0.0)));
        let (yaw, pitch) = Camera::angles_facing(DVec3::Z);
        c.yaw = yaw;
        c.pitch = pitch;
        assert_eq!(c.standard_view(), Some(StandardView::Top));
        assert!(c.faces(DVec3::Z));
        assert!(!c.faces(DVec3::X));
    }

    #[test]
    fn lerp_takes_the_short_way_round() {
        let a = Camera {
            yaw: 170f64.to_radians(),
            ..Default::default()
        };
        let mut b = a;
        b.yaw = -170f64.to_radians();
        let mid = Camera::lerp(&a, &b, 0.5);
        assert!((wrap_angle(mid.yaw).abs() - std::f64::consts::PI).abs() < 1e-9);
        assert!((Camera::lerp(&a, &b, 1.0).yaw - b.yaw).abs() < 1e-12);
        assert!(ease(0.0) == 0.0 && ease(1.0) == 1.0 && (ease(0.5) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn projects_the_target_to_the_centre() {
        let c = Camera::default();
        let (x, y) = c.project(c.target, 800.0, 600.0).unwrap();
        assert!((x - 400.0).abs() < 1e-6 && (y - 300.0).abs() < 1e-6);
        let mut top = Camera::default();
        top.set_view(StandardView::Top);
        let (x, y) = top
            .project(DVec3::new(10.0, 10.0, 0.0), 800.0, 600.0)
            .unwrap();
        assert!(x > 400.0 && y < 300.0, "X right, Y up in Top: {x} {y}");
    }

    #[test]
    fn zoom_at_keeps_the_point_under_the_cursor() {
        let mut c = Camera::default();
        c.set_view(StandardView::Front);
        let (w, h) = (800.0, 600.0);
        let p = c
            .pick_plane(600.0, 150.0, w, h, DVec3::ZERO, DVec3::Y)
            .unwrap();
        c.zoom_at(0.5, 600.0, 150.0, w, h);
        let (x, y) = c.project(p, w, h).unwrap();
        assert!(
            (x - 600.0).abs() < 1e-6 && (y - 150.0).abs() < 1e-6,
            "{x} {y}"
        );
    }

    #[test]
    fn look_along_matches_set_view_top() {
        let mut a = Camera::default();
        a.set_view(StandardView::Top);
        let mut b = Camera::default();
        b.look_along(DVec3::Z, DVec3::Y);
        assert!((a.direction() - b.direction()).length() < 1e-3);
    }

    /// Top and Bottom turned so a direction points up
    /// the screen; the HUD still calls them Top and Bottom.
    #[test]
    fn top_and_bottom_turn_so_forward_points_up() {
        for forward in [DVec3::NEG_Y, DVec3::Y, DVec3::X, DVec3::new(1.0, -1.0, 0.0)] {
            for view in [StandardView::Top, StandardView::Bottom] {
                let mut c = Camera::default();
                c.set_view_facing(view, forward);
                let (_, up, _) = c.basis();
                let want = forward.normalize();
                assert!(up.dot(want) > 0.999, "{view:?} {forward:?}: up {up:?}");
                assert_eq!(c.standard_view(), Some(view));
            }
        }
        // the standard Top: +Y up, so nothing turns for it
        let mut c = Camera::default();
        c.set_view_facing(StandardView::Top, DVec3::Y);
        assert!((c.yaw - StandardView::Top.angles().0).abs() < 1e-12);
        // the other views are as they are
        c.set_view_facing(StandardView::Front, DVec3::NEG_Y);
        assert_eq!(c.yaw, StandardView::Front.angles().0);
    }
}
