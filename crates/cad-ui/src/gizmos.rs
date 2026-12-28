//! The shared gizmos: one set of handles every tool on its contract
//! invokes, none its own. Each invocation is a param of the contract
//! with a `Handle`: which gizmo, the param it drives, and where it sits
//! (`Place`: on an input's pick, along its normal, or where the preview
//! says; `against` another param's, the other way). The kinds:
//! - **Arrow**: a dot on an arrow, dragged along it (an extrude's
//!   distance);
//! - **Radius**: a dot on a circle round a centre, dragged out from it,
//!   and through the centre to go the other way (a fillet's radius, a
//!   chamfer's size on the other side);
//! - **Angle**: a dot on an arc round an axis, dragged round it, counted
//!   on past half a turn (a revolve's angle, a draft's, a plane's);
//! - **Count**: a dot on the copy a count moves, round an axis (or along
//!   a line), the count what fits where it is dragged (a circular
//!   pattern's instances): no line of its own, its dot and its chip;
//! - **Tension**: a dot on an arrow leaving an end of a surface, dragged
//!   along it, as long as the tension makes the surface run on
//!   (the sketch's Bridge's, on a surface);
//! - **Transform**: `cad-render`'s `gizmo` (arrows, plane squares
//!   and rings moving and turning what the tool moves, Move/Copy's
//!   values), which `gizmo_use` draws and drags: a param of the contract
//!   with it invokes it (`transforms`), `tool_bind::transform_of` places
//!   it.
//!
//! One drawing and one drag's maths for each kind, here: where its dot
//! is ([`Gizmo::tip`]), what a ray at the pointer reads
//! ([`Gizmo::measure`]), what a drag rounds to ([`Gizmo::step`]) and its
//! lines ([`Gizmo::lines`]). Where each sits is `tool_bind`'s
//! (`frame_of`, `reach_of`, `arc_from`); what a dragged value does to the
//! tool (a mid plane's half, an end made Blind where its dot goes, a
//! fillet made a chamfer) is the tool's (`FeatureTool::drag_to`,
//! `tool_bind::dragged`). GPUI-free.

use crate::feature_edit::FeatureTool;
use cad_render::LineSet;
use cad_theme::Rgba;
use cad_tools::{Handle, Place};
use glam::DVec3;

/// One gizmo, as it is now.
#[derive(Clone, Debug, PartialEq)]
pub struct Gizmo {
    /// The param it drives.
    pub param: &'static str,
    pub handle: Handle,
    /// An arrow's start, a radius's centre; the point an angle's dot
    /// turns from (its 0°).
    pub anchor: DVec3,
    /// The way an arrow or a radius runs, unit; the axis an angle turns
    /// about, unit, right-handed.
    pub axis: DVec3,
    /// An angle's: a point on the axis it turns about.
    pub pivot: DVec3,
    /// Where its dot is: mm along its way (arrow, radius), degrees round
    /// (angle).
    pub at: f64,
    /// An angle's: where its arc starts, degrees (0, or back from the
    /// profile for a mid plane or two directions).
    pub from: f64,
    /// The tool's main value's: its chip is typed into, and its drag is
    /// the tool's own value's.
    pub main: bool,
    /// What its chip says (another than the main one's).
    pub label: String,
    /// A count's: it moves round its axis (its frame `round`), else along.
    pub round: bool,
}

/// Where a gizmo sits (`tool_bind::frame_of`): an arrow's or a radius's
/// start and the way it runs; an angle's 0° point, the axis it turns
/// about and a point on that axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub anchor: DVec3,
    pub axis: DVec3,
    pub pivot: DVec3,
    /// Round an axis, not along one.
    pub round: bool,
}

impl Frame {
    /// An arrow's or a radius's: from `anchor` along `axis`.
    pub fn along(anchor: DVec3, axis: DVec3) -> Self {
        Self {
            anchor,
            axis,
            pivot: anchor,
            round: false,
        }
    }

    /// An angle's: `start` turned about the line through `pivot` along
    /// `axis`.
    pub fn round(pivot: DVec3, axis: DVec3, start: DVec3) -> Self {
        Self {
            anchor: start,
            axis,
            pivot,
            round: true,
        }
    }
}

/// `p` turned `degrees` (right-handed) about the line through `pivot`
/// along `axis`.
pub fn turn(p: DVec3, pivot: DVec3, axis: DVec3, degrees: f64) -> DVec3 {
    let q = glam::DQuat::from_axis_angle(axis.normalize_or_zero(), degrees.to_radians());
    pivot + q * (p - pivot)
}

