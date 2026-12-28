//! Playing an extension's motion layers in its tab's view. GPUI-free;
//! the bar, the chips, the scrubber and the labels are
//! `extension_motion_views`.
//!
//! The extension sends a motion once (`cad_extension::motion`); the
//! host owns playing it, as it owns folding the tree:
//!
//! - **the playhead** of each group of motion layers (a disturbance's run
//!   and the one flown beside it play together): play, pause, the rate
//!   (½×, 1×, 2×, or the layer's own), scrubbing, Exaggeration ×1 (as
//!   it opens) or ×N, Restart,
//!   closing; every one a command (`playback.*`). It advances by the
//!   clock, not by frames, and stops or loops at the end as the layer
//!   says. Closing, and letting go of a scrub, tell the extension
//!   (`extension.input` with the layer's input id), so its report's
//!   controls follow;
//! - **the camera**: a hint per layer (a three-quarter view from the side
//!   moving with the trimmed flight, a chase from behind, a view from
//!   above framing the path, the right side square on), eased into when
//!   the motion shows and back to where it was when it closes; once
//!   there it follows the motion, the user's orbit and zoom kept;
//! - **the scene**: each body of the part posed (one rigid transform per
//!   body, control surfaces turned about their hinges as well), drawn
//!   larger than the path when the path is far bigger than the part
//!   (the view says so); the earlier poses as faint copies in the Ghost
//!   look, the older fainter; a run beside it as a faded copy in its
//!   lane; the trail fading with age; the start level dashed; the
//!   scrubber's forces, airflow and angle; and the labels the view draws
//!   over them (the height against the start, the lanes' names, the
//!   forces, the angle, the CG and neutral point).
//!
//! Copies of the part (earlier poses, a run beside it) share one mesh
//! per body (`RenderObject::shared`, as an assembly's instances do): a
//! copy costs a transform, not a mesh.

use crate::app_state::{AppState, CameraAnim};
use crate::extension_state::ExtTab;
use cad_commands::{CommandHandler as _, CommandId};
use cad_core::ids::ObjectName;
use cad_extension::geometry::LayerGeometry;
use cad_extension::motion::{self, CameraHint, End, MotionTrack, Pose};
use cad_extension::protocol::MotionPart;
use cad_render::camera::{Camera, Projection, ease};
use cad_render::scene::{Highlight, LineSet, MeshData, RenderObject};
use cad_theme::{Rgba, Theme};
use cad_words::ui::extension_motion as words;
use glam::DVec3;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long the camera takes to go to a motion's view, and back.
pub const EASE: Duration = Duration::from_millis(650);

/// The longest step the playhead takes between two frames: a stall of
/// the app does not jump the motion.
pub const MAX_STEP: f64 = 0.25;

/// What the drawn part's scale is chosen from (Exaggeration ×1 does not scale
/// the path, so a part a metre across on a path of a hundred metres is
/// drawn larger, and the view says so).
pub const SCALES: [f64; 7] = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0];

/// A group's playhead: the host's.
#[derive(Clone, Debug, PartialEq)]
pub struct Playhead {
    /// Where along the axis (seconds, or the scrubbed quantity).
    pub at: f64,
    pub playing: bool,
    pub rate: f64,
    /// Exaggeration ×N's poses show (when the layer has them); ×1, the
    /// motion as it is, when it opens.
    pub exaggerated: bool,
    /// The bar was closed: the motion stays away until the extension
    /// sends its layer again.
    pub closed: bool,
    /// A scrub holds it: it does not advance.
    pub held: bool,
    /// Paused part way through playing: Play goes on from there; along a
    /// scrubbed axis, else from its start.
    pub paused: bool,
    /// The arrival of the layer it was made for (`ExtTab::layer_versions`).
    version: u64,
}

impl Playhead {
    /// At the track's start, as the layer says it plays.
    pub fn new(track: &MotionTrack, version: u64) -> Self {
        let spec = &track.meta.playback;
        Self {
            at: track.first(),
            playing: track.meta.is_time() && spec.play.unwrap_or(true),
            rate: spec.first_rate(),
            exaggerated: false,
            closed: false,
            held: false,
            paused: false,
            version,
        }
    }

    /// Moves on by `dt` seconds of the clock (at most [`MAX_STEP`]): at
    /// its rate, to `end`; there it stops, or starts again from `start`.
    /// True when it moved.
    pub fn advance(&mut self, dt: f64, start: f64, end: f64, at_end: End) -> bool {
        if !self.playing || self.held || dt.is_nan() || dt <= 0.0 {
            return false;
        }
        let next = self.at + dt.min(MAX_STEP) * self.rate;
        if next >= end {
            match at_end {
                End::Loop if end > start => {
                    self.at = start + (next - end) % (end - start);
                }
                _ => {
                    self.at = end;
                    self.playing = false;
                }
            }
        } else {
            self.at = next;
        }
        true
    }
}

/// How a label reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelTone {
    Accent,
    Muted,
    Strong,
    Good,
    Warning,
    Error,
}

/// Where a label sits against its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Its text starts right of the point, centred on it.
    Right,
    /// Centred under the point.
    Below,
    /// Its text ends left of the point, centred on it.
    Left,
    /// Centred on the point (a marker's symbol).
    On,
}

/// A marker's symbol on the part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symbol {
    /// The centre of gravity's roundel.
    Cg,
    /// Another point (the neutral point): a diamond.
    Diamond,
}

/// Words, or a marker, at a point of the view, drawn over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub at: DVec3,
    pub text: String,
    pub tone: LabelTone,
    pub place: Place,
    pub symbol: Option<Symbol>,
}

impl Label {
    fn new(at: DVec3, text: impl Into<String>, tone: LabelTone, place: Place) -> Self {
        Self {
            at,
            text: text.into(),
            tone,
            place,
            symbol: None,
        }
    }
}

/// The group showing: its layers (the main lane first) and what the view
/// says about it this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Showing {
    pub group: String,
    /// Layer ids, the main lane first.
    pub layers: Vec<String>,
    /// The part drawn this many times larger than the path.
    pub scale: f64,
}

/// The camera easing into a motion's view (out of it is a `CameraAnim`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct EaseIn {
    from: Camera,
    start: Instant,
}

/// A tab's motion: the playheads, what shows, the camera's comings and
/// goings, and what it added to the scene.
#[derive(Clone, Debug, Default)]
pub struct Motion {
    /// Each group's playhead.
    pub heads: BTreeMap<String, Playhead>,
    /// The group showing, as of the last frame.
    pub showing: Option<Showing>,
    /// Labels for the view this frame.
    pub labels: Vec<Label>,
    /// The camera before a motion took the view: eased back to when the
    /// motion goes.
    before: Option<Camera>,
    ease_in: Option<EaseIn>,
    /// The point the camera follows, last frame (its moves move it).
    followed: Option<DVec3>,
    /// The clock at the last frame.
    last: Option<Instant>,
    /// Objects added to the scene (copies of the part, their meshes).
    added: Vec<ObjectName>,
    /// The copies' shared meshes (by their maker's name) and the body's
    /// mesh version each was made from.
    copied: BTreeMap<ObjectName, u64>,
}

impl Motion {
    /// The playhead of the group showing.
    pub fn head(&self) -> Option<&Playhead> {
        self.heads.get(&self.showing.as_ref()?.group)
    }

    /// Something plays: the view wants frames.
    pub fn playing(&self) -> bool {
        self.head().is_some_and(|h| h.playing && !h.held)
    }

    /// The camera is easing in: the harness waits for it.
    pub fn settling(&self) -> bool {
        self.ease_in.is_some()
    }
}

// ------------------------------------------------------------ the groups

/// The visible motion layers of a tab, in the view's order: (layer id,
/// group, track).
fn motion_layers(t: &ExtTab) -> Vec<(&str, &str, &MotionTrack)> {
    t.view
        .layers
        .iter()
        .filter(|l| l.visible)
        .filter_map(|l| match t.layers.get(&l.id) {
            Some(LayerGeometry::Motion(m)) => {
                Some((l.id.as_str(), m.meta.group_or(&l.id), m.as_ref()))
            }
            _ => None,
        })
        .collect()
}

/// A layer's track by its id (shown or not: a bound control draws one
/// that is not).
pub fn track<'a>(t: &'a ExtTab, layer: &str) -> Option<&'a MotionTrack> {
    match t.layers.get(layer) {
        Some(LayerGeometry::Motion(m)) => Some(m),
        _ => None,
    }
}

/// The group a layer plays in.
pub fn group_of(t: &ExtTab, layer: &str) -> Option<String> {
    track(t, layer).map(|m| m.meta.group_or(layer).to_owned())
}

/// Every layer of a group with geometry, the main lane first.
fn group_layers<'a>(t: &'a ExtTab, group: &str) -> Vec<(&'a str, &'a MotionTrack)> {
    let mut out: Vec<(&str, &MotionTrack)> = t
        .layers
        .iter()
        .filter_map(|(id, g)| match g {
            LayerGeometry::Motion(m) if m.meta.group_or(id) == group => Some((id.as_str(), &**m)),
            _ => None,
        })
        .collect();
    // the view's order, then the lanes'
    let order = |id: &str| t.view.layers.iter().position(|l| l.id == id);
    out.sort_by_key(|(id, m)| (m.meta.lane.as_ref().map_or(0, |l| l.index), order(id)));
    out
}

/// The group's first layer's arrival: its playhead is made again when it
/// changes.
fn group_version(t: &ExtTab, group: &str) -> u64 {
    group_layers(t, group)
        .iter()
        .map(|(id, _)| t.layer_versions.get(*id).copied().unwrap_or(0))
        .max()
        .unwrap_or(0)
}

/// The group to show: the first visible motion layer's whose playhead is
/// not closed. Playheads are made for groups new or sent again.
fn choose(t: &mut ExtTab) -> Option<(String, Vec<String>)> {
    let groups: Vec<String> = {
        let mut g: Vec<String> = Vec::new();
        for (_, group, _) in motion_layers(t) {
            if !g.iter().any(|x| x == group) {
                g.push(group.to_owned());
            }
        }
        g
    };
    for group in &groups {
        let version = group_version(t, group);
        let fresh = t
            .motion
            .heads
            .get(group)
            .is_none_or(|h| h.version != version);
        if fresh {
            let layers = group_layers(t, group);
            if let Some((_, main)) = layers.first() {
                let head = Playhead::new(main, version);
                t.motion.heads.insert(group.clone(), head);
            }
        }
    }
    // playheads of groups gone are forgotten
    let keep: Vec<String> = t
        .layers
        .iter()
        .filter_map(|(id, g)| match g {
            LayerGeometry::Motion(m) => Some(m.meta.group_or(id).to_owned()),
            _ => None,
        })
        .collect();
    t.motion.heads.retain(|g, _| keep.contains(g));
    let group = groups
        .into_iter()
        .find(|g| t.motion.heads.get(g).is_some_and(|h| !h.closed))?;
    let shown: Vec<String> = motion_layers(t)
        .into_iter()
        .filter(|(_, g, _)| *g == group)
        .map(|(id, _, _)| id.to_owned())
        .collect();
    let mut layers: Vec<String> = group_layers(t, &group)
        .into_iter()
        .map(|(id, _)| id.to_owned())
        .filter(|id| shown.contains(id))
        .collect();
    layers.dedup();
    Some((group, layers))
}

