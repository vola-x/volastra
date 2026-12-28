//! A component's planes, axes and origin, and the assembly's own, in the
//! view: drawn while they matter (a row pointed at in the
//! tree, picked, or taken by the Mate tool), or every one while Planes is
//! on (P, View Planes), and picked there as their tree rows
//! pick them. Each is placed with its owner (`Datum::entity` in the
//! component's frame), sized to its part. GPUI-free.

use crate::app_state::OpenDocument;
use crate::assembly_edit::AssemblyView;
use cad_core::assembly::{Assembly, Datum, MateRef};
use cad_render::overlays::{quad_fill, quad_outline};
use cad_render::scene::{FillSet, LineSet};
use cad_theme::Theme;
use glam::DVec3;

/// How near the pointer must come to an axis or the origin to take it, px.
const PICK_PX: f64 = 7.0;
/// The origin's cross, each arm, px.
const POINT_ARM_PX: f64 = 7.0;
/// The smallest a plane's square is drawn, half its side, mm.
const MIN_HALF: f64 = 10.0;

/// How a datum is lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lit {
    /// Planes on: drawn, faint.
    Shown,
    /// Its row pointed at.
    Hovered,
    /// Picked, or taken by the Mate tool.
    Picked,
}

/// A datum where the view draws it.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Plane([DVec3; 4]),
    Line([DVec3; 2]),
    Point(DVec3),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub r: MateRef,
    pub lit: Lit,
    pub shape: Shape,
}

/// The box `owner`'s datums are sized to, in its own frame: its part's
/// (a part's planes are sized to it), the assembly's everything
/// shown; the origin's surroundings when there is nothing yet.
fn extent(
    d: &OpenDocument,
    a: &Assembly,
    v: &AssemblyView,
    owner: &cad_core::ids::ObjectName,
) -> [DVec3; 2] {
    let found = if owner == &a.name {
        d.scene
            .bounds()
            .map(|[lo, hi]| [lo.map(f64::from), hi.map(f64::from)])
    } else {
        a.component(owner)
            .and_then(|c| v.meshes.get(&crate::assembly_edit::mesh_key(c)))
            .map(|m| m.result.bbox)
    };
    let [lo, hi] = found.unwrap_or([[-25.0; 3], [25.0; 3]]);
    // the origin always inside: its planes and axes go through it
    [
        DVec3::from_array(lo).min(DVec3::ZERO),
        DVec3::from_array(hi).max(DVec3::ZERO),
    ]
}

/// From the least to the most of the box's corners along `dir`, a tenth
/// more each way (at least `MIN_HALF` in all).
fn span(bbox: &[DVec3; 2], dir: DVec3) -> (f64, f64) {
    let along: Vec<f64> = (0..8)
        .map(|k| {
            DVec3::new(
                if k & 1 == 0 { bbox[0].x } else { bbox[1].x },
                if k & 2 == 0 { bbox[0].y } else { bbox[1].y },
                if k & 4 == 0 { bbox[0].z } else { bbox[1].z },
            )
            .dot(dir)
        })
        .collect();
    let lo = along.iter().copied().fold(f64::MAX, f64::min);
    let hi = along.iter().copied().fold(f64::MIN, f64::max);
    let margin = ((hi - lo) * 0.1).max(MIN_HALF - (hi - lo) / 2.0).max(2.0);
    (lo - margin, hi + margin)
}

/// Where `r`'s datum is drawn, in the assembly: a plane over its owner's
/// box, an axis across it, the origin.
pub fn shape_of(d: &OpenDocument, r: &MateRef) -> Option<Shape> {
    let a = d.state.assembly.as_ref()?;
    let v = d.assembly.as_ref()?;
    let datum = r.datum?;
    let at = a.placement_of(&r.component)?;
    let bbox = extent(d, a, v, &r.component);
    Some(match datum.plane() {
        Some(p) => {
            let [_, x, y, _] = p.frame().map(DVec3::from_array);
            let ((u0, u1), (v0, v1)) = (span(&bbox, x), span(&bbox, y));
            let corner = |u: f64, w: f64| at.point(x * u + y * w);
            Shape::Plane([
                corner(u0, v0),
                corner(u1, v0),
                corner(u1, v1),
                corner(u0, v1),
            ])
        }
        None if datum == Datum::Origin => Shape::Point(at.point(DVec3::ZERO)),
        None => {
            let dir = datum.entity().direction().unwrap_or(DVec3::X);
            let (t0, t1) = span(&bbox, dir);
            Shape::Line([at.point(dir * t0), at.point(dir * t1)])
        }
    })
}

