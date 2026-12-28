//! What the viewport draws for a document in its current mode, as render
//! fills and line sets: the standard planes in their states, the part's
//! axes and, face-on in a sketch, the grid; in a sketch also its geometry
//! coloured by how defined it is, the tool preview, inference guides and
//! the dimension lines and arrows (their values, the points and the
//! relation glyphs are GPUI overlays, `sketch_overlay`). No GPUI; the
//! viewport view calls [`build`] each frame and hands the result to the
//! renderer.

use crate::app_state::{Mode, OpenDocument, region_element};
use crate::sketch_edit::Editor;
use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::methods::feature::ElementRef;
use cad_render::overlays::{PlaneRect, quad_fill, quad_outline, rect_quad, sketch_grid};
use cad_render::{Camera, FillSet, LineSet, PickId};
use cad_sketch::dimension::{self, DimSpec};
use cad_sketch::dof::GeometryState;
use cad_sketch::items::SketchItem;
use cad_sketch::snap::SnapKind;
use cad_sketch::tools::Preview;
use cad_sketch::{ConstraintId, GeoId, Geometry, Point2, PointPos};
use cad_theme::{Rgba, Theme};
use glam::DVec3;

#[derive(Default)]
pub struct Built {
    pub fills: Vec<FillSet>,
    /// Where among `fills` what the running tool lights goes (its
    /// triangles are kept, a set for each box, `tool_lit::Shown::fills`).
    pub lit_at: Option<usize>,
    pub lines: Vec<LineSet>,
    /// Face-on in a sketch: flat ground under the grid.
    pub flat_background: bool,
}

fn fade(color: Rgba, k: f64) -> Rgba {
    color.with_alpha(color.a * k as f32)
}

/// How far the camera has turned towards a new sketch's plane, 0..1. Where a
/// plane's name lies, flat in the plane (no badge over the model; faint, and
/// hidden behind the model as the plane is): `origin` the start of its
/// baseline, `dir` the way it reads, `up` the way its letters stand, `em` its
/// size, all in the model. In the corner of the plane's rectangle nearest the
/// view's top left (`corner`), reading left to right as the plane is seen
/// (never mirrored, from behind too); none when the plane is seen within
/// about 15 degrees of edge-on, where it could not be read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneLabel {
    pub origin: DVec3,
    pub dir: DVec3,
    pub up: DVec3,
    pub em: f64,
    pub corner: DVec3,
}

/// A plane's name's size: its em a seventh of half its shorter side,
/// smaller for a long name, so it stays inside the plane.
const LABEL_EM: f64 = 0.14;
const LABEL_MARGIN: f64 = 0.08;

/// Where a plane's name lies in it, the plane drawn at `rect` in its own
/// axes (`OpenDocument::plane_rect`).
pub fn plane_label(
    frame: [DVec3; 4],
    rect: &PlaneRect,
    label: &str,
    camera: &cad_render::Camera,
) -> Option<PlaneLabel> {
    let [o, x, y, n] = frame;
    let (right, _, back) = camera.basis();
    let n = if n.dot(back) < 0.0 { -n } else { n };
    if n.dot(back).abs() < 0.26 {
        return None;
    }
    let dir = [x, -x, y, -y]
        .into_iter()
        .max_by(|a, b| a.dot(right).total_cmp(&b.dot(right)))?;
    let up = n.cross(dir);
    // the rectangle's reach along a way in it: (from, to), from the
    // origin; dir and up are each one of the plane's axes, either way
    let reach = |v: DVec3| {
        let (lo, hi) = if v.dot(x).abs() > 0.5 {
            (rect[0], rect[2])
        } else {
            (rect[1], rect[3])
        };
        if v.dot(x) + v.dot(y) > 0.0 {
            (lo, hi)
        } else {
            (-hi, -lo)
        }
    };
    let (along, upward) = (reach(dir), reach(up));
    let h = 0.5 * (along.1 - along.0).min(upward.1 - upward.0);
    let margin = LABEL_MARGIN * h;
    let font = cad_drawing::text::font();
    let room = along.1 - along.0 - 2.0 * margin;
    let wide = font.width(label, 1.0).max(1e-9);
    let em = (LABEL_EM * h).min(room / wide);
    let cap = font.cap_height(em);
    // the rectangle's corner most against the reading and most up, inset
    let corner = o + dir * along.0 + up * upward.1;
    let origin = corner + dir * margin - up * (margin + cap);
    Some(PlaneLabel {
        origin,
        dir,
        up,
        em,
        corner,
    })
}

/// Every drawn plane's name as `plane_label` lays it, one landing on
/// another on screen moved down its plane a line at a time (parallel
/// planes seen face on put theirs in the same corner): what the view
/// draws and where the selected plane's toolbar goes.
pub fn plane_labels(doc: &OpenDocument, width: f64, height: f64) -> Vec<(ObjectName, PlaneLabel)> {
    let font = cad_drawing::text::font();
    let camera = &doc.camera;
    let mut taken: Vec<[f64; 4]> = Vec::new();
    let mut out = Vec::new();
    let bounds = doc.plane_fit_bounds();
    for plane in doc.all_planes() {
        if !doc.plane_drawn(&plane.name) {
            continue;
        }
        let frame = plane.frame.map(DVec3::from_array);
        let rect = doc.plane_rect_in(plane, bounds);
        let Some(mut at) = plane_label(frame, &rect, plane.shown_label(), camera) else {
            continue;
        };
        let wide = font.width(plane.shown_label(), at.em);
        let cap = font.cap_height(at.em);
        let rect = |at: &PlaneLabel| -> Option<[f64; 4]> {
            let corners = [
                at.origin,
                at.origin + at.dir * wide,
                at.origin + at.up * cap,
                at.origin + at.dir * wide + at.up * cap,
            ];
            let pts: Vec<(f64, f64)> = corners
                .iter()
                .filter_map(|p| camera.project(*p, width, height))
                .collect();
            (pts.len() == 4).then(|| {
                let xs = pts.iter().map(|p| p.0);
                let ys = pts.iter().map(|p| p.1);
                [
                    xs.clone().fold(f64::MAX, f64::min),
                    ys.clone().fold(f64::MAX, f64::min),
                    xs.fold(f64::MIN, f64::max),
                    ys.fold(f64::MIN, f64::max),
                ]
            })
        };
        let clash = |r: &[f64; 4]| {
            taken
                .iter()
                .any(|t| r[0] < t[2] && t[0] < r[2] && r[1] < t[3] && t[1] < r[3])
        };
        for _ in 0..6 {
            match rect(&at) {
                Some(r) if clash(&r) => at.origin -= at.up * (at.em * 1.4),
                _ => break,
            }
        }
        if let Some(r) = rect(&at) {
            taken.push(r);
        }
        out.push((plane.name.clone(), at));
    }
    out
}

/// A plane's name's triangles where `plane_label` lays it, lifted off the
/// plane a hair toward the view so its fill does not hide it: a hair of
/// the plane's size, as its name is.
fn label_fill(at: &PlaneLabel, label: &str, toward: DVec3, color: Rgba) -> FillSet {
    let lift = toward * (0.014 * at.em);
    let place = |p: [f64; 2]| {
        (at.origin + at.dir * (p[0] * at.em) + at.up * (p[1] * at.em) + lift)
            .as_vec3()
            .to_array()
    };
    FillSet {
        triangles: cad_drawing::tess::line(label)
            .into_iter()
            .map(|t| t.map(place))
            .collect(),
        color,
        on_top: false,
    }
}

fn orient_progress(doc: &OpenDocument) -> f64 {
    match &doc.anim {
        Some(anim) if doc.session().is_some_and(|s| s.orienting) => {
            let now = crate::clock::now();
            let t = now.saturating_duration_since(anim.start).as_secs_f64()
                / anim.duration.as_secs_f64().max(1e-6);
            cad_render::camera::ease(t)
        }
        _ => 1.0,
    }
}