// ------------------------------------------------------------ the camera

fn v3(a: [f64; 3]) -> DVec3 {
    DVec3::from_array(a)
}

/// The part's bodies' box as modelled (mm), and its size.
fn part_box(t: &ExtTab) -> Option<(DVec3, DVec3)> {
    let mut b: Option<(DVec3, DVec3)> = None;
    for o in t
        .scene
        .objects
        .iter()
        .filter(|o| t.bodies.contains_key(&o.name) && !o.mesh.positions.is_empty())
    {
        let lo = DVec3::from_array(o.mesh.bbox[0].map(f64::from));
        let hi = DVec3::from_array(o.mesh.bbox[1].map(f64::from));
        b = Some(match b {
            Some((a, z)) => (a.min(lo), z.max(hi)),
            None => (lo, hi),
        });
    }
    b
}

/// The trimmed flight's place at `at` (the side camera moves with it):
/// the pivot's start carried along `forward` at the frame's speed, at its
/// level; the pivot's place when the frame has no speed.
fn trimmed(m: &MotionTrack, at: f64, exaggerated: bool) -> DVec3 {
    let f = &m.meta.frame;
    let start = v3(m.pose_at(0, exaggerated).position);
    match f.speed {
        Some(v) if v.is_finite() && m.meta.is_time() => {
            let up = v3(f.up).normalize_or_zero();
            let mut p = start + v3(f.forward).normalize_or_zero() * v * 1000.0 * (at - m.start());
            if let Some(level) = f.level {
                p += up * (level - p.dot(up));
            }
            p
        }
        _ => v3(m.pose(at, exaggerated).position),
    }
}

/// The path's length the side camera frames: the trail's fade at the
/// trimmed speed (the whole track when it does not fade).
fn window(m: &MotionTrack) -> Option<f64> {
    let speed = m.meta.frame.speed.filter(|v| v.is_finite() && *v > 0.0)?;
    let fade = m
        .meta
        .trail
        .as_ref()
        .and_then(|tr| tr.fade)
        .unwrap_or(m.end() - m.start());
    Some(speed * 1000.0 * fade.min(m.end() - m.start()).max(0.1))
}

/// How many times larger than the path the part is drawn: the largest of
/// [`SCALES`] that keeps it under a sixth of what the view frames (about
/// half the gap between the phugoid's ghosts).
pub fn part_scale(framed: f64, part: f64) -> f64 {
    if part.is_nan() || framed.is_nan() || part <= 0.0 || framed <= 0.0 {
        return 1.0;
    }
    let want = framed / (6.0 * part);
    SCALES
        .iter()
        .copied()
        .filter(|s| *s <= want)
        .fold(1.0, f64::max)
}

/// The scale the part is drawn at for this camera.
fn scale_for(hint: Option<CameraHint>, main: &MotionTrack, part: f64, exaggerated: bool) -> f64 {
    match hint {
        Some(CameraHint::Side) => window(main).map_or(1.0, |w| part_scale(w * 0.65, part)),
        Some(CameraHint::Above) => {
            let (lo, hi) = main.extent(exaggerated);
            part_scale((v3(hi) - v3(lo)).length(), part)
        }
        _ => 1.0,
    }
}

/// The distance at which a camera frames a sphere of `radius` (as
/// `Camera::fit`).
fn framing(c: &Camera, radius: f64) -> f64 {
    let fov = match c.projection {
        Projection::Perspective { fov_deg } => fov_deg,
        Projection::Orthographic => 40.0,
    };
    radius.max(1.0) / (fov.to_radians() * 0.5).sin() * 1.1
}

/// Points the camera from `dir` (target to eye), keeping its projection;
/// near and far wide enough for what it frames.
fn aimed(base: &Camera, target: DVec3, dir: DVec3, radius: f64) -> Camera {
    let mut c = *base;
    let d = dir.normalize_or_zero();
    c.target = target;
    c.yaw = d.y.atan2(d.x);
    c.pitch = d.z.clamp(-1.0, 1.0).asin().clamp(
        -cad_render::camera::MAX_PITCH,
        cad_render::camera::MAX_PITCH,
    );
    c.up = DVec3::Z;
    c.roll = 0.0;
    c.distance = framing(&c, radius);
    c.far = c.far.max(4.0 * (c.distance + radius));
    c.near = (c.distance * 0.002).clamp(0.1, 1000.0);
    c
}

/// What the camera follows: the side view the trimmed flight, the chase
/// the runs' pivots (between the lanes), the views from above and the
/// right nothing (they stay).
fn follow(hint: CameraHint, tracks: &[&MotionTrack], at: f64, exaggerated: bool) -> DVec3 {
    let main = tracks[0];
    match hint {
        CameraHint::Side => trimmed(main, at, exaggerated),
        CameraHint::Behind => {
            let ps: Vec<DVec3> = tracks
                .iter()
                .map(|m| v3(m.pose(at, exaggerated && m.has_exaggerated()).position))
                .collect();
            ps.iter().copied().sum::<DVec3>() / ps.len().max(1) as f64
        }
        CameraHint::Above => {
            let (lo, hi) = main.extent(exaggerated);
            (v3(lo) + v3(hi)) * 0.5
        }
        CameraHint::Right => v3(main.pose(main.first(), false).position),
    }
}

/// The camera a motion asks for at `at`: Side, three-quarters from its right, a
/// little behind and above, moving with the trimmed flight, so it flies to the
/// right of the view and away, its trail behind it; Behind, chasing from behind
/// and above, framing the part and the runs beside it; Above, three-quarters
/// from above framing the whole path; Right, square on the side the Right view
/// looks from (the part's +X; for the showcase its left, the nose to the left), framing the part.
pub fn hint_camera(
    base: &Camera,
    hint: CameraHint,
    tracks: &[&MotionTrack],
    at: f64,
    exaggerated: bool,
    part: (DVec3, DVec3),
    scale: f64,
) -> Camera {
    let main = tracks[0];
    let f = &main.meta.frame;
    let (fwd, up, right) = (
        v3(f.forward).normalize_or_zero(),
        v3(f.up).normalize_or_zero(),
        v3(f.right).normalize_or_zero(),
    );
    let size = (part.1 - part.0).length().max(1.0);
    let target = follow(hint, tracks, at, exaggerated);
    match hint {
        CameraHint::Side => {
            let w = window(main).unwrap_or(size * scale * 14.0);
            let dir = right * 0.8 - fwd * 0.5 + up * 0.32;
            aimed(
                base,
                target - fwd * 0.18 * w,
                dir,
                0.22 * w + size * scale * 0.5,
            )
        }
        CameraHint::Behind => {
            // the lanes side by side: their spread and a span about them
            let ps: Vec<DVec3> = tracks
                .iter()
                .map(|m| v3(m.pose(at, false).position))
                .collect();
            let spread = ps
                .iter()
                .map(|p| (*p - target).length())
                .fold(0.0, f64::max);
            let dir = -fwd + up * 0.36;
            aimed(base, target, dir, spread * 0.85 + size * 0.5)
        }
        CameraHint::Above => {
            let (lo, hi) = main.extent(exaggerated);
            let r = (v3(hi) - v3(lo)).length() * 0.5 + size * scale * 0.5;
            let dir = up * 0.9 - fwd * 0.35 - right * 0.4;
            aimed(base, target, dir, r)
        }
        CameraHint::Right => {
            // the part's span along the flight and up, as the side shows it
            let corners = (0..8).map(|k| {
                DVec3::new(
                    if k & 1 == 0 { part.0.x } else { part.1.x },
                    if k & 2 == 0 { part.0.y } else { part.1.y },
                    if k & 4 == 0 { part.0.z } else { part.1.z },
                )
            });
            let (mut a, mut b) = (0.0f64, 0.0f64);
            for c in corners {
                let d = c - target;
                a = a.max(d.dot(fwd).abs());
                b = b.max(d.dot(up).abs());
            }
            // the side nearer the Right view's (+X); square on
            let side = if right.x > 1e-9 || (right.x.abs() <= 1e-9 && right.y < 0.0) {
                right
            } else {
                -right
            };
            aimed(base, target, side, a.max(b * 2.2) * 1.25)
        }
    }
}

// ------------------------------------------------------------- the frame

/// Moves the playhead by the clock, poses the part, places the camera and
/// makes the trail, copies and labels for this frame. Called each frame
/// after the tab's scene is synced (`extension_state::sync_scene`,
/// `sync_handles`), whose objects and overlays it adds to.
pub fn sync(t: &mut ExtTab, theme: &Theme, now: Instant, h: f64) {
    let dt = t
        .motion
        .last
        .map_or(0.0, |l| now.saturating_duration_since(l).as_secs_f64());
    t.motion.last = Some(now);
    let Some((group, layers)) = choose(t) else {
        leave(t, now);
        return;
    };
    // the tracks are read while the rest of the tab changes: taken out for
    // the frame and put back, not copied
    let map = std::mem::take(&mut t.layers);
    let refs: Vec<&MotionTrack> = layers
        .iter()
        .filter_map(|id| match map.get(id) {
            Some(LayerGeometry::Motion(m)) => Some(m.as_ref()),
            _ => None,
        })
        .collect();
    if refs.is_empty() {
        t.layers = map;
        leave(t, now);
        return;
    }
    frame(t, theme, now, h, dt, group, layers.clone(), &refs);
    t.layers = map;
}

