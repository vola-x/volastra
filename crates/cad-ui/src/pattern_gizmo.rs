//! A component pattern's handle in the view: an arrow from
//! what it copies along its direction, or an arc round its axis, a dot at its
//! end to drag, as a part's Linear and Circular Pattern have. Dragged back
//! past where it starts, a row goes the other way. Where it lies is read from
//! the copies the engine placed, so it is right for whatever gives the
//! direction, an edge deep in a sub-assembly too. GPUI-free.

use crate::app_state::{AppState, OpenDocument};
use crate::assembly_edit::PatternField;
use crate::gizmos::Gizmo;
use cad_core::assembly::{PatternHow, Placement, ROW};
use cad_core::units::Quantity;
use cad_tools::Handle;
use glam::DVec3;

/// A handle being dragged: which value's, where it was when it was taken, the
/// way it then went, and how the pointer read against its dot.
#[derive(Clone, Debug)]
pub struct PatternDrag {
    field: PatternField,
    gizmo: Gizmo,
    flip: bool,
    grab: f64,
    last: f64,
}

/// The way a copy went from its seed, a row's.
fn way(from: &Placement, to: &Placement) -> Option<DVec3> {
    (to.translation() - from.translation()).try_normalize()
}

/// The axis a copy was turned about from its seed, right-handed for a turn
/// of `degrees` (0 to 360), and a point on it.
fn axis(from: &Placement, to: &Placement, degrees: f64) -> Option<(DVec3, DVec3)> {
    let turn = to.rotation() * from.rotation().inverse();
    let (mut a, angle) = turn.to_axis_angle();
    if angle.abs() < 1e-9 {
        return None;
    }
    // the same turn read the short way round: about the opposite axis
    let signed = angle.to_degrees();
    if (signed - degrees).abs() > (360.0 - signed - degrees).abs() {
        a = -a;
    }
    let moved = to.translation() - turn * from.translation();
    let across = moved - a * moved.dot(a);
    let half = degrees.to_radians() / 2.0;
    let point = (across + a.cross(across) * (half.cos() / half.sin())) / 2.0;
    point.is_finite().then_some((a, point))
}

/// The handles of the component pattern open in `d`, once a copy is placed:
/// its direction's or axis's, and Direction 2's.
pub fn of(d: &OpenDocument) -> Vec<Gizmo> {
    [PatternField::Gap, PatternField::GapAcross]
        .into_iter()
        .filter_map(|f| handle(d, f))
        .collect()
}

/// The handle of one of its two spacings.
fn handle(d: &OpenDocument, field: PatternField) -> Option<Gizmo> {
    let t = d.assembly.as_ref()?.pattern.as_ref()?;
    let second = field == PatternField::GapAcross;
    if t.viewing || (second && !t.has_second()) {
        return None;
    }
    let flip = if second { t.flip_across } else { t.flip };
    let label = |v: f64| {
        let q = if t.circular {
            Quantity::Angle
        } else {
            Quantity::Length
        };
        d.units.show(v, q)
    };
    if let Some(drag) = t.drag.as_ref().filter(|x| x.field == field) {
        let at = t.value(field) * if flip == drag.flip { 1.0 } else { -1.0 };
        return Some(Gizmo {
            at,
            label: label(at.abs()).to_string(),
            ..drag.gizmo.clone()
        });
    }
    let made = t.made.as_ref()?;
    let a = d.state.assembly.as_ref()?;
    let seed = a.component(t.seeds.first()?)?;
    // its instances, the seed's among them, by their index
    let mut placed: Vec<(u32, &Placement)> = crate::assembly_state::pattern_copies(d, made)
        .filter_map(|c| Some((c.pattern.as_ref()?, &c.placement)))
        .filter(|(x, _)| x.seed == seed.name)
        .map(|(x, at)| (x.index, at))
        .collect();
    placed.push((0, &seed.placement));
    placed.sort_by_key(|(i, _)| *i);
    let anchor = seed
        .placement
        .point(crate::assembly_state::middle_of(d, &seed.name));
    let at = t.value(field);
    let (handle, axis, pivot) = match t.how() {
        PatternHow::Linear { .. } => {
            // any two that stand apart by this direction alone: the one next
            // to the seed may be skipped
            let line = |i: u32| if second { i % ROW } else { i / ROW };
            let (from, to) = (placed.iter().enumerate()).find_map(|(k, (i, from))| {
                let next = placed[k + 1..].iter().find(|(j, _)| line(*j) == line(*i));
                next.map(|(_, to)| (from, to))
            })?;
            (Handle::Arrow, way(from, to)?, anchor)
        }
        how @ PatternHow::Circular { .. } => {
            let (index, copy) = placed.get(1)?;
            let each = how.each().rem_euclid(360.0);
            let turned = (each * f64::from(*index)).rem_euclid(360.0);
            let (axis, pivot) = axis(&seed.placement, copy, turned)?;
            (Handle::Angle, axis, pivot)
        }
    };
    Some(Gizmo {
        param: t.path(field),
        handle,
        anchor,
        axis,
        pivot,
        at,
        from: 0.0,
        main: !second,
        label: label(at).to_string(),
        round: t.circular,
    })
}