pub fn build(doc: &OpenDocument, theme: &Theme, width: f64, height: f64) -> Built {
    let cad = &theme.cad;
    let upp = doc.camera.units_per_pixel(height);
    let mut out = Built::default();
    let session = doc.session();
    let picking = matches!(doc.mode, Mode::Picking { .. });
    // every plane selected lights, one or several (Shift adds one); a tool on its contract's picked planes too, the one
    // selected in its box apart
    let picked_planes = contract_picks(doc, |e| e == cad_tools::Element::Plane);
    let held_planes = crate::tool_lit::Held::of(doc, theme);
    let selected = |name: &ObjectName| {
        doc.selection
            .items
            .iter()
            .any(|i| i.element.is_none() && &i.object == name)
            || picked_planes.iter().any(|(r, _)| &r.object == name)
    };
    let chosen_plane =
        |name: &ObjectName| picked_planes.iter().any(|(r, c)| *c && &r.object == name);
    let hovered = doc.hovered_plane();
    // the plane Show Me How's step says to click: shown
    // and lit in the guide's colour, hidden or not
    let guided = |name: &ObjectName| {
        doc.guide_refs
            .iter()
            .any(|r| &r.object == name && r.element.0.is_empty())
    };

    // With a solid on screen the planes fade so they stop tinting it,
    // fill and edge a fifth more than they first did.
    let (fill, edge) = if doc.has_solid() {
        (0.35 * 0.8, 0.61 * 0.8)
    } else {
        (1.0, 1.0)
    };
    let datum = fade(cad.datum_plane, fill);
    let datum_edge = fade(cad.datum_plane_edge, edge);
    let labels = if session.is_none() {
        plane_labels(doc, width, height)
    } else {
        Vec::new()
    };
    // Every plane alike, standard or made, each at its
    // size.
    let bounds = doc.plane_fit_bounds();
    for plane in doc.all_planes() {
        if !doc.plane_drawn(&plane.name) && !guided(&plane.name) {
            continue;
        }
        // another part's, in the colour of what parts offer
        let copy = crate::app_state::interface::copy_of(doc, &plane.name).is_some();
        let (datum, datum_edge) = match copy {
            true => (
                cad.interface.with_alpha(datum.a),
                cad.interface.with_alpha(datum_edge.a),
            ),
            false => (datum, datum_edge),
        };
        let quad = doc.plane_quad_in(plane, bounds);
        let dash = |on: f64, off: f64| Some((on * upp, off * upp));
        match session {
            Some(s) => {
                let target = s.plane.as_ref() == Some(&plane.name);
                if s.orienting {
                    let e = orient_progress(doc);
                    if target {
                        out.fills.push(quad_fill(
                            &quad,
                            fade(cad.face_selected, 0.4 * (1.0 - e) + 0.05),
                        ));
                        out.lines
                            .push(quad_outline(&quad, cad.edge_selected, 2.0, None));
                    } else {
                        out.fills.push(quad_fill(&quad, fade(datum, 1.0 - e)));
                        out.lines
                            .push(quad_outline(&quad, fade(datum_edge, 1.0 - e), 1.0, None));
                    }
                } else if target {
                    out.lines
                        .push(quad_outline(&quad, datum_edge, 1.0, dash(6.0, 4.0)));
                } else if copy {
                    // there to dimension to and project, as before it was
                    // copied (`interface::copies_drawn`)
                    let (edge, width) = if selected(&plane.name) {
                        (cad.edge_selected, 2.0)
                    } else if hovered == Some(&plane.name) {
                        (cad.edge_preselected, 1.6)
                    } else {
                        (datum_edge, 1.0)
                    };
                    out.fills.push(quad_fill(&quad, datum));
                    out.lines.push(quad_outline(&quad, edge, width, None));
                }
            }
            None if selected(&plane.name) => {
                let k = match (
                    chosen_plane(&plane.name),
                    picked_planes.iter().any(|(_, c)| *c),
                ) {
                    (true, _) => 1.0,
                    (false, true) => 0.2,
                    (false, false) => 0.45,
                };
                // held in a tool's box: its box's colour (DON'T DELETE ME:
                // `tool_lit::Held`); else the selection's
                let (face, edge) = match held_planes.object(&plane.name) {
                    Some(h) => (
                        h.color.with_alpha(cad.face_selected.a),
                        h.color.with_alpha(1.0),
                    ),
                    None => (cad.face_selected, cad.edge_selected),
                };
                out.fills.push(quad_fill(&quad, fade(face, k)));
                out.lines.push(quad_outline(&quad, edge, 2.0, None));
            }
            None if hovered == Some(&plane.name) => {
                out.fills.push(quad_fill(&quad, cad.face_preselected));
                out.lines
                    .push(quad_outline(&quad, cad.edge_preselected, 1.6, None));
            }
            None if guided(&plane.name) => {
                out.fills
                    .push(quad_fill(&quad, theme.ui.show_me.with_alpha(0.16)));
                out.lines
                    .push(quad_outline(&quad, theme.ui.show_me, 2.0, None));
            }
            None if picking => {
                out.fills.push(quad_fill(&quad, datum));
                out.lines.push(quad_outline(
                    &quad,
                    cad.edge_preselected,
                    1.2,
                    dash(7.0, 4.0),
                ));
            }
            None => {
                out.fills.push(quad_fill(&quad, datum));
                out.lines.push(quad_outline(&quad, datum_edge, 1.0, None));
            }
        }
        // its name, flat in it in its edge's colour (lit as the plane is
        // lit), faint: no badge over the model
        if let Some((_, at)) = labels.iter().find(|(n, _)| n == &plane.name) {
            let color = if selected(&plane.name) {
                cad.edge_selected
            } else if guided(&plane.name) && hovered != Some(&plane.name) {
                theme.ui.show_me
            } else if hovered == Some(&plane.name) || picking {
                cad.edge_preselected
            } else {
                datum_edge
            };
            let toward = at.dir.cross(at.up);
            out.fills.push(label_fill(
                &at,
                plane.shown_label(),
                toward,
                fade(color, 0.85),
            ));
        }
    }

    // The reference axes and points, outside a sketch; in
    // one the part's own axes alone, the origin's mark
    out.lines.extend(crate::refgeom_view::draw(
        doc,
        theme,
        upp,
        session.is_some(),
    ));
    // an assembly's planes, axes and origins as they matter, or all of
    // them with Planes on; none of one still on its way
    if doc.assembly.is_some() && doc.opening.is_none() {
        let (fills, lines) = crate::assembly_datums::draw(doc, theme, upp);
        out.fills.extend(fills);
        out.lines.extend(lines);
    }
    // G or R held to an axis: the axis through what it moves, in the
    // navigator's colour for it
    if let Some((i, centre)) = crate::app_state::AppState::grab_axis(doc) {
        let dir = [DVec3::X, DVec3::Y, DVec3::Z][i];
        let colour = [cad.axis_x, cad.axis_y, cad.axis_z][i];
        let half = 4000.0 * upp;
        let mut line = LineSet::new(1.5);
        line.on_top = true;
        line.push(
            (centre - dir * half).as_vec3().to_array(),
            (centre + dir * half).as_vec3().to_array(),
            colour,
        );
        out.lines.push(line);
    }

    if let Some(s) = session
        && !s.orienting
        && doc.grid
        && (doc.camera.faces(s.frame[3]) || doc.camera.faces(-s.frame[3]))
    {
        let (mut minor, mut major) = sketch_grid(
            &s.frame,
            &doc.camera,
            width,
            height,
            (cad.grid_minor, cad.grid_major),
            14.0,
        );
        // Over the model it drowns the face and the sketch on it: background only.
        minor.under_model = true;
        major.under_model = true;
        out.lines.insert(0, major);
        out.lines.insert(0, minor);
        out.flat_background = true;
    }

    // the sketch at work's own: the one open's, or the Curves' in Freeform
    if let (Some(s), Some(e)) = (doc.sketch_at_work(), &doc.editor) {
        let look = curves_look(doc, theme);
        sketch_layers(&mut out, s.frame, e, &look, upp);
    }
    model_sketches(&mut out, doc, theme, &doc.camera, upp);
    offered_items(&mut out, doc, theme, upp);
    guide_lines(&mut out, doc, theme, upp);
    guide_outline(&mut out, doc, theme, upp);
    // the dimensions of the sketches a feature being edited uses, what one
    // measures lit over the sketch
    for p in &doc.pane_sketches {
        let faint = !doc.pane_full(p);
        pane_dimensions(&mut out, p.frame, &p.editor, theme, upp, faint);
    }
    // a tool on its contract's marked picks (a boundary's directions, a
    // fill's edges and guides), each in its mark's colour, the one
    // selected in its box wider
    let marked = doc.marked_picks();
    if !marked.is_empty() {
        let (mut set, mut wide) = (LineSet::new(3.2), LineSet::new(5.0));
        set.on_top = true;
        wide.on_top = true;
        for (mark, _, chosen, points) in &marked {
            let color = match mark {
                cad_tools::Mark::First => cad.direction_first,
                cad_tools::Mark::Second => cad.direction_second,
                cad_tools::Mark::Guide => cad.guide,
                _ => cad.edge_selected,
            };
            let to = if *chosen { &mut wide } else { &mut set };
            match points.as_slice() {
                [p] => {
                    let r = 6.0 * upp;
                    for d in [DVec3::X, DVec3::Y, DVec3::Z] {
                        let (a, b) = (*p - d * r, *p + d * r);
                        to.push(a.as_vec3().to_array(), b.as_vec3().to_array(), color);
                    }
                }
                _ => push_path(to, points.iter().copied(), color, None),
            }
        }
        out.lines.push(set);
        out.lines.push(wide);
    }
    // an exploded view's lines
    let apart = crate::exploded::lines(doc);
    if !apart.is_empty() {
        let mut set = LineSet::new(1.5);
        // a theme from before the token: a dimension's
        let color = match cad.explode_line.a {
            0.0 => cad.sketch_dimension,
            _ => cad.explode_line,
        };
        for path in apart {
            push_path(&mut set, path, color, Some((9.0 * upp, 5.0 * upp)));
        }
        out.lines.push(set);
    }
    // how far a mate with limits goes
    for r in crate::mate_reach::of(doc) {
        let (lines, fill) = crate::mate_reach::draw(&r, theme, upp, doc.camera.direction());
        out.lines.extend(lines);
        out.fills.extend(fill);
    }
    // a component pattern's, as a part's
    let of_patterns = crate::pattern_gizmo::of(doc);
    for g in of_patterns.into_iter().chain(crate::exploded::gizmo(doc)) {
        out.lines
            .push(g.lines(upp, doc.camera.direction(), cad.manipulator));
    }
    if let Some(t) = &doc.feature_tool {
        // on its contract: the shared gizmos its params invoke, none of
        // its own (`gizmos`)
        let on_contract = t.contract.is_some();
        for g in crate::gizmos::of(t) {
            out.lines
                .push(g.lines(upp, doc.camera.direction(), cad.manipulator));
        }
        if !on_contract && t.has_handle() {
            out.lines.push(cad_render::manipulator::arrow(
                t.anchor,
                t.axis,
                t.reach(),
                10.0 * upp,
                doc.camera.direction(),
                cad.manipulator,
                2.0,
            ));
        }
        // What it was given, lit on the part as it was before the tool
        // (`tool_lit`, worked out before the frame): a draft's faces, a
        // shell's, a revolve's axis ... Its triangles are kept on the GPU
        // (`sync_frame`), here among the fills.
        let lit = &doc.tool_lit;
        if !lit.fills.is_empty() {
            out.lit_at = Some(out.fills.len());
        }
        let mut set = LineSet::new(3.0);
        set.on_top = true;
        // each box's in its colour (`cad.pick_inputs`), the
        // others softer while one is selected in its box
        let choice = t.contract.as_ref().is_some_and(|on| on.selected.is_some());
        for l in &lit.lines {
            let picked_edge = if choice { fade(l.color, 0.4) } else { l.color };
            for s in &l.segments {
                set.push(s[0], s[1], picked_edge);
            }
            for p in &l.points {
                let r = 5.0 * upp as f32;
                for d in [[r, 0., 0.], [0., r, 0.], [0., 0., r]] {
                    set.push(
                        [p[0] - d[0], p[1] - d[1], p[2] - d[2]],
                        [p[0] + d[0], p[1] + d[1], p[2] + d[2]],
                        l.color,
                    );
                }
            }
        }
        if !set.is_empty() {
            out.lines.push(set);
        }
        // The entry selected in its box: its faces in its
        // box's full colour, its edges wider, over the rest.
        let chosen = &lit.chosen;
        if !chosen.triangles.is_empty() {
            out.fills.push(FillSet {
                triangles: chosen.triangles.clone(),
                color: lit.chosen_color.with_alpha(cad.face_selected.a),
                on_top: false,
            });
        }
        let mut set = LineSet::new(5.0);
        set.on_top = true;
        for s in &chosen.segments {
            set.push(s[0], s[1], lit.chosen_color);
        }
        for p in &chosen.points {
            let r = 7.0 * upp as f32;
            for d in [[r, 0., 0.], [0., r, 0.], [0., 0., r]] {
                set.push(
                    [p[0] - d[0], p[1] - d[1], p[2] - d[2]],
                    [p[0] + d[0], p[1] + d[1], p[2] + d[2]],
                    lit.chosen_color,
                );
            }
        }
        if !set.is_empty() {
            out.lines.push(set);
        }
        // what a click takes, on a part not drawn, and what the row pointed at
        // in the panel stands for, over the rest (`HoverLit`)
        let hover = &doc.hover_lit;
        let mut set = LineSet::new(if row_pointed(doc) { 5.0 } else { 3.0 });
        set.on_top = true;
        for s in &hover.segments {
            set.push(s[0], s[1], cad.edge_preselected);
        }
        for p in &hover.points {
            let r = 7.0 * upp as f32;
            for d in [[r, 0., 0.], [0., r, 0.], [0., 0., r]] {
                set.push(
                    [p[0] - d[0], p[1] - d[1], p[2] - d[2]],
                    [p[0] + d[0], p[1] + d[1], p[2] + d[2]],
                    cad.edge_preselected,
                );
            }
        }
        if !set.is_empty() {
            out.lines.push(set);
        }
        // places picked on a face (a hole's), crossed;
        // the entry selected in its box larger, in the selection's colour
        let marks: Vec<(DVec3, bool)> = match &t.contract {
            Some(on) => on
                .lit(&crate::tool_bind::options_of(t))
                .filter_map(|(p, chosen)| Some((crate::tool_bind::place_point(p)?, chosen)))
                .collect(),
            None => vec![],
        };
        if !marks.is_empty() {
            let mut set = LineSet::new(2.0);
            set.on_top = true;
            let (u, v) = t.axis.normalize_or(DVec3::Z).any_orthonormal_pair();
            for (p, chosen) in marks {
                let (r, color) = if chosen {
                    (10.0 * upp, cad.face_selected.with_alpha(1.0))
                } else {
                    (6.0 * upp, cad.manipulator)
                };
                for d in [u, v] {
                    let (a, b) = (p - d * r, p + d * r);
                    set.push(a.as_vec3().to_array(), b.as_vec3().to_array(), color);
                }
            }
            out.lines.push(set);
        }
        // A knit's open edges, where its surfaces do not meet, over everything.
        if matches!(t.target, crate::feature_edit::Target::Bodies(_))
            && !t.placed.is_empty()
            && !t.waiting()
        {
            let mut open = LineSet::new(3.0);
            open.on_top = true;
            for p in &t.placed {
                push_path(
                    &mut open,
                    p.points.iter().map(|q| DVec3::from_array(*q)),
                    cad.edge_open,
                    None,
                );
            }
            out.lines.push(open);
        }
        // A boundary's or fill's edges, wherever they are (a sketch's
        // curves too), as the kernel last built them.
        // (A boundary's are its directions', drawn below.)
        // A sweep's path edges likewise, and the faces a
        // Delete Face takes out, outlined where they were: lit over the
        // result they would hide the opening.
        let sweeping = t.op.as_ref().is_some_and(|o| o.sweep().is_some());
        // a tool on its contract's picks that show as taken away
        // (`Shows::Removed`), as the kernel placed them
        let removed: Vec<ElementRef> = t
            .contract
            .as_ref()
            .map(|on| {
                let o = crate::tool_bind::options_of(t);
                on.shown(&o, cad_tools::Shows::Removed)
                    .map(|(p, _)| crate::tool_bind::wire(&p.at))
                    .collect()
            })
            .unwrap_or_default();
        // (a tool on its contract's are its marked picks)
        if ((t.kind.fills() && t.contract.is_none()) || sweeping || !removed.is_empty())
            && !t.placed.is_empty()
        {
            let mut picked = LineSet::new(3.0);
            picked.on_top = true;
            // (a fill's guides are its refs too: in their own colour, below)
            let shown = |p: &&cad_protocol::methods::feature::PlacedRef| {
                !t.guides.contains(&p.element)
                    && (removed.is_empty() || removed.contains(&p.element))
            };
            for p in t.placed.iter().filter(shown) {
                push_path(
                    &mut picked,
                    p.points.iter().map(|q| DVec3::from_array(*q)),
                    cad.edge_selected,
                    None,
                );
            }
            out.lines.push(picked);
        }
        // A fill's guides, the curves and points it
        // passes through, in their own colour over everything: a curve as
        // it runs, a point crossed; the vertex under the pointer while
        // they are picked, which shows nothing of its own.
        let mut guides = LineSet::new(3.0);
        guides.on_top = true;
        let cross = |set: &mut LineSet, p: DVec3, color: Rgba| {
            let r = 6.0 * upp;
            for d in [DVec3::X, DVec3::Y, DVec3::Z] {
                let (a, b) = (p - d * r, p + d * r);
                set.push(a.as_vec3().to_array(), b.as_vec3().to_array(), color);
            }
        };
        if t.picking_guides()
            && let Some((object, element)) = &doc.hover_element
            && element.as_str().starts_with("Vertex")
            && let Some(p) = doc.point_of(&ElementRef {
                object: object.clone(),
                element: element.clone(),
            })
        {
            cross(&mut guides, p, cad.edge_preselected);
        }
        if !guides.is_empty() {
            out.lines.push(guides);
        }
        // The plane it makes, its preview, where its last build put it
        // (`FeatureTool::plane_frame`): the part's planes are the part's
        // before the tool until OK.
        if let Some(frame) = t.plane_frame.filter(|_| !t.waiting()) {
            let quad = rect_quad(&frame, &t.plane_rect);
            out.fills
                .push(quad_fill(&quad, fade(cad.face_created, 0.6)));
            out.lines
                .push(quad_outline(&quad, cad.manipulator, 1.6, None));
        }
        // Where the edges it lost were, dashed, over everything, and what else it was given that is gone, where
        // the kernel knows.
        let gone = t.gone.iter().map(|g| &g.points).filter(|p| !p.is_empty());
        if !t.missing.is_empty() || gone.clone().next().is_some() {
            let mut lost = LineSet::new(2.0);
            lost.on_top = true;
            for points in t.missing.iter().chain(gone) {
                let points = points.iter().map(|p| DVec3::from_array(*p));
                push_path(
                    &mut lost,
                    points,
                    theme.ui.error,
                    Some((8.0 * upp, 5.0 * upp)),
                );
            }
            out.lines.push(lost);
        }
    }
    // Where a feature went wrong, while its card says what went wrong: the edges a fillet does not fit, where the ones it
    // lost were; over everything, the part shown without the feature.
    if let Some(problem) = doc
        .why
        .as_ref()
        .and_then(|w| doc.problem(w))
        .filter(|p| !p.blame.is_empty())
    {
        let mut blamed = LineSet::new(3.0);
        blamed.on_top = true;
        for points in &problem.blame {
            let points = points.iter().map(|p| DVec3::from_array(*p));
            push_path(&mut blamed, points, theme.ui.error, None);
        }
        out.lines.push(blamed);
    }
    // Section View's plane, outlined while its panel is open: where it cuts, the cut's fill the rest
    if doc.evaluate.panel == Some(crate::evaluate::EvalPanel::Section)
        && let Some(quad) = doc.evaluate.section.as_ref().and_then(|s| s.outline(doc))
    {
        out.lines
            .push(quad_outline(&quad, cad.datum_plane_edge, 1.4, None));
    }
    // a flat pattern's bend lines, dashed as a drawing's are, seen through the
    // sheet so a bend reads from either side
    if doc.flat_shown
        && let Some(flat) = &doc.flat_info
    {
        let mut set = LineSet::new(1.6);
        set.on_top = true;
        for bend in flat.bodies.iter().flat_map(|b| &b.bends) {
            let color = if bend.up { cad.bend_up } else { cad.bend_down };
            let (a, b) = (DVec3::from_array(bend.from), DVec3::from_array(bend.to));
            let length = (b - a).length();
            if length <= 0.0 {
                continue;
            }
            // the one chosen in Bend Data, solid and wide
            if doc.bend_chosen() == Some(bend.bend) {
                let mut lit = LineSet::new(3.0);
                lit.on_top = true;
                lit.push(
                    a.as_vec3().to_array(),
                    b.as_vec3().to_array(),
                    cad.edge_selected,
                );
                out.lines.push(lit);
                continue;
            }
            let way = (b - a) / length;
            let (on, off) = (9.0 * upp, 5.0 * upp);
            let mut at = 0.0;
            // bounded: a far zoom never makes millions of dashes
            for _ in 0..2000 {
                if at >= length {
                    break;
                }
                let end = (at + on).min(length);
                set.push(
                    (a + way * at).as_vec3().to_array(),
                    (a + way * end).as_vec3().to_array(),
                    color,
                );
                at = end + off;
            }
        }
        out.lines.push(set);
        // what the check chosen measured
        if let Some([a, b]) = doc
            .check_chosen()
            .filter(|_| doc.lies_flat())
            .and_then(|f| f.line)
        {
            let mut lit = LineSet::new(3.0);
            lit.on_top = true;
            lit.push(
                DVec3::from_array(a).as_vec3().to_array(),
                DVec3::from_array(b).as_vec3().to_array(),
                cad.edge_selected,
            );
            out.lines.push(lit);
        }
    }
    // Measure's distances: the shortest, and
    // where a pick is round the centre distance, dashed as a centre line
    // is, and the longest, thinner; or Point to Point's. Their values and
    // the dots at their ends are the view's (`viewport`)
    for g in crate::evaluate::gauges(doc) {
        if g.length <= 1e-9 {
            continue;
        }
        use crate::evaluate::Gauge;
        let width = if g.gauge == Gauge::Longest { 1.5 } else { 2.0 };
        let mut line = LineSet::new(width);
        line.on_top = true;
        let dash = (g.gauge == Gauge::Centre).then_some((8.0 * upp, 4.0 * upp));
        push_path(&mut line, g.ends, theme.cad.manipulator, dash);
        out.lines.push(line);
    }
    out
}