/// One frame of the group showing: `sync` with its tracks.
#[allow(clippy::too_many_arguments)]
fn frame(
    t: &mut ExtTab,
    theme: &Theme,
    now: Instant,
    h: f64,
    dt: f64,
    group: String,
    layers: Vec<String>,
    refs: &[&MotionTrack],
) {
    // a motion newly shown: the camera goes to its view from where it was
    let new = t.motion.showing.as_ref().is_none_or(|s| s.group != group);
    if new {
        if t.motion.before.is_none() {
            t.motion.before = Some(t.anim.map_or(t.camera, |a| a.to));
        }
        t.anim = None;
        t.motion.ease_in = Some(EaseIn {
            from: t.camera,
            start: now,
        });
        t.motion.followed = None;
    }
    let main = refs[0];
    let end = refs.iter().map(|m| m.end()).fold(main.end(), f64::max);
    let Some(head) = t.motion.heads.get_mut(&group) else {
        return;
    };
    head.advance(dt, main.start(), end, main.meta.playback.end);
    let (at, big) = (head.at, head.exaggerated && main.has_exaggerated());
    // the scale the part is drawn at, and the camera
    let part = part_box(t).unwrap_or((DVec3::splat(-500.0), DVec3::splat(500.0)));
    let size = (part.1 - part.0).length().max(1.0);
    let hint = main.meta.camera;
    let scale = scale_for(hint, main, size, big);
    if let Some(hint) = hint {
        let point = follow(hint, refs, at, big);
        match t.motion.ease_in {
            Some(e) => {
                let u = now.saturating_duration_since(e.start).as_secs_f64() / EASE.as_secs_f64();
                let to = hint_camera(&t.camera, hint, refs, at, big, part, scale);
                if u >= 1.0 {
                    t.camera = to;
                    t.motion.ease_in = None;
                } else {
                    t.camera = Camera::lerp(&e.from, &to, ease(u));
                    t.camera.near = to.near.min(e.from.near);
                    t.camera.far = to.far.max(e.from.far);
                }
            }
            None => {
                // there: it follows the motion, the user's orbit and zoom
                // kept; a view easing (Fit, Front) eases to where the
                // motion is now
                if let Some(prev) = t.motion.followed {
                    let d = point - prev;
                    t.camera.target += d;
                    if let Some(a) = &mut t.anim {
                        a.from.target += d;
                        a.to.target += d;
                    }
                }
            }
        }
        t.motion.followed = Some(point);
    } else {
        t.motion.ease_in = None;
    }
    t.motion.showing = Some(Showing {
        group,
        layers: layers.clone(),
        scale,
    });
    // what of it the view leaves out (a plot's Also show), and whether a
    // key names what it draws
    let draws = {
        let meta = t.view.layer(&layers[0]);
        Draws {
            markers: meta.is_none_or(|l| l.shows(MotionPart::Markers)),
            surfaces: meta.is_none_or(|l| l.shows(MotionPart::Surfaces)),
            keyed: meta.is_some_and(|l| !l.key.is_empty()),
        }
    };
    pose_scene(t, theme, &layers, refs, at, big, scale, draws);
    let lines = overlays(t, theme, refs, at, big, scale, part, h, draws);
    t.scene.overlays.extend(lines);
}

/// What the view draws of a motion beside its poses (`Layer::hide`,
/// `Layer::key`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Draws {
    /// The markers on the part (the CG, the neutral point).
    markers: bool,
    /// The control surfaces in the accent, and their turn in words.
    surfaces: bool,
    /// A key names the forces and markers: their labels say only sizes.
    keyed: bool,
}

/// No motion shows: the part back as modelled, the copies gone, the
/// camera eased back to where it was.
fn leave(t: &mut ExtTab, now: Instant) {
    if t.motion.showing.take().is_none() && t.motion.added.is_empty() {
        return;
    }
    t.motion.labels.clear();
    t.motion.ease_in = None;
    t.motion.followed = None;
    clear_scene(t);
    if let Some(before) = t.motion.before.take() {
        t.anim = Some(CameraAnim {
            from: t.camera,
            to: before,
            start: now,
            duration: EASE,
        });
    }
}

const IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn clear_scene(t: &mut ExtTab) {
    let added = std::mem::take(&mut t.motion.added);
    t.scene.objects.retain(|o| !added.contains(&o.name));
    t.motion.copied.clear();
    for o in &mut t.scene.objects {
        if t.bodies.contains_key(&o.name) {
            o.transform = IDENTITY;
            o.color = None;
        }
    }
}

fn to_f32(m: &motion::Mat4) -> [[f32; 4]; 4] {
    m.map(|c| c.map(|v| v as f32))
}

/// A track's poses at one moment, for every body: the part posed, and
/// each control surface's hinge turn on top (worked out once a pose, not
/// once a body).
struct Posed {
    part: [[f32; 4]; 4],
    surfaces: Vec<[[f32; 4]; 4]>,
}

impl Posed {
    fn new(m: &MotionTrack, pose: &Pose, at: f64, scale: f64) -> Self {
        let posed = pose.matrix(m.meta.frame.pivot, scale);
        Self {
            part: to_f32(&posed),
            surfaces: m
                .meta
                .surfaces
                .iter()
                .enumerate()
                .map(|(k, s)| {
                    let hinge = motion::hinge_matrix(s.hinge, m.angle(at, k));
                    to_f32(&motion::mat_mul(&posed, &hinge))
                })
                .collect(),
        }
    }

    /// The transform of a body on control surface `surface` (none: the
    /// part's).
    fn of(&self, surface: Option<usize>) -> [[f32; 4]; 4] {
        surface
            .and_then(|k| self.surfaces.get(k))
            .copied()
            .unwrap_or(self.part)
    }
}

/// A body's transform in a pose: its surface's hinge turn first.
#[cfg(test)]
fn body_matrix(m: &MotionTrack, pose: &Pose, body: &str, at: f64, scale: f64) -> [[f32; 4]; 4] {
    let k = m
        .meta
        .surfaces
        .iter()
        .position(|s| s.bodies.iter().any(|b| b == body));
    Posed::new(m, pose, at, scale).of(k)
}

/// At most this many copies of bodies (earlier poses and other runs) in
/// the view: a big part's every body times every ghost was ~9.5k draws a
/// frame and more objects than a scene numbers; the
/// ghosts are thinned evenly, the newest kept.
const COPIES: usize = 2400;

/// `ghosts` thinned to at most `room` of them, evenly, the newest kept.
fn thinned(ghosts: Vec<f64>, room: usize) -> Vec<f64> {
    let n = ghosts.len();
    if n <= room {
        return ghosts;
    }
    if room == 0 {
        return Vec::new();
    }
    // from the newest back, a step of n / room
    let mut out: Vec<f64> = (0..room).map(|i| ghosts[n - 1 - (i * n) / room]).collect();
    out.reverse();
    out
}

/// The copies' shared mesh of a body, of one kind (`ghosts`, `lanes`):
/// the body's mesh with its edges in `edge` (the copies' faces take
/// their look's see-through; their edges are the mesh's), made again
/// when the body's changes. Its slot is the one its copies draw with.
fn copy_source(
    t: &mut ExtTab,
    index: &mut std::collections::HashMap<ObjectName, usize>,
    body: &ObjectName,
    kind: &str,
    edge: Rgba,
) -> Option<((String, u64), u16)> {
    let src = t.scene.objects.get(*index.get(body)?)?;
    let version = src.mesh_version;
    let key = format!("motion~{body}#{kind}");
    let maker = ObjectName(key.clone());
    let at = index.get(&maker).copied();
    let stale = t.motion.copied.get(&maker) != Some(&version) || at.is_none();
    let at = if stale {
        let mut mesh: MeshData = (*src.mesh).clone();
        mesh.unbatch();
        mesh.edges.colors = vec![edge; mesh.edges.segments.len()];
        mesh.pick_ids.fill(0);
        mesh.edges.pick_ids.fill(0);
        let slot = t.scene.slot_for(&maker);
        let o = RenderObject {
            name: maker.clone(),
            slot,
            visible: false,
            highlight: Highlight::Ghost,
            pick_only: false,
            see_through: false,
            faint_edges: false,
            lit_as_body: false,
            painted: false,
            color: None,
            group_looks: Vec::new(),
            face_looks: Vec::new(),
            group_solid: Vec::new(),
            uncut: false,
            transform: IDENTITY,
            shared: None,
            mesh: std::sync::Arc::new(mesh),
            mesh_version: version.wrapping_mul(1000).wrapping_add(1),
        };
        t.motion.copied.insert(maker.clone(), version);
        if !t.motion.added.contains(&maker) {
            t.motion.added.push(maker.clone());
        }
        match at {
            // in place: the copies after it still share what it uploads
            Some(i) => {
                t.scene.objects[i] = o;
                i
            }
            // the maker first: the copies after it share what it uploads
            None => {
                t.scene.objects.push(o);
                let i = t.scene.objects.len() - 1;
                index.insert(maker.clone(), i);
                i
            }
        }
    } else {
        at?
    };
    let o = &mut t.scene.objects[at];
    // the tab's scene sync shows every object as the view says: kept out
    o.visible = false;
    // its edges as they were made (a rebuild of the tab's looks may have
    // reset them)
    if o.mesh.edges.colors.first().is_some_and(|c| *c != edge)
        || o.mesh.edges.colors.len() != o.mesh.edges.segments.len()
    {
        let mesh = std::sync::Arc::make_mut(&mut o.mesh);
        mesh.unbatch();
        mesh.edges.colors = vec![edge; mesh.edges.segments.len()];
        o.mesh_version += 1;
    }
    o.shared = Some((key.clone(), o.mesh_version));
    Some(((key, o.mesh_version), o.slot))
}

/// A copy of a body: an object drawing the shared mesh where `transform`
/// puts it, in a look. It draws with its maker's slot: a copy picks
/// nothing (no mesh of its own), and a slot each ran out of the scene's
/// on a big part.
#[allow(clippy::too_many_arguments)]
fn put_copy(
    t: &mut ExtTab,
    index: &mut std::collections::HashMap<ObjectName, usize>,
    name: ObjectName,
    (shared, slot): &((String, u64), u16),
    transform: [[f32; 4]; 4],
    highlight: Highlight,
    color: Option<Rgba>,
) {
    if let Some(o) = index.get(&name).and_then(|i| t.scene.objects.get_mut(*i)) {
        o.visible = true;
        o.transform = transform;
        o.highlight = highlight;
        o.color = color;
        o.slot = *slot;
        if o.shared.as_ref() != Some(shared) {
            o.shared = Some(shared.clone());
            o.mesh_version += 1;
        }
        return;
    }
    t.scene.objects.push(RenderObject {
        pick_only: false,
        see_through: false,
        faint_edges: false,
        lit_as_body: false,
        painted: false,
        name: name.clone(),
        slot: *slot,
        visible: true,
        highlight,
        color,
        group_looks: Vec::new(),
        face_looks: Vec::new(),
        group_solid: Vec::new(),
        uncut: false,
        transform,
        shared: Some(shared.clone()),
        // the mesh is the maker's, shared on the GPU: none here, so the
        // copy neither picks nor counts in the view's bounds
        mesh: Default::default(),
        mesh_version: 1,
    });
    index.insert(name.clone(), t.scene.objects.len() - 1);
    t.motion.added.push(name);
}

