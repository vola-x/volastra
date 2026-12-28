//! Reference axes and points in the view: the made ones
//! (`Part.axes`, `Part.points` past the origin's) drawn, hovered, selected
//! and picked as the planes are, and hidden on their own (Hide; planes, axes and points
//! hide apart, so P, the planes', leaves them).
//! The part's own X, Y and Z Axis show until hidden and
//! mark the origin, as long on screen at any zoom: they took the place of a
//! triad drawn there that nothing could pick,
//! in a sketch too. Every axis along X, Y or Z is drawn in the navigator's
//! colour for it. GPUI-free.

use crate::app_state::OpenDocument;
use cad_core::document::{RefAxis, RefPoint};
use cad_core::ids::ObjectName;
use cad_render::scene::LineSet;
use cad_theme::{Rgba, Theme};
use glam::DVec3;

/// How far a made axis is drawn each side of where it is placed, mm.
pub const AXIS_HALF_LENGTH: f64 = 40.0;
/// How far the part's own axes are drawn each side of the origin, px: the
/// origin's mark, as long at any zoom.
pub const STANDARD_AXIS_PX: f64 = 70.0;
/// A point's cross, each arm, px.
const POINT_ARM_PX: f64 = 6.0;
/// How strongly the origin's mark shows through the model in a sketch.
const BEHIND: f32 = 0.75;
/// How near the cursor must come to take one, px.
const PICK_PX: f64 = 6.0;

/// Every axis the view may draw: the made ones and the part's own X, Y
/// and Z Axis.
pub fn all_axes(d: &OpenDocument) -> impl Iterator<Item = &RefAxis> {
    d.state.part.iter().flat_map(|p| p.axes.iter())
}

/// Whether `name` is one of the part's own axes, hidden until shown.
pub fn is_standard_axis(d: &OpenDocument, name: &ObjectName) -> bool {
    d.state
        .part
        .as_ref()
        .is_some_and(|p| p.axes.iter().any(|a| a.standard && &a.name == name))
}

/// The part's own origin.
pub fn is_origin(d: &OpenDocument, name: &ObjectName) -> bool {
    d.state
        .part
        .as_ref()
        .and_then(|p| p.origin.as_ref())
        .is_some_and(|o| &o.point == name)
}

pub fn made_points(d: &OpenDocument) -> impl Iterator<Item = &RefPoint> {
    d.state
        .part
        .iter()
        .flat_map(|p| p.points.iter())
        .filter(|a| !a.standard)
}

/// Whether `name` is an axis or a point of the part (any, the origin's
/// too).
pub fn is_axis(d: &OpenDocument, name: &ObjectName) -> bool {
    d.state
        .part
        .as_ref()
        .is_some_and(|p| p.axes.iter().any(|a| &a.name == name))
}

pub fn is_point(d: &OpenDocument, name: &ObjectName) -> bool {
    d.state
        .part
        .as_ref()
        .is_some_and(|p| p.points.iter().any(|a| &a.name == name))
}

/// An axis's line, as the view draws it.
pub fn axis_line(d: &OpenDocument, name: &ObjectName) -> Option<[DVec3; 2]> {
    let a = d
        .state
        .part
        .as_ref()?
        .axes
        .iter()
        .find(|a| &a.name == name)?;
    let (o, dir) = (
        DVec3::from_array(a.origin),
        DVec3::from_array(a.direction).normalize_or_zero(),
    );
    Some([o - dir * AXIS_HALF_LENGTH, o + dir * AXIS_HALF_LENGTH])
}

/// An axis's line as the view draws it, `upp` mm a pixel: the part's own
/// [`STANDARD_AXIS_PX`] each way from the origin, a made one as
/// [`axis_line`].
pub fn drawn_line(d: &OpenDocument, name: &ObjectName, upp: f64) -> Option<[DVec3; 2]> {
    if !is_standard_axis(d, name) {
        return axis_line(d, name);
    }
    let a = d
        .state
        .part
        .as_ref()?
        .axes
        .iter()
        .find(|a| &a.name == name)?;
    let (o, dir) = (
        DVec3::from_array(a.origin),
        DVec3::from_array(a.direction).normalize_or_zero(),
    );
    let half = STANDARD_AXIS_PX * upp;
    Some([o - dir * half, o + dir * half])
}