impl Gizmo {
    /// Where its dot is.
    pub fn tip(&self) -> DVec3 {
        match self.handle {
            Handle::Angle => turn(self.anchor, self.pivot, self.axis, self.at),
            Handle::Count if self.round => turn(self.anchor, self.pivot, self.axis, self.at),
            _ => self.anchor + self.axis * self.at,
        }
    }

    /// What the ray `origin + t dir` at the pointer reads: the distance
    /// along an arrow's or a radius's way to the point nearest it; the
    /// angle round an angle's axis, of the many a point has the one
    /// nearest `near` (so a drag goes on past half a turn). `None` for a
    /// ray along the way.
    pub fn measure(&self, origin: DVec3, dir: DVec3, near: f64) -> Option<f64> {
        match self.handle {
            Handle::Angle | Handle::Count if self.handle == Handle::Angle || self.round => {
                let raw = self.angle_at(origin, dir)?;
                Some(raw + 360.0 * ((near - raw) / 360.0).round())
            }
            _ => cad_render::manipulator::axis_param(origin, dir, self.anchor, self.axis),
        }
    }

    /// An angle's: the angle (-180° to 180°) the ray points at round its
    /// axis, from its 0° point, in the plane square to the axis through
    /// that point (seen edge-on, the point of the ray nearest it).
    fn angle_at(&self, origin: DVec3, dir: DVec3) -> Option<f64> {
        let axis = self.axis.normalize_or_zero();
        let denom = dir.dot(axis);
        let hit = if denom.abs() > 1e-9 {
            origin + dir * ((self.anchor - origin).dot(axis) / denom)
        } else {
            origin + dir * (self.anchor - origin).dot(dir) / dir.length_squared()
        };
        let centre = self.pivot + axis * (self.anchor - self.pivot).dot(axis);
        let (a, b) = (self.anchor - centre, hit - centre);
        let b = b - axis * b.dot(axis);
        if a.length() < 1e-9 || b.length() < 1e-9 {
            return None;
        }
        Some(a.cross(b).dot(axis).atan2(a.dot(b)).to_degrees())
    }

    /// What a drag rounds to: `step` (mm, for the zoom; 0 for none) along
    /// an arrow or a radius; whole degrees round an angle, unless `step`
    /// is 0.
    pub fn step(&self, step: f64) -> f64 {
        match self.handle {
            Handle::Angle if step > 0.0 => 1.0,
            Handle::Angle => 0.0,
            // what fits where it is is whole already (the tool's)
            Handle::Count => 0.0,
            _ => step,
        }
    }

    /// Its lines in the scene, `upp` mm a pixel: an arrow from where it
    /// starts to its dot; a radius's spoke to its dot and its circle
    /// through it, in the plane holding the spoke that faces the camera
    /// (`view`) most; an angle's arc from where it starts to its dot, a
    /// head the way it turns.
    pub fn lines(&self, upp: f64, view: DVec3, color: Rgba) -> LineSet {
        use cad_render::manipulator::{arrow, turn as arc};
        let head = 10.0 * upp;
        match self.handle {
            Handle::Angle => arc(&self.arc(), head, view, color, 2.0),
            // its dot on its copy, no line
            Handle::Count => LineSet::new(2.0),
            Handle::Radius => {
                let mut out = LineSet::new(2.0);
                out.on_top = true;
                let f = |p: DVec3| p.as_vec3().to_array();
                let (c, tip) = (self.anchor, self.tip());
                if self.at.abs() > 1e-12 {
                    out.push(f(c), f(tip), color);
                }
                let side = {
                    let s = view.cross(self.axis);
                    if s.length_squared() < 1e-12 {
                        self.axis.any_orthonormal_vector()
                    } else {
                        s.normalize()
                    }
                };
                let (r, n) = (self.at.abs(), 64);
                let p = |i: usize| {
                    let a = std::f64::consts::TAU * i as f64 / n as f64;
                    c + (self.axis * a.cos() + side * a.sin()) * r
                };
                let faint = color.with_alpha(color.a * 0.6);
                for i in 0..n {
                    out.push(f(p(i)), f(p(i + 1)), faint);
                }
                out
            }
            _ => arrow(self.anchor, self.axis, self.at, head, view, color, 2.0),
        }
    }

    /// An angle's arc, from where it starts to its dot: a point every 4°,
    /// a few at least so a small one reads as an arc.
    pub fn arc(&self) -> Vec<DVec3> {
        let (from, to) = (self.from, self.at);
        let steps = ((to - from).abs() / 4.0).ceil().clamp(4.0, 180.0) as usize;
        (0..=steps)
            .map(|i| {
                let a = from + (to - from) * i as f64 / steps as f64;
                turn(self.anchor, self.pivot, self.axis, a)
            })
            .collect()
    }
}