/// Poses the part's bodies, and puts the earlier poses and the runs
/// beside it as copies. Each frame of a motion playing: the objects are
/// found by an index made once a frame, each pose worked out once, and
/// the copies capped ([`COPIES`]) (a big part's every
/// body looked up by name in every object, and posed again for every
/// ghost, took ~90 ms a frame).
#[allow(clippy::too_many_arguments)]
fn pose_scene(
    t: &mut ExtTab,
    theme: &Theme,
    layers: &[String],
    tracks: &[&MotionTrack],
    at: f64,
    big: bool,
    scale: f64,
    draws: Draws,
) {
    let main = tracks[0];
    let surface_of = |m: &MotionTrack, body: &str| {
        m.meta
            .surfaces
            .iter()
            .position(|s| s.bodies.iter().any(|b| b == body))
    };
    let bodies: Vec<(ObjectName, String, Option<usize>)> = t
        .bodies
        .iter()
        .map(|(n, b)| (n.clone(), b.clone(), surface_of(main, b)))
        .collect();
    let mut index: std::collections::HashMap<ObjectName, usize> = t
        .scene
        .objects
        .iter()
        .enumerate()
        .map(|(i, o)| (o.name.clone(), i))
        .collect();
    // the part itself, as the main run poses it; on a scrubbed axis its
    // control surfaces in the accent (what holds it trimmed)
    let now = Posed::new(main, &main.pose(at, big), at, scale);
    let lit = |surface: Option<usize>| draws.surfaces && !main.meta.is_time() && surface.is_some();
    for (name, _, surface) in &bodies {
        let color = lit(*surface).then_some(theme.ui.accent);
        if let Some(o) = index.get(name).and_then(|i| t.scene.objects.get_mut(*i)) {
            o.transform = now.of(*surface);
            o.color = color;
        }
    }
    let mut keep: std::collections::HashSet<ObjectName> = Default::default();
    let hidden = |t: &ExtTab, body: &str| {
        t.view.bodies.get(body).copied().unwrap_or(t.view.part)
            == cad_extension::protocol::PartLook::Hidden
    };
    let shown = bodies
        .iter()
        .filter(|(_, b, _)| !hidden(t, b))
        .count()
        .max(1);
    let lanes = tracks.len().saturating_sub(1);
    let room = (COPIES / shown).saturating_sub(lanes);
    let ghosts: Vec<Posed> = thinned(main.ghosts_passed(at), room)
        .into_iter()
        .map(|g| Posed::new(main, &main.pose(g, big), g, scale))
        .collect();
    let others: Vec<(&String, &MotionTrack, Posed)> = layers
        .iter()
        .zip(tracks.iter())
        .skip(1)
        .map(|(id, m)| {
            let big = big && m.has_exaggerated();
            (id, *m, Posed::new(m, &m.pose(at, big), at, scale))
        })
        .collect();
    let n = ghosts.len();
    for (name, body, surface) in &bodies {
        if hidden(t, body) {
            continue;
        }
        // the earlier poses, faint, the older fainter: the accent's
        // outlines
        let shared = if n > 0 {
            copy_source(
                t,
                &mut index,
                name,
                "ghosts",
                theme.ui.accent.with_alpha(0.5),
            )
        } else {
            None
        };
        if let Some(shared) = &shared {
            keep.insert(ObjectName(shared.0.0.clone()));
            for (k, g) in ghosts.iter().enumerate() {
                let fade = 0.35 + 0.65 * (k + 1) as f32 / n as f32;
                let copy = ObjectName(format!("motion~{name}~ghost{k}"));
                keep.insert(copy.clone());
                put_copy(
                    t,
                    &mut index,
                    copy,
                    shared,
                    g.of(*surface),
                    Highlight::Ghost,
                    Some(theme.cad.face.with_alpha(fade)),
                );
            }
        }
        // the runs beside it, faded, in their lanes, outlined muted
        let shared = if !others.is_empty() {
            copy_source(
                t,
                &mut index,
                name,
                "lanes",
                theme.ui.text_muted.with_alpha(0.6),
            )
        } else {
            None
        };
        if let Some(shared) = &shared {
            keep.insert(ObjectName(shared.0.0.clone()));
            for (i, (id, m, posed)) in others.iter().enumerate() {
                let copy = ObjectName(format!("motion~{name}~lane{}~{id}", i + 1));
                keep.insert(copy.clone());
                put_copy(
                    t,
                    &mut index,
                    copy,
                    shared,
                    posed.of(surface_of(m, body)),
                    Highlight::Preview,
                    None,
                );
            }
        }
    }
    // copies no longer wanted go
    let gone: std::collections::HashSet<ObjectName> = t
        .motion
        .added
        .iter()
        .filter(|n| !keep.contains(*n))
        .cloned()
        .collect();
    if !gone.is_empty() {
        t.scene.objects.retain(|o| !gone.contains(&o.name));
        t.motion.added.retain(|n| !gone.contains(n));
        t.motion.copied.retain(|maker, _| !gone.contains(maker));
    }
}

/// Dashes along a segment, `dash` long with gaps as long.
fn dashed(set: &mut LineSet, a: DVec3, b: DVec3, dash: f64, color: Rgba) {
    let len = (b - a).length();
    if len <= 0.0 || dash.is_nan() || dash <= 0.0 {
        return;
    }
    let dir = (b - a) / len;
    let n = ((len / (2.0 * dash)).ceil() as usize).min(4000);
    for k in 0..n {
        let s = k as f64 * 2.0 * dash;
        let e = (s + dash).min(len);
        set.push(
            (a + dir * s).as_vec3().to_array(),
            (a + dir * e).as_vec3().to_array(),
            color,
        );
    }
}

fn tone_color(theme: &Theme, tone: cad_extension::protocol::Tone) -> Rgba {
    use cad_extension::protocol::Tone;
    match tone {
        Tone::Good => theme.ui.success,
        Tone::Warning => theme.ui.warning,
        Tone::Error => theme.ui.error,
        Tone::Muted => theme.ui.text_muted,
        Tone::Info => theme.ui.text,
    }
}

pub fn label_tone(tone: cad_extension::protocol::Tone) -> LabelTone {
    use cad_extension::protocol::Tone;
    match tone {
        Tone::Good => LabelTone::Good,
        Tone::Warning => LabelTone::Warning,
        Tone::Error => LabelTone::Error,
        Tone::Muted => LabelTone::Muted,
        Tone::Info => LabelTone::Strong,
    }
}

/// "1.2 m below where it started", from the real height (Exaggeration ×N does
/// not change it).
pub fn height_words(metres: f64) -> String {
    if metres.abs() < 0.05 {
        words::LEVEL_WITH_WHERE_IT_STARTED.text().into()
    } else {
        words::else_m_below_where_it_started(
            &(if metres > 0.0 { "above" } else { "below" }),
            crate::extension_state::format_value(
                metres.abs(),
                if metres.abs() < 10.0 { 1 } else { 0 },
            ),
        )
        .to_string()
    }
}