/// Brings the document's scene in line with its state for this frame:
/// the part's looks and hidden bodies, a Move/Copy's bodies, an
/// assembly's components, a section, what `build` draws, and the ids the
/// shader lights (selected, hovered, made by the running tool). What the
/// viewport does before it renders, every frame; no GPUI, so its cost on
/// a big part is held to the budget by a test.
pub fn sync_frame(doc: &mut OpenDocument, theme: &Theme, w: f64, h: f64) {
    doc.view_size = (w, h);
    crate::part_state::sync_scene(doc);
    crate::move_preview::sync(doc, theme);
    crate::app_state::carry::show(doc);
    crate::assembly_state::sync_scene(doc);
    crate::evaluate::sync_scene(doc);
    let measuring = doc.evaluate.panel == Some(crate::evaluate::EvalPanel::Measure);
    crate::section_cut::sync_scene(doc, theme.cad.section_cap, measuring);
    crate::interference::sync_scene(doc, theme);
    crate::tool_lit::sync(doc, theme);
    crate::tool_lit::sync_hover(doc, theme);
    crate::tool_lit::sync_bend(doc, theme);
    crate::tool_lit::sync_guide(doc, theme);
    ghost_as_saved(doc);
    let built = build(doc, theme, w, h);
    let after = built.fills.len();
    doc.scene.fills = built.fills;
    doc.scene.kept_fills = match built.lit_at {
        Some(at) => doc
            .tool_lit
            .fills
            .iter()
            .map(|fill| cad_render::KeptFill { at, ..fill.clone() })
            .collect(),
        None => vec![],
    };
    // a body or a feature a click under the pointer takes whole, lit
    // whole over the rest: a tool's, or a face
    // standing for its body under the selection filter
    if let Some(fill) = doc
        .hover_lit
        .fill
        .as_ref()
        // or a group under the Group filter
        .filter(|_| doc.tool_hover.is_some() || doc.group_hover.is_some() || row_pointed(doc))
    {
        doc.scene.kept_fills.push(cad_render::KeptFill {
            at: after,
            ..fill.clone()
        });
    }
    if let Some(fill) = doc.bend_lit.fill.as_ref() {
        doc.scene.kept_fills.push(cad_render::KeptFill {
            at: after,
            ..fill.clone()
        });
    }
    // what Show Me How's step says to click
    if let Some(fill) = doc.guide_lit.fill.as_ref() {
        doc.scene.kept_fills.push(cad_render::KeptFill {
            at: after,
            ..fill.clone()
        });
    }
    doc.scene.overlays = built.lines;
    doc.scene.flat_background = built.flat_background;
    // the part's reference images, on their planes
    doc.scene.images = doc.ref_scene_images();
    // Faces and edges: highlighted by the shader; vertices, which it draws
    // nothing of, ringed after (`vertex_rings`).
    let scene = &doc.scene;
    let id = |object: &ObjectName, element: &ElementName| {
        let slot = scene.slot_of(object)?;
        let (kind, index) = element.parse()?;
        Some(PickId::element(slot, kind, index).encode())
    };
    // Not while a feature tool runs: the body shows its preview,
    // whose elements are numbered afresh, so the picked ids would
    // light up other edges.
    let previewing = doc.feature_tool.is_some();
    // A fill's edges light on what it builds on, shown over the
    // preview (a tool on its contract lights its picks, `tool_lit`).
    let tool_edges: Vec<u32> = doc
        .feature_tool
        .as_ref()
        .filter(|t| t.contract.is_none())
        .map(|t| match &t.target {
            crate::feature_edit::Target::Edges(edges) => edges
                .iter()
                .filter_map(|e| id(&e.object, &e.element))
                .collect(),
            // (Knit: the surfaces it joins are tinted as what it
            // makes, below; a Delete Body's bodies show faint,
            // not lit.)
            _ => vec![],
        })
        .unwrap_or_default();
    let base = doc.feature_tool.as_ref().and_then(|t| t.base.clone());
    // A selected feature lights the faces it made.
    let selected: Vec<u32> = doc
        .selection
        .items
        .iter()
        .filter(|_| !previewing)
        .flat_map(|i| match &i.element {
            Some(e) => id(&i.object, e).into_iter().collect::<Vec<_>>(),
            // an assembly: a component lights whole, a mate
            // its two entities
            None if doc.state.assembly.is_some() => {
                let a = doc.state.assembly.as_ref();
                match a.and_then(|a| a.mate(&i.object)) {
                    Some(m) => [&m.first, &m.second]
                        .into_iter()
                        .filter_map(|r| id(&r.component, &r.element))
                        .collect(),
                    // a component pattern: its copies
                    None if a.is_some_and(|a| a.patterns.iter().any(|p| p.name == i.object)) => {
                        crate::assembly_state::pattern_faces(doc, &i.object)
                    }
                    None => crate::assembly_state::component_faces(doc, &i.object),
                }
            }
            None => doc
                .faces_made_by(&i.object)
                .filter_map(|(o, e)| id(o, e))
                .collect(),
        })
        .collect();
    // what a pick of the Mate tool or a pattern lights: its face or edge, a
    // component picked whole, and nothing of the component for one of its
    // planes, axes or origin, drawn themselves (`assembly_datums`)
    let of_pick = |r: &cad_core::assembly::MateRef| -> Vec<u32> {
        if r.datum.is_some() {
            vec![]
        } else if r.element.as_str().is_empty() {
            crate::assembly_state::component_faces(doc, &r.component)
        } else {
            id(&r.component, &r.element).into_iter().collect()
        }
    };
    // the one whose row in the panel the pointer is on
    let pointed: Vec<u32> = pointed_pick(doc).map(of_pick).unwrap_or_default();
    // the Mate tool's picks, lit as they are picked
    let picked: Vec<u32> = doc
        .assembly
        .as_ref()
        .and_then(|v| v.mate.as_ref())
        .map(|t| t.picks.iter().flat_map(of_pick).collect())
        .unwrap_or_default();
    // a component pattern's picks: its direction, and
    // the components it copies whole
    let picked: Vec<u32> = picked
        .into_iter()
        .chain(
            doc.assembly
                .as_ref()
                .and_then(|v| v.pattern.as_ref())
                .map(|t| {
                    t.seeds
                        .iter()
                        .flat_map(|n| crate::assembly_state::component_faces(doc, n))
                        .chain(
                            t.along
                                .iter()
                                .chain(t.second_picked())
                                .filter_map(|r| id(&r.component, &r.element)),
                        )
                        .collect::<Vec<u32>>()
                })
                .unwrap_or_default(),
        )
        // all that goes in a new sub-assembly, or the one dissolved
        .chain(
            doc.assembly
                .as_ref()
                .and_then(|v| v.sub.as_ref())
                .iter()
                .flat_map(|t| t.lit())
                .flat_map(|n| crate::assembly_state::component_faces(doc, n)),
        )
        // what the exploded view's step shown moves
        .chain(
            doc.assembly
                .as_ref()
                .and_then(|v| v.explode.tool.as_ref()?.current())
                .iter()
                .flat_map(|s| &s.components)
                .flat_map(|m| crate::assembly_state::component_faces(doc, &m.name)),
        )
        .collect();
    // what is picked inside a component, lit alone
    let inner: Vec<u32> = doc
        .assembly
        .as_ref()
        .map(|v| {
            v.inner_picks
                .iter()
                .flat_map(|p| crate::assembly_state::inner_faces(doc, p))
                .collect()
        })
        .unwrap_or_default();
    let selected: Vec<u32> = selected
        .into_iter()
        .chain(picked)
        .chain(inner)
        // and what Interference Analysis' box holds
        .chain(crate::interference::lit(doc))
        // (the pick whose row the pointer is on in a hover's colour, its mate
        // selected in the tree too)
        .filter(|i| !pointed.contains(i))
        .collect();
    // (while a tool previews, what it builds on and the 3D curves no body
    // holds, which a fill's guides are picked on; a tool on its contract,
    // what a click there takes, as the hover found it: nothing else is
    // hovered)
    let on_contract = doc
        .feature_tool
        .as_ref()
        .is_some_and(|t| t.contract.is_some());
    let preselected = doc
        .hover_element
        .as_ref()
        // (a row of its panel pointed at lights what it stands for, and
        // nothing that lies under the panel)
        .filter(|_| !row_pointed(doc))
        .filter(|(o, _)| {
            !previewing
                || base.as_ref() == Some(o)
                || doc.is_curve(o)
                || (on_contract && doc.tool_hover.is_some())
        })
        .and_then(|(o, e)| id(o, e));
    // what a click with the keys held would take, lit as the hover is
    let preselected_set: Vec<u32> = hover_set(doc)
        .filter_map(|i| id(&i.object, i.element.as_ref()?))
        .chain(pointed)
        .collect();
    // a mate's row pointed at in the tree: its two entities lit
    // (a component's lights whole, `assembly_state::sync_scene`)
    let hovered_mate = doc
        .hover
        .as_ref()
        .filter(|_| preselected.is_none())
        .and_then(|h| doc.state.assembly.as_ref()?.mate(h));
    let (preselected, preselected_also) = match hovered_mate {
        Some(m) => (
            id(&m.first.component, &m.first.element),
            id(&m.second.component, &m.second.element),
        ),
        None => (preselected, None),
    };
    // the copy an edit was opened from stays lit while it shows: the part
    // numbers its faces as it did, and the one of that number still opens the
    // same
    let copy = doc.feature_tool.as_ref().and_then(|t| {
        let copied = t.copied.as_ref()?;
        let (object, element) = &copied.face;
        let (opens, by) = doc.face_opens(object, element)?;
        let same = t.feature.as_ref() == Some(opens) && by == copied.by;
        let from = copied.by.len() < by.len()
            && by.get(copied.by.len()) == t.feature.as_ref()
            && by.starts_with(&copied.by);
        (same || from).then(|| id(object, element)).flatten()
    });
    let selected = if previewing {
        tool_edges.into_iter().chain(copy).collect()
    } else if doc.assembly.as_ref().is_some_and(|v| v.splitting.is_some()) {
        // Split Part lists what is in the one component selected: lit whole,
        // it hides the body whose row is pointed at
        vec![]
    } else {
        selected
    };
    let hover_inner = doc.assembly.as_ref().and_then(|v| v.hover_inner.as_ref());
    // what the script's line under the cursor made, lit as a
    // hover
    let line_made: Vec<ObjectName> = crate::app_script_view::cursor_made(doc)
        .into_iter()
        .cloned()
        .collect();
    // Apply waiting: the body or the part a click takes, lit whole
    let mut apply_hover = crate::app_state::face_finishes::apply_hover(doc);
    // a tool that takes whole components: the one under the
    // pointer, with what goes with it
    apply_hover.extend(crate::exploded::hovered(doc));
    let hover_lit = (hover_inner.is_some()
        || crate::interference::active(doc)
        || !line_made.is_empty()
        || !apply_hover.is_empty())
        && doc.feature_tool.is_none();
    let preselected = preselected.filter(|_| apply_hover.is_empty());
    // The faces the running tool makes, tinted: what changes.
    // (not an Import's: every face is new, none changes). A
    // knit's are the surfaces it joins, shown as they were.
    let created: Vec<u32> = match doc.feature_tool.as_ref() {
        Some(t) if doc.importing() || t.waiting() => vec![],
        Some(crate::feature_edit::FeatureTool {
            target: crate::feature_edit::Target::Bodies(bodies),
            ..
        }) => bodies
            .iter()
            .flat_map(|b| doc.faces_of_body(b))
            .filter_map(|(o, e)| id(o, e))
            .collect(),
        Some(t) => t
            .feature
            .as_ref()
            .map(|f| doc.faces_made_by(f).filter_map(|(o, e)| id(o, e)).collect())
            .unwrap_or_default(),
        // the row inside a component the pointer is on: it alone lights, in the
        // preselection's colour below
        None => match hover_inner {
            Some(p) => crate::assembly_state::inner_faces(doc, p),
            None if !apply_hover.is_empty() => apply_hover,
            None if !line_made.is_empty() => line_made
                .iter()
                .flat_map(|f| doc.faces_made_by(f).filter_map(|(o, e)| id(o, e)))
                .collect(),
            // the body or component a click takes whole
            None => crate::interference::hovered(doc),
        },
    };
    // in zebra stripes a preview is seen as stripes: a tint
    // over them hid whether it runs on from what is beside it until OK
    doc.scene.created = if doc.scene.shading == cad_render::scene::Shading::Zebra {
        vec![]
    } else {
        created
    };
    // A cut's in the colour of what it takes away.
    doc.scene.created_color = doc
        .feature_tool
        .as_ref()
        .filter(|t| t.takes_away())
        .map(|_| theme.cad.face_removed)
        .or(hover_lit.then_some(theme.cad.face_preselected));
    // An extrude's see-through addition goes with the tool
    // (kept, it stays opaque until the part comes back).
    let preview = ObjectName::from(crate::app_state::PREVIEW_OBJECT);
    if doc.feature_tool.is_none()
        && doc.scene.objects.iter().any(|o| {
            o.name == preview
                && matches!(
                    o.highlight,
                    cad_render::scene::Highlight::Preview | cad_render::scene::Highlight::Removed
                )
        })
    {
        doc.scene.remove(&preview);
    }
    // hidden only while something shows in its place (`show_in_place`), however
    // what showed went
    if doc.scene.get(&preview).is_none() {
        for o in doc.scene.objects.iter_mut().filter(|o| o.pick_only) {
            o.pick_only = false;
            o.visible = true;
        }
    }
    // in zebra stripes a preview is seen whole, as stripes:
    // see-through and tinted it hid whether it runs on from what lies beside
    // it, until OK
    if doc.feature_tool.is_some() {
        use cad_render::scene::{Highlight, Shading};
        let zebra = doc.scene.shading == Shading::Zebra;
        if let Some(o) = doc.scene.get_mut(&preview) {
            match (zebra, o.highlight) {
                (true, Highlight::Preview) => {
                    o.highlight = Highlight::None;
                    o.color = None;
                    o.lit_as_body = true;
                }
                (false, Highlight::None) => {
                    let created = theme.cad.face_created;
                    o.lit_as_body = false;
                    o.highlight = Highlight::Preview;
                    o.color = Some(theme.cad.face.mix(created.with_alpha(1.0), created.a));
                }
                _ => {}
            }
        }
    }
    doc.scene.selected = selected;
    doc.scene.preselected = preselected;
    doc.scene.preselected_also = preselected_also;
    doc.scene.preselected_set = preselected_set;
    // an assembly's mate, component or what is inside one, picked or its row
    // pointed at: seen through what is in front of it, being buried more often
    // than not. A part's faces are picked where they show.
    doc.scene.through = cad_render::scene::Through {
        selected: doc.assembly.is_some(),
        hovered: doc.assembly.as_ref().is_some_and(|v| {
            v.hover_inner.is_some()
                || pointed_pick(doc).is_some()
                || (doc.hover.is_some() && !doc.hover_in_view)
        }),
    };
    let rings = vertex_rings(doc, theme, h);
    if !rings.is_empty() {
        doc.scene.overlays.push(rings);
    }
}

/// A part rebuilding as it opened shows what its file kept
/// see-through, until the rebuilt part replaces it; then as any part.
fn ghost_as_saved(doc: &mut OpenDocument) {
    use cad_render::scene::Highlight;
    let rebuilding = doc
        .rebuild
        .as_ref()
        .is_some_and(crate::open_rebuild::Rebuild::opening_running);
    if rebuilding {
        for o in &mut doc.scene.objects {
            if o.highlight == Highlight::None {
                o.highlight = Highlight::Ghost;
            }
        }
        doc.ghosted = true;
    } else if std::mem::take(&mut doc.ghosted) {
        for o in &mut doc.scene.objects {
            if o.highlight == Highlight::Ghost {
                o.highlight = Highlight::None;
            }
        }
    }
}

/// What a click with the keys held would take of the hover (`refresh_hover_set`), while that is still the hover.
fn hover_set(doc: &OpenDocument) -> impl Iterator<Item = &cad_core::selection::SelectionItem> {
    doc.hover_set
        .iter()
        .filter(|_| doc.hover_set_for.is_some() && doc.hover_set_for == doc.hover_element)
}

/// Where the vertex `id` names is, world mm: its mesh's point where its
/// object's transform puts it (a component's placement in an assembly).
/// `None` for a face's or an edge's id, or an object not shown.
fn vertex_at(scene: &cad_render::Scene, id: u32) -> Option<DVec3> {
    let p = PickId::decode(id).filter(|p| p.kind == cad_render::PickKind::Vertex)?;
    let o = scene
        .objects
        .iter()
        .find(|o| o.slot == p.slot && (o.visible || o.pick_only))?;
    let points = &o.mesh.vertices;
    // numbered from 1 in order, unless a hidden body's were left out
    let (at, _) = (p.index as usize)
        .checked_sub(1)
        .and_then(|i| points.get(i))
        .filter(|(_, v)| o.id(*v) == id)
        .or_else(|| points.iter().find(|(_, v)| o.id(*v) == id))?;
    let m = glam::Mat4::from_cols_array_2d(&o.transform).as_dmat4();
    Some(m.transform_point3(DVec3::from_array(at.map(f64::from))))
}

/// A vertex under the pointer or picked, as a ring facing the view in the
/// edges' colours, over everything: the shader lights faces and edges
/// alone, so a picked vertex looked like a click that missed. A ring as a sketch's point has, not a tool's cross,
/// whose arms lie along a box's edges at its corner.
fn vertex_rings(doc: &OpenDocument, theme: &Theme, h: f64) -> LineSet {
    let scene = &doc.scene;
    let r = 4.0 * doc.camera.units_per_pixel(h);
    let (right, up, _) = doc.camera.basis();
    let mut set = LineSet::new(2.0);
    set.on_top = true;
    let hovered = [scene.preselected, scene.preselected_also]
        .into_iter()
        .flatten()
        .chain(scene.preselected_set.iter().copied())
        .filter(|id| !scene.selected.contains(id))
        .map(|id| (id, theme.cad.edge_preselected));
    let picked = scene
        .selected
        .iter()
        .map(|id| (*id, theme.cad.edge_selected));
    for (id, color) in picked.chain(hovered) {
        let Some(at) = vertex_at(scene, id) else {
            continue;
        };
        const STEPS: usize = 20;
        let point = |i: usize| {
            let t = std::f64::consts::TAU * i as f64 / STEPS as f64;
            (at + (right * t.cos() + up * t.sin()) * r)
                .as_vec3()
                .to_array()
        };
        for i in 0..STEPS {
            set.push(point(i), point(i + 1), color);
        }
    }
    set
}

/// The most dashes one dashed path is cut into. Zoomed far in on a long
/// dashed line (a revolve's axis on a part metres tall), dashes a few
/// pixels long ran to millions, past what the GPU takes in one buffer,
/// and the app aborted.
const MOST_DASHES: f64 = 20_000.0;

/// A polyline as dashes `on` long with `off` between, world units.
/// Every path the view draws goes through here, solid or dashed. A dash
/// runs on across the path's pieces, so a curve made of many short
/// pieces dashes like a straight line (an arc's pieces are shorter than a
/// dash: restarting the pattern on each drew construction arcs solid).
fn push_path(
    set: &mut LineSet,
    points: impl IntoIterator<Item = DVec3>,
    color: Rgba,
    dash: Option<(f64, f64)>,
) {
    let points: Vec<DVec3> = points.into_iter().collect();
    let Some((&first, points)) = points.split_first() else {
        return;
    };
    let mut a = first;
    let Some((on, off)) = dash.filter(|(on, off)| *on > 0.0 && *off >= 0.0) else {
        for &b in points {
            set.push(a.as_vec3().to_array(), b.as_vec3().to_array(), color);
            a = b;
        }
        return;
    };
    // past MOST_DASHES on one path the dashes lengthen rather than grow in
    // number
    let length: f64 = std::iter::once(first)
        .chain(points.iter().copied())
        .collect::<Vec<_>>()
        .windows(2)
        .map(|w| (w[1] - w[0]).length())
        .sum();
    let scale = (length / ((on + off) * MOST_DASHES)).max(1.0);
    let (on, off) = (on * scale, off * scale);
    let mut drawing = true;
    let mut left = on;
    for &b in points {
        let mut from = a;
        let mut length = (b - from).length();
        while length > 1e-12 {
            let step = left.min(length);
            let next = from + (b - from) * (step / length);
            if drawing {
                set.push(from.as_vec3().to_array(), next.as_vec3().to_array(), color);
            }
            left -= step;
            length -= step;
            from = next;
            if left <= 1e-12 {
                drawing = !drawing;
                left = if drawing { on } else { off };
            }
        }
        a = b;
    }
}

/// The sketch at work (the Curves in Freeform) and the sketches shown, as
/// the view draws them: what a picture asked for its sketches adds, `camera` and `height` (pixels) the picture's, which
/// the dashes and the points' dots are drawn for.
pub fn sketch_lines(
    doc: &OpenDocument,
    theme: &Theme,
    camera: &Camera,
    height: f64,
) -> Vec<LineSet> {
    let upp = camera.units_per_pixel(height);
    let mut out = Built::default();
    if let (Some(s), Some(e)) = (doc.sketch_at_work(), &doc.editor) {
        let look = curves_look(doc, theme);
        match &e.space {
            // a 3D sketch's curves where they are in space: the editor draws
            // them through its lens, a plane square to the user's view, which
            // any other view sees flattened
            Some(space) => out.lines.extend(space_lines(&space.truth, &look)),
            None => sketch_layers(&mut out, s.frame, e, &look, upp),
        }
    }
    model_sketches(&mut out, doc, theme, camera, upp);
    out.lines
}

/// A 3D sketch's curves as they are in space, each sampled along it, its
/// construction fainter; its points and control points' circles left out.
fn space_lines(truth: &cad_sketch::SketchState, theme: &Theme) -> Vec<LineSet> {
    use cad_protocol::sketch::SpaceShape;
    let Some(space) = truth.space.as_deref() else {
        return vec![];
    };
    let cad = &theme.cad;
    let (mut curves, mut faint) = (LineSet::new(1.6), LineSet::new(1.0));
    let f = |p: [f64; 3]| [p[0] as f32, p[1] as f32, p[2] as f32];
    for (i, shape) in space.geometry.iter().enumerate() {
        let points: Vec<[f64; 3]> = match shape {
            SpaceShape::Line { start, end } => vec![*start, *end],
            SpaceShape::Point { .. } | SpaceShape::Circle { .. } | SpaceShape::Face => continue,
            other => match other.as_spline() {
                SpaceShape::BSpline {
                    poles,
                    weights,
                    knots,
                    multiplicities,
                    degree,
                } => {
                    let weights = match weights.len() == poles.len() {
                        true => weights,
                        false => vec![1.0; poles.len()],
                    };
                    cad_sketch::spline::Nurbs3::new(
                        &poles,
                        &weights,
                        &knots,
                        &multiplicities,
                        degree,
                    )
                    .map_or(poles, |n| n.sample(24))
                }
                _ => continue,
            },
        };
        let construction = truth
            .geometry
            .iter()
            .any(|g| g.id.0 as usize == i && g.construction);
        let (set, color) = match construction {
            true => (&mut faint, fade(cad.sketch_construction, 0.6)),
            false => (&mut curves, cad.sketch_under_constrained),
        };
        for w in points.windows(2) {
            set.segments.push([f(w[0]), f(w[1])]);
            set.colors.push(color);
        }
    }
    vec![faint, curves]
}