/// The colour of an axis running along X, Y or Z, either way: the
/// navigator's for that axis; none for any
/// other direction.
pub fn axis_tone(theme: &Theme, dir: DVec3) -> Option<Rgba> {
    let d = dir.normalize_or_zero();
    let along = |a: DVec3| d.dot(a).abs() >= 1.0 - 1e-9;
    if along(DVec3::X) {
        Some(theme.cad.axis_x)
    } else if along(DVec3::Y) {
        Some(theme.cad.axis_y)
    } else if along(DVec3::Z) {
        Some(theme.cad.axis_z)
    } else {
        None
    }
}

/// The two arms of a point's cross, each half of one, facing the view.
pub fn cross(d: &OpenDocument, upp: f64) -> [DVec3; 2] {
    let (right, up, _) = d.camera.basis();
    let arm = POINT_ARM_PX * upp;
    [right + up, right - up].map(|u| u * (arm / u.length().max(1e-9)))
}

/// The colour `name` is lit in, held in a running tool's box, selected or
/// hovered; none when it is not lit.
pub fn lit(d: &OpenDocument, theme: &Theme, name: &ObjectName) -> Option<Rgba> {
    let cad = &theme.cad;
    if let Some(h) = crate::tool_lit::Held::of(d, theme).object(name) {
        Some(h.color.with_alpha(1.0))
    } else if d.selection.objects().any(|o| o == name) {
        Some(cad.edge_selected)
    } else if d.hover.as_ref() == Some(name) {
        Some(cad.edge_preselected)
    } else {
        None
    }
}

/// Drawn: shown (unless hidden on its own, or the Reference Geometry
/// switch is off), or selected or hovered.
pub fn drawn(d: &OpenDocument, name: &ObjectName) -> bool {
    (!d.hidden.contains(name) && d.references && !d.isolated_out(name))
        || d.selection.previews(name)
        || d.hover.as_ref() == Some(name)
}