/// The trail, the level, the runs' names, the forces, the airflow, the
/// angle and the wind: lines for the scene and labels for the view.
#[allow(clippy::too_many_arguments)]
fn overlays(
    t: &mut ExtTab,
    theme: &Theme,
    tracks: &[&MotionTrack],
    at: f64,
    big: bool,
    scale: f64,
    part: (DVec3, DVec3),
    h: f64,
    draws: Draws,
) -> Vec<LineSet> {
    let mut out = Vec::new();
    let mut labels = Vec::new();
    let per_px = t.camera.units_per_pixel(h).max(1e-6);
    let main = tracks[0];
    let f = &main.meta.frame;
    let (fwd, up) = (
        v3(f.forward).normalize_or_zero(),
        v3(f.up).normalize_or_zero(),
    );
    let size = (part.1 - part.0).length().max(1.0);
    let (_, _, back) = t.camera.basis();
    // the trails, fading with age
    for (i, m) in tracks.iter().enumerate() {
        let big = big && m.has_exaggerated();
        let pts = m.trail(at, big);
        if pts.len() < 2 {
            continue;
        }
        let fade = m.meta.trail.as_ref().and_then(|tr| tr.fade);
        if m.meta.trail.is_none() {
            continue;
        }
        let base = if i == 0 {
            theme.ui.accent
        } else {
            theme.ui.text_muted
        };
        let mut set = LineSet::new(if i == 0 { 2.4 } else { 2.0 });
        set.tube = true;
        for w in pts.windows(2) {
            let age = at - w[1].0;
            let a = match fade {
                Some(fd) if fd > 0.0 => (1.0 - age / fd).clamp(0.0, 1.0).powf(1.4) as f32,
                _ => 1.0,
            };
            if a <= 0.02 {
                continue;
            }
            let alpha = if i == 0 { 0.95 * a } else { 0.55 * a };
            set.push(
                v3(w[0].1).as_vec3().to_array(),
                v3(w[1].1).as_vec3().to_array(),
                base.with_alpha(alpha),
            );
        }
        out.push(set);
        // a run beside another says whose it is, under it
        if tracks.len() > 1
            && let Some(lane) = &m.meta.lane
            && !lane.name.is_empty()
        {
            let p = v3(m.pose(at, big).position) - up * size * 0.32;
            let tone = if i == 0 {
                LabelTone::Accent
            } else {
                LabelTone::Muted
            };
            labels.push(Label::new(p, lane.name.clone(), tone, Place::Below));
        }
    }
    let pose = main.pose(at, big);
    let pivot = v3(pose.position);
    // the level it started at, dashed, and the height against it
    if main.meta.camera == Some(CameraHint::Side)
        && let Some(level) = f.level
    {
        let here = trimmed(main, at, big);
        let reach = window(main).unwrap_or(size * 10.0);
        let mut set = LineSet::new(1.2);
        dashed(
            &mut set,
            here - fwd * reach * 1.5,
            here + fwd * reach * 0.25,
            per_px * 6.0,
            theme.ui.border_strong,
        );
        // straight down (or up) from the pivot to the level
        let foot = pivot + up * (level - pivot.dot(up));
        let real = main.pose(at, false).position;
        let metres = (v3(real).dot(up) - level) / 1000.0;
        if (pivot - foot).length() > per_px * 4.0 {
            dashed(&mut set, foot, pivot, per_px * 3.0, theme.ui.warning);
        }
        out.push(set);
        // beside the dashed line, clear of the part drawn on it
        let (sr, _, _) = t.camera.basis();
        let clear = (size * scale * 0.4).min(per_px * 120.0) + per_px * 12.0;
        labels.push(Label::new(
            (foot + pivot) * 0.5 + sr * clear,
            height_words(metres),
            LabelTone::Warning,
            Place::Right,
        ));
    }
    // the scrubber's: the airflow past it, the angle, the forces, markers,
    // sized by the part's length along the flight (what the side shows)
    if !main.meta.is_time() {
        let along = (0..8)
            .map(|k| {
                DVec3::new(
                    if k & 1 == 0 { part.0.x } else { part.1.x },
                    if k & 2 == 0 { part.0.y } else { part.1.y },
                    if k & 4 == 0 { part.0.z } else { part.1.z },
                )
                .dot(fwd)
            })
            .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let reach = ((along.1 - along.0) * 0.5).max(1.0);
        if let Some(air) = main.meta.airflow {
            let air = v3(air).normalize_or_zero();
            let mut set = LineSet::new(1.0);
            for off in [-0.82, -0.66, 0.66, 0.82] {
                let y = up * reach * off;
                let a = pivot + y - air * reach * 1.6;
                let b = pivot + y + air * reach * 1.6;
                dashed(&mut set, a, b, per_px * 8.0, theme.ui.border_strong);
                let head = per_px * 7.0;
                let side = up * head * 0.5;
                set.push(
                    b.as_vec3().to_array(),
                    (b - air * head + side).as_vec3().to_array(),
                    theme.ui.text_muted,
                );
                set.push(
                    b.as_vec3().to_array(),
                    (b - air * head - side).as_vec3().to_array(),
                    theme.ui.text_muted,
                );
            }
            out.push(set);
            let unit = &main.meta.axis.unit;
            labels.push(Label::new(
                pivot + up * reach * 0.82 - air * reach * 1.55 + up * per_px * 12.0,
                words::airflow_at_unit(crate::extension_state::format_value(at, 1), &unit)
                    .to_string(),
                LabelTone::Muted,
                Place::Right,
            ));
            // the angle between the airflow and the part's line
            let nose = motion::rotate(pose.attitude, f.forward);
            let line = v3(nose).normalize_or_zero();
            let ahead = -air;
            let angle = line.dot(ahead).clamp(-1.0, 1.0).acos().to_degrees();
            if angle > 0.05 {
                let mut set = LineSet::new(1.0);
                dashed(
                    &mut set,
                    pivot - line * reach * 0.9,
                    pivot + line * reach * 1.25,
                    per_px * 5.0,
                    theme.ui.text_muted,
                );
                dashed(
                    &mut set,
                    pivot,
                    pivot + ahead * reach * 1.25,
                    per_px * 5.0,
                    theme.ui.text_muted,
                );
                out.push(set);
                let mut arc = LineSet::new(2.0);
                arc.on_top = true;
                let r = reach * 0.75;
                let axis = ahead.cross(line).normalize_or_zero();
                let steps = 24;
                let mut prev = pivot + ahead * r;
                for k in 1..=steps {
                    let a = (angle * k as f64 / steps as f64).to_radians();
                    let q = glam::DQuat::from_axis_angle(axis, a);
                    let p = pivot + q * ahead * r;
                    arc.push(
                        prev.as_vec3().to_array(),
                        p.as_vec3().to_array(),
                        theme.ui.warning,
                    );
                    prev = p;
                }
                out.push(arc);
                let mid = glam::DQuat::from_axis_angle(axis, (angle * 0.5).to_radians());
                let at = pivot + mid * ahead * (r + per_px * 8.0);
                // outside the arc, on whichever side of the pivot it is
                let (sr, _, _) = t.camera.basis();
                let place = if (at - pivot).dot(sr) < 0.0 {
                    Place::Left
                } else {
                    Place::Right
                };
                labels.push(Label::new(
                    at,
                    format!("{}°", crate::extension_state::format_value(angle, 1)),
                    LabelTone::Warning,
                    place,
                ));
            }
        }
        // forces at the pivot: lift and weight a fixed length, the others
        // by their size against the largest
        let values: Vec<f64> = (0..main.meta.forces.len())
            .map(|k| main.force_at(k, at).unwrap_or(0.0).abs())
            .collect();
        let most = values.iter().copied().fold(0.0, f64::max).max(1e-9);
        for (k, fc) in main.meta.forces.iter().enumerate() {
            let len = reach * 0.5 * values[k] / most;
            if len < per_px * 2.0 {
                continue;
            }
            let dir = v3(fc.direction).normalize_or_zero();
            let from = pivot + dir * per_px * 14.0;
            let c = tone_color(theme, fc.tone);
            let set = cad_render::manipulator::arrow(from, dir, len, per_px * 8.0, back, c, 2.4);
            out.push(set);
            let tip = from + dir * len;
            // beside the tip, clear of the markers on the part's line
            let (sr, su, _) = t.camera.basis();
            let size = format!(
                "{} {}",
                crate::extension_state::format_value(
                    values[k],
                    if values[k] < 10.0 { 1 } else { 0 }
                ),
                fc.unit
            );
            // with a key, the key names it: its size alone
            let words = if draws.keyed {
                size.trim_end().to_owned()
            } else {
                format!("{} {size}", cad_words::lowered(&fc.label))
                    .trim_end()
                    .to_owned()
            };
            labels.push(Label::new(
                tip + sr * per_px * 6.0 + su * per_px * 10.0,
                words,
                label_tone(fc.tone),
                Place::Right,
            ));
        }
        // the CG's roundel says what it is; the others are named (by the
        // key, when it has one)
        for mk in main.meta.markers.iter().filter(|_| draws.markers) {
            let p = DVec3::from(pose.place(f.pivot, scale, mk.at));
            let cg = mk.id == "cg";
            let text = if cg || draws.keyed {
                String::new()
            } else {
                mk.label.clone()
            };
            let mut l = Label::new(p, text, LabelTone::Strong, Place::Below);
            l.symbol = Some(if cg { Symbol::Cg } else { Symbol::Diamond });
            labels.push(l);
        }
        // the first control surface's turn, by its hinge
        if let Some((k, sf)) = main
            .meta
            .surfaces
            .iter()
            .enumerate()
            .filter(|_| draws.surfaces)
            .find(|(_, s)| !s.bodies.is_empty())
        {
            let a = main.angle(at, k);
            let mid = DVec3::from(pose.place(
                f.pivot,
                scale,
                [
                    0.5 * (sf.hinge[0][0] + sf.hinge[1][0]),
                    0.5 * (sf.hinge[0][1] + sf.hinge[1][1]),
                    0.5 * (sf.hinge[0][2] + sf.hinge[1][2]),
                ],
            ));
            let words = if a.abs() < 0.05 {
                words::name_level(&sf.name).to_string()
            } else {
                format!(
                    "{} {}° {}",
                    sf.name,
                    crate::extension_state::format_value(a.abs(), 1),
                    if a > 0.0 { "down" } else { "up" }
                )
            };
            let (sr, su, _) = t.camera.basis();
            labels.push(Label::new(
                mid + sr * per_px * 24.0 - su * per_px * 46.0,
                words,
                LabelTone::Accent,
                Place::Right,
            ));
        }
    }
    // the wind while it blows: arrows across, upwind of the part
    if let (Some(w), Some(now)) = (&main.meta.wind, main.wind_at(at)) {
        let full = if w.strength.abs() > 0.0 {
            w.strength.abs()
        } else {
            1.0
        };
        let frac = (now.abs() / full).clamp(0.0, 1.0);
        if frac > 0.05 {
            let dir = v3(w.direction).normalize_or_zero() * now.signum();
            let mut set = LineSet::new(1.6);
            set.on_top = true;
            let c = theme.ui.warning.with_alpha(0.85);
            for k in 0..4 {
                let off = up * (size * 0.14 * (k as f64 - 1.5)) - fwd * size * 0.12 * k as f64;
                let tip = pivot - dir * size * 0.42 + off;
                let tail = tip - dir * size * 0.45 * frac;
                set.push(tail.as_vec3().to_array(), tip.as_vec3().to_array(), c);
                let head = size * 0.05;
                let side = up * head * 0.6;
                set.push(
                    tip.as_vec3().to_array(),
                    (tip - dir * head + side).as_vec3().to_array(),
                    c,
                );
                set.push(
                    tip.as_vec3().to_array(),
                    (tip - dir * head - side).as_vec3().to_array(),
                    c,
                );
            }
            out.push(set);
            if !w.label.is_empty() {
                labels.push(Label::new(
                    pivot - dir * size * 0.85 + up * size * 0.3,
                    w.label.clone(),
                    LabelTone::Warning,
                    Place::Right,
                ));
            }
        }
    }
    t.motion.labels = labels;
    out
}

// ------------------------------------------------------------- commands

impl AppState {
    /// The showing tab plays something now (the view wants frames).
    pub fn ext_playing(&self) -> bool {
        self.ext_tab().is_some_and(|t| t.motion.playing())
    }

    /// Tells the extension about its motion layer's playhead (a scrub let
    /// go, the bar closed): `extension.input` with the layer's input id.
    fn tell_playback(&mut self, layer: &str, value: Value) {
        let Some(t) = self.ext_tab() else { return };
        if t.stopped.is_some() || !t.opened {
            return;
        }
        let id = t
            .view
            .layer(layer)
            .map(|l| l.input_id().to_owned())
            .unwrap_or_else(|| layer.to_owned());
        let node = t.selected().map(str::to_owned);
        if let Err(e) = self.execute(
            CommandId("extension.input"),
            json!({ "id": id, "value": value, "node": node }),
        ) {
            self.say_status(e, true);
        }
    }