/// The lines an item another part offers is picked by, as it is drawn, each with which it is: a sketch's curves by their
/// numbers, a plane's outline, an
/// axis's line, a point.
pub fn offered_lines(
    doc: &OpenDocument,
    o: &crate::app_state::interface::Offered,
    bounds: Option<(DVec3, DVec3)>,
    upp: f64,
) -> Vec<(usize, Vec<DVec3>)> {
    use cad_core::interface::InterfaceKind;
    let Some(frame) = o.frame() else {
        return vec![];
    };
    match o.row.kind {
        InterfaceKind::Plane => {
            let [a, b, c, d] = offered_quad(&frame, o.row.size, bounds);
            vec![(0, vec![a, b, c, d, a])]
        }
        InterfaceKind::Axis => vec![(0, offered_axis(&frame).to_vec())],
        InterfaceKind::Point => vec![(0, vec![frame[0]; 2])],
        InterfaceKind::Surface => {
            o.item
                .as_ref()
                .and_then(|i| i.drawn.as_ref())
                .map_or(vec![], |s| {
                    let at = |p: &[f32; 3]| o.placement.point(DVec3::from_array(p.map(f64::from)));
                    s.edges
                        .iter()
                        .map(|e| (0, e.iter().map(at).collect()))
                        .collect()
                })
        }
        InterfaceKind::Sketch | InterfaceKind::SpaceSketch => {
            let Some((state, frame)) = doc.sketch_or_offered(&o.name()) else {
                return vec![];
            };
            let plane = Plane(*frame);
            state
                .geometry
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    let line = polyline(&ring_or_curve(&g.geometry, 3.0 * upp), upp);
                    (i, line.into_iter().map(|p| plane.world(p)).collect())
                })
                .collect()
        }
    }
}

/// An offered axis's line, as long as the part's own made ones.
fn offered_axis(frame: &[DVec3; 4]) -> [DVec3; 2] {
    let half = frame[3].normalize_or_zero() * crate::refgeom_view::AXIS_HALF_LENGTH;
    [frame[0] - half, frame[0] + half]
}

/// An offered plane: as big as the user made it in its part, else round the
/// part edited.
fn offered_quad(
    frame: &[DVec3; 4],
    size: Option<[f64; 4]>,
    bounds: Option<(DVec3, DVec3)>,
) -> [DVec3; 4] {
    use cad_render::overlays as ov;
    let rect = size.filter(crate::app_state::plane_size::sound);
    ov::rect_quad(
        frame,
        &rect.unwrap_or_else(|| ov::fitted_rect(frame, bounds)),
    )
}

/// What the other parts of the assembly offer the part edited in it: at full
/// strength, through the model, where the rest of them is drawn faint.
fn offered_items(out: &mut Built, doc: &OpenDocument, theme: &Theme, upp: f64) {
    use cad_core::interface::InterfaceKind;
    let lit = doc.context.as_ref().and_then(|c| c.lit.as_ref());
    let bounds = doc.plane_fit_bounds();
    let mut plain = LineSet::new(2.0);
    plain.on_top = true;
    let mut strong = LineSet::new(3.0);
    strong.on_top = true;
    for o in crate::app_state::interface::in_view(doc) {
        let name = o.name();
        let hot = lit == Some(&o.key) || doc.hover.as_ref() == Some(&name);
        // the whole of it picked, by its row
        let picked = doc
            .selection
            .items
            .iter()
            .any(|i| i.object == name && i.element.is_none());
        // one curve or point of it: under the pointer of an open sketch, with
        // what the keys held take with it, or picked by the sketch
        let part = |element: &str| {
            let is =
                |object: &ObjectName, e: &ElementName| *object == name && e.as_str() == element;
            let under = doc.hover_element.as_ref().is_some_and(|(o, e)| is(o, e))
                || hover_set(doc).any(|i| i.element.as_ref().is_some_and(|e| is(&i.object, e)));
            if under {
                return Some(theme.cad.sketch_preselected);
            }
            doc.editor
                .as_ref()
                .is_some_and(|ed| ed.seen.iter().any(|(_, o, e)| is(o, e)))
                .then_some(theme.cad.sketch_selected)
        };
        let color = match (picked, hot) {
            (true, _) => theme.cad.sketch_selected,
            (_, true) => theme.cad.sketch_preselected,
            _ => theme.cad.interface,
        };
        let Some(frame) = o.frame() else { continue };
        let set = match hot || picked {
            true => &mut strong,
            false => &mut plain,
        };
        let f = |p: DVec3| p.as_vec3().to_array();
        match o.row.kind {
            InterfaceKind::Sketch | InterfaceKind::SpaceSketch => {
                let Some((state, frame)) = doc.sketch_or_offered(&name) else {
                    continue;
                };
                let plane = Plane(*frame);
                for (i, g) in state.geometry.iter().enumerate() {
                    let g_drawn = ring_or_curve(&g.geometry, 3.0 * upp);
                    let one = part(&format!("Geo{i}"));
                    let color =
                        one.unwrap_or_else(|| fade(color, if g.construction { 0.6 } else { 1.0 }));
                    push_curve(set, &plane, &g_drawn, g.construction, color, upp);
                    // its points, only as they are pointed at or picked
                    for (pos, center) in crate::app_state::drawn_points(g) {
                        let element = crate::app_state::drawn_element(g.id, Some(pos));
                        if let Some(color) = part(element.as_str()) {
                            let radius = 4.0 * upp;
                            let ring = Geometry::Circle { center, radius };
                            push_curve(set, &plane, &ring, false, color, upp);
                        }
                    }
                }
            }
            InterfaceKind::Plane => {
                let quad = offered_quad(&frame, o.row.size, bounds);
                out.fills.push(quad_fill(
                    &quad,
                    color.with_alpha(if hot || picked { 0.2 } else { 0.08 }),
                ));
                for i in 0..4 {
                    set.push(f(quad[i]), f(quad[(i + 1) % 4]), color);
                }
            }
            InterfaceKind::Surface => {
                let Some(s) = o.item.as_ref().and_then(|i| i.drawn.as_ref()) else {
                    continue;
                };
                let at = |p: &[f32; 3]| f(o.placement.point(DVec3::from_array(p.map(f64::from))));
                out.fills.push(FillSet {
                    triangles: s
                        .triangles
                        .iter()
                        .map(|t| [at(&t[0]), at(&t[1]), at(&t[2])])
                        .collect(),
                    color: color.with_alpha(if hot || picked { 0.2 } else { 0.08 }),
                    on_top: false,
                });
                for e in &s.edges {
                    push_path(
                        set,
                        e.iter().map(|p| DVec3::from_array(at(p).map(f64::from))),
                        color,
                        None,
                    );
                }
            }
            // as the part's own axes and points are drawn
            InterfaceKind::Axis => {
                let dash = Some((8.0 * upp, 4.0 * upp));
                push_path(set, offered_axis(&frame).into_iter(), color, dash);
            }
            InterfaceKind::Point => {
                for u in crate::refgeom_view::cross(doc, upp) {
                    set.push(f(frame[0] - u), f(frame[0] + u), color);
                }
            }
        }
    }
    for set in [plain, strong] {
        if !set.segments.is_empty() {
            out.lines.push(set);
        }
    }
}