/// The axes and points, dashed lines and crosses in the theme's datum
/// colour, an axis along X, Y or Z in the navigator's colour for it;
/// selected, or given to the running tool, and hovered as the view shows a
/// picked edge. In a sketch (`sketching`) the part's own axes alone, the
/// origin's mark, and its copies of other parts'.
pub fn draw(d: &OpenDocument, theme: &Theme, upp: f64, sketching: bool) -> Vec<LineSet> {
    let cad = &theme.cad;
    // held in a running tool's box: its box's colour (DON'T DELETE ME:
    // `tool_lit::Held`; a revolve's axis by a made axis
    // lit nothing before)
    let held = crate::tool_lit::Held::of(d, theme);
    let lit = |name: &ObjectName| {
        if let Some(h) = held.object(name) {
            Some(h.color.with_alpha(1.0))
        } else if d.selection.objects().any(|o| o == name) {
            Some(cad.edge_selected)
        } else if d.hover.as_ref() == Some(name) {
            Some(cad.edge_preselected)
        } else {
            None
        }
    };
    // another part's, in the colour of what parts offer
    let theirs =
        |name: &ObjectName| crate::app_state::interface::copy_of(d, name).map(|_| cad.interface);
    let colour = |name: &ObjectName| lit(name).or_else(|| theirs(name)).unwrap_or(cad.datum_axis);
    let mut lines = LineSet::new(1.5);
    for a in all_axes(d).filter(|a| {
        (drawn(d, &a.name) || held.object(&a.name).is_some())
            && (!sketching || a.standard || theirs(&a.name).is_some())
    }) {
        let Some([from, to]) = drawn_line(d, &a.name, upp) else {
            continue;
        };
        // dash and gap, as the view's other dashed lines, in px
        let (on, off) = (8.0 * upp, 4.0 * upp);
        let length = (to - from).length();
        let dir = (to - from) / length.max(1e-9);
        let c = lit(&a.name)
            .or_else(|| theirs(&a.name))
            .or_else(|| axis_tone(theme, dir))
            .unwrap_or(cad.datum_axis);
        let mut s = 0.0;
        while s < length {
            let e = (s + on).min(length);
            lines.push(
                (from + dir * s).as_vec3().to_array(),
                (from + dir * e).as_vec3().to_array(),
                c,
            );
            s += on + off;
        }
    }
    let mut crosses = LineSet::new(2.0);
    crosses.on_top = true;
    let points = made_points(d).filter(|p| drawn(d, &p.name) || held.object(&p.name).is_some());
    for p in points.filter(|p| !sketching || theirs(&p.name).is_some()) {
        let at = DVec3::from_array(p.at);
        let c = colour(&p.name);
        for u in cross(d, upp) {
            crosses.push(
                (at - u).as_vec3().to_array(),
                (at + u).as_vec3().to_array(),
                c,
            );
        }
    }
    // the axis or point a running tool has placed, as selected
    if let Some((at, dir)) = d
        .feature_tool
        .as_ref()
        .and_then(|t| t.op.as_ref())
        .and_then(|o| o.refgeom())
        .and_then(|g| g.placed.map(|p| (g.kind, p)))
        .map(|(kind, (at, dir))| {
            (
                at,
                (kind == crate::feature_ops::OpKind::Axis).then_some(dir),
            )
        })
    {
        match dir {
            Some(dir) => {
                let (from, to) = (at - dir * AXIS_HALF_LENGTH, at + dir * AXIS_HALF_LENGTH);
                lines.push(
                    from.as_vec3().to_array(),
                    to.as_vec3().to_array(),
                    cad.edge_selected,
                );
            }
            None => {
                for u in cross(d, upp) {
                    crosses.push(
                        (at - u).as_vec3().to_array(),
                        (at + u).as_vec3().to_array(),
                        cad.edge_selected,
                    );
                }
            }
        }
    }
    // in a sketch on a solid's face the origin is inside the solid: its mark
    // is seen through it, as the sketch is, or nothing says where to click
    // for it
    let mut through = LineSet::default();
    if sketching {
        through = lines.clone();
        through.behind_model = true;
        for c in &mut through.colors {
            *c = c.with_alpha(c.a * BEHIND);
        }
    }
    [lines, through, crosses]
        .into_iter()
        .filter(|s| !s.segments.is_empty())
        .collect()
}