    /// `playback.*`: the playhead of the motion showing in the active
    /// extension tab (or, for `scrub` with a `layer`, of that layer's
    /// group, shown or not: a report's bound control).
    pub(crate) fn playback_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let verb = id.strip_prefix("playback.")?;
        let Some(t) = self.ext_tab() else {
            return Some(Err(words::NOTHING_IS_PLAYING.into()));
        };
        let layer_arg = args.get("layer").and_then(Value::as_str).map(str::to_owned);
        // the group meant, its main layer and its track
        let group = match &layer_arg {
            Some(l) => group_of(t, l),
            None => t.motion.showing.as_ref().map(|s| s.group.clone()),
        };
        let Some(group) = group else {
            return Some(Err(match layer_arg {
                Some(l) => words::no_motion_l(&l),
                None => words::NOTHING_IS_PLAYING.into(),
            }));
        };
        let layers = group_layers(t, &group);
        let Some((main_id, main)) = layers.first().map(|(i, m)| (i.to_string(), (*m).clone()))
        else {
            return Some(Err(words::NOTHING_IS_PLAYING.into()));
        };
        let end = layers
            .iter()
            .map(|(_, m)| m.end())
            .fold(main.end(), f64::max);
        let version = group_version(t, &group);
        let mut tell: Option<Value> = None;
        let r = {
            let Some(t) = self.ext_tab_mut() else {
                return Some(Err(words::NOTHING_IS_PLAYING.into()));
            };
            let head = t
                .motion
                .heads
                .entry(group.clone())
                .or_insert_with(|| Playhead::new(&main, version));
            match verb {
                "toggle" | "play" | "pause" | "restart" => {
                    let play = match verb {
                        "toggle" => !head.playing,
                        "play" | "restart" => true,
                        _ => false,
                    };
                    // played to its end: Play starts it again; Restart
                    // does whether it played, waited or ended. Along another
                    // axis (the speeds) Play goes through it from its start
                    // ("play it from the stall up") unless
                    // it paused part way
                    let again = verb == "restart";
                    let starts = play && !head.playing;
                    let from_start =
                        head.at >= end - 1e-9 || (!main.meta.is_time() && !head.paused);
                    if again || (starts && from_start) {
                        head.at = main.start();
                    }
                    head.paused = !play && head.playing;
                    head.playing = play;
                    // the clock counts from the next frame, not from
                    // the last one drawn while it waited
                    if starts || again {
                        t.motion.last = None;
                    }
                    Ok(())
                }
                "rate" => match args.get("rate").and_then(Value::as_f64) {
                    Some(r)
                        if main
                            .meta
                            .playback
                            .choices()
                            .iter()
                            .any(|c| (c - r).abs() < 1e-9) =>
                    {
                        head.rate = r;
                        Ok(())
                    }
                    Some(r) => Err(words::this_motion_does_not_play_at(&r)),
                    None => Err(words::PLAYBACK_RATE_NEEDS_A_RATE.into()),
                },
                "scrub" => match args.get("at").and_then(Value::as_f64) {
                    Some(at) => {
                        let done = args.get("done").and_then(Value::as_bool).unwrap_or(true);
                        // not `clamp`: an extension's motion says both ends
                        head.at = at.max(main.start()).min(end);
                        head.held = !done;
                        head.paused = false;
                        // a bound control dragged opens a motion closed
                        if layer_arg.is_some() {
                            head.closed = false;
                        }
                        if done {
                            tell = Some(json!({ "at": head.at, "done": true }));
                        }
                        Ok(())
                    }
                    None => Err(words::PLAYBACK_SCRUB_NEEDS_AT.into()),
                },
                "motion" => match args.get("factor").and_then(Value::as_f64) {
                    Some(f) if (f - 1.0).abs() < 1e-9 => {
                        head.exaggerated = false;
                        Ok(())
                    }
                    Some(f)
                        if main
                            .meta
                            .exaggerated
                            .as_ref()
                            .is_some_and(|e| (e.factor - f).abs() < 1e-9) =>
                    {
                        head.exaggerated = true;
                        Ok(())
                    }
                    Some(f) => Err(words::this_motion_has_no_exaggeration_f(&f)),
                    None => Err(words::PLAYBACK_MOTION_NEEDS_A_FACTOR.into()),
                },
                "close" => {
                    head.closed = true;
                    head.playing = false;
                    tell = Some(json!({ "closed": true }));
                    Ok(())
                }
                _ => Err(words::unknown_command_playback_verb(&verb)),
            }
        };
        if r.is_ok()
            && let Some(v) = tell
        {
            self.tell_playback(&main_id, v);
        }
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_extension::motion::{MotionMeta, MotionTrack};
    use cad_protocol::envelope::AttachmentMeta;
    use serde_json::json;

    /// A track built by hand: `n` samples a second apart flying along −y
    /// at 12 m/s, pitching nose up by `k` degrees a second.
    pub(crate) fn track(meta: Value, n: usize, k: f64) -> MotionTrack {
        let meta: MotionMeta = serde_json::from_value(meta).unwrap();
        let t: Vec<f32> = (0..n).map(|i| i as f32).collect();
        let pos: Vec<f32> = (0..n)
            .flat_map(|i| [0.0, -12000.0 * i as f32, 0.0])
            .collect();
        let att: Vec<f32> = (0..n)
            .flat_map(|i| {
                motion::axis_angle([1.0, 0.0, 0.0], (k * i as f64).to_radians()).map(|v| v as f32)
            })
            .collect();
        let mut out = vec![
            cad_extension::Outgoing::f32s("t", &t, 1),
            cad_extension::Outgoing::f32s("positions", &pos, 3),
            cad_extension::Outgoing::f32s("attitudes", &att, 4),
        ];
        let angles: Vec<f32> = (0..n).map(|i| i as f32).collect();
        if !meta.surfaces.is_empty() {
            out.push(cad_extension::Outgoing::f32s("angles", &angles, 1));
        }
        // Exaggeration ×N's poses: the same flight, three times the pitch
        let big: Vec<f32> = (0..n)
            .flat_map(|i| {
                motion::axis_angle([1.0, 0.0, 0.0], (3.0 * k * i as f64).to_radians())
                    .map(|v| v as f32)
            })
            .collect();
        if meta.exaggerated.is_some() {
            out.push(cad_extension::Outgoing::f32s(
                "exaggerated.positions",
                &pos,
                3,
            ));
            out.push(cad_extension::Outgoing::f32s(
                "exaggerated.attitudes",
                &big,
                4,
            ));
        }
        let metas: Vec<AttachmentMeta> = out
            .iter()
            .map(|o| AttachmentMeta {
                name: o.name.into(),
                dtype: o.dtype,
                shape: o.shape.clone(),
                len: o.bytes.len() as u64,
            })
            .collect();
        let bufs: Vec<Vec<u8>> = out.iter().map(|o| o.bytes.to_vec()).collect();
        MotionTrack::decode(meta, &metas, &bufs).unwrap()
    }

    pub(crate) fn mode(n: usize) -> Value {
        json!({
            "title": "Phugoid", "axis": {"quantity": "time", "unit": "s"}, "samples": n,
            "camera": "side",
            "frame": {"forward": [0, -1, 0], "up": [0, 0, 1], "right": [-1, 0, 0],
                      "pivot": [0, 0, 0], "level": 0, "speed": 12},
            "trail": {"fade": 3}, "ghosts": [1, 2, 3]
        })
    }

    #[test]
    fn the_playhead_moves_by_the_clock_and_stops_or_loops_at_the_end() {
        let m = track(mode(5), 5, 1.0);
        let mut h = Playhead::new(&m, 1);
        assert!(h.playing && h.at == 0.0 && h.rate == 1.0 && !h.exaggerated);
        // frame-rate independent: sixty steps of a sixtieth or one of a
        // second (less than the longest step) come to the same place
        let mut a = h.clone();
        for _ in 0..60 {
            a.advance(1.0 / 60.0, 0.0, 4.0, End::Stop);
        }
        let mut b = h.clone();
        for _ in 0..4 {
            b.advance(0.25, 0.0, 4.0, End::Stop);
        }
        assert!((a.at - 1.0).abs() < 1e-9 && (b.at - 1.0).abs() < 1e-9);
        // a stall of the app does not jump it
        let mut c = h.clone();
        c.advance(3.0, 0.0, 4.0, End::Stop);
        assert!((c.at - MAX_STEP).abs() < 1e-9);
        // at half speed, half as far
        h.rate = 0.5;
        h.advance(0.2, 0.0, 4.0, End::Stop);
        assert!((h.at - 0.1).abs() < 1e-9);
        // the end: it stops there, or starts again
        h.at = 3.95;
        h.rate = 1.0;
        h.advance(0.1, 0.0, 4.0, End::Stop);
        assert_eq!((h.at, h.playing), (4.0, false));
        assert!(!h.advance(0.1, 0.0, 4.0, End::Stop), "paused, it stays");
        h.playing = true;
        h.at = 3.95;
        h.advance(0.1, 0.0, 4.0, End::Loop);
        assert!((h.at - 0.05).abs() < 1e-9 && h.playing);
        // held by a scrub, it waits
        h.held = true;
        assert!(!h.advance(0.1, 0.0, 4.0, End::Loop));
    }

    /// Exaggeration opens at ×1, the motion as it is, even where the
    /// layer has ×N.
    #[test]
    fn exaggeration_opens_at_one() {
        let mut v = mode(5);
        v["exaggerated"] = json!({"factor": 3});
        let m = track(v, 5, 1.0);
        assert!(m.has_exaggerated());
        let h = Playhead::new(&m, 1);
        assert!(!h.exaggerated && h.playing);
    }

    #[test]
    fn a_scrubbed_axis_waits_and_starts_where_the_layer_says() {
        let mut v = mode(4);
        v["axis"] = json!({"quantity": "speed", "unit": "m/s"});
        v["playback"] = json!({"start": 2.5, "rate": 0.25, "rates": [0.25, 0.5, 1]});
        let m = track(v, 4, 1.0);
        let h = Playhead::new(&m, 3);
        assert_eq!((h.at, h.playing, h.rate), (2.5, false, 0.25));
    }

    #[test]
    fn the_part_is_drawn_larger_on_a_long_path_and_says_so() {
        // a metre-wide part on the phugoid's 138 m of trail: ten times
        assert_eq!(part_scale(138_000.0 * 0.65, 1000.0), 10.0);
        assert_eq!(part_scale(138_000.0, 1000.0), 20.0);
        assert_eq!(part_scale(1_000_000.0, 1000.0), 100.0);
        // close to the part: as it is
        assert_eq!(part_scale(3000.0, 1000.0), 1.0);
        assert_eq!(part_scale(0.0, 1000.0), 1.0);
    }