/// Sketches outside their editing session, as they show in the
/// model: in their definition colours, highlighted when hovered or
/// selected.
fn model_sketches(out: &mut Built, doc: &OpenDocument, theme: &Theme, camera: &Camera, upp: f64) {
    let editing = doc.sketch_at_work().and_then(|s| s.sketch.as_ref());
    // as wide as the sketch open's curves (thinner and fainter, they
    // could not be found to pick)
    let k = doc.sketch_look.line_scale() as f32;
    let (width, lit_width) = (
        doc.sketch_look.line as f32,
        doc.sketch_look.line_lit() as f32,
    );
    let on_top = |set: &mut LineSet| set.on_top = true;
    let mut set = Strokes::shown(width, |_| {});
    let mut strong = LineSet::new(lit_width);
    // Through the solid: a feature's sketch is usually under or inside
    // what it made.
    let mut faint = Strokes::new(1.4 * k, on_top);
    // A sketch the moment is about is seen through the model, wherever
    // it is: selected or hovered, lit, a sketch
    // or a curve of it; one a running tool uses, making or editing a
    // feature, in its own colours. Only shown, it is seen through the
    // model fainter (`behind`).
    let mut through = LineSet::new(lit_width);
    through.on_top = true;
    let mut used = Strokes::shown(width, on_top);
    // A sketch shown is seen through the model too, fainter where the
    // model is in front of it, so it reads as inside or behind: each curve again, faded, drawn only where the model
    // hides it.
    let mut behind = Strokes::shown(width, |set| set.behind_model = true);
    let through_model = |c: Rgba| fade(c, 0.7);
    // Their points, a dot each, to be seen before the pointer is on them;
    // their curves' ends too while a tool takes points.
    let mut dots = Dots::new(doc.sketch_look.point_radius(false), camera, upp);
    let dot_ends =
        doc.feature_tool.is_some() && doc.view_takes().looks_for(cad_tools::Kind::Vertex);
    let given = tool_refs(doc);
    // a tool on its contract: every sketch, region, curve and point it
    // picked, the one selected in its box apart
    let sketch_picks = contract_picks(doc, |e| {
        use cad_tools::Element as E;
        matches!(
            e,
            E::Sketch | E::Region | E::Curve { .. } | E::SketchPoint { .. }
        )
    });
    // the entry selected in a tool's box: the selection's colour at full
    // strength and wider; while one is, the tool's other picks softer
    let mut chosen_set = LineSet::new(5.0);
    chosen_set.on_top = true;
    let has_choice = doc
        .feature_tool
        .as_ref()
        .and_then(|t| t.contract.as_ref())
        .is_some_and(|on| on.selected.is_some());
    let soft = |c: Rgba| if has_choice { fade(c, 0.3) } else { c };
    // those whose row in its panel the pointer is on
    let pointed: Vec<ElementRef> = pointed_picks(doc)
        .iter()
        .map(|p| crate::tool_bind::wire(&p.at))
        .collect();
    // what the running tool holds in its boxes, each in its box's colour:
    // one source for every drawer (`tool_lit::Held`, DON'T DELETE ME). Held curves and points are drawn last, over
    // everything this draws, so nothing hides them.
    let held = crate::tool_lit::Held::of(doc, theme);
    let mut held_set = LineSet::new(3.0);
    held_set.on_top = true;
    // which show faded, once for them all
    let faded = doc.faded_sketches();
    // a tool on its contract whose box taking clicks takes no construction
    // curves: they are not there for it (`Picks::reference`), so the sketch
    // hovered whole and the entry chosen in its box light its own curves alone,
    // never a curve's control polygon
    let past_reference = doc
        .feature_tool
        .as_ref()
        .is_some_and(|t| t.contract.is_some())
        && !doc.view_takes().takes_construction();
    // what is selected of each object, read once: each sketch, region
    // and curve asked the whole selection, every frame (a whole part's
    // faces selected and a hundred sketches shown: 11 ms a frame)
    let mut chosen: std::collections::HashMap<&ObjectName, Vec<Option<&ElementName>>> =
        std::collections::HashMap::new();
    for i in &doc.selection.items {
        chosen
            .entry(&i.object)
            .or_default()
            .push(i.element.as_ref());
    }
    let nothing = Vec::new();
    // a held curve dragged while its tool runs in Freeform:
    // the Curves as their editor has them, a step behind the pointer, not
    // as the document last heard; so too the curves Move/Copy Bodies carries
    // with its bodies, where its values put them
    let carried = doc.carried.as_ref().and(doc.curves_session.as_ref());
    let tweaked = match (doc.tweak_session().or(carried), &doc.editor) {
        (Some(s), Some(e)) => doc
            .free_curves()
            .map(|c| (c, (e.model.state.clone(), s.frame))),
        _ => None,
    };
    for (name, (state, frame)) in &doc.sketches {
        if Some(name) == editing {
            continue;
        }
        let (state, frame) = match &tweaked {
            Some((c, (s, f))) if *c == name => (s, f),
            _ => (state, frame),
        };
        if !doc.sketch_shown(name) {
            // A picked face's sketch: there, faded, not in the way; its
            // reference geometry fainter still. Its curves only: a
            // sketch's dimensions and relations show in it open, never
            // outside.
            if faded.contains(name) {
                let plane = Plane(*frame);
                let model = cad_sketch::SketchModel::new(state.clone());
                // in the context grey, not the defined sketch's black,
                // which reads as the model's edges
                for g in state.geometry.iter().filter(|g| !model.is_internal(g.id)) {
                    let color = fade(
                        theme.cad.sketch_context,
                        if g.construction { 0.35 } else { 0.7 },
                    );
                    push_curve(
                        faint.of(g.construction),
                        &plane,
                        &g.geometry,
                        g.construction,
                        color,
                        upp,
                    );
                }
            }
            continue;
        }
        let plane = Plane(*frame);
        // its regions' own: a 3D sketch's frame is the view's
        let filled = Plane(doc.region_frame(name).unwrap_or(*frame));
        // the Curves' curves hidden one by one (Freeform)
        let hidden_curves = if doc.free_curves() == Some(name) {
            doc.hidden_whole(state)
        } else {
            Default::default()
        };
        // Freeform's Curves in their own look, a tool running or not
        let free_look;
        let theme = if doc.free_curves() == Some(name) {
            free_look = curves_look(doc, theme);
            &*free_look
        } else {
            theme
        };
        // a copy of another part's: nothing holds its curves, so in a sketch's
        // colours it would read as one to finish
        let copy_look;
        let theme = if crate::app_state::interface::copy_of(doc, name).is_some() {
            let mut t = theme.clone();
            t.cad.sketch_under_constrained = theme.cad.interface;
            t.cad.sketch_fully_constrained = theme.cad.interface;
            copy_look = t;
            &copy_look
        } else {
            theme
        };
        let model = cad_sketch::SketchModel::new(state.clone());
        let classes: std::collections::HashMap<_, _> =
            cad_sketch::dof::classify(&model).into_iter().collect();
        let mine = chosen.get(name).unwrap_or(&nothing);
        // The sketch itself, not a region of it.
        // (a tool on its contract lights what it picked, not the selection
        // it started from)
        let selected = mine.iter().any(Option::is_none)
            && !doc
                .feature_tool
                .as_ref()
                .is_some_and(|t| t.contract.is_some());
        // Picked in the model fills; a running extrude's picks show as its
        // see-through preview instead (a fill under it tints it all), and
        // only the hovered region fills, to say what a click changes.
        let tool = doc.tool_sketch().is_some_and(|s| s == name);
        // An extrude waiting for its input picks regions of any sketch.
        let pending = doc
            .feature_tool
            .as_ref()
            .is_some_and(|t| matches!(t.target, crate::feature_edit::Target::Pending));
        // its regions a tool on its contract picked: filled, the one
        // selected in its box fuller
        if let Some(regions) = doc.regions.get(name) {
            for (r, chosen) in sketch_picks.iter().filter(|(r, _)| &r.object == name) {
                if let Some(i) =
                    crate::app_state::region_index(&r.element).filter(|i| *i < regions.len())
                {
                    out.fills.push(FillSet {
                        triangles: regions
                            .triangles(i)
                            .iter()
                            .map(|t| t.map(|p| filled.at(p)))
                            .collect(),
                        color: match (pointed.contains(r), *chosen, has_choice) {
                            (true, ..) => theme.cad.face_preselected,
                            (_, true, _) => fade(theme.cad.face_selected, 0.9),
                            (_, false, true) => fade(theme.cad.face_selected, 0.2),
                            (_, false, false) => fade(theme.cad.face_selected, 0.45),
                        },
                        on_top: false,
                    });
                }
            }
        }
        let on_contract = doc
            .feature_tool
            .as_ref()
            .is_some_and(|t| t.contract.is_some());
        // a tool on its contract: the region under the pointer where a
        // click takes it (the hover found it so), filled to say what a
        // click changes
        if on_contract
            && let Some(regions) = doc.regions.get(name)
            && let Some((o, e)) = doc.hover_element.as_ref()
            && o == name
            && let Some(i) = crate::app_state::region_index(e).filter(|i| *i < regions.len())
        {
            // a letter in Extrude: its whole text, as a click takes it
            let extrude = doc
                .feature_tool
                .as_ref()
                .is_some_and(|t| t.kind == crate::feature_edit::ToolKind::Extrude);
            let lit = match extrude.then(|| regions.text_of(state, i)).flatten() {
                Some(n) => regions.of_text(state, n),
                None => vec![i],
            };
            for i in lit {
                out.fills.push(FillSet {
                    triangles: regions
                        .triangles(i)
                        .iter()
                        .map(|t| t.map(|p| filled.at(p)))
                        .collect(),
                    color: theme.cad.face_preselected,
                    on_top: false,
                });
            }
        }
        if let Some(regions) = doc.regions.get(name)
            && (doc.feature_tool.is_none() || tool || pending)
            && !on_contract
        {
            for i in 0..regions.len() {
                let element = region_element(i);
                let picked = !tool && mine.contains(&Some(&element));
                let hot = doc
                    .hover_element
                    .as_ref()
                    .is_some_and(|(o, e)| o == name && *e == element);
                if picked || hot {
                    out.fills.push(FillSet {
                        triangles: regions
                            .triangles(i)
                            .iter()
                            .map(|t| t.map(|p| filled.at(p)))
                            .collect(),
                        color: if picked {
                            fade(theme.cad.face_selected, 0.45)
                        } else {
                            theme.cad.face_preselected
                        },
                        on_top: false,
                    });
                }
            }
        }
        let hovered = doc.hover.as_ref() == Some(name);
        let in_use = doc.tool_uses_sketch(name);
        // A sketch a tool on its contract picked, whole or by its
        // regions: lit as a selected one; the one selected in its box
        // apart.
        // its curves lit in the colour of the box holding it, its
        // construction curves not: they are no profile (an axis among them
        // lights in its own box's colour, `held`)
        let profile_lit = held.profile(name);
        let whole_chosen = sketch_picks
            .iter()
            .any(|(r, c)| *c && &r.object == name && r.element.as_str().is_empty());
        // the sketch selected in a tool's box, whole: its regions filled,
        // through the model, so it reads apart from the rest
        if whole_chosen && let Some(regions) = doc.regions.get(name) {
            for i in (0..regions.len()).filter(|i| regions.offers(*i)) {
                out.fills.push(FillSet {
                    triangles: regions
                        .triangles(i)
                        .iter()
                        .map(|t| t.map(|p| filled.at(p)))
                        .collect(),
                    color: fade(theme.cad.face_selected, 0.45),
                    on_top: true,
                });
            }
        }
        // Its curves picked (in the model, or a boundary's or fill's), and
        // the one under the cursor: a curve of the Curves joined to others
        // whole, as a click takes it.
        // (A boundary's are drawn in their direction's colour, `build`.)
        let mut hot_curves: Vec<ElementName> = match &doc.hover_element {
            Some((o, e)) if o == name => doc.joined_elements(o, e),
            _ => vec![],
        };
        // and what a click with the keys held would take of it (its run,
        // the sketch, those alike)
        hot_curves.extend(
            hover_set(doc)
                .filter(|i| &i.object == name)
                .filter_map(|i| i.element.clone()),
        );
        let curve = |g: &cad_sketch::GeometryItem| -> (bool, bool, bool) {
            let element = format!("Geo{}", g.id.0);
            // picked in the model, or a tool's
            let selected = doc.feature_tool.is_none()
                && mine
                    .iter()
                    .any(|e| e.is_some_and(|e| e.as_str() == element));
            let picked = selected
                || doc.feature_tool.as_ref().is_some_and(|t| match &t.target {
                    crate::feature_edit::Target::Edges(edges) => edges
                        .iter()
                        .any(|e| &e.object == name && e.element.as_str() == element),
                    crate::feature_edit::Target::Directions(d) => d
                        .first
                        .iter()
                        .chain(&d.second)
                        .any(|c| &c.curve.object == name && c.curve.element.as_str() == element),
                    _ => false,
                })
                || given
                    .iter()
                    .any(|r| &r.object == name && r.element.as_str() == element)
                || sketch_picks
                    .iter()
                    .any(|(r, _)| &r.object == name && r.element.as_str() == element);
            let hot = hot_curves.iter().any(|e| e.as_str() == element);
            (picked, hot, selected)
        };
        for g in &state.geometry {
            // A curve's control points and knots are its own to edit, in
            // its sketch; a curve of the Curves hidden by
            // itself is not drawn
            if model.is_internal(g.id) || hidden_curves.contains(&g.id) {
                continue;
            }
            let (picked, hot, chosen) = curve(g);
            let looked_past = past_reference && g.construction;
            let hovered = hovered && !looked_past;
            let thin = draws_thin(classes.get(&g.id).copied(), g.construction, false);
            // held in a box: its box's colour, over everything, whatever
            // else it is (DON'T DELETE ME: `tool_lit::Held`)
            if editing.is_none()
                && let Some(h) = held.lit(name, &format!("Geo{}", g.id.0))
            {
                let to = if h.chosen {
                    &mut chosen_set
                } else {
                    &mut held_set
                };
                push_curve(to, &plane, &g.geometry, g.construction, h.color, upp);
                continue;
            }
            if editing.is_some() {
                // Another sketch than the one open: dimmed, there to snap,
                // relate and project to; what of
                // it is hovered or selected lit where it is drawn, not at
                // its projection, dimmed as the open sketch lights
                // another's, being theirs; picked whole (its
                // row), to project, all of it.
                let chosen = chosen || selected;
                if chosen || hot {
                    let color = if chosen {
                        theme.cad.sketch_selected
                    } else {
                        theme.cad.sketch_preselected
                    };
                    let color = color.with_alpha(color.a * 0.55);
                    push_curve(
                        &mut through,
                        &plane,
                        &g.geometry,
                        g.construction,
                        color,
                        upp,
                    );
                    continue;
                }
                let color = shown_color(theme, classes.get(&g.id).copied(), g.construction);
                let color = fade(color, OTHER_SKETCH);
                push_curve(
                    set.of(thin),
                    &plane,
                    &g.geometry,
                    g.construction,
                    color,
                    upp,
                );
                push_curve(
                    behind.of(thin),
                    &plane,
                    &g.geometry,
                    g.construction,
                    through_model(color),
                    upp,
                );
                continue;
            }
            let as_profile = profile_lit.filter(|_| !g.construction);
            // the curve under the pointer lit as a hover over its profile's
            // colour: a line of the profile is what Revolve's axis takes, and
            // drawn as the profile it lit nothing
            let color = if selected {
                theme.cad.sketch_selected
            } else if hot {
                theme.cad.sketch_preselected
            } else if let Some(h) = as_profile {
                h.color
            } else if picked {
                soft(theme.cad.sketch_selected)
            } else if hovered || hot {
                theme.cad.sketch_preselected
            } else if in_use {
                // a feature's, while it is made or edited: grey, apart
                // from the model's edges; its
                // construction lines dashed and thinner, no fainter: a
                // plane's second reference is looked for among them
                theme.cad.sketch_context
            } else {
                shown_color(theme, classes.get(&g.id).copied(), g.construction)
            };
            let lit = hovered || as_profile.is_some() || picked || hot;
            // the entry selected in a tool's box: wider, over the rest
            let apart = !looked_past
                && (whole_chosen
                    || sketch_picks.iter().any(|(r, c)| {
                        *c && &r.object == name && r.element.as_str() == format!("Geo{}", g.id.0)
                    }));
            if apart {
                push_curve(
                    &mut chosen_set,
                    &plane,
                    &g.geometry,
                    g.construction,
                    theme.cad.sketch_selected,
                    upp,
                );
                continue;
            }
            let target = if selected || chosen || hovered || hot || (in_use && lit) {
                &mut through
            } else if in_use {
                used.of(thin)
            } else if lit {
                &mut strong
            } else {
                set.of(thin)
            };
            push_curve(target, &plane, &g.geometry, g.construction, color, upp);
            // not over everything already: seen through the model, fainter
            if !(selected || chosen || hovered || hot || in_use) {
                push_curve(
                    behind.of(thin && !lit),
                    &plane,
                    &g.geometry,
                    g.construction,
                    through_model(color),
                    upp,
                );
            }
        }
        // Its points hovered, selected or given a tool: a
        // ring, as another sketch's are in a sketch open, there where it
        // is drawn.
        if editing.is_some() {
            for g in state
                .geometry
                .iter()
                .filter(|g| !model.is_internal(g.id) && !hidden_curves.contains(&g.id))
            {
                if let Geometry::Point { at } = g.geometry {
                    let color = shown_color(theme, classes.get(&g.id).copied(), g.construction);
                    dots.shown(plane.world(at), color, (1.0 - OTHER_SKETCH) as f32, theme);
                }
            }
            let lit =
                !mine.is_empty() || doc.hover_element.as_ref().is_some_and(|(o, _)| o == name);
            for g in state
                .geometry
                .iter()
                .filter(|g| lit && !model.is_internal(g.id))
            {
                for (pos, at) in crate::app_state::drawn_points(g) {
                    let element = crate::app_state::drawn_element(g.id, Some(pos));
                    let selected = mine.iter().any(|e| e.is_some_and(|e| *e == element));
                    let hot = doc
                        .hover_element
                        .as_ref()
                        .is_some_and(|(o, e)| o == name && *e == element);
                    if !(selected || hot) {
                        continue;
                    }
                    let ring = Geometry::Circle {
                        center: at,
                        radius: 4.0 * upp,
                    };
                    let color = if selected {
                        theme.cad.sketch_selected
                    } else {
                        theme.cad.sketch_preselected
                    };
                    let color = color.with_alpha(color.a * 0.55);
                    push_curve(&mut through, &plane, &ring, false, color, upp);
                }
            }
            continue;
        }
        let points = state
            .geometry
            .iter()
            .filter(|g| !model.is_internal(g.id) && !hidden_curves.contains(&g.id))
            .flat_map(|g| {
                let points = crate::app_state::sketch_points(g).into_iter();
                points.map(move |(r, at)| (g, r, at))
            });
        // the pixels dotted already: two curves' ends that meet are one dot
        let mut dotted = std::collections::HashSet::new();
        for (g, r, at) in points {
            let Some(element) = r.element() else { continue };
            if (dot_ends || matches!(g.geometry, Geometry::Point { .. }))
                && dotted.insert(at.map(|v| (v / upp).round() as i64))
            {
                let at = plane.world(at);
                if selected {
                    dots.over(at, theme.cad.sketch_selected);
                } else if hovered {
                    dots.over(at, theme.cad.sketch_preselected);
                } else if in_use {
                    dots.over(at, theme.cad.sketch_context);
                } else {
                    let color = shown_color(theme, classes.get(&g.id).copied(), g.construction);
                    dots.shown(at, color, 0.0, theme);
                }
            }
            let is = |o: &ObjectName, e: &ElementName| o == name && *e == element;
            let selected = doc.feature_tool.is_none() && mine.contains(&Some(&element));
            // held in a box: ringed in its box's colour, over everything
            // (DON'T DELETE ME: `tool_lit::Held`)
            if let Some(h) = held.lit(name, element.as_str()) {
                let ring = Geometry::Circle {
                    center: at,
                    radius: if h.chosen { 6.0 } else { 4.0 } * upp,
                };
                let to = if h.chosen {
                    &mut chosen_set
                } else {
                    &mut held_set
                };
                push_curve(to, &plane, &ring, false, h.color, upp);
                continue;
            }
            let picked = selected || given.iter().any(|r| is(&r.object, &r.element));
            let hot = doc.hover_element.as_ref().is_some_and(|(o, e)| is(o, e));
            if !(picked || hot) {
                continue;
            }
            let ring = Geometry::Circle {
                center: at,
                radius: 4.0 * upp,
            };
            let color = if picked {
                theme.cad.sketch_selected
            } else {
                theme.cad.sketch_preselected
            };
            push_curve(&mut through, &plane, &ring, false, color, upp);
        }
    }
    let sets = faint.sets().into_iter().chain(set.sets());
    let sets = sets.chain([strong]).chain(behind.sets()).chain(used.sets());
    let sets = sets.chain([dots.behind, dots.front, dots.over]);
    for set in sets.chain([through, held_set, chosen_set]) {
        if !set.is_empty() {
            out.lines.push(set);
        }
    }
}

/// The running tool's picks whose row in its panel the pointer is on.
fn pointed_picks(doc: &OpenDocument) -> Vec<cad_tools::Pick> {
    let Some(t) = doc.feature_tool.as_ref() else {
        return vec![];
    };
    t.contract
        .as_ref()
        .map(|on| on.pointed_picks(&crate::tool_bind::options_of(t)).to_vec())
        .unwrap_or_default()
}

/// Whether the pointer is on one of them.
fn row_pointed(doc: &OpenDocument) -> bool {
    !pointed_picks(doc).is_empty() || pointed_pick(doc).is_some()
}

/// The pick whose row in the Mate tool's or a component pattern's panel the
/// pointer is on, while that tool still holds it.
pub(crate) fn pointed_pick(doc: &OpenDocument) -> Option<&cad_core::assembly::MateRef> {
    let v = doc.assembly.as_ref()?;
    v.pointed_pick.as_ref().filter(|r| {
        v.mate.as_ref().is_some_and(|t| t.picks.contains(r))
            || v.pattern
                .as_ref()
                .is_some_and(|t| t.along.iter().chain(t.second_picked()).any(|x| x == *r))
    })
}

/// What a tool on its contract has picked of the kinds `kind` takes, each
/// with whether it is the entry selected in its box.
fn contract_picks(
    doc: &OpenDocument,
    kind: impl Fn(cad_tools::Element) -> bool,
) -> Vec<(ElementRef, bool)> {
    let Some(t) = doc.feature_tool.as_ref() else {
        return vec![];
    };
    let Some(on) = &t.contract else {
        return vec![];
    };
    let o = crate::tool_bind::options_of(t);
    on.lit(&o)
        .filter(|(p, _)| kind(p.element))
        .map(|(p, chosen)| (crate::tool_bind::wire(&p.at), chosen))
        .collect()
}

/// What the running tool was given that may be a sketch's curve or point,
/// or a reference axis or point: Plane's references, an axis's or a
/// point's, a move's.
pub(crate) fn tool_refs(doc: &OpenDocument) -> Vec<&ElementRef> {
    let Some(t) = doc.feature_tool.as_ref() else {
        return vec![];
    };
    let mut out: Vec<&ElementRef> = t.plane_refs().iter().collect();
    match t.op.as_ref() {
        Some(crate::feature_ops::Op::RefGeom(g)) => out.extend(g.refs.iter().map(|(r, _)| r)),
        Some(crate::feature_ops::Op::Bodies(b)) => {
            let m = &b.moving;
            out.extend(
                [&m.from, &m.to, &m.centre, &m.axis, &m.along]
                    .into_iter()
                    .flatten(),
            );
        }
        _ => {}
    }
    out
}

/// Sketch-space to world, f32 for the renderer.
struct Plane([DVec3; 4]);

impl Plane {
    fn at(&self, p: Point2) -> [f32; 3] {
        self.world(p).as_vec3().to_array()
    }

    fn world(&self, p: Point2) -> DVec3 {
        let [o, x, y, _] = self.0;
        o + x * p[0] + y * p[1]
    }
}

/// Straight pieces of a curve, fine enough at the current zoom.
pub fn polyline(g: &Geometry, upp: f64) -> Vec<Point2> {
    let arc = |c: Point2, r: f64, a0: f64, sweep: f64| -> Vec<Point2> {
        // about one segment per 4 px of arc length
        let n = ((r * sweep.abs()) / (4.0 * upp)).ceil().clamp(8.0, 256.0) as usize;
        (0..=n)
            .map(|i| {
                let a = a0 + sweep * i as f64 / n as f64;
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            })
            .collect()
    };
    match g {
        Geometry::Point { at } => vec![*at],
        Geometry::Line { start, end } => vec![*start, *end],
        Geometry::Circle { center, radius } => arc(*center, *radius, 0.0, std::f64::consts::TAU),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let mut sweep = end_angle - start_angle;
            if sweep <= 0.0 {
                sweep += std::f64::consts::TAU;
            }
            arc(*center, *radius, *start_angle, sweep)
        }
        // about one segment per 4 px along the major radius
        Geometry::Ellipse { major_radius, .. } | Geometry::EllipticalArc { major_radius, .. } => {
            let step =
                (4.0 * upp / major_radius.max(1e-9)).clamp(std::f64::consts::TAU / 512.0, 0.2);
            cad_sketch::ellipse::points(g, step)
        }
        Geometry::BSpline { .. } => cad_sketch::spline::points(g),
    }
}

/// Pushes `points` as a polyline, dashed (`on`, `off` in sketch units) or not.
fn push_polyline(
    set: &mut LineSet,
    plane: &Plane,
    points: &[Point2],
    color: Rgba,
    dash: Option<(f64, f64)>,
) {
    push_path(set, points.iter().map(|p| plane.world(*p)), color, dash);
}

/// Every sketch curve the view draws goes through here: construction
/// geometry dashes, whatever the curve and whichever tool made it.
fn push_curve(
    set: &mut LineSet,
    plane: &Plane,
    geometry: &Geometry,
    construction: bool,
    color: Rgba,
    upp: f64,
) {
    let dash = construction.then_some((8.0 * upp, 4.0 * upp));
    push_polyline(set, plane, &polyline(geometry, upp), color, dash);
}

/// A point as a ring of `radius` round it, so it shows as a curve does;
/// any other geometry as it is.
fn ring_or_curve(g: &Geometry, radius: f64) -> Geometry {
    match *g {
        Geometry::Point { at } => Geometry::Circle { center: at, radius },
        ref g => g.clone(),
    }
}

/// The Curves' look in Freeform: their curves and points in `free_curve`
/// whatever their relations leave free, selected in the model's selection
/// colour as every selection in the model is (in a sketch's colours every
/// curve read as selected). Anything else, a sketch open, as the theme has
/// it.
pub fn curves_look<'a>(doc: &OpenDocument, theme: &'a Theme) -> std::borrow::Cow<'a, Theme> {
    if !doc.is_free() || doc.session().is_some() {
        return std::borrow::Cow::Borrowed(theme);
    }
    let mut t = theme.clone();
    t.cad.sketch_under_constrained = theme.cad.free_curve;
    t.cad.sketch_fully_constrained = theme.cad.free_curve;
    t.cad.sketch_selected = theme.cad.edge_selected;
    std::borrow::Cow::Owned(t)
}

/// Whether a curve draws thin ([`SketchLook::CONSTRUCTION`]): construction
/// geometry, unless its colour says something of it, which a thin line would
/// say faintly: over-defined, or a copy of the model's.
///
/// [`SketchLook::CONSTRUCTION`]: crate::sketch_edit::SketchLook::CONSTRUCTION
fn draws_thin(state: Option<GeometryState>, construction: bool, copy: bool) -> bool {
    construction && !copy && state != Some(GeometryState::Conflicting)
}