/// A gizmo being dragged: which param, the offset between what the
/// pointer read and where its dot was when it began, and what it read
/// last (an angle's, to go on past half a turn).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoDrag {
    pub param: &'static str,
    pub grab: f64,
    pub last: f64,
    /// The main value's: the tool's own drag (`FeatureTool::drag_to`).
    pub main: bool,
}

/// The tool's gizmos now: one for each param that exists under its
/// options and has a handle, placed as the contract says. None while it
/// waits for its input, and none for a tool not on its contract.
pub fn of(t: &FeatureTool) -> Vec<Gizmo> {
    let Some(on) = &t.contract else {
        return vec![];
    };
    // nothing to drag on one only looked at
    if t.waiting() || t.viewing {
        return vec![];
    }
    let o = crate::tool_bind::options_of(t);
    let mut out = vec![];
    for p in on.tool.params_now(&o) {
        let Some(handle) = p.handle else { continue };
        // the transform gizmo is `gizmo_use`'s (`transforms`)
        if handle == Handle::Transform {
            continue;
        }
        let Some(at) = crate::tool_bind::reach_of(t, p.id) else {
            continue;
        };
        // on the pick its place names (an extrude's profile, a fillet's
        // first edge, a revolve's profile round its axis): where the tool
        // has it; else where the preview put it
        let frame = match p.place {
            Place::Pick(_) | Place::Preview => crate::tool_bind::frame_of(t, p.id),
        };
        let Some(frame) = frame else { continue };
        let axis = match p.against {
            // the other way from that param's: its sign the way it goes
            Some(other) => frame.axis * -crate::tool_bind::sign_of(t, other),
            None => frame.axis,
        };
        out.push(Gizmo {
            param: p.id,
            handle,
            anchor: frame.anchor,
            axis,
            pivot: frame.pivot,
            at,
            from: crate::tool_bind::arc_from(t, p.id),
            main: p.main,
            label: crate::tool_bind::label_of(t, p.id),
            round: frame.round,
        });
    }
    out
}

/// Whether the tool's values are moved and turned by the transform gizmo
/// now: a param of its contract with `Handle::Transform` exists under its
/// options (Move/Copy's ΔX, ΔY, ΔZ, its distance, its angle; not Point to
/// point's, which has none). `gizmo_use` draws it and drags it.
pub fn transforms(t: &FeatureTool) -> bool {
    let Some(on) = &t.contract else {
        return false;
    };
    let o = crate::tool_bind::options_of(t);
    on.tool
        .params_now(&o)
        .any(|p| p.handle == Some(Handle::Transform))
}

/// A press on gizmo `param`'s dot, the pointer's ray there: its drag
/// begins. The main one's is the tool's value's drag.
pub fn begin(t: &mut FeatureTool, param: &'static str, origin: DVec3, dir: DVec3) -> bool {
    let Some(g) = of(t).into_iter().find(|g| g.param == param) else {
        return false;
    };
    let Some(along) = g.measure(origin, dir, g.at) else {
        return false;
    };
    // a count's value is what fits where its dot goes: the tool's
    // (`tool_bind::dragged`), not a drag of the value itself
    let main = g.main && g.handle != Handle::Count;
    t.gizmo_drag = Some(GizmoDrag {
        param,
        grab: along - g.at,
        last: along,
        main,
    });
    if main {
        t.drag_begin(along);
    } else {
        t.entry = None;
        crate::tool_bind::unbind(t, param);
    }
    true
}

/// The pointer's ray moved, `step` rounding a length (0 for none).
pub fn drag_to(t: &mut FeatureTool, origin: DVec3, dir: DVec3, step: f64) {
    let Some(drag) = t.gizmo_drag else {
        return;
    };
    let Some(g) = of(t).into_iter().find(|g| g.param == drag.param) else {
        return;
    };
    let Some(along) = g.measure(origin, dir, drag.last) else {
        return;
    };
    if let Some(d) = t.gizmo_drag.as_mut() {
        d.last = along;
    }
    let step = match g.handle {
        Handle::Tension => tension_step(step, crate::tool_bind::pull_reach(t, drag.param)),
        _ => g.step(step),
    };
    if drag.main {
        t.drag_to(along, step);
        return;
    }
    let v = along - drag.grab;
    let v = if step > 0.0 {
        (v / step).round() * step
    } else {
        v
    };
    crate::tool_bind::dragged(t, drag.param, v);
}