/// The axis or point under the cursor, nearest first; points before axes,
/// taken from further off (Settings' Point pick distance, as a sketch's
/// point wins over a curve beside it), so the origin is clicked where the
/// part's own axes cross it; only
/// points where `points`, only axes where `axes` (what the active input's
/// set takes). The part's own axes, shown by default, give way to an edge
/// or a vertex of the model there (a box drawn from the origin has edges
/// along them).
/// `drawn_here`: whether a sketch's curve or point is under the pointer,
/// asked only once the origin or a part's own axis is near.
#[allow(clippy::too_many_arguments)]
pub fn at(
    d: &OpenDocument,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
    points: bool,
    axes: bool,
    drawn_here: &dyn Fn() -> bool,
) -> Option<ObjectName> {
    let near = |q: Option<(f64, f64)>| q.map(|(x, y)| ((x - px).powi(2) + (y - py).powi(2)).sqrt());
    // what a body's face in front of it hides is not taken: the face is; one lying on the face, within a hair, is. The
    // face is asked for only once something is near: this runs on every
    // pointer move
    let (o, dir) = d.camera.ray(px, py, w, h);
    let face = std::cell::OnceCell::new();
    let slack = 1e-3 * d.camera.distance.abs().max(1.0);
    let behind = |q: DVec3| {
        face.get_or_init(|| {
            cad_render::raypick::pick_face(&d.scene, &d.camera, px, py, w, h).map(|hit| hit.depth)
        })
        .is_some_and(|f| (q - o).dot(dir) > f + slack)
    };
    let mut best: Option<(f64, ObjectName)> = None;
    // an edge or a vertex of the model under the pointer, or a sketch's curve
    // or point (a line drawn from the origin along an axis), asked for once
    // the origin or a part's own axis is near
    let model_line = std::cell::OnceCell::new();
    let on_model_line = || {
        *model_line.get_or_init(|| {
            cad_render::raypick::pick(&d.scene, &d.camera, px, py, w, h).is_some_and(|hit| {
                matches!(
                    hit.id.kind,
                    cad_render::pick::PickKind::Edge | cad_render::pick::PickKind::Vertex
                )
            }) || drawn_here()
        })
    };
    // the made points and the origin, drawn as a dot of its own (viewport);
    // the origin gives way, as the part's own axes do, to an edge or a
    // vertex of the model under the pointer (a box drawn from it has its
    // corner there), and to a sketch's curve or point
    let every_point = d.state.part.iter().flat_map(|p| p.points.iter());
    let reach = PICK_PX.max(d.sketch_look.point_reach);
    for p in every_point.filter(|p| points && drawn(d, &p.name)) {
        if let Some(dist) = near(d.camera.project(DVec3::from_array(p.at), w, h))
            && dist <= reach
            && !behind(DVec3::from_array(p.at))
            && best.as_ref().is_none_or(|(b, _)| dist < *b)
            && !(p.standard && on_model_line())
        {
            best = Some((dist, p.name.clone()));
        }
    }
    if best.is_some() {
        return best.map(|(_, n)| n);
    }
    let upp = d.camera.units_per_pixel(h);
    for a in all_axes(d).filter(|a| axes && drawn(d, &a.name)) {
        let Some([from, to]) = drawn_line(d, &a.name, upp) else {
            continue;
        };
        let (Some(p), Some(q)) = (d.camera.project(from, w, h), d.camera.project(to, w, h)) else {
            continue;
        };
        let dist = segment_distance((px, py), p, q);
        if dist <= PICK_PX
            && !behind(nearest_to_ray(o, dir, from, to))
            && best.as_ref().is_none_or(|(b, _)| dist < *b)
            && !(a.standard && on_model_line())
        {
            best = Some((dist, a.name.clone()));
        }
    }
    best.map(|(_, n)| n)
}

/// The point of the segment `a`..`b` nearest the ray from `o` along the
/// unit `dir`.
fn nearest_to_ray(o: DVec3, dir: DVec3, a: DVec3, b: DVec3) -> DVec3 {
    let u = b - a;
    let w0 = o - a;
    let (bb, c, dd, e) = (dir.dot(u), u.dot(u), dir.dot(w0), u.dot(w0));
    let denom = c - bb * bb;
    let s = if denom.abs() < 1e-12 || c < 1e-24 {
        0.0
    } else {
        ((e - bb * dd) / denom).clamp(0.0, 1.0)
    };
    a + u * s
}

/// Distance from `c` to the segment `a`..`b`, px.
fn segment_distance(c: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-12 {
        0.0
    } else {
        (((c.0 - a.0) * dx + (c.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let (x, y) = (a.0 + dx * t, a.1 + dy * t);
    ((c.0 - x).powi(2) + (c.1 - y).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_distance_to_a_segment_is_to_its_nearest_point() {
        assert!((segment_distance((5.0, 3.0), (0.0, 0.0), (10.0, 0.0)) - 3.0).abs() < 1e-12);
        assert!((segment_distance((-4.0, 3.0), (0.0, 0.0), (10.0, 0.0)) - 5.0).abs() < 1e-12);
        assert!((segment_distance((1.0, 1.0), (0.0, 0.0), (0.0, 0.0)) - 2f64.sqrt()).abs() < 1e-12);
    }
}