/// Curves drawn in one look, those that draw thin ([`draws_thin`]) apart and
/// under the rest, each set being one width.
struct Strokes {
    full: LineSet,
    thin: LineSet,
}

impl Strokes {
    /// Curves `width` wide, their sets as `look` makes them.
    fn new(width: f32, look: impl Fn(&mut LineSet)) -> Self {
        let set = |width| {
            let mut set = LineSet::new(width);
            look(&mut set);
            set
        };
        Strokes {
            full: set(width),
            thin: set(width * crate::sketch_edit::SketchLook::CONSTRUCTION as f32),
        }
    }

    /// As [`Self::new`], of a sketch not open: its construction lines not
    /// as thin beside its curves as an open one's, there being no points
    /// or relations round them to find them by.
    fn shown(width: f32, look: impl Fn(&mut LineSet)) -> Self {
        let mut strokes = Self::new(width, look);
        strokes.thin.width_px = width * 0.75;
        strokes
    }

    fn of(&mut self, thin: bool) -> &mut LineSet {
        if thin { &mut self.thin } else { &mut self.full }
    }

    fn sets(self) -> [LineSet; 2] {
        [self.thin, self.full]
    }
}

/// How strong another sketch than the one open is drawn, of what it is
/// with none open.
const OTHER_SKETCH: f64 = 0.6;

/// The points of the sketches not open: a dot each, as big as a point of
/// the sketch open (Settings' Point size), facing the view. Each dot's
/// pieces lie over one another at its middle, so its colours are opaque: a
/// see-through one would be darker there.
struct Dots {
    /// Where nothing hides them.
    front: LineSet,
    /// Where the model does (`LineSet::behind_model`).
    behind: LineSet,
    /// Over everything: a sketch the moment is about.
    over: LineSet,
    /// The dot's outline from its middle, model units: a ring as wide as
    /// its radius, half its radius out.
    ring: [DVec3; Dots::PIECES],
    /// Towards the eye, so a face the point lies on hides none of its dot.
    lift: DVec3,
}

impl Dots {
    const PIECES: usize = 12;

    /// Dots `radius` pixels in radius, as `camera` sees them.
    fn new(radius: f64, camera: &Camera, upp: f64) -> Self {
        let (right, up, _) = camera.basis();
        let set = || LineSet::new(radius as f32);
        let (mut behind, mut over) = (set(), set());
        behind.behind_model = true;
        over.on_top = true;
        Dots {
            front: set(),
            behind,
            over,
            ring: std::array::from_fn(|i| {
                let (sin, cos) = (std::f64::consts::TAU * i as f64 / Self::PIECES as f64).sin_cos();
                (right * cos + up * sin) * (radius / 2.0 * upp)
            }),
            lift: camera.direction() * (2.0 * radius * upp),
        }
    }

    fn push(set: &mut LineSet, ring: &[DVec3], at: DVec3, color: Rgba) {
        let p = |i: usize| (at + ring[i % ring.len()]).as_vec3().to_array();
        for i in 0..ring.len() {
            set.push(p(i), p(i + 1), color);
        }
    }

    /// A dot of a sketch shown, `back` of the way to the faces' colour, and
    /// further where the model hides it.
    fn shown(&mut self, at: DVec3, color: Rgba, back: f32, theme: &Theme) {
        let at = at + self.lift;
        let face = theme.cad.face;
        let front = color.mix(face, back);
        Self::push(&mut self.front, &self.ring, at, front);
        Self::push(&mut self.behind, &self.ring, at, front.mix(face, 0.3));
    }

    /// A dot over everything.
    fn over(&mut self, at: DVec3, color: Rgba) {
        Self::push(&mut self.over, &self.ring, at, color);
    }
}

/// The colour of a geometry of a sketch not open: [`state_color`], but its
/// construction lines opaque and half way to the curves' colour. Fainter
/// they could not be found on a face to pick, in any theme; in the sketch open they stay faint, where they
/// distracted from the curves.
fn shown_color(theme: &Theme, state: Option<GeometryState>, construction: bool) -> Rgba {
    let own = state_color(theme, state, construction);
    if construction && state != Some(GeometryState::Conflicting) {
        own.with_alpha(1.0)
            .mix(theme.cad.sketch_fully_constrained, 0.5)
    } else {
        own
    }
}

/// The colour of a geometry by its solver state.
pub fn state_color(theme: &Theme, state: Option<GeometryState>, construction: bool) -> Rgba {
    let cad = &theme.cad;
    match state {
        Some(GeometryState::Conflicting) => cad.sketch_conflicting,
        _ if construction => cad.sketch_construction,
        Some(GeometryState::FullyConstrained) => cad.sketch_fully_constrained,
        _ => cad.sketch_under_constrained,
    }
}

/// The colour of the sketch's own geometry: the solver's verdict where it
/// finds fault, else what it holds to the model (gone; or
/// kept on it, apart from the edges it lies on), else its
/// state.
pub fn own_color(
    theme: &Theme,
    state: Option<GeometryState>,
    construction: bool,
    lost: bool,
    held: bool,
) -> Rgba {
    match state {
        Some(GeometryState::Conflicting) => state_color(theme, state, construction),
        _ if lost => theme.cad.sketch_missing,
        _ if held => theme.cad.sketch_external,
        _ => state_color(theme, state, construction),
    }
}

/// The colour of what a tool is drawing, before the click that places it:
/// construction lines (a curve's control polygon) as they will be.
fn preview_color(theme: &Theme, construction: bool) -> Rgba {
    if construction {
        theme.cad.sketch_construction
    } else {
        theme.cad.sketch_preview
    }
}

/// Geometry a hovered or selected relation or dimension ties.
pub fn constraint_geos(e: &Editor, id: ConstraintId) -> Vec<GeoId> {
    e.constraint(id)
        .map(|c| {
            [Some(c.first), c.second, c.third]
                .into_iter()
                .flatten()
                .map(|r| r.geo)
                .filter(|g| !g.is_axis())
                .collect()
        })
        .unwrap_or_default()
}

/// Where a dimension sits: where it was placed, or a default outside.
pub fn placement(e: &Editor, id: ConstraintId, spec: &DimSpec) -> Option<Point2> {
    e.dim_placement(id, spec)
}

/// Colour of a dimension: conflicting red, driven grey, else the
/// dimension colour; one the others already hold (redundant) as it would
/// be, faded ([`REDUNDANT_FADE`]): no fault.
pub fn dimension_color(theme: &Theme, e: &Editor, id: ConstraintId, driving: bool) -> Rgba {
    let solve = &e.model.state.solve;
    let color = if solve.conflicting.contains(&id) {
        return theme.cad.sketch_conflicting;
    } else if constraint_geos(e, id).iter().any(|g| e.curve_lost(*g)) {
        // to a curve its template no longer has
        return theme.cad.sketch_missing;
    } else if !driving {
        theme.cad.sketch_dimension_reference
    } else {
        theme.cad.sketch_dimension
    };
    if is_redundant(solve, id) {
        color.with_alpha(color.a * REDUNDANT_FADE)
    } else {
        color
    }
}

/// How much of its colour's strength a relation or dimension the others
/// already hold keeps: drawn as any other, a little faded, never a warning.
pub const REDUNDANT_FADE: f32 = 0.55;

/// Whether the solver names `id` as held already by the others, wholly or in
/// part.
pub fn is_redundant(solve: &cad_protocol::sketch::SolveReport, id: ConstraintId) -> bool {
    solve.redundant.contains(&id) || solve.partially_redundant.contains(&id)
}

fn push_dimension(
    lines: &mut LineSet,
    fills: &mut Vec<FillSet>,
    plane: &Plane,
    layout: &dimension::DimLayout,
    color: Rgba,
    upp: f64,
) {
    use cad_sketch::geometry as g;
    for [a, b] in &layout.lines {
        lines.push(plane.at(*a), plane.at(*b), color);
    }
    for &(c, r, a0, sweep) in &layout.arcs {
        let pts = polyline(
            &Geometry::Arc {
                center: c,
                radius: r,
                start_angle: a0,
                end_angle: a0 + sweep,
            },
            upp,
        );
        push_polyline(lines, plane, &pts, color, None);
    }
    // through the model with their lines, or behind it with them
    let mut arrows = FillSet {
        triangles: vec![],
        color,
        on_top: lines.on_top,
    };
    for (tip, dir) in &layout.arrows {
        let back = g::sub(*tip, g::scale(*dir, 9.0 * upp));
        let side = g::scale(g::perp(*dir), 3.2 * upp);
        arrows.triangles.push([
            plane.at(*tip),
            plane.at(g::add(back, side)),
            plane.at(g::sub(back, side)),
        ]);
    }
    if !arrows.triangles.is_empty() {
        fills.push(arrows);
    }
}

/// The dimensions of a sketch a feature being edited uses,
/// as the sketcher draws them: their lines and arrows, and what one hovered
/// or typed measures; `faint` while the pointer is elsewhere, of several
/// sketches. Its curves are the model's own drawing of it
/// (`model_sketches`).
fn pane_dimensions(
    out: &mut Built,
    frame: [DVec3; 4],
    e: &Editor,
    theme: &Theme,
    upp: f64,
    faint: bool,
) {
    let cad = &theme.cad;
    let plane = Plane(frame);
    let hovered = e.hovered();
    let mut dims = LineSet::new(1.1);
    dims.on_top = true;
    // wider than the sketch's curves as the tool holds them, which these
    // lie on
    let mut strong = LineSet::new(e.look.line_lit().max(4.0) as f32);
    strong.on_top = true;
    let mut dim_fills = vec![];
    for (c, spec) in e.dimensions() {
        let Some(layout) = e.dim_layout(c, &spec, upp) else {
            continue;
        };
        let item = SketchItem::Constraint { id: c.id };
        let lit = if e.is_selected(&item) {
            Some(cad.sketch_selected)
        } else if hovered == Some(item) {
            Some(cad.sketch_preselected)
        } else {
            None
        };
        let color = lit.unwrap_or_else(|| {
            let color = dimension_color(theme, e, c.id, c.driving);
            if faint { fade(color, 0.32) } else { color }
        });
        push_dimension(&mut dims, &mut dim_fills, &plane, &layout, color, upp);
        let Some(color) = lit else { continue };
        for geo in constraint_geos(e, c.id) {
            let Some(item) = e.model.geometry(geo) else {
                continue;
            };
            let (shape, construction) = (item.geometry.clone(), item.construction);
            push_curve(&mut strong, &plane, &shape, construction, color, upp);
        }
    }
    out.fills.extend(dim_fills);
    out.lines.push(dims);
    out.lines.push(strong);
}

fn sketch_layers(out: &mut Built, frame: [DVec3; 4], e: &Editor, theme: &Theme, upp: f64) {
    let cad = &theme.cad;
    let plane = Plane(frame);
    let classes = e.classify();
    let hovered = e.hovered();
    let mut hot: Vec<GeoId> = vec![];
    if let Some(SketchItem::Constraint { id }) = hovered {
        hot = constraint_geos(e, id);
    }
    // What the sketch holds to the model that the model no longer has; one hovered (its row in the details) lights what
    // holds to it too.
    let missing = e.model.missing_externals();
    hot.extend(e.hovered_missing_copies());
    // what a click with the keys held would take of the hover: its run, the sketch, those alike
    hot.extend(e.hover_set.iter().filter_map(|i| match i {
        SketchItem::Edge { geo } => Some(*geo),
        _ => None,
    }));
    // a curve joined to others lights with them, as a click takes them
    if let Some(SketchItem::Edge { geo }) = hovered
        && geo.0 >= 0
    {
        let joined = e.joined_with(geo);
        if joined.len() > 1 {
            hot.extend(joined);
        }
    }
    let mut selected_constraint_geos: Vec<GeoId> = e
        .selection
        .iter()
        .filter_map(|i| match i {
            SketchItem::Constraint { id } => Some(constraint_geos(e, *id)),
            _ => None,
        })
        .flatten()
        .collect();
    // a sketch entity selected or pointed at by its base point is all its
    // curves
    for ent in &e.model.state.entities {
        let base = SketchItem::Point {
            geo: ent.base,
            pos: PointPos::Start,
        };
        if e.is_selected(&base) {
            selected_constraint_geos.extend(&ent.curves);
        } else if hovered == Some(base) {
            hot.extend(&ent.curves);
        }
    }

    // The sketch open is what the moment is about: all of it seen
    // through the model, as its points, glyphs and values over the view
    // are. Dimensions under the geometry.
    let mut dims = LineSet::new(1.1);
    dims.on_top = true;
    let mut dim_fills = vec![];
    for (c, spec) in e.dimensions() {
        let Some(layout) = e.dim_layout(c, &spec, upp) else {
            continue;
        };
        let mut color = dimension_color(theme, e, c.id, c.driving);
        let item = SketchItem::Constraint { id: c.id };
        if e.is_selected(&item) {
            color = cad.sketch_selected;
        } else if hovered == Some(item) {
            color = cad.sketch_preselected;
        }
        push_dimension(&mut dims, &mut dim_fills, &plane, &layout, color, upp);
    }
    if let Some(spec) = e.dimension_preview()
        && let Some(cursor) = e.cursor
        && let Some(layout) = dimension::layout(&e.model, &spec, cursor, upp)
    {
        let color = cad
            .sketch_dimension
            .with_alpha(cad.sketch_dimension.a * 0.8);
        push_dimension(&mut dims, &mut dim_fills, &plane, &layout, color, upp);
    }
    out.fills.extend(dim_fills);
    out.lines.push(dims);

    // Geometry: normal, then emphasised (hovered / selected) on top, as
    // wide as Settings' Line width (`SketchLook`).
    let (line, lit) = (e.look.line as f32, e.look.line_lit() as f32);
    let on_top = |set: &mut LineSet| set.on_top = true;
    let mut normal = Strokes::new(line, on_top);
    let mut strong = LineSet::new(lit);
    strong.on_top = true;
    // The model's and other sketches' curves in play, through the solid:
    // drawn where they project into the sketch, which for a curve seen
    // edge-on (a loft's profile from a guide's sketch) is inside it.
    let mut through = LineSet::new(lit);
    through.on_top = true;
    // Curves that show their control points: the control polygon dashed
    // between them; each control point is a point of the
    // sketch, drawn and picked as every point is (`sketch_overlay`'s
    // `point_mark`, Settings' Point size and pick distance).
    // the legs the sketch holds as lines draw as its own;
    // a sketch shown before it had them, dashed here
    let legs: Vec<(GeoId, usize)> = e.model.control_legs().values().copied().collect();
    for (curve, poles) in e.model.control_points() {
        // a curve hidden, its control points with it (Freeform's Curves)
        if e.model.is_hidden(curve) {
            continue;
        }
        let centres: Vec<Point2> = poles
            .iter()
            .filter_map(|g| e.model.point(*g, PointPos::Mid))
            .collect();
        for (k, w) in centres.windows(2).enumerate() {
            if legs.contains(&(curve, k)) {
                continue;
            }
            push_curve(
                normal.of(true),
                &plane,
                &Geometry::Line {
                    start: w[0],
                    end: w[1],
                },
                true,
                cad.sketch_construction,
                upp,
            );
        }
    }
    // Its copies, in the missing colour unless the solver has worse to
    // say of them; those kept on the model in the reference colour.
    let lost_copies = e.model.lost_copies();
    let held_copies = e.model.held_copies();
    for item in &e.model.state.geometry {
        if e.model.is_internal(item.id) || e.model.is_hidden(item.id) {
            continue;
        }
        let edge = SketchItem::Edge { geo: item.id };
        let selected = e.is_selected(&edge) || selected_constraint_geos.contains(&item.id);
        let hover = hovered == Some(edge) || hot.contains(&item.id);
        let state = classes.get(&item.id).copied();
        let (lost, held) = (
            lost_copies.contains(&item.id),
            held_copies.contains(&item.id),
        );
        let mut color = own_color(theme, state, item.construction, lost, held);
        if selected {
            color = cad.sketch_selected;
        } else if hover {
            color = cad.sketch_preselected;
        }
        let set = if selected || hover {
            &mut strong
        } else {
            normal.of(draws_thin(state, item.construction, lost || held))
        };
        push_curve(set, &plane, &item.geometry, item.construction, color, upp);
    }
    // The sketch's axes are not drawn, but one a click would take (a
    // pattern's direction) or picked is lit along the view
    for axis in [GeoId::H_AXIS, GeoId::V_AXIS] {
        let edge = SketchItem::Edge { geo: axis };
        let color = if e.is_selected(&edge) {
            cad.sketch_selected
        } else if hovered == Some(edge) {
            cad.sketch_preselected
        } else {
            continue;
        };
        let far = 5000.0 * upp;
        let (start, end) = if axis == GeoId::H_AXIS {
            ([-far, 0.0], [far, 0.0])
        } else {
            ([0.0, -far], [0.0, far])
        };
        push_curve(
            &mut strong,
            &plane,
            &Geometry::Line { start, end },
            true,
            color,
            upp,
        );
    }
    // References to the model (`state.external`) are not drawn: Project
    // Geometry's copies on top of them are the sketch's own geometry, and
    // a relation drawn to the model shows by its glyph. One the model lost
    // is, where it was, a vertex as a ring: nothing else
    // shows where a relation to it holds, and the model under it has
    // moved on.
    for geo in &missing {
        let Some(item) = e.model.geometry(*geo) else {
            continue;
        };
        let shape = ring_or_curve(&item.geometry, 5.0 * upp);
        if hovered == Some(SketchItem::Edge { geo: *geo }) {
            push_curve(
                &mut strong,
                &plane,
                &shape,
                false,
                cad.sketch_preselected,
                upp,
            );
        } else {
            push_curve(
                normal.of(false),
                &plane,
                &shape,
                false,
                cad.sketch_missing,
                upp,
            );
        }
    }
    // The model underneath where it is in play: the edge a snap took (or
    // whose end, middle or centre it took), or what Project Geometry would
    // bring in; a vertex gets a ring.
    // (Pierce's curve, or a snap's, found where the view draws it is lit
    // there, `model_sketches` or the model's edge, not at its projection)
    let underlay = e
        .project_hover
        .map(cad_sketch::model::underlay_id)
        .or_else(|| match e.snap.filter(|s| s.is_underlay())?.kind {
            SnapKind::Point { geo, .. }
            | SnapKind::OnCurve { geo }
            | SnapKind::Quadrant { geo, .. } => Some(geo),
            _ => None,
        })
        .filter(|_| !e.underlay_in_view);
    if let Some((geo, item)) = underlay.and_then(|geo| Some((geo, e.model.geometry(geo)?))) {
        let shape = ring_or_curve(&item.geometry, 5.0 * upp);
        // another sketch's construction curve dashed, as it is
        let dashed =
            !matches!(item.geometry, Geometry::Point { .. }) && e.is_other_construction(geo);
        push_curve(
            &mut through,
            &plane,
            &shape,
            dashed,
            cad.sketch_preselected,
            upp,
        );
    }
    // The model's and other sketches' curves and points hovered or
    // selected (picked for a dimension or a relation, or with the model
    // key), and what a relation or dimension lit ties of them: lit as the
    // sketch's own are, another sketch's dimmed, being theirs.
    for (shape, selected, theirs, construction) in e.lit_references(4.0 * upp) {
        let color = if selected {
            cad.sketch_selected
        } else {
            cad.sketch_preselected
        };
        let color = if theirs {
            color.with_alpha(color.a * 0.55)
        } else {
            color
        };
        push_curve(&mut through, &plane, &shape, construction, color, upp);
    }
    for (g, construction) in &e.ghost {
        let color = state_color(theme, None, *construction);
        push_curve(
            normal.of(*construction),
            &plane,
            g,
            *construction,
            color,
            upp,
        );
    }
    // What Check Sketch or Exit found: its curves and a ring at the place,
    // in the warning colour
    for shape in e.finding_shapes(7.0 * upp) {
        push_curve(&mut strong, &plane, &shape, false, theme.ui.warning, upp);
    }
    // Curvature combs: thin teeth, their outline over
    // them; under the curves, which are drawn after.
    let mut comb = LineSet::new(1.0);
    comb.on_top = true;
    for teeth in e.comb_teeth().iter() {
        for (base, tip) in teeth {
            push_polyline(
                &mut comb,
                &plane,
                &[*base, *tip],
                cad.curvature_comb.with_alpha(cad.curvature_comb.a * 0.55),
                None,
            );
        }
        let outline: Vec<Point2> = teeth.iter().map(|(_, tip)| *tip).collect();
        push_polyline(&mut comb, &plane, &outline, cad.curvature_comb, None);
    }
    out.lines.push(comb);

    // The tool's preview and the inference guides.
    let mut preview = Strokes::new(2.0, on_top);
    let mut guides = LineSet::new(1.0);
    guides.on_top = true;
    if let Some(t) = &e.tool {
        for p in &t.out.preview {
            match p {
                Preview::Geometry {
                    geometry,
                    construction,
                } => {
                    push_curve(
                        preview.of(*construction),
                        &plane,
                        geometry,
                        *construction,
                        preview_color(theme, *construction),
                        upp,
                    );
                }
                // the model's curves a tool takes, lit as picks are
                Preview::Lit { geometry, picked } => {
                    let color = if *picked {
                        cad.sketch_selected
                    } else {
                        cad.sketch_preselected
                    };
                    push_curve(&mut through, &plane, geometry, false, color, upp);
                }
                // what a trim takes away: dashed, in the warning colour
                Preview::Remove(geometry) => {
                    push_curve(
                        preview.of(false),
                        &plane,
                        geometry,
                        true,
                        cad.sketch_conflicting,
                        upp,
                    );
                }
                // a bridge's comb, as a curve's is drawn
                Preview::Comb(teeth) => {
                    for (base, tip) in teeth {
                        push_polyline(
                            &mut guides,
                            &plane,
                            &[*base, *tip],
                            cad.curvature_comb.with_alpha(cad.curvature_comb.a * 0.55),
                            None,
                        );
                    }
                    let outline: Vec<Point2> = teeth.iter().map(|(_, tip)| *tip).collect();
                    push_polyline(&mut guides, &plane, &outline, cad.curvature_comb, None);
                }
                // a tension arrow's shaft and head; its grip is the overlay's
                Preview::Handle {
                    kind: cad_sketch::tools::HandleKind::Tension { from },
                    at,
                    lit,
                } => {
                    let color = if *lit {
                        cad.sketch_preselected
                    } else {
                        theme.ui.warning
                    };
                    push_arrow(preview.of(false), &plane, *from, *at, color, upp);
                }
                // a G2 or G3 tension's track, the way its ring moves
                Preview::Handle {
                    kind: cad_sketch::tools::HandleKind::Along { way },
                    at,
                    lit,
                } => {
                    let color = if *lit {
                        cad.sketch_preselected
                    } else {
                        theme.ui.warning.with_alpha(theme.ui.warning.a * 0.6)
                    };
                    let r = 18.0 * upp;
                    push_polyline(
                        preview.of(false),
                        &plane,
                        &[
                            [at[0] - way[0] * r, at[1] - way[1] * r],
                            [at[0] + way[0] * r, at[1] + way[1] * r],
                        ],
                        color,
                        Some((3.0 * upp, 3.0 * upp)),
                    );
                }
                Preview::Snap(snap) => {
                    let guide = cad.sketch_snap.with_alpha(0.75);
                    for from in [snap.guides.vertical, snap.guides.horizontal]
                        .into_iter()
                        .flatten()
                    {
                        push_polyline(
                            &mut guides,
                            &plane,
                            &[from, snap.point],
                            guide,
                            Some((4.0 * upp, 4.0 * upp)),
                        );
                    }
                }
                _ => {}
            }
        }
    }
    // a kept bridge selected: its tension arrows while its relations
    // hold, on a plane too
    if e.tool.is_none() {
        for p in cad_sketch::tools::bridge::held_handles(&e.model, &e.selection) {
            if let Preview::Handle {
                kind: cad_sketch::tools::HandleKind::Tension { from },
                at,
                ..
            } = p
            {
                push_arrow(preview.of(false), &plane, from, at, theme.ui.warning, upp);
            }
        }
    }
    out.lines.extend(normal.sets());
    out.lines.push(strong);
    out.lines.push(through);
    out.lines.push(guides);
    out.lines.extend(preview.sets());
}