/// The datums the view draws now, each once, lit by what it is to the
/// moment: the assembly's own axes, the Mate tool's picks and the datums
/// picked, the row pointed at, and with Planes on every plane of every
/// component shown and of the assembly (components' axes and origins only
/// when they matter: drawn all at once they would hide the parts).
/// `upp`: the camera's mm a pixel, which the assembly's own axes, always
/// shown, are drawn as long on screen by, as a part's own are.
pub fn placed(d: &OpenDocument, upp: f64) -> Vec<Placed> {
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
        return vec![];
    };
    let mut want: Vec<(MateRef, Lit)> = Vec::new();
    let mut take = |r: &MateRef, lit: Lit| {
        if r.datum.is_none() {
            return;
        }
        match want.iter_mut().find(|(o, _)| o == r) {
            Some((_, l)) => *l = (*l).max(lit),
            None => want.push((r.clone(), lit)),
        }
    };
    // (the Reference Geometry switch off: none but what the moment needs)
    if v.show_datums && d.references {
        let owners = std::iter::once(&a.name).chain(
            a.components
                .iter()
                .filter(|c| v.shows(a, &c.name))
                .map(|c| &c.name),
        );
        for owner in owners {
            for datum in [Datum::FrontPlane, Datum::TopPlane, Datum::RightPlane] {
                take(&MateRef::datum(owner.as_str(), datum), Lit::Shown);
            }
        }
    }
    // the assembly's own axes always, the origin's mark: no triad is drawn
    // there; not while its origin is hidden
    for datum in [Datum::XAxis, Datum::YAxis, Datum::ZAxis] {
        if !v.origin_hidden && d.references {
            take(&MateRef::datum(a.name.as_str(), datum), Lit::Shown);
        }
    }
    if let Some(r) = &v.hover_datum {
        take(r, Lit::Hovered);
    }
    for r in &v.datum_picks {
        take(r, Lit::Picked);
    }
    // the Mate tool's picks and a component pattern's direction, the one
    // whose row the pointer is on as a hover
    let pointed = crate::viewport_scene::pointed_pick(d);
    let mated = v.mate.iter().flat_map(|t| &t.picks);
    let along = (v.pattern.iter()).flat_map(|t| t.along.iter().chain(t.second_picked()));
    for r in mated.chain(along) {
        take(
            r,
            if pointed == Some(r) {
                Lit::Hovered
            } else {
                Lit::Picked
            },
        );
    }
    // a mate picked, or its row pointed at: the planes, axes and origins it
    // holds together, as its faces and edges light
    for (m, lit) in mates_lit(d, a) {
        take(&m.first, lit);
        take(&m.second, lit);
    }
    want.into_iter()
        .filter_map(|(r, lit)| {
            let shape = match r.datum {
                // shown only, the origin's mark: as long on screen at any
                // zoom
                Some(datum @ (Datum::XAxis | Datum::YAxis | Datum::ZAxis))
                    if lit == Lit::Shown && r.component == a.name =>
                {
                    let at = a.placement_of(&r.component)?;
                    let dir = datum.entity().direction().unwrap_or(DVec3::X);
                    let half = crate::refgeom_view::STANDARD_AXIS_PX * upp;
                    Shape::Line([at.point(-dir * half), at.point(dir * half)])
                }
                _ => shape_of(d, &r)?,
            };
            Some(Placed { r, lit, shape })
        })
        .collect()
}

/// The mates the moment is about, and how each lights: those picked, and the
/// one whose row the pointer is on.
fn mates_lit<'a>(
    d: &'a OpenDocument,
    a: &'a Assembly,
) -> impl Iterator<Item = (&'a cad_core::assembly::Mate, Lit)> {
    d.selection
        .items
        .iter()
        .filter(|i| i.element.is_none())
        // (the mate edited gives way to its tool's own picks while one of
        // their rows is pointed at)
        .filter(|_| crate::viewport_scene::pointed_pick(d).is_none())
        .filter_map(|i| Some((a.mate(&i.object)?, Lit::Picked)))
        .chain(
            d.hover
                .iter()
                .filter_map(|h| Some((a.mate(h)?, Lit::Hovered))),
        )
}