/// What a tension's drag rounds to, in mm along its arrow, `reach` long at a
/// tension of 1: hundredths, twentieths or tenths, the finest a few pixels
/// apart at this zoom, as `step` (mm, for the zoom; 0 for none) says it.
fn tension_step(step: f64, reach: f64) -> f64 {
    if step <= 0.0 {
        return 0.0;
    }
    let of = [0.01, 0.05]
        .into_iter()
        .find(|x| x * reach >= step / 6.0)
        .unwrap_or(0.1);
    of * reach
}

/// The drag ended.
pub fn end(t: &mut FeatureTool) {
    t.gizmo_drag = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gizmo(handle: Handle, anchor: DVec3, axis: DVec3, pivot: DVec3, at: f64) -> Gizmo {
        Gizmo {
            param: "value",
            handle,
            anchor,
            axis,
            pivot,
            at,
            from: 0.0,
            main: true,
            label: String::new(),
            round: handle == Handle::Angle,
        }
    }

    /// An arrow's dot is where its way and reach put it, and a ray
    /// through a point along it reads that point's distance back.
    #[test]
    fn an_arrow_reads_back_where_the_ray_points() {
        let a = DVec3::new(1.0, 2.0, 0.0);
        let g = gizmo(Handle::Arrow, a, DVec3::Z, a, 10.0);
        assert_eq!(g.tip(), DVec3::new(1.0, 2.0, 10.0));
        let along = g
            .measure(DVec3::new(50.0, 2.0, 7.0), DVec3::NEG_X, g.at)
            .expect("the ray crosses the arrow's line");
        assert!((along - 7.0).abs() < 1e-9, "{along}");
        assert_eq!(g.step(0.5), 0.5);
    }

    /// A radius reads its distance out from its centre along its way,
    /// signed: through the centre and out the other side is less than
    /// none (a fillet dragged in, a chamfer); its circle passes through
    /// its dot.
    #[test]
    fn a_radius_reads_out_from_its_centre_and_through_it() {
        let c = DVec3::new(0.0, 0.0, 5.0);
        let g = gizmo(Handle::Radius, c, DVec3::X, c, 3.0);
        assert_eq!(g.tip(), DVec3::new(3.0, 0.0, 5.0));
        let read = |x: f64| {
            g.measure(DVec3::new(x, -40.0, 5.0), DVec3::Y, g.at)
                .unwrap()
        };
        assert!((read(4.5) - 4.5).abs() < 1e-9);
        assert!((read(-2.0) + 2.0).abs() < 1e-9, "the other side");
        let lines = g.lines(0.1, DVec3::NEG_Z, Rgba::new(1.0, 0.5, 0.0, 1.0));
        let off = |p: [f32; 3]| (DVec3::from_array(p.map(f64::from)) - c).length();
        assert!(
            lines
                .segments
                .iter()
                .skip(1)
                .all(|s| (off(s[0]) - 3.0).abs() < 1e-4),
            "the circle through the dot"
        );
    }

    /// An angle's dot is its start turned round the axis by its value; a
    /// ray at a point turned further reads that angle, counted on past
    /// half a turn from the angle read last; a drag rounds to whole
    /// degrees, or nothing.
    #[test]
    fn an_angle_turns_round_its_axis_and_goes_on_past_half_a_turn() {
        // round z through the origin, from (10, 0, 0)
        let g = gizmo(
            Handle::Angle,
            DVec3::new(10.0, 0.0, 0.0),
            DVec3::Z,
            DVec3::ZERO,
            90.0,
        );
        assert!((g.tip() - DVec3::new(0.0, 10.0, 0.0)).length() < 1e-9);
        // looking down z at (0, -10): -90°, or 270° near 200°
        let down = |x: f64, y: f64, near: f64| {
            g.measure(DVec3::new(x, y, 50.0), DVec3::NEG_Z, near)
                .unwrap()
        };
        assert!((down(0.0, -10.0, 0.0) + 90.0).abs() < 1e-9);
        assert!((down(0.0, -10.0, 200.0) - 270.0).abs() < 1e-9);
        assert!((down(-10.0, 0.0, 170.0) - 180.0).abs() < 1e-9);
        assert_eq!(g.step(0.5), 1.0);
        assert_eq!(g.step(0.0), 0.0);
        // its arc runs from where it starts to its dot
        let arc = g.arc();
        assert!((arc[0] - g.anchor).length() < 1e-9);
        assert!((arc[arc.len() - 1] - g.tip()).length() < 1e-9);
    }
}