impl AppState {
    /// A press on the handle's dot: its drag begins. A value that follows a
    /// variable is not dragged, its panel saying where it is changed.
    pub(crate) fn pattern_drag_begin(&mut self, x: f64, y: f64, w: f64, h: f64) -> bool {
        let Some(d) = self.active() else {
            return false;
        };
        let near = |g: &Gizmo| {
            let (gx, gy) = d.camera.project(g.tip(), w, h)?;
            let off = (gx - x).hypot(gy - y);
            (off <= crate::app_state::HANDLE_GRAB_PX).then_some(off)
        };
        // the nearest, where both are under the pointer
        let taken = [PatternField::Gap, PatternField::GapAcross]
            .into_iter()
            .filter_map(|f| {
                let g = handle(d, f)?;
                Some((near(&g)?, f, g))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, field, g)) = taken else {
            return false;
        };
        let (o, dir) = d.camera.ray(x, y, w, h);
        let Some(read) = g.measure(o, dir, g.at) else {
            return false;
        };
        let Some(t) = self.pattern_tool_mut() else {
            return false;
        };
        if t.expression(field).is_some() {
            t.refused = Some(field);
            return true;
        }
        t.entry = None;
        t.drag = Some(PatternDrag {
            field,
            grab: read - g.at,
            last: read,
            flip: match field {
                PatternField::GapAcross => t.flip_across,
                _ => t.flip,
            },
            gizmo: g,
        });
        true
    }

    /// The pointer moved with the handle held; `free` rounds nothing. Whether
    /// one is held.
    pub(crate) fn pattern_drag_to(&mut self, x: f64, y: f64, w: f64, h: f64, free: bool) -> bool {
        let Some(d) = self.active() else {
            return false;
        };
        let (doc, upp) = (d.id, d.camera.units_per_pixel(h));
        let (o, dir) = d.camera.ray(x, y, w, h);
        let Some(t) = self.pattern_tool_mut() else {
            return false;
        };
        let circular = t.circular;
        let Some(drag) = t.drag.as_mut() else {
            return false;
        };
        let Some(read) = drag.gizmo.measure(o, dir, drag.last) else {
            return true;
        };
        drag.last = read;
        let step = match (free, circular) {
            (true, _) => 0.0,
            (false, true) => 1.0,
            (false, false) => cad_render::gizmo::length_step(upp),
        };
        let raw = read - drag.grab;
        let round = |v: f64| {
            if step > 0.0 {
                (v / step).round() * step
            } else {
                v
            }
        };
        let most = if circular { 360.0 } else { f64::INFINITY };
        let value = round(raw.abs()).min(most);
        let flip = drag.flip != (raw < 0.0);
        let field = drag.field;
        let across = field == PatternField::GapAcross;
        let flipped = if across { t.flip_across } else { t.flip };
        // on what it copies, there is no pattern to make
        if value <= 1e-9 || ((t.value(field) - value).abs() < 1e-12 && flipped == flip) {
            return true;
        }
        if across {
            t.spacing_across = value;
            t.spaced_across = true;
            t.flip_across = flip;
        } else if circular {
            t.angle = value;
            t.flip = flip;
        } else {
            t.spacing = value;
            t.spaced = true;
            t.flip = flip;
        }
        t.error = None;
        self.pattern_build(doc);
        true
    }

    /// The handle let go. Whether one was held.
    pub(crate) fn pattern_drag_end(&mut self) -> bool {
        self.pattern_tool_mut()
            .is_some_and(|t| t.drag.take().is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_axis_of_a_ring_is_read_from_where_a_copy_went() {
        let seed = Placement::translated(DVec3::new(30.0, 0.0, 5.0));
        let centre = DVec3::new(10.0, 20.0, 0.0);
        for (dir, degrees) in [
            (DVec3::Z, 60.0),
            (-DVec3::Z, 60.0),
            (DVec3::Z, 180.0),
            (DVec3::Z, 300.0),
            (DVec3::new(1.0, 2.0, 2.0) / 3.0, 90.0),
        ] {
            let how = PatternHow::Circular {
                angle: degrees,
                count: 2,
                equal: false,
            };
            let way = cad_core::assembly::PatternWay {
                origin: centre,
                direction: dir,
                ..Default::default()
            };
            let copy = how.step(&way, 1).then(&seed);
            let (a, p) = axis(&seed, &copy, degrees).expect("an axis");
            if (degrees - 180.0_f64).abs() > 1e-9 {
                assert!(a.distance(dir) < 1e-6, "{a} for {dir} at {degrees}");
            }
            assert!((p - centre).cross(dir).length() < 1e-6, "{p} at {degrees}");
        }
    }
}