/// An arrow from `from` to `at`, its head as long as nine pixels.
fn push_arrow(set: &mut LineSet, plane: &Plane, from: Point2, at: Point2, color: Rgba, upp: f64) {
    push_polyline(set, plane, &[from, at], color, None);
    let d = [at[0] - from[0], at[1] - from[1]];
    let l = d[0].hypot(d[1]);
    if l > 1e-12 {
        let (ux, uy) = (d[0] / l, d[1] / l);
        let head = 9.0 * upp;
        let back = [at[0] - ux * head, at[1] - uy * head];
        let side = [-uy * head * 0.55, ux * head * 0.55];
        push_polyline(
            set,
            plane,
            &[
                [back[0] + side[0], back[1] + side[1]],
                at,
                [back[0] - side[0], back[1] - side[1]],
            ],
            color,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_state::SketchSession;
    use cad_core::document::{DocumentState, OriginPlane, Part, PartOrigin, RefPlane};
    use cad_core::ids::DocId;
    use cad_core::selection::SelectionItem;
    use cad_render::overlays::frame_of;
    use glam::DVec3;

    /// Projected arcs drew solid. Construction dashes along the
    /// whole curve, whatever it is made of.
    #[test]
    fn construction_curves_dash_along_their_length() {
        let plane = Plane([DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z]);
        let upp = 0.1;
        for g in [
            Geometry::Circle {
                center: [0.0, 0.0],
                radius: 10.0,
            },
            Geometry::Arc {
                center: [0.0, 0.0],
                radius: 5.0,
                start_angle: 0.0,
                end_angle: 1.5,
            },
            Geometry::Line {
                start: [0.0, 0.0],
                end: [20.0, 0.0],
            },
        ] {
            let length = |set: &LineSet| -> f64 {
                set.segments
                    .iter()
                    .map(|[a, b]| (glam::Vec3::from(*a) - glam::Vec3::from(*b)).length() as f64)
                    .sum()
            };
            let mut solid = LineSet::new(1.0);
            push_curve(&mut solid, &plane, &g, false, Rgba::default(), upp);
            let mut dashed = LineSet::new(1.0);
            push_curve(&mut dashed, &plane, &g, true, Rgba::default(), upp);
            // 8 on, 4 off: about two thirds drawn, in many pieces.
            let ratio = length(&dashed) / length(&solid);
            assert!((ratio - 2.0 / 3.0).abs() < 0.05, "{g:?}: {ratio}");
            let gaps = dashed
                .segments
                .windows(2)
                .filter(|w| glam::Vec3::from(w[0][1]).distance(glam::Vec3::from(w[1][0])) > 1e-4)
                .count();
            assert!(gaps >= 3, "{g:?}: {gaps} gaps");
        }
    }

    fn doc() -> OpenDocument {
        let mut state = DocumentState::default();
        let origin = PartOrigin {
            xy_plane: "XY_Plane".into(),
            xz_plane: "XZ_Plane".into(),
            yz_plane: "YZ_Plane".into(),
            point: "Origin001".into(),
        };
        state.part = Some(Part {
            axes: vec![],
            points: vec![],
            library_step: None,
            name: "Part".into(),
            planes: OriginPlane::ALL
                .into_iter()
                .map(|p| RefPlane::standard(origin.plane(p).clone(), p))
                .collect(),
            origin: Some(origin),
            ..Default::default()
        });
        OpenDocument::new(DocId(1), state)
    }

    fn theme() -> Theme {
        cad_theme::builtin::theme("tokyo-night").unwrap()
    }

    /// Where a feature went wrong lights while its card is open, in the
    /// error colour over everything, and only then.
    #[test]
    fn a_failures_edges_light_while_its_card_is_open() {
        use cad_core::document::{FeatureKind, ObjectStatus, ObjectSummary};
        let mut d = doc();
        let name: cad_core::ids::ObjectName = "Fillet".into();
        d.state.objects.insert(
            name.clone(),
            ObjectSummary {
                name: name.clone(),
                label: "Fillet1".into(),
                kind: FeatureKind::Fillet,
                visible: true,
                status: ObjectStatus::Error {
                    message: cad_words::Text::verbatim("The 6 mm radius does not fit its edge."),
                    summary: Some(cad_words::Text::verbatim("the radius does not fit")),
                    fix: None,
                    detail: "BRep_API: command not done".into(),
                    blame: vec![vec![[10.0, 0.0, 0.0], [10.0, 0.0, 4.0]]],
                },
                feature: Some(name.clone()),
                shape: false,
            },
        );
        let t = theme();
        let lit = |d: &OpenDocument| {
            build(d, &t, 1200.0, 900.0)
                .lines
                .iter()
                .filter(|l| l.on_top && l.colors.iter().all(|c| *c == t.ui.error))
                .map(|l| l.segments.len())
                .sum::<usize>()
        };
        assert_eq!(lit(&d), 0, "closed: nothing");
        d.why = Some(name);
        assert_eq!(lit(&d), 1, "open: the edge");
    }

    /// A sketch the moment is about is seen through the model: selected or hovered, a sketch or a curve of
    /// it; one a running tool uses, making a feature or editing one, in
    /// its own colours. Shown only, it is seen through the model fainter
    /// than where nothing hides it.
    #[test]
    fn a_sketch_in_play_draws_through_the_model() {
        use cad_core::document::{FeatureKind, ObjectStatus, ObjectSummary};
        use cad_sketch::{GeometryItem, SketchState};
        let mut d = doc();
        let name: cad_core::ids::ObjectName = "Sketch".into();
        d.state.objects.insert(
            name.clone(),
            ObjectSummary {
                name: name.clone(),
                label: "Sketch1".into(),
                kind: FeatureKind::Sketch,
                visible: true,
                status: ObjectStatus::Ok,
                feature: None,
                shape: false,
            },
        );
        let line = GeometryItem {
            id: GeoId(0),
            geometry: Geometry::Line {
                start: [0.0, 0.0],
                end: [40.0, 0.0],
            },
            construction: false,
        };
        let state = SketchState {
            geometry: vec![line],
            ..Default::default()
        };
        d.sketches.insert(
            name.clone(),
            (state, [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z]),
        );
        // the most opaque of what is drawn over the model, and of what
        // the model hides
        let alphas = |d: &OpenDocument| {
            let mut out = Built::default();
            model_sketches(&mut out, d, &theme(), &d.camera, 0.1);
            assert!(!out.lines.is_empty(), "drawn");
            let most = |of: &dyn Fn(&LineSet) -> bool| {
                out.lines
                    .iter()
                    .filter(|l| of(l))
                    .flat_map(|l| l.colors.iter().map(|c| c.a))
                    .fold(0.0f32, f32::max)
            };
            (
                most(&|l| l.on_top || l.behind_model),
                most(&|l| !l.on_top && !l.behind_model),
            )
        };
        // through the model as strong as anywhere: in play
        let through = |d: &OpenDocument| {
            let (over, under) = alphas(d);
            over > 0.0 && over >= under
        };
        let (over, under) = alphas(&d);
        assert!(
            over > 0.0 && over < under,
            "shown: through the model, fainter ({over} under {under})"
        );
        assert!(!through(&d), "shown");
        d.hover = Some(name.clone());
        assert!(through(&d), "hovered");
        d.hover = None;
        d.selection.set(SelectionItem {
            object: name.clone(),
            element: None,
        });
        assert!(through(&d), "selected");
        d.selection.set(SelectionItem {
            object: name.clone(),
            element: Some(cad_core::ElementName("Geo0".into())),
        });
        assert!(through(&d), "a curve of it selected");
        // a feature that uses it: through while it is made or edited, in
        // the sketch's own colour
        d.selection.clear();
        d.state
            .part
            .as_mut()
            .unwrap()
            .features
            .push(cad_core::document::Feature {
                uses: vec![],
                name: "Cut".into(),
                label: "Cut1".into(),
                kind: FeatureKind::Cut,
                status: ObjectStatus::Ok,
                suppressed: false,
                visible: true,
                children: vec![name.clone()],
                bodies: vec![],
            });
        d.state.part.as_mut().unwrap().tip = Some("Cut".into());
        let mut tool = crate::feature_edit::FeatureTool::start_op(
            crate::feature_ops::OpKind::Cut,
            "Part".into(),
            crate::feature_edit::Target::Op,
            0.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        tool.op = Some(crate::feature_ops::Op::Cut(
            crate::feature_cut::Cut::standard(None, vec![]),
        ));
        d.feature_tool = Some(tool.clone());
        assert!(!through(&d), "a new cut, nothing picked");
        // on its contract, as the app runs it: the sketch cuts the body
        let mut making = tool.clone();
        let o = crate::tool_bind::options_of(&making);
        let mut on = crate::tool_model::OnContract::new(&cad_tools::CUT, &o);
        on.inputs.put(
            "tool",
            cad_tools::Pick::whole(cad_tools::Element::Sketch, name.clone()),
        );
        on.inputs.put(
            "bodies",
            cad_tools::Pick::whole(cad_tools::Element::Body, "Body"),
        );
        making.contract = Some(on);
        crate::tool_bind::sync(&mut making);
        making.rebuild();
        d.feature_tool = Some(making);
        assert!(through(&d), "a new cut by it");
        tool.editing = Some("Cut1".into());
        tool.feature = Some("Cut".into());
        d.feature_tool = Some(tool);
        assert!(through(&d), "the cut edited");
        let mut out = Built::default();
        let t = theme();
        model_sketches(&mut out, &d, &t, &d.camera, 0.1);
        // not lit, and in the context grey, not the defined black that
        // reads as an edge
        assert!(
            out.lines
                .iter()
                .filter(|l| l.on_top)
                .flat_map(|l| &l.colors)
                .all(|c| *c == t.cad.sketch_context),
            "grey"
        );
    }

    /// A blank part: its three planes, each with its name lying flat in
    /// it in its edge's colour, faint; no triad
    /// (its own axes mark the origin).
    #[test]
    fn blank_part_shows_three_planes() {
        let t = theme();
        let built = build(&doc(), &t, 1200.0, 900.0);
        let planes = built.fills.iter().filter(|f| f.color == t.cad.datum_plane);
        assert_eq!(planes.count(), 3, "the planes");
        let name = fade(t.cad.datum_plane_edge, 0.85);
        let names = built.fills.iter().filter(|f| f.color == name);
        assert_eq!(names.count(), 3, "their names");
        assert_eq!(built.fills.len(), 6, "nothing else");
        assert_eq!(built.lines.len(), 3);
        assert!(!built.flat_background);
    }

    #[test]
    fn selection_highlights_one_plane() {
        let mut d = doc();
        d.selection.set(SelectionItem {
            object: "XY_Plane".into(),
            element: None,
        });
        let t = theme();
        let built = build(&d, &t, 1200.0, 900.0);
        assert!(
            built
                .lines
                .iter()
                .any(|l| l.colors[0] == t.cad.edge_selected)
        );
    }

    /// Outside its editing a sketch is its curves only: shown faded for
    /// the feature pointed at, it draws the same with a dimension as
    /// without.
    #[test]
    fn a_sketch_not_open_draws_its_curves_only() {
        use cad_core::document::{Feature, FeatureKind, ObjectStatus, ObjectSummary};
        use cad_sketch::{Constraint, ConstraintKind, GeoRef, GeometryItem, PointPos, SketchState};
        let drawn = |constraints: Vec<Constraint>| {
            let mut d = doc();
            let name: cad_core::ids::ObjectName = "Sketch".into();
            d.state.objects.insert(
                name.clone(),
                ObjectSummary {
                    name: name.clone(),
                    label: "Sketch1".into(),
                    kind: FeatureKind::Sketch,
                    // absorbed: the engine hides it
                    visible: false,
                    status: ObjectStatus::Ok,
                    feature: None,
                    shape: false,
                },
            );
            let state = SketchState {
                geometry: vec![GeometryItem {
                    id: GeoId(0),
                    geometry: Geometry::Line {
                        start: [0.0, 0.0],
                        end: [40.0, 0.0],
                    },
                    construction: false,
                }],
                constraints,
                ..Default::default()
            };
            d.sketches.insert(
                name.clone(),
                (state, [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z]),
            );
            let part = d.state.part.as_mut().unwrap();
            part.features.push(Feature {
                uses: vec![],
                name: "Extrude".into(),
                label: "Boss-Extrude1".into(),
                kind: FeatureKind::Extrude,
                status: ObjectStatus::Ok,
                suppressed: false,
                visible: true,
                children: vec![name.clone()],
                bodies: vec![],
            });
            part.tip = Some("Extrude".into());
            d.selection.set(SelectionItem {
                object: "Extrude".into(),
                element: None,
            });
            assert!(d.sketch_faded(&name));
            let mut out = Built::default();
            model_sketches(&mut out, &d, &theme(), &d.camera, 0.1);
            out.lines
                .iter()
                .map(|l| l.segments.len())
                .collect::<Vec<_>>()
        };
        let dimension = Constraint {
            id: ConstraintId(0),
            kind: ConstraintKind::Distance,
            first: GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: Some(40.0),
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let bare = drawn(vec![]);
        assert!(!bare.is_empty(), "its line drawn");
        assert_eq!(drawn(vec![dimension]), bare);
    }

    /// The sketch open is seen through the model, all of it: its curves,
    /// its dimensions and their arrowheads.
    #[test]
    fn the_open_sketch_draws_through_the_model() {
        use cad_sketch::{Constraint, ConstraintKind, GeoRef, GeometryItem, PointPos, SketchState};
        let state = SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [40.0, 0.0],
                },
                construction: false,
            }],
            constraints: vec![Constraint {
                id: ConstraintId(0),
                kind: ConstraintKind::Distance,
                first: GeoRef {
                    geo: GeoId(0),
                    pos: PointPos::None,
                },
                second: None,
                third: None,
                value: Some(40.0),
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            }],
            ..Default::default()
        };
        let e = crate::sketch_edit::Editor::new(state);
        let mut out = Built::default();
        sketch_layers(&mut out, frame_of(OriginPlane::Top), &e, &theme(), 0.1);
        let drawn: Vec<_> = out.lines.iter().filter(|l| !l.is_empty()).collect();
        assert!(drawn.len() >= 2, "the line and its dimension");
        assert!(drawn.iter().all(|l| l.on_top));
        assert!(
            !out.fills.is_empty() && out.fills.iter().all(|f| f.on_top),
            "arrowheads"
        );
    }

    #[test]
    fn face_on_sketch_draws_the_grid_and_the_dashed_plane_only() {
        let mut d = doc();
        let frame = frame_of(OriginPlane::Top);
        d.camera.set_view(cad_render::StandardView::Top);
        d.mode = Mode::Sketch(SketchSession {
            sketch: Some("Sketch1".into()),
            label: "Sketch1".into(),
            plane: Some("XY_Plane".into()),
            frame,
            is_new: true,
            tool: None,
            orienting: false,
            closing: false,
            geometry_count: 0,
            dof: 0,
            changed: false,
            viewing: false,
        });
        let built = build(&d, &theme(), 1200.0, 900.0);
        assert!(built.flat_background);
        assert!(built.fills.is_empty());
        // grid minor + major, the dashed outline
        assert_eq!(built.lines.len(), 3);
        assert!(built.lines[2].segments.len() > 4, "dashed");
        // The grid gives way to the model; the rest does not.
        assert!(built.lines[0].under_model && built.lines[1].under_model);
        assert!(!built.lines[2].under_model);
        // Orbit away: no grid, the dashed outline alone (no triad now).
        d.camera.orbit(0.4, -0.3);
        assert!(!d.camera.faces(DVec3::Z));
        let built = build(&d, &theme(), 1200.0, 900.0);
        assert!(!built.flat_background);
        assert_eq!(built.lines.len(), 1);
    }

    /// A plane's name lies flat in its corner:
    /// reading left to right and not mirrored from either side, inside
    /// the square; none seen edge-on; parallel planes seen face on put
    /// theirs a line apart, not on each other.
    #[test]
    fn plane_names_lie_in_their_planes_readable_and_apart() {
        use cad_render::camera::StandardView;
        let mut d = doc();
        let top = cad_render::overlays::frame_of(OriginPlane::Top);
        let font = cad_drawing::text::font();
        // the standard square, and a plane dragged long and off its
        // origin: in its corner, inside it, either way
        let long: PlaneRect = [-20.0, -400.0, 900.0, 60.0];
        for rect in [cad_render::overlays::STANDARD_RECT, long] {
            for view in [
                StandardView::Isometric,
                StandardView::Top,
                StandardView::Bottom,
            ] {
                d.camera.set_view(view);
                let (right, _, back) = d.camera.basis();
                let at = plane_label(top, &rect, "Top Plane", &d.camera).expect("seen");
                assert!(at.dir.dot(right) > 0.5, "{view:?}: reads left to right");
                assert!(
                    at.dir.cross(at.up).dot(back) > 0.0,
                    "{view:?}: not mirrored"
                );
                assert!(at.origin.dot(top[3]).abs() < 1e-9, "in the plane");
                let quad = rect_quad(&top, &rect);
                assert!(quad.contains(&at.corner), "{view:?}: a corner of it");
                let end = at.origin + at.dir * font.width("Top Plane", at.em);
                for p in [at.origin, end] {
                    assert!(
                        p.x >= rect[0] && p.x <= rect[2] && p.y >= rect[1] && p.y <= rect[3],
                        "{view:?} {rect:?}: inside it"
                    );
                }
            }
        }
        d.camera.set_view(StandardView::Top);
        let front = cad_render::overlays::frame_of(OriginPlane::Front);
        assert_eq!(
            plane_label(
                front,
                &cad_render::overlays::STANDARD_RECT,
                "Front Plane",
                &d.camera
            ),
            None,
            "edge-on"
        );
        // a plane 30 above Top, seen from above with it
        let mut made = RefPlane::standard("XY_Plane".into(), OriginPlane::Top);
        made.name = "Plane".into();
        made.kept_label = "Plane1".into();
        made.standard = None;
        made.frame[0][2] = 30.0;
        d.state.part.as_mut().unwrap().planes.push(made);
        let labels = plane_labels(&d, 1200.0, 900.0);
        let at = |n: &str| {
            labels
                .iter()
                .find(|(m, _)| m.as_str() == n)
                .map(|(_, a)| *a)
        };
        let (a, b) = (at("XY_Plane").unwrap(), at("Plane").unwrap());
        let (pa, pb) = (
            d.camera.project(a.origin, 1200.0, 900.0).unwrap(),
            d.camera.project(b.origin, 1200.0, 900.0).unwrap(),
        );
        assert!((pa.1 - pb.1).abs() > 10.0, "a line apart: {pa:?} {pb:?}");
    }

    /// DON'T DELETE ME: every
    /// pick a running tool holds in a box lights in its box's colour, drawn
    /// over everything else the view draws of it. A revolve of a sketch
    /// whole about the sketch's centreline: the centreline in the axis
    /// box's colour, never the profile's (it is no profile, and lit as
    /// one, picking it as the axis showed nothing: a recurring report); the
    /// sketch's other curves in the profile box's; no set after the held
    /// ones draws the centreline in another colour. A plane and a made axis
    /// held in a box light in its colour too.
    #[test]
    fn every_pick_a_box_holds_lights_in_its_colour() {
        use cad_core::document::{FeatureKind, ObjectStatus, ObjectSummary};
        use cad_sketch::{GeometryItem, SketchState};
        use cad_tools::{Element, Pick};
        let mut d = doc();
        let name: cad_core::ids::ObjectName = "Sketch".into();
        let line = |id, start: [f64; 2], end: [f64; 2], construction| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction,
        };
        let state = SketchState {
            geometry: vec![
                line(0, [10.0, 0.0], [20.0, 0.0], false),
                line(1, [20.0, 0.0], [20.0, 30.0], false),
                line(2, [20.0, 30.0], [10.0, 30.0], false),
                line(3, [10.0, 30.0], [10.0, 0.0], false),
                // the centreline
                line(4, [0.0, -5.0], [0.0, 40.0], true),
            ],
            ..Default::default()
        };
        d.sketches.insert(
            name.clone(),
            (state, [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z]),
        );
        d.state.objects.insert(
            name.clone(),
            ObjectSummary {
                name: name.clone(),
                label: "Sketch1".into(),
                kind: FeatureKind::Sketch,
                visible: true,
                status: ObjectStatus::Ok,
                feature: Some(name.clone()),
                shape: true,
            },
        );
        let mut tool = crate::feature_edit::FeatureTool::start_op(
            crate::feature_ops::OpKind::Revolve,
            "Part".into(),
            crate::feature_edit::Target::Op,
            360.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        tool.op = Some(crate::feature_ops::Op::new(
            crate::feature_ops::OpKind::Revolve,
        ));
        let o = crate::tool_bind::options_of(&tool);
        let mut on = crate::tool_model::OnContract::new(&cad_tools::REVOLVE, &o);
        on.inputs
            .put("profile", Pick::whole(Element::Sketch, name.clone()));
        on.inputs.put(
            "axis",
            Pick::new(Element::curve(true, true), name.clone(), "Geo4").on(name.clone()),
        );
        let (profile_slot, axis_slot) = (on.input_slot("profile"), on.input_slot("axis"));
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        let t = theme();
        let (profile, axis) = (
            crate::tool_lit::box_color(&t, profile_slot),
            crate::tool_lit::box_color(&t, axis_slot),
        );
        assert_ne!(profile, axis, "two boxes, two colours");
        let mut out = Built::default();
        model_sketches(&mut out, &d, &t, &d.camera, 0.1);
        // the centreline's segments: those on x = 0 (dashed)
        let on_axis = |s: &[[f32; 3]; 2]| s[0][0].abs() < 1e-4 && s[1][0].abs() < 1e-4;
        let mut seen = false;
        for set in &out.lines {
            for (s, c) in set.segments.iter().zip(&set.colors) {
                if on_axis(s) {
                    assert_eq!(*c, axis, "the centreline in the axis box's colour, only");
                    assert!(set.on_top, "over everything");
                    seen = true;
                }
            }
        }
        assert!(seen, "the centreline is drawn");
        // the profile's curves in the profile box's colour
        let edge =
            |s: &[[f32; 3]; 2]| (s[0][0] - 20.0).abs() < 1e-4 && (s[1][0] - 20.0).abs() < 1e-4;
        assert!(
            out.lines
                .iter()
                .flat_map(|l| l.segments.iter().zip(&l.colors))
                .any(|(s, c)| edge(s) && *c == profile),
            "the profile in its box's colour"
        );
        // a plane held in a box: its box's colour
        let held = crate::tool_lit::Held::of(&d, &t);
        assert_eq!(held.lit(&name, "Geo4").map(|h| h.color), Some(axis));
        assert_eq!(held.object(&name).map(|h| h.color), Some(profile));
        assert_eq!(held.profile(&name).map(|h| h.color), Some(profile));
        assert_eq!(
            held.lit(&name, "Geo0"),
            None,
            "the profile's curves are held by the sketch"
        );
    }

    /// A sketch's construction curve, drawn dashed in the model as it
    /// is, is no curve to make geometry of; its other curves are.
    #[test]
    fn a_sketchs_construction_curve_is_told_from_its_others() {
        use cad_sketch::{GeometryItem, SketchState};
        let mut d = doc();
        let line = |id, construction| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line {
                start: [0.0, id as f64],
                end: [40.0, id as f64],
            },
            construction,
        };
        let state = SketchState {
            geometry: vec![line(0, false), line(1, true)],
            ..Default::default()
        };
        let name: cad_core::ids::ObjectName = "Sketch".into();
        d.sketches.insert(
            name.clone(),
            (state, [DVec3::ZERO, DVec3::X, DVec3::Y, DVec3::Z]),
        );
        let geo = |n: &str| cad_core::ElementName(n.into());
        assert!(!crate::app_state::is_construction_curve(
            &d,
            &name,
            &geo("Geo0")
        ));
        assert!(crate::app_state::is_construction_curve(
            &d,
            &name,
            &geo("Geo1")
        ));
        assert!(!crate::app_state::is_construction_curve(
            &d,
            &name,
            &geo("Start1")
        ));
        assert!(!crate::app_state::is_construction_curve(
            &d,
            &"Pad".into(),
            &geo("Geo1")
        ));
    }

    /// A vertex picked or under the pointer is ringed where its object's
    /// transform puts it (a component placed in an assembly), in the
    /// selection's or the preselection's colour; a face's id rings nothing.
    #[test]
    fn a_vertex_picked_or_hovered_is_ringed_where_it_is() {
        use cad_render::{MeshData, PickKind};
        let mut d = doc();
        let name = ObjectName::from("Block");
        let o = d.scene.upsert_mesh(&name, MeshData::default());
        let slot = o.slot;
        let vertex = |i| PickId::element(slot, cad_core::ids::ElementKind::Vertex, i);
        std::sync::Arc::make_mut(&mut o.mesh).vertices = vec![
            ([1.0, 2.0, 3.0], vertex(1).encode()),
            ([0.0; 3], vertex(2).encode()),
        ];
        o.transform =
            glam::Mat4::from_translation(glam::Vec3::new(10.0, 0.0, 0.0)).to_cols_array_2d();
        let at = vertex_at(&d.scene, vertex(1).encode()).expect("its point");
        assert!((at - DVec3::new(11.0, 2.0, 3.0)).length() < 1e-6, "{at}");
        let face = PickId {
            kind: PickKind::Face,
            ..vertex(1)
        };
        assert_eq!(vertex_at(&d.scene, face.encode()), None);

        let t = theme();
        assert!(vertex_rings(&d, &t, 600.0).is_empty(), "nothing picked");
        d.scene.selected = vec![face.encode(), vertex(1).encode()];
        d.scene.preselected = Some(vertex(2).encode());
        let rings = vertex_rings(&d, &t, 600.0);
        assert!(rings.on_top);
        let picked = rings
            .colors
            .iter()
            .filter(|c| **c == t.cad.edge_selected)
            .count();
        let hovered = rings
            .colors
            .iter()
            .filter(|c| **c == t.cad.edge_preselected)
            .count();
        assert!(picked > 0 && picked == hovered, "{picked} {hovered}");
        // every point of the picked one's ring as far from where it is
        let r = 4.0 * d.camera.units_per_pixel(600.0);
        for [a, _] in &rings.segments[..picked] {
            let off = (DVec3::from(glam::Vec3::from(*a)) - at).length();
            assert!((off - r).abs() < 1e-3 * r.max(1.0), "{off} {r}");
        }
        // hovered while picked: one ring, the selection's
        d.scene.preselected = Some(vertex(1).encode());
        let rings = vertex_rings(&d, &t, 600.0);
        assert!(rings.colors.iter().all(|c| *c == t.cad.edge_selected));
    }
}