/// The axis of each round face the mates lit are held by, across the face and
/// a little past it (a Concentric's two are one line): what the mate is on,
/// where the face is only where it was picked. A Tangent is on the face
/// itself.
fn mate_axes(d: &OpenDocument) -> Vec<([DVec3; 2], Lit)> {
    use cad_core::assembly::{Entity, MateKind};
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
        return vec![];
    };
    let edited = v.mate.iter().flat_map(|t| t.picks.iter()).map(|r| {
        let on = crate::viewport_scene::pointed_pick(d) == Some(r);
        (r, if on { Lit::Hovered } else { Lit::Picked })
    });
    mates_lit(d, a)
        .filter(|(m, _)| m.kind != MateKind::Tangent)
        .flat_map(|(m, lit)| [(&m.first, lit), (&m.second, lit)])
        .chain(edited)
        .filter_map(|(r, lit)| {
            let Some(Some(
                Entity::Cylinder { origin, axis, .. } | Entity::Turned { origin, axis, .. },
            )) = v.entity_of(r)
            else {
                return None;
            };
            let at = a.placement_of(&r.component)?;
            let c = a.component(&r.component)?;
            // on something moving inside a flexible sub-assembly: from its
            // frame to the component's
            let inside = c.sub.as_deref().filter(|_| !v.within(r).is_empty());
            let by = inside.and_then(|s| cad_core::assembly::place_in(s, v.within(r)));
            let by = by.unwrap_or_default();
            let (origin, axis) = (by.point(origin), by.vector(axis));
            let mesh = v.meshes.get(&crate::assembly_edit::mesh_key(c))?;
            let face = crate::tool_lit::geometry(
                mesh,
                &crate::tool_lit::Picked {
                    refs: vec![cad_protocol::methods::feature::ElementRef {
                        object: r.component.clone(),
                        element: r.element.clone(),
                    }],
                    ..Default::default()
                },
            );
            let axis = axis.normalize_or_zero();
            let (lo, hi) = face
                .triangles
                .iter()
                .flatten()
                .map(|p| (DVec3::from_array(p.map(f64::from)) - origin).dot(axis))
                .fold((f64::MAX, f64::MIN), |(lo, hi), t| (lo.min(t), hi.max(t)));
            if lo > hi {
                return None;
            }
            let past = ((hi - lo) * 0.25).max(1.0);
            Some((
                [
                    at.point(origin + axis * (lo - past)),
                    at.point(origin + axis * (hi + past)),
                ],
                lit,
            ))
        })
        .collect()
}

/// What the view draws for them: planes as squares (the part's datum
/// colours, lit as a picked face), axes as dashed lines, the origin as a
/// cross; `upp` the camera's mm a pixel.
pub fn draw(d: &OpenDocument, theme: &Theme, upp: f64) -> (Vec<FillSet>, Vec<LineSet>) {
    let cad = &theme.cad;
    let mut fills = Vec::new();
    let mut lines = Vec::new();
    let mut thin = LineSet::new(1.6);
    thin.on_top = true;
    let (right, up, _) = d.camera.basis();
    let axes = mate_axes(d).into_iter().map(|(ends, lit)| Placed {
        // (drawn only: its face is what a click takes)
        r: MateRef::new("", ""),
        lit,
        shape: Shape::Line(ends),
    });
    for p in placed(d, upp).into_iter().chain(axes) {
        let edge = match p.lit {
            Lit::Picked => cad.edge_selected,
            Lit::Hovered => cad.edge_preselected,
            Lit::Shown => cad.datum_plane_edge,
        };
        match &p.shape {
            Shape::Plane(quad) => {
                let (fill, width) = match p.lit {
                    Lit::Picked => (
                        cad.face_selected.with_alpha(cad.face_selected.a * 0.45),
                        2.0,
                    ),
                    Lit::Hovered => (cad.face_preselected, 1.6),
                    Lit::Shown => (cad.datum_plane, 1.0),
                };
                fills.push(quad_fill(quad, fill));
                let mut outline = quad_outline(quad, edge, width, None);
                // picked or pointed at, it is found inside the parts too,
                // faint there; every one shown is not
                if p.lit != Lit::Shown {
                    outline.on_top = true;
                    let mut through = quad_fill(quad, fill.with_alpha(fill.a * 0.35));
                    through.on_top = true;
                    fills.push(through);
                }
                lines.push(outline);
            }
            Shape::Line([from, to]) => {
                let (on, off) = (8.0 * upp, 4.0 * upp);
                let length = (*to - *from).length();
                let dir = (*to - *from) / length.max(1e-9);
                // along X, Y or Z: the navigator's colour for it
                let colour = if p.lit == Lit::Shown {
                    crate::refgeom_view::axis_tone(theme, dir).unwrap_or(cad.datum_axis)
                } else {
                    edge
                };
                let mut s = 0.0;
                while s < length {
                    let e = (s + on).min(length);
                    thin.push(
                        (*from + dir * s).as_vec3().to_array(),
                        (*from + dir * e).as_vec3().to_array(),
                        colour,
                    );
                    s += on + off;
                }
            }
            Shape::Point(at) => {
                let arm = POINT_ARM_PX * upp;
                for u in [right + up, right - up] {
                    let k = arm / u.length().max(1e-9);
                    thin.push(
                        (*at - u * k).as_vec3().to_array(),
                        (*at + u * k).as_vec3().to_array(),
                        edge,
                    );
                }
            }
        }
    }
    if !thin.segments.is_empty() {
        lines.push(thin);
    }
    (fills, lines)
}