    #[test]
    fn the_cameras_look_where_their_motion_is() {
        let m = track(mode(10), 10, 0.0);
        let part = (
            DVec3::new(-450.0, -170.0, -8.0),
            DVec3::new(450.0, 330.0, 60.0),
        );
        let base = Camera::default();
        let tracks = [&m];
        // side: from the right of the flight (−x, the showcase's), behind
        // (+y), above
        let c = hint_camera(&base, CameraHint::Side, &tracks, 2.0, false, part, 5.0);
        let d = c.direction();
        assert!(d.x < -0.5 && d.y > 0.0 && d.z > 0.0, "{d:?}");
        // it moves with the trimmed flight: a second later, 12 m on
        let c2 = hint_camera(&base, CameraHint::Side, &tracks, 3.0, false, part, 5.0);
        assert!(((c2.target - c.target) - DVec3::new(0.0, -12000.0, 0.0)).length() < 1e-6);
        assert_eq!(
            (c2.yaw, c2.pitch, c2.distance),
            (c.yaw, c.pitch, c.distance)
        );
        // far enough to see it all, near enough for depth
        assert!(c.far > c.distance * 2.0 && c.near >= 0.1);
        // behind: from behind (+y) and above, on the part
        let c = hint_camera(&base, CameraHint::Behind, &tracks, 2.0, false, part, 1.0);
        let d = c.direction();
        assert!(d.y > 0.5 && d.z > 0.0 && d.x.abs() < 1e-9, "{d:?}");
        assert!((c.target - DVec3::new(0.0, -24000.0, 0.0)).length() < 1e-6);
        // the right side, square on, close
        let c = hint_camera(&base, CameraHint::Right, &tracks, 2.0, false, part, 1.0);
        let d = c.direction();
        assert!((d - DVec3::X).length() < 1e-6, "{d:?}");
        assert!(c.distance < 3000.0);
    }

    // ------------------------------------------------ through the app

    use crate::LaunchOptions;
    use cad_core::document::{Body, BodyKind};
    use cad_core::ids::{ElementKind, ElementName};
    use cad_protocol::attachments::TessellatedShape;
    use cad_protocol::methods::shape::{BodyElements, FaceRange};

    fn python() -> bool {
        let ok = cad_extension::manifest::find_program("python3").is_some();
        if !ok {
            eprintln!("skipped: no python3");
        }
        ok
    }