/// Show Me How's edges and sketch curves to click, in the
/// guide's colour, over everything: a curve behind the model is still the
/// one to click.
fn guide_lines(out: &mut Built, doc: &OpenDocument, theme: &Theme, upp: f64) {
    if doc.guide_refs.is_empty() {
        return;
    }
    let color = theme.ui.show_me;
    let mut set = LineSet::new(4.0);
    set.on_top = true;
    for s in &doc.guide_lit.segments {
        set.push(s[0], s[1], color);
    }
    for r in &doc.guide_refs {
        let Some((state, frame)) = doc.sketches.get(&r.object) else {
            continue;
        };
        let plane = Plane(*frame);
        // a curve, or the whole sketch (what an outline step kept)
        for g in &state.geometry {
            if (r.element.0.is_empty() && !g.construction)
                || format!("Geo{}", g.id.0) == r.element.0
            {
                push_curve(&mut set, &plane, &g.geometry, false, color, upp);
            }
        }
    }
    if !set.is_empty() {
        out.lines.push(set);
    }
}

/// Show Me How's outline to draw over: faint and dashed on
/// its plane in the guide's colour, seen through the model, never picked
/// or snapped to (it is no sketch's).
fn guide_outline(out: &mut Built, doc: &OpenDocument, theme: &Theme, upp: f64) {
    let Some(o) = doc.guide_outline.as_ref() else {
        return;
    };
    let color = theme.ui.show_me.with_alpha(0.45);
    let plane = Plane(o.frame);
    let mut set = LineSet::new(2.0);
    set.on_top = true;
    for (g, _) in &o.geometry {
        push_curve(&mut set, &plane, g, true, color, upp);
    }
    if !set.is_empty() {
        out.lines.push(set);
    }
    // its dimensions, faint in the guide's colour
    if let Some(e) = doc.guide_outline_editor.as_ref() {
        let held = crate::sketch_overlay::guide_held(doc, o);
        let mut dims = LineSet::new(1.1);
        dims.on_top = true;
        let mut fills = vec![];
        for (c, spec) in e.dimensions().filter(|(c, _)| !held.contains(&c.id)) {
            if let Some(layout) = e.dim_layout(c, &spec, upp) {
                push_dimension(&mut dims, &mut fills, &plane, &layout, color, upp);
            }
        }
        out.fills.extend(fills);
        if !dims.is_empty() {
            out.lines.push(dims);
        }
    }
}