fn segment_distance(c: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-12 {
        0.0
    } else {
        (((c.0 - a.0) * dx + (c.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    ((c.0 - a.0 - t * dx).powi(2) + (c.1 - a.1 - t * dy).powi(2)).sqrt()
}

/// The datum drawn under the pointer, if any: an origin or an axis
/// within a few pixels first (thin, they are taken before what is behind
/// them), else the nearest plane the ray meets in front of `face_depth`
/// (the face under the pointer, if one is).
pub fn at(
    d: &OpenDocument,
    px: f64,
    py: f64,
    w: f64,
    h: f64,
    face_depth: Option<f64>,
) -> Option<MateRef> {
    let shown = placed(d, d.camera.units_per_pixel(h));
    let near = |p: DVec3| {
        d.camera
            .project(p, w, h)
            .map(|(x, y)| ((x - px).powi(2) + (y - py).powi(2)).sqrt())
    };
    // the assembly's own axes, always shown, give way to what is in front of
    // them and to a component's edge or vertex there
    let (o, ray) = d.camera.ray(px, py, w, h);
    let model_line = std::cell::OnceCell::new();
    let gives_way = |[a, b]: [DVec3; 2]| {
        let u = b - a;
        let s = (u.dot(o - a) - u.dot(ray) * ray.dot(o - a))
            / (u.length_squared() - u.dot(ray).powi(2)).max(1e-12);
        let at = a + u * s.clamp(0.0, 1.0);
        let slack = 1e-3 * d.camera.distance.abs().max(1.0);
        face_depth.is_some_and(|f| (at - o).dot(ray) > f + slack)
            || *model_line.get_or_init(|| {
                cad_render::raypick::pick(&d.scene, &d.camera, px, py, w, h).is_some_and(|hit| {
                    matches!(
                        hit.id.kind,
                        cad_render::pick::PickKind::Edge | cad_render::pick::PickKind::Vertex
                    )
                })
            })
    };
    let mut best: Option<(f64, &MateRef)> = None;
    for p in &shown {
        let dist = match &p.shape {
            Shape::Point(at) => near(*at),
            Shape::Line([a, b]) => match (d.camera.project(*a, w, h), d.camera.project(*b, w, h)) {
                (Some(a), Some(b)) => Some(segment_distance((px, py), a, b)),
                _ => None,
            },
            Shape::Plane(_) => None,
        };
        let shown_line = match &p.shape {
            Shape::Line(l) if p.lit == Lit::Shown => Some(*l),
            _ => None,
        };
        if let Some(dist) = dist
            && dist <= PICK_PX
            && best.is_none_or(|(b, _)| dist < b)
            && !shown_line.is_some_and(gives_way)
        {
            best = Some((dist, &p.r));
        }
    }
    if let Some((_, r)) = best {
        return Some(r.clone());
    }
    let quads: Vec<(usize, [DVec3; 4])> = shown
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match &p.shape {
            Shape::Plane(q) => Some((i, *q)),
            _ => None,
        })
        .collect();
    let (i, depth) = cad_render::overlays::pick_plane_hit(&d.camera, px, py, w, h, &quads)?;
    if face_depth.is_some_and(|f| f < depth) {
        return None;
    }
    Some(shown[i].r.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plane is as big as its part along each of its axes, a tenth
    /// more each way; a small part's not smaller than `MIN_HALF`.
    #[test]
    fn datums_are_sized_to_their_part() {
        let bbox = [DVec3::ZERO, DVec3::new(100.0, 60.0, 10.0)];
        let (lo, hi) = span(&bbox, DVec3::X);
        assert!((lo + 10.0).abs() < 1e-9 && (hi - 110.0).abs() < 1e-9);
        let (lo, hi) = span(&bbox, -DVec3::Y);
        assert!((lo + 66.0).abs() < 1e-9 && (hi - 6.0).abs() < 1e-9);
        let (lo, hi) = span(&[DVec3::ZERO, DVec3::splat(2.0)], DVec3::Z);
        assert!(hi - lo >= 2.0 * MIN_HALF - 1e-9);
    }

    #[test]
    fn segment_distance_is_to_the_nearest_point_of_it() {
        assert!((segment_distance((5.0, 3.0), (0.0, 0.0), (10.0, 0.0)) - 3.0).abs() < 1e-12);
        assert!((segment_distance((13.0, 4.0), (0.0, 0.0), (10.0, 0.0)) - 5.0).abs() < 1e-12);
    }
}