    /// The app with a blank part made a 10 mm cube, its one body (the mock
    /// builds no solids), as `extension_state`'s tests have it.
    fn with_cube() -> AppState {
        let h = 5.0f32;
        let quads: [[[f32; 3]; 4]; 6] = [
            [[-h, -h, -h], [-h, -h, h], [-h, h, h], [-h, h, -h]],
            [[h, -h, -h], [h, h, -h], [h, h, h], [h, -h, h]],
            [[-h, -h, -h], [h, -h, -h], [h, -h, h], [-h, -h, h]],
            [[-h, h, -h], [-h, h, h], [h, h, h], [h, h, -h]],
            [[-h, -h, -h], [-h, h, -h], [h, h, -h], [h, -h, -h]],
            [[-h, -h, h], [h, -h, h], [h, h, h], [-h, h, h]],
        ];
        let mut shape = TessellatedShape::default();
        for (i, q) in quads.iter().enumerate() {
            let base = shape.positions.len() as u32;
            shape.positions.extend_from_slice(q);
            shape.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 4]);
            let start = shape.indices.len() as u32;
            shape
                .indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            shape.result.faces.push(FaceRange {
                element: ElementName::new(ElementKind::Face, i as u32 + 1),
                start,
                count: 6,
                made_by: None,
                opens: None,
                body: Some("Pad".into()),
                kind: None,
            });
        }
        shape.result.bbox = [[-5.0; 3], [5.0; 3]];
        shape.result.bodies = vec![BodyElements {
            body: Some("Pad".into()),
            faces: 6,
            edges: 0,
            vertices: 0,
        }];
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        let d = s.active_mut().unwrap();
        d.state.part.as_mut().unwrap().bodies.push(Body {
            role: Default::default(),
            name: "Pad".into(),
            id: "Pad".into(),
            label: "Boss-Extrude1".into(),
            kind: BodyKind::Solid,
            visible: true,
            material: None,
            finish: None,
            mass: None,
            sheet: None,
            from: None,
            made: None,
        });
        d.scene.upsert(&"Part".into(), &shape);
        s
    }

    fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        let spec = s.commands.get(id).unwrap_or_else(|| panic!("{id}")).id;
        s.execute_at(spec, args, Instant::now())
    }

    fn until(s: &mut AppState, what: &str, done: impl Fn(&AppState) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            s.tick(Instant::now());
            if done(s) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}");
    }

    /// Flow open on the cube, showing one of the showcase's recorded
    /// motions (`motion_preview`, tests and the harness only).
    fn showing(track: &str) -> AppState {
        let mut s = with_cube();
        run(&mut s, "flow.open", Value::Null).unwrap();
        until(&mut s, "the Flow tab open", |s| {
            s.ext_tab()
                .is_some_and(|t| t.opened && !t.view.tree.nodes.is_empty())
        });
        run(
            &mut s,
            "extension.action",
            json!({ "action": "motion_preview", "args": { "track": track } }),
        )
        .unwrap();
        until(&mut s, "the motion in the view", |s| {
            s.ext_tab().is_some_and(|t| {
                t.view.layer("motion").is_some()
                    && matches!(t.layers.get("motion"), Some(LayerGeometry::Motion(_)))
            })
        });
        s
    }

    fn frame_at(s: &mut AppState, now: Instant) {
        let theme = s.theme.clone();
        let t = s.ext_tab_mut().unwrap();
        crate::extension_state::sync_scene(t, &theme);
        sync(t, &theme, now, 800.0);
    }

    fn copies(s: &AppState, kind: &str) -> Vec<Highlight> {
        s.ext_tab()
            .unwrap()
            .scene
            .objects
            .iter()
            .filter(|o| o.visible && o.name.0.contains(kind))
            .map(|o| o.highlight)
            .collect()
    }

    /// A big part's ghosts are thinned evenly, the newest kept.
    #[test]
    fn ghosts_are_thinned_to_the_room_newest_kept() {
        let g: Vec<f64> = (0..10).map(f64::from).collect();
        assert_eq!(thinned(g.clone(), 20), g);
        assert_eq!(thinned(g.clone(), 0), Vec::<f64>::new());
        let t = thinned(g.clone(), 3);
        assert_eq!(t.len(), 3);
        assert_eq!(*t.last().unwrap(), 9.0, "the newest");
        assert!(t.windows(2).all(|w| w[0] < w[1]), "in order: {t:?}");
    }

    /// The phugoid, recorded for the showcase: it plays at once, the
    /// commands move its playhead, the part is posed and drawn larger, the
    /// earlier poses show as ghosts, the trail and the height label are
    /// there, the camera eases to the side and back when it closes, and
    /// the extension is told.
    #[test]
    fn a_mode_plays_and_its_commands_move_the_playhead() {
        if !python() {
            return;
        }
        let mut s = showing("phugoid");
        let before = s.ext_tab().unwrap().camera;
        let t0 = Instant::now();
        frame_at(&mut s, t0);
        let t = s.ext_tab().unwrap();
        let shown = t.motion.showing.clone().unwrap();
        assert_eq!(shown.layers, vec!["motion".to_string()]);
        assert!(
            shown.scale > 1.0,
            "a 10 mm cube on a 138 m trail is drawn larger"
        );
        assert!(t.motion.playing() && t.motion.settling());
        assert!(
            s.ext_playing() && s.documents_animating(),
            "frames, and the harness waits"
        );
        // pause and scrub: the harness sets the time so
        run(&mut s, "playback.pause", Value::Null).unwrap();
        run(&mut s, "playback.scrub", json!({ "at": 9.6 })).unwrap();
        frame_at(&mut s, t0 + EASE);
        frame_at(&mut s, t0 + EASE + Duration::from_millis(500));
        let t = s.ext_tab().unwrap();
        let head = t.motion.head().unwrap();
        assert_eq!((head.at, head.playing), (9.6, false), "paused, it stays");
        assert!(!t.motion.settling(), "the camera is there");
        // the side view, from the right of the flight a little behind
        let d = t.camera.direction();
        assert!(d.x < -0.5 && d.y > 0.0 && d.z > 0.0, "{d:?}");
        // the cube posed: its transform puts its pivot at the pose
        let Some(LayerGeometry::Motion(m)) = t.layers.get("motion") else {
            panic!()
        };
        let pose = m.pose(9.6, false);
        let cube = t
            .scene
            .objects
            .iter()
            .find(|o| o.name.0 == "Part/Pad")
            .unwrap();
        let p = glam::Mat4::from_cols_array_2d(&cube.transform)
            .transform_point3(glam::Vec3::from(m.meta.frame.pivot.map(|v| v as f32)));
        assert!(
            (p.as_dvec3() - DVec3::from(pose.position)).length() < 1.0,
            "{p:?}"
        );
        // a ghost a quarter period apart, passed; the trail; the height
        let ghosts = m.ghosts_passed(9.6).len();
        assert!(ghosts >= 5, "{ghosts}");
        assert_eq!(copies(&s, "~ghost"), vec![Highlight::Ghost; ghosts]);
        let t = s.ext_tab().unwrap();
        assert!(
            t.motion
                .labels
                .iter()
                .any(|l| l.text.ends_with("its starting height"))
        );
        assert!(
            t.scene
                .overlays
                .iter()
                .any(|l| l.tube && l.segments.len() > 100),
            "the trail"
        );
        // the rate and Exaggeration ×N: only what the track offers
        run(&mut s, "playback.rate", json!({ "rate": 2.0 })).unwrap();
        assert!(run(&mut s, "playback.rate", json!({ "rate": 3.0 })).is_err());
        assert!(run(&mut s, "playback.motion", json!({ "factor": 3.0 })).is_err());
        run(&mut s, "playback.motion", json!({ "factor": 1.0 })).unwrap();
        // played on by the clock, twice as fast
        run(&mut s, "playback.toggle", Value::Null).unwrap();
        let t1 = t0 + EASE + Duration::from_secs(1);
        frame_at(&mut s, t1);
        frame_at(&mut s, t1 + Duration::from_millis(100));
        let at = s.ext_tab().unwrap().motion.head().unwrap().at;
        assert!((at - 9.8).abs() < 1e-6, "{at}");
        // closed: the extension is told, takes the layer away, the part is
        // as modelled and the camera goes back
        run(&mut s, "playback.close", Value::Null).unwrap();
        until(&mut s, "the layer gone from the view", |s| {
            s.ext_tab()
                .is_some_and(|t| t.view.layer("motion").is_none())
        });
        frame_at(&mut s, t1 + Duration::from_secs(1));
        let t = s.ext_tab().unwrap();
        assert!(t.motion.showing.is_none());
        assert!(copies(&s, "motion~").is_empty());
        let t2 = s.ext_tab().unwrap();
        let cube = t2
            .scene
            .objects
            .iter()
            .find(|o| o.name.0 == "Part/Pad")
            .unwrap();
        assert_eq!(cube.transform, IDENTITY);
        assert_eq!(t.anim.map(|a| a.to), Some(before), "eased back");
    }

    /// Restart goes back to the start and plays, whether the motion
    /// played, waited or ended;
    /// Fit frames the part where it flies, and the camera keeps following.
    #[test]
    fn restart_plays_from_the_start_and_fit_frames_the_part_flying() {
        if !python() {
            return;
        }
        let mut s = showing("phugoid");
        let t0 = Instant::now();
        frame_at(&mut s, t0);
        let (start, end) = {
            let Some(LayerGeometry::Motion(m)) = s.ext_tab().unwrap().layers.get("motion") else {
                panic!()
            };
            (m.start(), m.end())
        };
        let head = |s: &AppState| {
            let h = s.ext_tab().unwrap().motion.head().unwrap();
            (h.at, h.playing)
        };
        // playing
        run(&mut s, "playback.scrub", json!({ "at": 9.6 })).unwrap();
        run(&mut s, "playback.restart", Value::Null).unwrap();
        assert_eq!(head(&s), (start, true));
        // paused
        run(&mut s, "playback.pause", Value::Null).unwrap();
        run(&mut s, "playback.scrub", json!({ "at": 9.6 })).unwrap();
        run(&mut s, "playback.restart", Value::Null).unwrap();
        assert_eq!(head(&s), (start, true));
        // ended
        run(&mut s, "playback.scrub", json!({ "at": end })).unwrap();
        let t1 = t0 + EASE + Duration::from_secs(1);
        frame_at(&mut s, t1);
        frame_at(&mut s, t1 + Duration::from_millis(100));
        assert_eq!(head(&s), (end, false), "at its end it stops");
        run(&mut s, "playback.restart", Value::Null).unwrap();
        assert_eq!(head(&s), (start, true));
        // the clock counts from the next frame: it plays on from there
        frame_at(&mut s, t1 + Duration::from_secs(5));
        frame_at(
            &mut s,
            t1 + Duration::from_secs(5) + Duration::from_millis(100),
        );
        let (at, playing) = head(&s);
        assert!(playing && (at - start - 0.1).abs() < 1e-6, "{at}");

        // Fit: the part as posed (drawn larger) fills the view where it is
        // now, not where it was modelled
        run(&mut s, "playback.pause", Value::Null).unwrap();
        run(&mut s, "playback.scrub", json!({ "at": 20.0 })).unwrap();
        let t2 = t1 + Duration::from_secs(6);
        frame_at(&mut s, t2);
        let t = s.ext_tab().unwrap();
        let cube = t
            .scene
            .objects
            .iter()
            .find(|o| o.name.0 == "Part/Pad")
            .unwrap();
        let m = glam::Mat4::from_cols_array_2d(&cube.transform);
        let centre = m.transform_point3(glam::Vec3::ZERO).as_dvec3();
        assert!(centre.length() > 1000.0, "posed far along its path");
        run(&mut s, "view.fit", Value::Null).unwrap();
        let to = s.ext_tab().unwrap().anim.unwrap().to;
        assert!(
            (to.target - centre).length() < 1.0,
            "{:?} {centre:?}",
            to.target
        );
        // played on while the view eases there: it still follows
        run(&mut s, "playback.play", Value::Null).unwrap();
        frame_at(&mut s, t2 + Duration::from_millis(100));
        frame_at(&mut s, t2 + Duration::from_millis(200));
        let to = s.ext_tab().unwrap().anim.unwrap().to;
        assert!(
            (to.target - centre).length() > 1.0,
            "the view's end moves with the flight"
        );
    }

    /// Where a scrubbed track starts (its axis's first value).
    fn m_start(s: &AppState) -> f64 {
        match s.ext_tab().unwrap().layers.get("motion") {
            Some(LayerGeometry::Motion(m)) => m.start(),
            _ => panic!("no motion"),
        }
    }

    /// The speed scrubber waits for a drag, starts at the trim, and a
    /// panel's bound control drags the same playhead.
    #[test]
    fn the_scrubber_waits_and_scrubs() {
        if !python() {
            return;
        }
        let mut s = showing("speeds");
        frame_at(&mut s, Instant::now());
        let t = s.ext_tab().unwrap();
        let Some(LayerGeometry::Motion(m)) = t.layers.get("motion") else {
            panic!()
        };
        let head = t.motion.head().unwrap();
        assert!(!head.playing);
        assert_eq!(head.at, m.first());
        // the recorded showcase's trim: 9.6 m/s at its own 517 g, above the slider's start below the stall
        assert!(
            (9.0..10.5).contains(&m.first()),
            "from the trim, {}",
            m.first()
        );
        // Play goes through the speeds from the start (the stall's side), at the rate in the axis's units a second;
        // paused, it goes on from there
        run(&mut s, "playback.toggle", Value::Null).unwrap();
        let head = s.ext_tab().unwrap().motion.head().unwrap().clone();
        assert!(head.playing && head.at == m_start(&s));
        let t0 = Instant::now();
        for k in 0..=10 {
            frame_at(&mut s, t0 + Duration::from_millis(50 * k));
        }
        let at = s.ext_tab().unwrap().motion.head().unwrap().at;
        assert!(
            (at - m_start(&s) - 0.5).abs() < 0.05,
            "half a m/s in half a second at 1x: {at}"
        );
        run(&mut s, "playback.toggle", Value::Null).unwrap();
        run(&mut s, "playback.toggle", Value::Null).unwrap();
        assert!(
            (s.ext_tab().unwrap().motion.head().unwrap().at - at).abs() < 1e-9,
            "paused part way, it goes on from there"
        );
        run(&mut s, "playback.pause", Value::Null).unwrap();
        // a bound control names its layer; the same playhead moves
        run(
            &mut s,
            "playback.scrub",
            json!({ "at": 9.8, "layer": "motion", "done": false }),
        )
        .unwrap();
        let head = s.ext_tab().unwrap().motion.head().unwrap().clone();
        assert!(head.held && (head.at - 9.8).abs() < 1e-9);
        run(
            &mut s,
            "playback.scrub",
            json!({ "at": 9.8, "layer": "motion" }),
        )
        .unwrap();
        assert!(!s.ext_tab().unwrap().motion.head().unwrap().held);
        frame_at(&mut s, Instant::now() + EASE);
        let t = s.ext_tab().unwrap();
        // the right side, the forces and the angle labelled
        assert!((t.camera.direction() - DVec3::X).length() < 1e-3);
        let words: Vec<&str> = t.motion.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(words.iter().any(|w| w.starts_with("lift ")), "{words:?}");
        assert!(words.iter().any(|w| w.ends_with('°')), "{words:?}");
        assert!(
            words.iter().any(|w| w.starts_with("airflow, 9.8")),
            "{words:?}"
        );
    }

    /// A gust and the simulation flown beside it play under one playhead,
    /// the second faint in its lane, seen from behind.
    #[test]
    fn a_disturbance_and_its_comparison_play_together() {
        if !python() {
            return;
        }
        let mut s = showing("side_gust");
        until(&mut s, "both runs", |s| {
            s.ext_tab()
                .is_some_and(|t| t.layers.contains_key("motion.1"))
        });
        let t0 = Instant::now();
        frame_at(&mut s, t0);
        run(&mut s, "playback.pause", Value::Null).unwrap();
        run(&mut s, "playback.scrub", json!({ "at": 1.6 })).unwrap();
        frame_at(&mut s, t0 + EASE);
        let t = s.ext_tab().unwrap();
        assert_eq!(
            t.motion.showing.as_ref().unwrap().layers,
            vec!["motion".to_string(), "motion.1".to_string()]
        );
        assert_eq!(copies(&s, "~lane"), vec![Highlight::Preview]);
        let d = s.ext_tab().unwrap().camera.direction();
        assert!(d.y > 0.5 && d.z > 0.0, "from behind: {d:?}");
        let names: Vec<String> = s
            .ext_tab()
            .unwrap()
            .motion
            .labels
            .iter()
            .map(|l| l.text.clone())
            .collect();
        assert!(
            names.contains(&"Flight Simulation 001".to_string()),
            "{names:?}"
        );
        assert!(names.iter().any(|n| n.starts_with("002")), "{names:?}");
    }

    /// An elevon posed with the part turns about its
    /// hinge as the part has it, its turn first and then the part's pose:
    /// its hinge edge stays on the posed wing's hinge line at any pose and
    /// scale, and what is behind the hinge turns by the surface's angle.
    #[test]
    fn a_posed_elevon_keeps_its_hinge_edge_on_the_wings_hinge_line() {
        let hinge = [[410.0, 214.51, 25.44], [110.0, 102.84, 13.96]];
        let mut meta = mode(6);
        meta["frame"]["pivot"] = json!([0.0, 181.0, 24.7]);
        // the showcase's Elevon L, on its +X
        meta["surfaces"] = json!([{"name": "Elevon L", "hinge": hinge, "bodies": ["Loft001"]}]);
        let m = track(meta, 6, 2.0);
        let apply = |mat: &[[f32; 4]; 4], p: DVec3| -> DVec3 {
            let c = |r: usize| {
                f64::from(mat[0][r]) * p.x
                    + f64::from(mat[1][r]) * p.y
                    + f64::from(mat[2][r]) * p.z
                    + f64::from(mat[3][r])
            };
            DVec3::new(c(0), c(1), c(2))
        };
        let (a, b) = (v3(hinge[0]), v3(hinge[1]));
        for (at, scale) in [(1.0, 1.0), (2.5, 1.0), (4.0, 3.0)] {
            let pose = m.pose(at, false);
            let wing = body_matrix(&m, &pose, "Cut", at, scale);
            let elevon = body_matrix(&m, &pose, "Loft001", at, scale);
            for u in [0.0, 0.3, 1.0] {
                let p = a.lerp(b, u);
                let (w, e) = (apply(&wing, p), apply(&elevon, p));
                assert!(w.distance(e) < 1e-2, "at {at}: {w} against {e}");
            }
            // behind the hinge (the trailing edge, +Y): turned about it by
            // the surface's angle, as far from it
            let te = DVec3::new(260.0, 230.0, 15.0);
            let along = (b - a).normalize();
            let foot = a + along * (te - a).dot(along);
            let (f, w, e) = (apply(&wing, foot), apply(&wing, te), apply(&elevon, te));
            assert!(((w - f).length() - (e - f).length()).abs() < 1e-2);
            let turned = (w - f).angle_between(e - f).to_degrees();
            assert!((turned - m.angle(at, 0).abs()).abs() < 1e-3, "{turned}");
        }
    }

    #[test]
    fn heights_read_in_words() {
        assert_eq!(height_words(-1.24), "1.2 m below its starting height");
        assert_eq!(height_words(4.6), "4.6 m above its starting height");
        assert_eq!(height_words(0.01), "at its starting height");
        assert_eq!(height_words(-12.4), "12 m below its starting height");
    }
}
