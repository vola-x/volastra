//! The drawing canvas as a GPUI view: every sheet side by side on one
//! infinite canvas (decision 1), drawn by `cad-render`'s sheet
//! renderer from the display list into a texture
//! GPUI composites. On top sit GPUI overlays: sheet names, "Updating…" on a
//! view whose part changed, ghost labels, the note being typed with its
//! `{{` list, and the docks and panels (`drawing_panels`).
//!
//! Pointer input: a click goes to the running tool, else selects; a drag
//! moves views and annotations (Alt: no snapping) or draws a selection
//! box; a right-click is "done"; the middle button or Space-less trackpad
//! scrolling pans; the wheel and a pinch zoom about the cursor.

use crate::app_state::AppState;
use crate::drawing_edit::{Drag, DrawingEditor, Field, Sel};
use crate::kit::{TextFit as _, c};
use cad_drawing::display::{Ink, Item, Owner};
use cad_drawing::geom::{self, P2};
use cad_render::{LineWeights, SheetCamera, SheetLayer, SheetLine, SheetRenderer, SheetScene};
use cad_theme::{Rgba, Theme};
use cad_words::ui::drawing_canvas as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt, App, Bounds, Context, CursorStyle, DevicePixels, Entity, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, Render,
    ScrollDelta, StatefulInteractiveElement, Styled, Window, canvas, div, px, size,
};
use gpui_ce_wgpu::{WgpuContextHandle, WgpuRenderTarget};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

#[derive(Clone, Copy, Debug)]
struct Press {
    button: MouseButton,
    start: Point<Pixels>,
    last: Point<Pixels>,
    moved: bool,
}

pub struct DrawingCanvas {
    state: Entity<AppState>,
    context: Option<WgpuContextHandle>,
    target: Option<WgpuRenderTarget>,
    renderer: Option<SheetRenderer>,
    scene: SheetScene,
    /// What the content layer was built from: drawing, layout version,
    /// theme, stale views, format mode.
    built: Option<BuiltFrom>,
    overlay_version: u64,
    /// Counts content rebuilds: the renderer uploads a layer only when its
    /// version changes, and a rebuild for a theme or a fade leaves the
    /// drawing's own version as it was.
    builds: u64,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The texture to composite, read at paint: a resize renders anew in
    /// prepaint, after the element tree took its children.
    shown: Rc<std::cell::RefCell<Option<gpui::SurfaceSource>>>,
    press: Option<Press>,
    /// The running tool's preview as this frame's overlay drew it: the
    /// labels over the canvas take it from there rather than working it
    /// out twice more.
    preview: Option<crate::drawing_edit::Preview>,
}

/// What the content layer was built from: drawing, layout version, theme,
/// stale views, format mode, views fading in (and how far).
type BuiltFrom = (u32, u64, String, Vec<u32>, bool, Vec<(u32, u8)>);

/// The views the engine could not draw (`DrawingEditor::failed_view`).
fn views_failed(e: &crate::drawing_edit::DrawingEditor) -> Vec<cad_drawing::model::ViewId> {
    e.layout()
        .views
        .keys()
        .copied()
        .filter(|v| e.view_failure(*v).is_some())
        .collect()
}

fn col(c: Rgba) -> [f32; 4] {
    c.to_array()
}

/// An ink's colour on screen.
pub fn ink_color(t: &Theme, ink: Ink) -> Rgba {
    let dr = &t.drawing;
    match ink {
        Ink::Visible => dr.line,
        Ink::Hidden | Ink::Thin => dr.line_thin,
        Ink::Callout | Ink::Annotation => dr.annotation,
        Ink::Format => dr.format,
        Ink::FormatText => dr.format_text,
        Ink::AnnotationText => dr.annotation_text,
        Ink::DraftText => dr.draft_text,
        Ink::Revision => dr.revision,
        Ink::ExplodeLine => dr.explode_line,
        Ink::Sketch => dr.sketch,
        Ink::Lost => t.ui.error,
        // a hidden component shown back faintly (Shift+H)
        Ink::Ghost => dr.line_thin.with_alpha(dr.line_thin.a * 0.45),
    }
}

/// Puts display items into a layer, offset to their sheet on the canvas.
pub(crate) fn push_items<'a>(
    layer: &mut SheetLayer,
    items: impl Iterator<Item = &'a Item>,
    origin: P2,
    color: &dyn Fn(&Item) -> Option<[f32; 4]>,
    widen: f32,
) {
    let at = |p: P2| [(p[0] + origin[0]) as f32, (p[1] + origin[1]) as f32];
    for item in items {
        let Some(rgba) = color(item) else { continue };
        match item {
            Item::Stroke(s) => {
                let pieces = match &s.dash {
                    Some(d) => cad_drawing::display::dashes(&s.points, d),
                    None => vec![s.points.clone()],
                };
                let flags = if s.dash.is_some() {
                    SheetLine::BUTT_CAPS
                } else {
                    SheetLine::ROUND_CAPS
                };
                for piece in pieces {
                    let pts: Vec<[f32; 2]> = piece.iter().map(|p| at(*p)).collect();
                    if widen > 0.0 {
                        layer.push_polyline(&pts, false, s.width as f32 + widen, rgba, flags);
                    } else {
                        layer.push_polyline(&pts, false, s.width as f32, rgba, flags);
                    }
                }
            }
            Item::Fill(f) => {
                for t in cad_drawing::tess::fill(f) {
                    layer.push_triangle(at(t[0]), at(t[1]), at(t[2]), rgba);
                }
            }
            Item::Text(t) => {
                for tri in cad_drawing::tess::text(t) {
                    layer.push_triangle(at(tri[0]), at(tri[1]), at(tri[2]), rgba);
                }
            }
            // a template's logo: painted as an image over the sheet by the
            // canvas element (`DrawingCanvas::view`), the sheet renderer
            // drawing no pictures
            Item::Picture(_) => {}
        }
    }
}

/// A sheet's items into the layer that holds them until the drawing changes,
/// in their order. A building's hidden lines are a hundred thousand strokes
/// and a dash or more each, over half a second on one core, so many are laid
/// out on all of them.
pub(crate) fn push_content(
    layer: &mut SheetLayer,
    items: &[Item],
    origin: P2,
    color: &(dyn Fn(&Item) -> Option<[f32; 4]> + Sync),
) {
    use rayon::prelude::*;
    const AT_ONCE: usize = 2048;
    if items.len() <= AT_ONCE {
        return push_items(layer, items.iter(), origin, &|i| color(i), 0.0);
    }
    let parts: Vec<SheetLayer> = items
        .par_chunks(AT_ONCE)
        .map(|chunk| {
            let mut part = SheetLayer::default();
            push_items(&mut part, chunk.iter(), origin, &|i| color(i), 0.0);
            part
        })
        .collect();
    layer
        .lines
        .reserve(parts.iter().map(|p| p.lines.len()).sum());
    layer
        .triangles
        .reserve(parts.iter().map(|p| p.triangles.len()).sum());
    for p in parts {
        layer.lines.extend_from_slice(&p.lines);
        layer.triangles.extend_from_slice(&p.triangles);
    }
}

impl DrawingCanvas {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            context: None,
            target: None,
            renderer: None,
            scene: SheetScene {
                layers: vec![SheetLayer::new(0), SheetLayer::new(0), SheetLayer::new(0)],
            },
            built: None,
            overlay_version: 0,
            builds: 0,
            bounds: Rc::new(Cell::new(Bounds::default())),
            shown: Default::default(),
            press: None,
            preview: None,
        }
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds.get()
    }

    fn size(&self, window: &Window) -> (f64, f64) {
        let b = self.bounds.get();
        if b.size.width > px(1.) && b.size.height > px(1.) {
            (f64::from(b.size.width), f64::from(b.size.height))
        } else {
            let v = window.viewport_size();
            (f64::from(v.width), f64::from(v.height))
        }
    }

    fn local(&self, p: Point<Pixels>) -> [f64; 2] {
        let o = self.bounds.get().origin;
        [f64::from(p.x - o.x), f64::from(p.y - o.y)]
    }

    /// The canvas millimetres under a window point.
    fn world(&self, p: Point<Pixels>, cx: &App, window: &Window) -> P2 {
        let (w, h) = self.size(window);
        let st = self.state.read(cx);
        let cam = st.drawing().map(|d| d.camera).unwrap_or_default();
        cam.px_to_world(self.local(p), w, h)
    }

    /// Rebuilds the content layer when the drawing's layout changed, and
    /// the overlay layer every frame (selection, hover, previews).
    fn build(&mut self, e: &DrawingEditor, t: &Theme, theme_id: &str) {
        let stale: Vec<u32> = e.stale_views().iter().map(|v| v.0).collect();
        // views fading in, and how far (in 1/32 steps, so the layer is
        // rebuilt as they fade, not every frame for nothing)
        let fades: Vec<(u32, u8)> = e
            .appeared
            .keys()
            .map(|v| (v.0, (e.fade(*v) * 32.0) as u8))
            .filter(|(_, k)| *k < 32)
            .collect();
        let key = (
            e.id.0,
            e.version,
            theme_id.to_owned(),
            stale.clone(),
            false,
            fades.clone(),
        );
        let d = &e.drawing;
        if self.built.as_ref() != Some(&key) {
            self.builds += 1;
            let v = self.builds * 3 + 1;
            // paper
            let paper = &mut self.scene.layers[0];
            paper.clear(v);
            for s in &d.sheets {
                let o = d.sheet_origin(s.id);
                let z = s.size();
                let (a, b) = (
                    [o[0] as f32, o[1] as f32],
                    [(o[0] + z[0]) as f32, (o[1] + z[1]) as f32],
                );
                paper.push_rect(a, b, col(t.drawing.paper));
                paper.push_polyline(
                    &[a, [b[0], a[1]], b, [a[0], b[1]], a],
                    false,
                    1.0,
                    col(t.drawing.paper_edge),
                    SheetLine::PIXEL_WIDTH,
                );
            }
            // content
            let stale: BTreeSet<u32> = stale.into_iter().collect();
            let content = &mut self.scene.layers[1];
            content.clear(v + 1);
            let color = |item: &Item| {
                // a style's own colour, else the theme's for its ink (a
                // lost reference keeps the lost colour)
                let mut rgba = match item.color() {
                    Some([r, g, b]) if item.ink() != Ink::Lost => [
                        f32::from(r) / 255.0,
                        f32::from(g) / 255.0,
                        f32::from(b) / 255.0,
                        1.0,
                    ],
                    _ => col(ink_color(t, item.ink())),
                };
                let dim = match item.owner() {
                    Owner::Curve { view, .. } | Owner::View(view) => stale.contains(&view.0),
                    _ => false,
                };
                if dim {
                    rgba[3] *= 0.35;
                }
                if let Owner::Curve { view, .. } | Owner::View(view) = item.owner()
                    && let Some((_, k)) = fades.iter().find(|(v, _)| *v == view.0)
                {
                    rgba[3] *= f32::from(*k) / 32.0;
                }
                Some(rgba)
            };
            for sd in &e.layout().sheets {
                let o = d.sheet_origin(sd.sheet);
                push_content(content, &sd.items, o, &color);
            }
            self.built = Some(key);
        }
        // overlay: selection, hover, picks, previews
        self.overlay_version += 1;
        let ov = &mut self.scene.layers[2];
        ov.clear(self.overlay_version * 3 + 2);
        let accent = col(t.ui.accent);
        let hover = col(t.cad.edge_preselected);
        let sel: BTreeSet<Sel> = e.selection.iter().copied().collect();
        let lost = if e.show_lost { e.lost() } else { Vec::new() };
        let owner_sel = |o: Owner| Sel::of(o);
        for sd in &e.layout().sheets {
            let o = d.sheet_origin(sd.sheet);
            let color = |item: &Item| {
                // a sketch's dimension lights as its sketch's editor has it
                // (hovered, selected), drawn as the drawing draws it
                if let Owner::SketchDim(of, id) = item.owner() {
                    let ed = &e.sketch.as_ref().filter(|h| h.of == of)?.editor;
                    let it = cad_sketch::items::SketchItem::Constraint {
                        id: cad_protocol::sketch::ConstraintId(id),
                    };
                    return if ed.is_selected(&it) {
                        Some(col(t.cad.sketch_selected))
                    } else if ed.hovered() == Some(it) {
                        Some(col(t.cad.sketch_preselected))
                    } else {
                        None
                    };
                }
                let s = owner_sel(item.owner())?;
                // a selected view shows its box, not its lines lit; its
                // label and callouts light when pointed at
                if let Sel::View(_) = s {
                    return (e.hover == Some(s)).then_some(hover);
                }
                if sel.contains(&s) {
                    Some(accent)
                } else if e.hover == Some(s) {
                    Some(hover)
                } else if let Sel::Ann(a) = s
                    && lost.contains(&a)
                {
                    Some(col(t.ui.error))
                } else {
                    None
                }
            };
            push_items(ov, sd.items.iter(), o, &color, 0.15);
            // selected (or its grip hovered): a strong outline; the sheet
            // under the pointer: a faint one, with its grip
            let strong =
                sel.contains(&Sel::Sheet(sd.sheet)) || e.hover == Some(Sel::Sheet(sd.sheet));
            if strong || e.shows_grip(sd.sheet) {
                let z = sd.size;
                let (a, b) = (
                    [o[0] as f32, o[1] as f32],
                    [(o[0] + z[0]) as f32, (o[1] + z[1]) as f32],
                );
                let faint = [accent[0], accent[1], accent[2], accent[3] * 0.35];
                ov.push_polyline(
                    &[a, [b[0], a[1]], b, [a[0], b[1]], a],
                    false,
                    if strong { 2.0 } else { 1.0 },
                    if strong { accent } else { faint },
                    SheetLine::PIXEL_WIDTH,
                );
            }
        }
        // title block fields: while the format is edited, and a cell
        // pointed at or clicked to fill in
        {
            for (s, on) in e
                .selection
                .iter()
                .map(|s| (*s, true))
                .chain(e.hover.map(|h| (h, false)))
            {
                if let Sel::Field(sheet, i) = s
                    && let Some(f) = d.sheet_format(sheet)
                    && let Some(field) = f.fields.get(i as usize)
                {
                    let o = d.sheet_origin(sheet);
                    let b = field.cell;
                    let (a, bb) = (
                        [(b.min[0] + o[0]) as f32, (b.min[1] + o[1]) as f32],
                        [(b.max[0] + o[0]) as f32, (b.max[1] + o[1]) as f32],
                    );
                    let mut fill = if on { accent } else { hover };
                    fill[3] = 0.12;
                    ov.push_rect(a, bb, fill);
                    ov.push_polyline(
                        &[a, [bb[0], a[1]], bb, [a[0], bb[1]], a],
                        false,
                        1.5,
                        if on { accent } else { hover },
                        SheetLine::PIXEL_WIDTH,
                    );
                }
            }
        }
        // a template's own mark selected or pointed at,
        // and a mark tool's box from its first corner to the pointer
        {
            for (s, on) in e
                .selection
                .iter()
                .map(|s| (*s, true))
                .chain(e.hover.map(|h| (h, false)))
            {
                if let Sel::Mark(sheet, m) = s
                    && let Some(f) = d.sheet_format(sheet)
                {
                    let o = d.sheet_origin(sheet);
                    let b = f.part_bounds(cad_drawing::format::Part::Mark(
                        cad_drawing::format::MarkId(m),
                    ));
                    if b.is_empty() {
                        continue;
                    }
                    let (a, bb) = (
                        [(b.min[0] + o[0]) as f32, (b.min[1] + o[1]) as f32],
                        [(b.max[0] + o[0]) as f32, (b.max[1] + o[1]) as f32],
                    );
                    let mut fill = if on { accent } else { hover };
                    fill[3] = 0.12;
                    ov.push_rect(a, bb, fill);
                    ov.push_polyline(
                        &[a, [bb[0], a[1]], bb, [a[0], bb[1]], a],
                        false,
                        1.5,
                        if on { accent } else { hover },
                        SheetLine::PIXEL_WIDTH,
                    );
                }
            }
            if let Some(crate::drawing_edit::Tool::TemplateMark { first, .. }) = &e.tool
                && let Some(c) = e.cursor
                && let Some(sheet) = first.map(|(s, _)| s).or_else(|| d.sheet_at(c))
            {
                let o = d.sheet_origin(sheet);
                let q = e.template_snap(sheet, e.to_local(sheet, c));
                let at = |p: P2| [(p[0] + o[0]) as f32, (p[1] + o[1]) as f32];
                if let Some((_, a)) = first {
                    let (a, b) = (at(*a), at(q));
                    let (lo, hi) = (
                        [a[0].min(b[0]), a[1].min(b[1])],
                        [a[0].max(b[0]), a[1].max(b[1])],
                    );
                    let mut fill = accent;
                    fill[3] = 0.1;
                    ov.push_rect(lo, hi, fill);
                    ov.push_polyline(
                        &[lo, [hi[0], lo[1]], hi, [lo[0], hi[1]], lo],
                        false,
                        1.5,
                        accent,
                        SheetLine::PIXEL_WIDTH,
                    );
                }
                // where the click lands: a corner of the sheet's lines lit
                let r = 4.0 / e.camera.px_per_mm.max(1e-6);
                let p = at(q);
                let ring: Vec<[f32; 2]> = (0..=16)
                    .map(|i| {
                        let a = i as f32 / 16.0 * std::f32::consts::TAU;
                        [p[0] + r as f32 * a.cos(), p[1] + r as f32 * a.sin()]
                    })
                    .collect();
                ov.push_polyline(&ring, false, 1.5, accent, SheetLine::PIXEL_WIDTH);
            }
        }
        // a model vertex selected or hovered: a dot, 4.5 px
        // across its radius, as the sketcher's points
        {
            let projections = e.projections();
            let lit = e
                .selection
                .iter()
                .map(|s| (*s, accent))
                .chain(e.hover.map(|s| (s, hover)));
            for (s, colour) in lit {
                let Sel::Vertex(v, i) = s else { continue };
                let Some(m) = cad_drawing::pick::point_pick(d, e.layout(), &projections, v, i)
                else {
                    continue;
                };
                let Some(sheet) = d.view(v).map(|v| v.sheet) else {
                    continue;
                };
                let o = d.sheet_origin(sheet);
                let c = [m.point[0] + o[0], m.point[1] + o[1]];
                let r = 4.5 / e.camera.px_per_mm.max(1e-9);
                let dot: Vec<[f32; 2]> = geom::arc_points(c, r, 0.0, std::f64::consts::TAU, 0.05)
                    .into_iter()
                    .map(|p| [p[0] as f32, p[1] as f32])
                    .collect();
                ov.push_convex(&dot, colour);
            }
        }
        // a view near the pointer or selected: its box padded 20 px, dashed
        let px_mm = 1.0 / e.camera.px_per_mm.max(1e-6);
        let views: Vec<_> = e.layout().views.keys().copied().collect();
        for v in views {
            if !e.shows_view_box(v) {
                continue;
            }
            let Some(b) = e.view_box(v) else { continue };
            let corners = [
                b.min,
                [b.max[0], b.min[1]],
                b.max,
                [b.min[0], b.max[1]],
                b.min,
            ];
            let soft = [accent[0], accent[1], accent[2], accent[3] * 0.6];
            for piece in cad_drawing::display::dashes(&corners, &[3.0 * px_mm, 2.0 * px_mm]) {
                let pts: Vec<[f32; 2]> = piece.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
                ov.push_polyline(
                    &pts,
                    false,
                    1.0,
                    soft,
                    SheetLine::PIXEL_WIDTH | SheetLine::BUTT_CAPS,
                );
            }
        }
        // model geometry under the cursor, and what a tool picked, marked
        // by kind: a vertex an 8 px diamond, a centre its circle dashed
        // with a dot, an edge drawn heavier; what is picked is filled.
        // Only a point with nothing drawn there is marked under the
        // pointer, never an edge
        let picks: Vec<_> = e.picked().into_iter().chain(e.hover_pick.clone()).collect();
        let px = 1.0 / e.camera.px_per_mm as f32;
        let ring = |c: [f32; 2], r: f32| -> Vec<[f32; 2]> {
            (0..=20)
                .map(|k| {
                    let a = k as f32 / 20.0 * std::f32::consts::TAU;
                    [c[0] + r * a.cos(), c[1] + r * a.sin()]
                })
                .collect()
        };
        for (i, m) in picks.iter().enumerate() {
            let Some(info) = e.layout().views.get(&m.view) else {
                continue;
            };
            let o = d.sheet_origin(info.sheet);
            let hovering = Some(m) == e.hover_pick.as_ref() && i + 1 == picks.len();
            let colr = if hovering { hover } else { accent };
            let at = |p: P2| [(p[0] + o[0]) as f32, (p[1] + o[1]) as f32];
            use cad_drawing::pick::PickKind;
            match (&m.kind, &m.curve) {
                (PickKind::Edge, Some(curve)) => {
                    let (pts, _) = cad_drawing::layout::curve_on_sheet(curve, &info.xform);
                    let pts: Vec<[f32; 2]> = pts.into_iter().map(at).collect();
                    ov.push_polyline(
                        &pts,
                        false,
                        2.5,
                        colr,
                        SheetLine::PIXEL_WIDTH | SheetLine::ROUND_CAPS,
                    );
                }
                (PickKind::Centre, Some(curve)) => {
                    let (pts, _) = cad_drawing::layout::curve_on_sheet(curve, &info.xform);
                    let p64: Vec<P2> = pts.iter().map(|p| geom::add(*p, o)).collect();
                    for piece in
                        cad_drawing::display::dashes(&p64, &[4.0 * px as f64, 3.0 * px as f64])
                    {
                        let pts: Vec<[f32; 2]> =
                            piece.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
                        let mut soft = colr;
                        soft[3] *= 0.6;
                        ov.push_polyline(
                            &pts,
                            false,
                            1.5,
                            soft,
                            SheetLine::PIXEL_WIDTH | SheetLine::BUTT_CAPS,
                        );
                    }
                    ov.push_convex(&ring(at(m.point), 3.0 * px), colr);
                }
                _ => {
                    let c = at(m.point);
                    if hovering {
                        let k = 4.0 * px;
                        let diamond = [
                            [c[0], c[1] - k * 1.41],
                            [c[0] + k * 1.41, c[1]],
                            [c[0], c[1] + k * 1.41],
                            [c[0] - k * 1.41, c[1]],
                            [c[0], c[1] - k * 1.41],
                        ];
                        ov.push_polyline(&diamond, false, 1.5, colr, SheetLine::PIXEL_WIDTH);
                    } else {
                        let mut fill = colr;
                        fill[3] *= 0.4;
                        ov.push_convex(&ring(c, 4.0 * px), fill);
                        ov.push_polyline(
                            &ring(c, 4.0 * px),
                            false,
                            1.5,
                            colr,
                            SheetLine::PIXEL_WIDTH,
                        );
                    }
                }
            }
        }
        // handles: 3 px rings on the paper's colour, a size
        // handle filled
        let paper = col(t.drawing.paper);
        for (g, at) in e.grips() {
            let c = [at[0] as f32, at[1] as f32];
            let filled = matches!(g, crate::drawing_edit::Grip::DetailRadius { .. });
            ov.push_convex(&ring(c, 3.5 * px), if filled { accent } else { paper });
            ov.push_polyline(
                &ring(c, 3.5 * px),
                false,
                1.2,
                accent,
                SheetLine::PIXEL_WIDTH,
            );
        }
        // the hosted sketch at work: the part sketcher's look
        if let Some(h) = e.sketch.as_ref().filter(|_| e.sketch_active()) {
            push_hosted_sketch(ov, e, h, t);
        } else if let Some(h) = &e.sketch {
            // only pointed at: the line under the pointer lights, the rest
            // keeps its printed look until a click takes it
            push_sketch_hover(ov, e, h, t);
        }
        // the running tool's preview
        let pv = e.preview();
        let preview = col(t.ui.accent);
        let mut faint = preview;
        faint[3] = 0.6;
        for (sheet, item) in &pv.items {
            let o = d.sheet_origin(*sheet);
            push_items(ov, std::iter::once(item), o, &|_| Some(faint), 0.0);
        }
        // a view still projecting draws as the ghost it was placed from
        let holders: Vec<(cad_drawing::model::SheetId, cad_drawing::geom::Bounds)> = e
            .layout()
            .views
            .keys()
            .filter_map(|v| e.placeholder(*v))
            .collect();
        for (sheet, b) in pv
            .ghosts
            .iter()
            .map(|(s, b, _, _)| (s, b))
            .chain(holders.iter().map(|(s, b)| (s, b)))
        {
            let o = d.sheet_origin(*sheet);
            let (a, bb) = (
                [(b.min[0] + o[0]) as f32, (b.min[1] + o[1]) as f32],
                [(b.max[0] + o[0]) as f32, (b.max[1] + o[1]) as f32],
            );
            ov.push_rect(a, bb, col(t.drawing.ghost_fill));
            let ring = [a, [bb[0], a[1]], bb, [a[0], bb[1]], a];
            let ring64: Vec<P2> = ring.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
            for piece in cad_drawing::display::dashes(&ring64, &[2.0, 1.5]) {
                let pts: Vec<[f32; 2]> = piece.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
                ov.push_polyline(
                    &pts,
                    false,
                    1.0,
                    preview,
                    SheetLine::PIXEL_WIDTH | SheetLine::BUTT_CAPS,
                );
            }
        }
        // a view the engine could not draw: its box, dashed, in the
        // error colour
        let error = col(t.ui.error);
        for v in e.layout().views.keys() {
            let Some((sheet, b, _)) = e.failed_view(*v) else {
                continue;
            };
            let o = d.sheet_origin(sheet);
            let (a, bb) = (
                [b.min[0] + o[0], b.min[1] + o[1]],
                [b.max[0] + o[0], b.max[1] + o[1]],
            );
            let ring = [a, [bb[0], a[1]], bb, [a[0], bb[1]], a];
            for piece in cad_drawing::display::dashes(&ring, &[2.0, 1.5]) {
                let pts: Vec<[f32; 2]> = piece.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
                ov.push_polyline(
                    &pts,
                    false,
                    1.0,
                    error,
                    SheetLine::PIXEL_WIDTH | SheetLine::BUTT_CAPS,
                );
            }
        }
        for (sheet, pts) in &pv.lines {
            let o = d.sheet_origin(*sheet);
            let pts: Vec<[f32; 2]> = pts
                .iter()
                .map(|p| [(p[0] + o[0]) as f32, (p[1] + o[1]) as f32])
                .collect();
            ov.push_polyline(
                &pts,
                false,
                1.5,
                preview,
                SheetLine::PIXEL_WIDTH | SheetLine::ROUND_CAPS,
            );
        }
        for (sheet, c, r) in &pv.circles {
            let o = d.sheet_origin(*sheet);
            let pts: Vec<[f32; 2]> =
                geom::arc_points(geom::add(*c, o), *r, 0.0, std::f64::consts::TAU, 0.05)
                    .into_iter()
                    .map(|p| [p[0] as f32, p[1] as f32])
                    .collect();
            ov.push_polyline(&pts, false, 1.5, preview, SheetLine::PIXEL_WIDTH);
        }
        // the projected-view gesture: eight rays round the parent
        if let Some((sheet, c, dir)) = pv.rays {
            let o = d.sheet_origin(sheet);
            let c = geom::add(c, o);
            let r0 = 14.0 / e.camera.px_per_mm;
            let r1 = 60.0 / e.camera.px_per_mm;
            for k in 0..8 {
                let a = k as f64 * std::f64::consts::FRAC_PI_4;
                let u = [a.cos(), -a.sin()];
                let on = cad_drawing::snap::sector(c, geom::add(c, u)) == dir;
                let mut colr = preview;
                colr[3] = if on { 1.0 } else { 0.3 };
                let a0 = geom::add(c, geom::mul(u, r0));
                let a1 = geom::add(c, geom::mul(u, r1));
                ov.push_line(
                    [a0[0] as f32, a0[1] as f32],
                    [a1[0] as f32, a1[1] as f32],
                    if on { 2.0 } else { 1.0 },
                    colr,
                    SheetLine::PIXEL_WIDTH | SheetLine::ROUND_CAPS,
                );
            }
        }
        // alignment guides, a drag's and those of what a tool is placing
        let guides: Vec<_> = (e.guides.iter())
            .map(|g| (e.current_sheet(), [g.a, g.b]))
            .chain(pv.guides.iter().map(|(s, g)| (Some(*s), *g)))
            .collect();
        self.preview = Some(pv);
        for (s, [a, b]) in guides {
            if let Some(s) = s {
                let o = d.sheet_origin(s);
                let pts = [geom::add(a, o), geom::add(b, o)];
                for piece in cad_drawing::display::dashes(&pts, &[2.0, 1.5]) {
                    let p: Vec<[f32; 2]> =
                        piece.iter().map(|q| [q[0] as f32, q[1] as f32]).collect();
                    ov.push_polyline(
                        &p,
                        false,
                        1.0,
                        col(t.cad.sketch_snap),
                        SheetLine::PIXEL_WIDTH | SheetLine::BUTT_CAPS,
                    );
                }
            }
        }
        // the selection box: window solid, crossing dashed
        if let Some(Drag::Box { start, now, .. }) = &e.drag {
            let b = geom::Bounds::new(*start, *now);
            let ring = [
                b.min,
                [b.max[0], b.min[1]],
                b.max,
                [b.min[0], b.max[1]],
                b.min,
            ];
            let mut fill = accent;
            fill[3] = 0.08;
            ov.push_rect(
                [b.min[0] as f32, b.min[1] as f32],
                [b.max[0] as f32, b.max[1] as f32],
                fill,
            );
            let crossing = now[0] < start[0];
            let pieces = if crossing {
                cad_drawing::display::dashes(
                    &ring,
                    &[
                        2.0 / e.camera.px_per_mm * 3.0,
                        2.0 / e.camera.px_per_mm * 2.0,
                    ],
                )
            } else {
                vec![ring.to_vec()]
            };
            for piece in pieces {
                let p: Vec<[f32; 2]> = piece.iter().map(|q| [q[0] as f32, q[1] as f32]).collect();
                ov.push_polyline(
                    &p,
                    false,
                    1.0,
                    accent,
                    SheetLine::PIXEL_WIDTH | SheetLine::BUTT_CAPS,
                );
            }
        }
    }

    fn render_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preview = None;
        let Some(context) = WgpuContextHandle::from_window(window) else {
            self.context = None;
            self.target = None;
            *self.shown.borrow_mut() = None;
            self.renderer = None;
            return;
        };
        if self
            .context
            .as_ref()
            .is_some_and(|prev| !context.is_same_device(prev))
            || context.device_lost()
        {
            self.target = None;
            *self.shown.borrow_mut() = None;
            self.renderer = None;
            self.built = None;
            if context.device_lost() {
                return;
            }
        }
        self.context = Some(context.clone());
        let (w, h) = self.size(window);
        let scale = window.scale_factor();
        let target_size = size(
            DevicePixels(((w as f32 * scale).round() as i32).max(1)),
            DevicePixels(((h as f32 * scale).round() as i32).max(1)),
        );
        if self.target.as_ref().is_none_or(|t| t.size() != target_size) {
            let target = WgpuRenderTarget::new(&context, target_size);
            // the target's texture, composited by the window with no copy (on
            // Windows a texture shared with its Direct3D 11 renderer)
            *self.shown.borrow_mut() = Some(target.source());
            self.target = Some(target);
        }
        if self.renderer.is_none() {
            self.renderer = Some(SheetRenderer::new(
                context.device().clone(),
                context.queue().clone(),
                context.texture_format(),
            ));
            self.built = None;
        }
        // the canvas knows its size: a drawing waiting to be fitted fits
        // (not before layout: the window's size is not the canvas's)
        let laid_out = self.bounds.get().size.width > px(1.);
        self.state.update(cx, |s, _| {
            s.canvas_size = (w, h);
            if let Some(d) = s.drawing_mut()
                && d.fit_pending
                && laid_out
            {
                d.fit(w, h);
            }
        });
        let entity = self.state.clone();
        let state = entity.read(cx);
        let Some(e) = state.drawing() else { return };
        let theme = state.theme.clone();
        // the id and its generation: Omarchy's colours change under one id
        let theme_id = format!("{}#{}", state.theme_id, state.theme_gen);
        let camera = e.camera;
        self.build(e, &theme, &theme_id);
        // `render_frame` set the target just above.
        let target = self.target.as_ref().unwrap();
        let (tw, th) = (target.size().width.0 as u32, target.size().height.0 as u32);
        if let Some(r) = self.renderer.as_mut() {
            r.render(
                target.view(),
                tw,
                th,
                scale,
                &self.scene,
                &camera,
                theme.drawing.canvas,
                // as thin zoomed in as at 100%, so fine detail still shows
                LineWeights::SCREEN,
            );
        }
    }

    // ------------------------------------------------------------- input

    fn on_down(
        &mut self,
        button: MouseButton,
        p: Point<Pixels>,
        mods: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.press = Some(Press {
            button,
            start: p,
            last: p,
            moved: false,
        });
        if button == MouseButton::Left {
            let world = self.world(p, cx, window);
            self.state.update(cx, |s, cx| {
                // not editable here (the PDM): a press selects, never drags
                let read_only = s
                    .drawing()
                    .is_some_and(|e| s.only_looks(crate::pdm_docs::drawing_doc(e.id)));
                if let Some(d) = s.drawing_mut() {
                    d.shift = mods.shift;
                    d.alt = mods.alt;
                    d.cmd = crate::shell::primary(mods);
                    d.read_only = read_only;
                    d.stroke_start(world);
                    if d.tool.is_none() && d.editing.is_none() && !d.sketching() {
                        d.press(world, mods.shift || crate::shell::primary(mods));
                    }
                }
                cx.notify();
            });
        }
    }

    /// Timed as commands are (`perf`): what the pointer is over is found
    /// on every move.
    fn on_move(
        &mut self,
        p: Point<Pixels>,
        mods: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = std::time::Instant::now();
        self.moved(p, mods, window, cx);
        self.state.update(cx, |s, _| {
            s.perf
                .record(words::DRAWING_POINTER_MOVE.text(), start.elapsed())
        });
    }

    fn moved(
        &mut self,
        p: Point<Pixels>,
        mods: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (w, h) = self.size(window);
        if let Some(mut pr) = self.press {
            let total = p - pr.start;
            // the middle button only pans: from the first pixel; the right
            // one clicks too, so it pans past 4 px, from where it began
            let was = pr.moved;
            if !pr.moved
                && (pr.button == MouseButton::Middle
                    || f32::from(total.x.abs() + total.y.abs()) >= 4.0)
            {
                pr.moved = true;
            }
            let delta = if was { p - pr.last } else { total };
            pr.last = p;
            self.press = Some(pr);
            if matches!(pr.button, MouseButton::Middle | MouseButton::Right) && pr.moved {
                self.state.update(cx, |s, cx| {
                    if let Some(d) = s.drawing_mut() {
                        d.camera
                            .pan_by_pixels(f64::from(delta.x), f64::from(delta.y));
                    }
                    s.view_moved(cx);
                });
                return;
            }
            if pr.button == MouseButton::Left && !pr.moved {
                return;
            }
        }
        let world = {
            let st = self.state.read(cx);
            let cam = st.drawing().map(|d| d.camera).unwrap_or_default();
            cam.px_to_world(self.local(p), w, h)
        };
        // the left button held past a few pixels while a sketch tool runs:
        // a stroke (Power Trim), a move to the other tools
        let stroke = self
            .press
            .is_some_and(|pr| pr.button == MouseButton::Left && pr.moved);
        self.state.update(cx, |s, cx| {
            if let Some(d) = s.drawing_mut() {
                d.shift = mods.shift;
                d.alt = mods.alt;
                d.cmd = crate::shell::primary(mods);
                let sketching = d.sketching() || d.sketch_press.is_some();
                if stroke && d.stroking() {
                    d.stroke_to(world);
                    cx.notify();
                } else if stroke && d.sketching() {
                    d.cursor = Some(world);
                    if d.sketch_pointer_drag(world) {
                        cx.notify();
                    }
                } else if d.pointer_move(world) {
                    cx.notify();
                }
                // a hosted sketch's drags ask the solver as they go, with a
                // tool or without (dragging a selected line)
                if sketching {
                    s.flush_drawings();
                }
            }
        });
    }

    fn on_up(
        &mut self,
        button: MouseButton,
        p: Point<Pixels>,
        mods: gpui::Modifiers,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Only a press that began on the canvas clicks it: a release after
        // pressing a panel's input (the panels are drawn over the canvas)
        // would otherwise click the paper under it and deselect.
        let Some(pr) = self.press.take().filter(|p| p.button == button) else {
            return;
        };
        let moved = pr.moved;
        let world = self.world(p, cx, window);
        let extend = mods.shift || crate::shell::primary(mods);
        self.state.update(cx, |s, cx| {
            // a right press that confirmed typing was that input's OK
            let spent = std::mem::take(&mut s.right_click_spent);
            // customising the command bar: a right-click on the sheet is OK
            if button == MouseButton::Right && !moved && s.bar_session().is_some() {
                s.run("command_bar.done", serde_json::Value::Null);
                cx.notify();
                return;
            }
            let at = (f32::from(p.x), f32::from(p.y));
            // with no tool at work, what is under the pointer offers its
            // menu; with one, a right-click is OK
            let menu = (button == MouseButton::Right && !moved && !spent)
                .then(|| s.drawing().and_then(|d| d.menu_target(world)))
                .flatten();
            if let Some(sel) = menu {
                s.open_drawing_menu(sel, at);
                cx.notify();
                return;
            }
            let Some(d) = s.drawing_mut() else { return };
            match button {
                MouseButton::Left => {
                    // a sketch's press is not the drawing's drag: it ends
                    // here too, or the geometry follows the pointer after
                    // the button is up
                    if d.holding() {
                        d.release(world, moved, extend);
                    }
                    if !moved {
                        d.click(world, extend, count);
                    } else if d.stroking() {
                        d.stroke_end(world);
                    } else if d.sketching() {
                        d.sketch_stroke_end(world);
                    }
                }
                MouseButton::Right if !moved && !spent => d.right_click(),
                _ => {}
            }
            s.flush_drawings();
            cx.notify();
        });
    }

    fn on_scroll(
        &mut self,
        delta: ScrollDelta,
        p: Point<Pixels>,
        mods: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (w, h) = self.size(window);
        let local = self.local(p);
        self.state.update(cx, |s, cx| {
            let wheel = match delta {
                ScrollDelta::Lines(l) => s.wheel_zoom(f64::from(l.y)),
                ScrollDelta::Pixels(_) => 1.0,
            };
            let Some(d) = s.drawing_mut() else { return };
            match delta {
                // a mouse wheel zooms, by Settings › General's step
                ScrollDelta::Lines(_) => {
                    d.camera.zoom_at(wheel, local[0], local[1], w, h);
                }
                // a trackpad pans; with ⌘ it zooms
                ScrollDelta::Pixels(px) => {
                    if mods.platform || mods.control {
                        let f = (f64::from(px.y) * 0.01).exp();
                        d.camera.zoom_at(f, local[0], local[1], w, h);
                    } else {
                        d.camera.pan_by_pixels(f64::from(px.x), f64::from(px.y));
                    }
                }
            }
            s.view_moved(cx);
        });
    }
}

/// Canvas millimetres to the canvas element's pixels.
fn to_px(cam: &SheetCamera, p: P2, w: f64, h: f64) -> (f32, f32) {
    let q = cam.world_to_px(p, w, h);
    (q[0] as f32, q[1] as f32)
}

impl Render for DrawingCanvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // timed as commands are (`perf`): a render holds the window too
        let start = std::time::Instant::now();
        let view = self.view(window, cx);
        self.state.update(cx, |s, _| {
            s.perf.record(words::DRAWING_RENDER.text(), start.elapsed())
        });
        // the harness's `{"on": "sheet"}`
        crate::targets::Named::region(view, || "sheet".into())
    }
}

impl DrawingCanvas {
    fn view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.render_frame(window, cx);
        let state = self.state.read(cx);
        let t = state.theme.clone();
        let held = state.projections_held();
        let (w, h) = self.size(window);
        let bounds_cell = self.bounds.clone();
        let this = cx.entity().downgrade();
        let mut root = div()
            .id("drawing-canvas")
            .relative()
            .flex_1()
            .min_h_0()
            .rounded(crate::kit::radius(10.))
            .overflow_hidden()
            .bg(c(t.drawing.canvas))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let old = bounds_cell.replace(bounds);
                        if old.size != bounds.size {
                            // Render at the new size in this very frame: a
                            // refresh asked for while drawing is dropped, and
                            // the old texture would show stretched until
                            // something else redraws. Overlays laid out at
                            // the old size catch up on the next frame.
                            let _ = this.update(cx, |v, cx| v.render_frame(window, cx));
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        if self.target.is_some() {
            let shown = self.shown.clone();
            root = root.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        if let Some(source) = shown.borrow().clone() {
                            window.paint_surface(bounds, source);
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
            let backdrop = c(t.ui.bg_window);
            root = root.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        crate::viewport::corners(
                            bounds,
                            crate::kit::radius_f(10.),
                            backdrop,
                            window,
                        )
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        let Some(e) = state.drawing() else {
            return root;
        };
        // its file still being read: the Loading card, Stop
        // closing it, and nothing on the canvas answers
        if let (Some(opening), Some(index)) = (&e.opening, state.active_drawing) {
            let stop = crate::kit::loading_stop(
                &self.state,
                &t,
                &e.drawing.name,
                serde_json::json!({ "drawing": index, "force": true }),
            );
            let step = match opening {
                crate::files::Opening::Reading(path) => {
                    Some(words::reading_path(&(crate::files::file_name(path))).to_string())
                }
                crate::files::Opening::Fetching(_) => {
                    state.pdm_fetch_step(crate::windows::TabKey::Drawing(e.id))
                }
            };
            return root.child(crate::kit::loading_overlay(
                &t,
                state.loading_held(),
                step,
                Some(stop),
            ));
        }
        // cursors: grab over a grip, grabbing while a view or annotation
        // moves, a hand over what a click takes
        let on_grip = match e.hover {
            Some(Sel::Sheet(s)) => e.shows_grip(s),
            Some(Sel::View(v)) => {
                e.shows_view_grip(v)
                    && e.cursor
                        .is_some_and(|p| e.view_grip_box(v).is_some_and(|b| b.contains(p)))
            }
            _ => false,
        };
        let panning = self
            .press
            .is_some_and(|p| p.moved && p.button != MouseButton::Left);
        if panning
            || matches!(
                e.drag,
                Some(Drag::Move(..))
                    | Some(Drag::Handle { .. })
                    | Some(Drag::Label { .. })
                    | Some(Drag::Sheet { .. })
            )
            || matches!(e.tool, Some(crate::drawing_edit::Tool::Grab(..)))
        {
            // gpui cannot hide the pointer while it moves: the grabbing hand says
            // what is happening
            root = root.cursor(CursorStyle::ClosedHand);
        } else if e.tool.is_some() {
            // a running tool aims, as the part sketcher's tools do
            root = root.cursor(CursorStyle::Crosshair);
        } else if on_grip
            || e.cursor
                .and_then(|p| e.grip_under(p))
                .is_some_and(|g| !matches!(g, crate::drawing_edit::Grip::LeaderTip { .. }))
        {
            root = root.cursor(CursorStyle::OpenHand);
        } else if e.cursor.and_then(|p| e.grip_under(p)).is_some() {
            // a leader's tip goes onto geometry: aim
            root = root.cursor(CursorStyle::Crosshair);
        } else if e.hover.is_some() {
            root = root.cursor(CursorStyle::PointingHand);
        }
        root = root
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, window, cx| {
                // on a dock or a panel: nothing under it lights
                if this.press.is_none() && crate::kit::on_what_is_over_the_view(ev.position) {
                    this.state.update(cx, |s, cx| {
                        if let Some(d) = s.drawing_mut()
                            && d.cursor.is_some()
                        {
                            d.pointer_left();
                            cx.notify();
                        }
                    });
                    return;
                }
                this.on_move(ev.position, ev.modifiers, window, cx)
            }))
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                if !*on && this.press.is_none() {
                    this.state.update(cx, |s, cx| {
                        if let Some(d) = s.drawing_mut() {
                            d.pointer_left();
                        }
                        cx.notify();
                    });
                }
            }))
            .on_scroll_wheel(
                cx.listener(|this, ev: &gpui::ScrollWheelEvent, window, cx| {
                    this.on_scroll(ev.delta, ev.position, ev.modifiers, window, cx)
                }),
            )
            .on_pinch(cx.listener(|this, ev: &gpui::PinchEvent, window, cx| {
                let (w, h) = this.size(window);
                let local = this.local(ev.position);
                this.state.update(cx, |s, cx| {
                    if let Some(d) = s.drawing_mut() {
                        let f = 1.0 + f64::from(ev.delta);
                        d.camera.zoom_at(f, local[0], local[1], w, h);
                    }
                    s.view_moved(cx);
                });
            }));
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            root = root
                .on_mouse_down(
                    button,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                        this.on_down(button, ev.position, ev.modifiers, window, cx)
                    }),
                )
                .on_mouse_up(
                    button,
                    cx.listener(move |this, ev: &gpui::MouseUpEvent, window, cx| {
                        this.on_up(
                            button,
                            ev.position,
                            ev.modifiers,
                            ev.click_count,
                            window,
                            cx,
                        )
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(|this, ev: &gpui::MouseUpEvent, window, cx| {
                        let world = this.world(ev.position, cx, window);
                        let moved = this.press.is_some_and(|p| p.moved);
                        this.press = None;
                        this.state.update(cx, |s, cx| {
                            if let Some(d) = s.drawing_mut()
                                && d.holding()
                            {
                                d.release(world, moved, false);
                                // a click that ended outside clicks nothing
                                d.sketch_press = None;
                            }
                            s.flush_drawings();
                            cx.notify();
                        });
                    }),
                );
        }

        let cam = e.camera;
        let d = &e.drawing;
        // a template's logos: images over the content, as
        // the PDF and SVG exports write them
        let pictures: Vec<(gpui::Bounds<gpui::Pixels>, cad_drawing::picture::Picture)> = e
            .layout()
            .sheets
            .iter()
            .flat_map(|sd| {
                let o = d.sheet_origin(sd.sheet);
                sd.items.iter().filter_map(move |it| match it {
                    Item::Picture(p) => {
                        let (x0, y0) =
                            to_px(&cam, [p.rect.min[0] + o[0], p.rect.min[1] + o[1]], w, h);
                        let (x1, y1) =
                            to_px(&cam, [p.rect.max[0] + o[0], p.rect.max[1] + o[1]], w, h);
                        Some((
                            gpui::Bounds::from_corners(
                                gpui::point(px(x0.min(x1)), px(y0.min(y1))),
                                gpui::point(px(x0.max(x1)), px(y0.max(y1))),
                            ),
                            p.picture.clone(),
                        ))
                    }
                    _ => None,
                })
            })
            .collect();
        if !pictures.is_empty() {
            root = root.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        for (b, pic) in &pictures {
                            let b = gpui::Bounds {
                                origin: bounds.origin + b.origin,
                                size: b.size,
                            };
                            if let Some(img) = crate::template_views::picture_image(pic) {
                                let _ = window.paint_image(b, b, Default::default(), img, 0, false);
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        // sheet names above their top-left corners
        for s in &d.sheets {
            let o = d.sheet_origin(s.id);
            let (x, y) = to_px(&cam, o, w, h);
            // a template's own sheet says what it is for ("A3 landscape ·
            // Following"); a drawing's its paper and template
            let format = if s.own.is_some() {
                String::new()
            } else if s.template.is_some() {
                format!("{} {}", d.template_title(s.id), s.paper.short_name())
            } else {
                s.paper.name().to_owned()
            };
            root = root.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y - 22.))
                    .flex()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .grows_to_text()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text))
                            .child(s.name.clone()),
                    )
                    .children((s.own.is_none()).then(|| {
                        div()
                            .text_color(c(t.ui.text_faint))
                            .child(cad_words::app::clauses(&format, &s.scale).to_string())
                    })),
            );
        }
        // a sheet's grip: the one way to select it
        for s in &d.sheets {
            if !e.shows_grip(s.id) {
                continue;
            }
            let Some(g) = e.grip_box(s.id) else { continue };
            let (x, y) = to_px(&cam, g.min, w, h);
            let on = e.selection.contains(&Sel::Sheet(s.id)) || e.hover == Some(Sel::Sheet(s.id));
            root = root.child(grip(&t, x, y, on));
        }
        // a view's grip: the way to take it and drag it
        let views: Vec<_> = e.layout().views.keys().copied().collect();
        for v in views {
            if !e.shows_view_grip(v) {
                continue;
            }
            let Some(g) = e.view_grip_box(v) else {
                continue;
            };
            let (x, y) = to_px(&cam, g.min, w, h);
            // lit when selected or pointed at (not when its outliner row is)
            let on = e.selection.contains(&Sel::View(v)) || e.cursor.is_some_and(|p| g.contains(p));
            root = root.child(grip(&t, x, y, on));
        }
        // views being re-projected after a part change, or showing the
        // mesh's lines until the engine's come
        for v in e.stale_views() {
            if let Some(info) = e.layout().views.get(&v) {
                let o = d.sheet_origin(info.sheet);
                let (x, y) = to_px(
                    &cam,
                    geom::add([info.bounds.max[0], info.bounds.min[1]], o),
                    w,
                    h,
                );
                root = root.child(
                    div()
                        .absolute()
                        .left(px(x - 80.))
                        .top(px(y - 24.))
                        .h(px(20.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(c(t.ui.bg_elevated))
                        .border_1()
                        .border_color(c(t.ui.border))
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .child(e.pending_label(v)),
                );
            }
        }
        // views still projecting: the name, a bar and Cancel
        let mut waits: Vec<(Option<u32>, String, geom::Bounds)> = vec![];
        for v in e.layout().views.keys() {
            if let Some((sheet, b)) = e.placeholder(*v) {
                let o = d.sheet_origin(sheet);
                let b = geom::Bounds {
                    min: geom::add(b.min, o),
                    max: geom::add(b.max, o),
                };
                waits.push((
                    Some(v.0),
                    e.row_label(crate::drawing_edit::Node::View(*v)),
                    b,
                ));
            }
        }
        // the three standard views, before the first is placed: in the
        // middle of their sheet
        if let Some(sheet) = e.pending_three()
            && let Some(size) = d.sheet(sheet).map(cad_drawing::model::Sheet::size)
        {
            let o = d.sheet_origin(sheet);
            let b = geom::Bounds {
                min: geom::add([size[0] * 0.3, size[1] * 0.45], o),
                max: geom::add([size[0] * 0.7, size[1] * 0.55], o),
            };
            waits.push((None, words::DRAWING_THE_THREE_VIEWS.text().to_owned(), b));
        }
        for (view, name, b) in waits {
            let id = view.unwrap_or(u32::MAX);
            let (x0, y0) = to_px(&cam, b.min, w, h);
            let (x1, y1) = to_px(&cam, b.max, w, h);
            let (cx_, bw) = ((x0 + x1) / 2., (x1 - x0).abs());
            let (top, bottom) = (y0.min(y1), y0.max(y1));
            root = root.child(
                div()
                    .absolute()
                    .left(px(cx_ - 150.))
                    .w(px(300.))
                    .top(px((top + bottom) / 2. - 8.))
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(c(t.ui.accent))
                    .grows_to_text()
                    .child(name),
            );
            let bar_w = (bw * 0.8).max(40.);
            root = root.child(
                div()
                    .absolute()
                    .left(px(cx_ - bar_w / 2.))
                    .top(px(bottom + 8.))
                    .w(px(bar_w))
                    .h(px(3.))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(c(t.ui.border))
                    .child(busy_bar(&t, bar_w, id, held)),
            );
            root = root.child(
                div()
                    .id(("cancel-projection", id as usize))
                    .absolute()
                    .left(px(cx_ - 41.))
                    .top(px(bottom + 19.))
                    .w(px(82.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(c(t.ui.bg_elevated))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .on_mouse_down(MouseButton::Left, {
                        let state = self.state.clone();
                        move |_, _, cx| {
                            cx.stop_propagation();
                            state.update(cx, |s, cx| {
                                let args = match view {
                                    Some(v) => serde_json::json!({ "view": v }),
                                    None => serde_json::json!({}),
                                };
                                s.run("drawing.cancel_projection", args);
                                cx.notify();
                            });
                        }
                    })
                    .child(cad_words::app::CANCEL.text()),
            );
        }
        // views the engine could not draw: the name and why, in the
        // error colour, where the lines would be
        for v in views_failed(e) {
            let Some((sheet, b, why)) = e.failed_view(v) else {
                continue;
            };
            let name = e.row_label(crate::drawing_edit::Node::View(v));
            let o = d.sheet_origin(sheet);
            let (x0, y0) = to_px(&cam, geom::add(b.min, o), w, h);
            let (x1, y1) = to_px(&cam, geom::add(b.max, o), w, h);
            let cx_ = (x0 + x1) / 2.;
            let (top, bottom) = (y0.min(y1), y0.max(y1));
            root = root.child(
                div()
                    .absolute()
                    .left(px(cx_ - 150.))
                    .w(px(300.))
                    .top(px((top + bottom) / 2. - 18.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.error))
                    .child(div().max_w_full().truncate().child(name))
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(11.))
                            .child(words::could_not_be_drawn_why(why.clone()).to_string()),
                    ),
            );
        }
        // the hosted sketch's glyphs, points, snaps, typed values and
        // dimension values (the part sketcher's overlay)
        if let Some(hs) = e.sketch.as_ref().filter(|_| e.sketch_active()) {
            let origin = d.sheet_origin(hs.sheet);
            let at = |q: [f64; 2]| {
                let p = geom::add(hs.x.to_sheet(q), origin);
                Some(to_px(&cam, p, w, h))
            };
            root = root.children(
                crate::sketch_overlay::overlay_on(
                    &self.state,
                    &state.keymap,
                    &hs.editor,
                    &t,
                    &at,
                    (w as f32, h as f32),
                    hs.editor.px,
                    true,
                )
                .all(),
            );
        }
        // ghost names: in the middle of a bare box, as the placeholder has
        // them; over the box when its lines are drawn
        let pv = self.preview.take().unwrap_or_else(|| e.preview());
        for (sheet, b, label, drawn) in pv.ghosts {
            let o = d.sheet_origin(sheet);
            let at = if drawn {
                [b.center()[0], b.min[1]]
            } else {
                b.center()
            };
            let (x, y) = to_px(&cam, geom::add(at, o), w, h);
            root = root.child(
                div()
                    .absolute()
                    .left(px(x - 150.))
                    .w(px(300.))
                    .top(px(if drawn { y - 20. } else { y - 8. }))
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(c(t.ui.accent))
                    .grows_to_text()
                    .child(label),
            );
        }
        // where a note being placed will belong
        for (sheet, at, label) in pv.labels {
            let o = d.sheet_origin(sheet);
            let (x, y) = to_px(&cam, geom::add(at, o), w, h);
            root = root.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y - 22.))
                    .h(px(18.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .rounded(crate::kit::radius(4.))
                    .bg(c(t.ui.bg_elevated))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_muted))
                    .grows_to_text()
                    .child(label),
            );
        }
        // the note being typed, in place, with its {{ list
        if let Some(edit) = &e.editing
            && let Field::Note(a) = &edit.target
            && let Some(info) = e.layout().annotations.get(a)
        {
            let o = d.sheet_origin(info.sheet);
            let b = info.text_box.unwrap_or(info.bounds);
            let (x, y) = to_px(&cam, geom::add(b.min, o), w, h);
            root = root.child(note_editor(
                &self.state,
                &t,
                edit,
                [x, y],
                geom::sub(b.max, b.min).map(|v| v as f32 * cam.px_per_mm as f32),
                e,
                cam.px_per_mm as f32,
            ));
        }
        root = root.children(crate::drawing_panels::canvas_overlays(
            &self.state,
            state,
            e,
            &t,
        ));
        root
    }
}

/// The indeterminate part of a projecting view's bar: projection says
/// nothing of how far it is, so a segment sweeps along. Still while the
/// harness holds projections, so a visual test sees the same frame.
fn busy_bar(t: &Theme, w: f32, id: u32, still: bool) -> gpui::AnyElement {
    let seg = (w * 0.3).max(16.);
    let bar = div()
        .absolute()
        .top_0()
        .h_full()
        .w(px(seg))
        .rounded(crate::kit::radius(1.5))
        .bg(c(t.ui.accent));
    if still {
        return bar.left(px((w - seg) * 0.35)).into_any_element();
    }
    bar.with_animation(
        ("projecting", id as usize),
        Animation::new(std::time::Duration::from_millis(1200))
            .repeat()
            .with_easing(gpui::ease_in_out),
        move |el, k| el.left(px(-seg + (w + seg) * k)),
    )
    .into_any_element()
}

/// A sketch only pointed at: the line under the pointer in the part
/// sketcher's preselection colour.
fn push_sketch_hover(
    ov: &mut SheetLayer,
    e: &DrawingEditor,
    h: &crate::drawing_sketch::HostedSketch,
    t: &Theme,
) {
    use cad_sketch::items::SketchItem;
    let ed = &h.editor;
    let origin = e.drawing.sheet_origin(h.sheet);
    // a point lights alone, as the part sketcher's does (a dot 4.5 px
    // across its radius), not the edge it ends
    if let Some(SketchItem::Point { geo, pos }) = ed.hovered()
        && let Some(q) = ed.model.point(geo, pos)
    {
        let p = h.x.to_sheet(q);
        let c = [p[0] + origin[0], p[1] + origin[1]];
        let r = 4.5 / e.camera.px_per_mm.max(1e-9);
        let dot: Vec<[f32; 2]> = geom::arc_points(c, r, 0.0, std::f64::consts::TAU, 0.05)
            .into_iter()
            .map(|p| [p[0] as f32, p[1] as f32])
            .collect();
        ov.push_convex(&dot, col(t.cad.sketch_preselected));
        return;
    }
    let Some(SketchItem::Edge { geo }) = ed.hovered() else {
        return;
    };
    let Some(item) = ed.model.geometry(geo) else {
        return;
    };
    let pts: Vec<[f32; 2]> = crate::viewport_scene::polyline(&item.geometry, ed.px)
        .into_iter()
        .map(|q| {
            let p = h.x.to_sheet(q);
            [(p[0] + origin[0]) as f32, (p[1] + origin[1]) as f32]
        })
        .collect();
    ov.push_polyline(
        &pts,
        false,
        2.8,
        col(t.cad.sketch_preselected),
        SheetLine::PIXEL_WIDTH | SheetLine::ROUND_CAPS,
    );
}

/// A hosted sketch drawn as the part sketcher draws one: its
/// geometry in solver-state colours over the paper's, hovered and selected
/// lit, the model edge a snap took, the tool's preview and inference
/// guides, and a Automode Dimension's preview. Widths in pixels.
fn push_hosted_sketch(
    ov: &mut SheetLayer,
    e: &DrawingEditor,
    h: &crate::drawing_sketch::HostedSketch,
    t: &Theme,
) {
    use crate::viewport_scene::{constraint_geos, own_color, polyline};
    use cad_sketch::Geometry;
    use cad_sketch::items::SketchItem;
    use cad_sketch::snap::SnapKind;
    use cad_sketch::tools::Preview;
    let ed = &h.editor;
    let cad = &t.cad;
    let upp = ed.px;
    let origin = e.drawing.sheet_origin(h.sheet);
    let at = |q: [f64; 2]| {
        let p = h.x.to_sheet(q);
        [(p[0] + origin[0]) as f32, (p[1] + origin[1]) as f32]
    };
    // construction dashes 8 on 4 off, as in the part sketcher (px)
    let mm_per_px = 1.0 / e.camera.px_per_mm.max(1e-9);
    let push = |ov: &mut SheetLayer, g: &Geometry, construction: bool, color: Rgba, width: f32| {
        let pts: Vec<[f64; 2]> = polyline(g, upp)
            .into_iter()
            .map(|q| {
                let p = at(q);
                [f64::from(p[0]), f64::from(p[1])]
            })
            .collect();
        let pieces = if construction {
            cad_drawing::display::dashes(&pts, &[8.0 * mm_per_px, 4.0 * mm_per_px])
        } else {
            vec![pts]
        };
        for piece in pieces {
            let p: Vec<[f32; 2]> = piece.iter().map(|q| [q[0] as f32, q[1] as f32]).collect();
            ov.push_polyline(
                &p,
                false,
                width,
                col(color),
                SheetLine::PIXEL_WIDTH | SheetLine::ROUND_CAPS,
            );
        }
    };
    let classes = ed.classify();
    let hovered = ed.hovered();
    let mut hot = vec![];
    if let Some(SketchItem::Constraint { id }) = hovered {
        hot = constraint_geos(ed, id);
    }
    let sel_geos: Vec<_> = ed
        .selection
        .iter()
        .filter_map(|i| match i {
            SketchItem::Constraint { id } => Some(constraint_geos(ed, *id)),
            _ => None,
        })
        .flatten()
        .collect();
    let (lost, held) = (ed.model.lost_copies(), ed.model.held_copies());
    for item in &ed.model.state.geometry {
        // an offset's round absorbed into a corner
        if ed.model.is_absorbed(item.id) {
            continue;
        }
        let edge = SketchItem::Edge { geo: item.id };
        let selected = ed.is_selected(&edge) || sel_geos.contains(&item.id);
        let hover = hovered == Some(edge) || hot.contains(&item.id);
        let mut color = own_color(
            t,
            classes.get(&item.id).copied(),
            item.construction,
            lost.contains(&item.id),
            held.contains(&item.id),
        )
        // opaque: the sheet draws the same line under it in the drawing's
        // Construction style, which would show through
        .with_alpha(1.0);
        if selected {
            color = cad.sketch_selected;
        } else if hover {
            color = cad.sketch_preselected;
        }
        let w = if selected || hover { 2.8 } else { 2.0 };
        push(ov, &item.geometry, item.construction, color, w);
    }
    // the model edge a snap took (a vertex: a ring)
    let underlay = match ed.snap.filter(|s| s.is_underlay()).map(|s| s.kind) {
        Some(
            SnapKind::Point { geo, .. }
            | SnapKind::OnCurve { geo }
            | SnapKind::Quadrant { geo, .. },
        ) => Some(geo),
        _ => None,
    };
    let lit = underlay
        .and_then(|geo| ed.model.geometry(geo))
        .map(|i| &i.geometry);
    if let Some(g) = lit {
        let shape = match g {
            Geometry::Point { at } => Geometry::Circle {
                center: *at,
                radius: 5.0 * upp,
            },
            g => g.clone(),
        };
        push(ov, &shape, false, cad.sketch_preselected, 2.8);
    }
    // the model's edges and points hovered, picked or tied to a relation
    // or dimension lit
    for (shape, selected, ..) in ed.lit_references(4.0 * upp) {
        let color = if selected {
            cad.sketch_selected
        } else {
            cad.sketch_preselected
        };
        push(ov, &shape, false, color, 2.8);
    }
    for (g, construction) in &ed.ghost {
        push(ov, g, *construction, cad.sketch_under_constrained, 2.0);
    }
    // what Check Sketch found, in the warning colour
    for shape in ed.finding_shapes(7.0 * upp) {
        push(ov, &shape, false, t.ui.warning, 2.8);
    }
    if let Some(tool) = &ed.tool {
        for p in &tool.out.preview {
            match p {
                Preview::Geometry {
                    geometry,
                    construction,
                } => push(ov, geometry, *construction, cad.sketch_preview, 2.0),
                Preview::Remove(geometry) => push(ov, geometry, true, cad.sketch_conflicting, 2.0),
                Preview::Lit { geometry, picked } => {
                    let color = if *picked {
                        cad.sketch_selected
                    } else {
                        cad.sketch_preselected
                    };
                    push(ov, geometry, false, color, 2.8);
                }
                Preview::Snap(snap) => {
                    let guide = cad.sketch_snap.with_alpha(0.75);
                    for from in [snap.guides.vertical, snap.guides.horizontal]
                        .into_iter()
                        .flatten()
                    {
                        let pts = [at(from), at(snap.point)];
                        let pts: Vec<[f64; 2]> = pts
                            .iter()
                            .map(|q| [f64::from(q[0]), f64::from(q[1])])
                            .collect();
                        for piece in
                            cad_drawing::display::dashes(&pts, &[4.0 * mm_per_px, 4.0 * mm_per_px])
                        {
                            let p: Vec<[f32; 2]> =
                                piece.iter().map(|q| [q[0] as f32, q[1] as f32]).collect();
                            ov.push_polyline(
                                &p,
                                false,
                                1.0,
                                col(guide),
                                SheetLine::PIXEL_WIDTH | SheetLine::BUTT_CAPS,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }
    // Automode Dimension's preview is the drawing's own (`preview().items`)
}

/// A grip: 24 × 16 px, rounded, an accent rim and 3 × 2 dots;
/// filled with the accent when its sheet or view is selected or pointed.
fn grip(t: &Theme, x: f32, y: f32, on: bool) -> impl IntoElement {
    let dot = || {
        div()
            .size(px(3.))
            .rounded_full()
            .bg(c(if on { t.ui.accent_fg } else { t.ui.text_muted }))
    };
    let row = || {
        div()
            .flex()
            .gap(px(3.5))
            .child(dot())
            .child(dot())
            .child(dot())
    };
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(crate::drawing_edit::GRIP_PX.0 as f32))
        .h(px(crate::drawing_edit::GRIP_PX.1 as f32))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(3.))
        .rounded(crate::kit::radius(4.))
        .border_1()
        .border_color(c(t.ui.accent))
        .bg(c(if on { t.ui.accent } else { t.ui.bg_elevated }))
        .child(row())
        .child(row())
}

/// The note being typed: its text with the caret, and the `{{` list
/// (names, their values and where each comes from). `at` is the corner of the
/// note's text on screen and `covers` how big it is.
fn note_editor(
    state: &gpui::Entity<AppState>,
    t: &Theme,
    edit: &crate::drawing_edit::FieldEdit,
    [x, y]: [f32; 2],
    covers: [f32; 2],
    e: &DrawingEditor,
    zoom: f32,
) -> impl IntoElement {
    // the note's own size and case (its height, else its font style's)
    let (cap, upper) = match &edit.target {
        Field::Note(a) => match e.drawing.annotation(*a).map(|x| &x.kind) {
            Some(cad_drawing::model::AnnKind::Note(n)) => {
                let fs = e
                    .drawing
                    .styles
                    .font(n.style.as_deref().unwrap_or(cad_drawing::style::role::TEXT));
                (
                    n.height.unwrap_or(fs.height),
                    fs.case == cad_drawing::style::TextCase::Upper,
                )
            }
            _ => (3.5, false),
        },
        _ => (3.5, false),
    };
    let size = (cap as f32 * zoom * 1.05).clamp(11.0, 48.0);
    let line_h = size * 1.3;
    // an upper-case style shows capitals as it is typed (the text keeps
    // what was typed)
    let shown;
    let edit = if upper && edit.text.to_uppercase().len() == edit.text.len() {
        let mut up = edit.clone();
        up.buf.text = up.buf.text.to_uppercase();
        shown = up;
        &shown
    } else {
        edit
    };
    let typed = edit.text.split('\n').count();
    let mut lines = div().flex().flex_col();
    for row in crate::drawing_panels::typed_lines(t, edit, size * 1.1) {
        lines = lines.child(row.min_h(px(line_h)));
    }
    // a press puts the caret where it lands (line by line); dragging
    // selects
    let origin: std::rc::Rc<std::cell::Cell<Option<gpui::Point<gpui::Pixels>>>> =
        Default::default();
    let probe = {
        let origin = origin.clone();
        gpui::canvas(move |b, _, _| origin.set(Some(b.origin)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    };
    let text = edit.text.clone();
    let byte_at = move |p: gpui::Point<gpui::Pixels>, window: &mut gpui::Window| -> usize {
        let Some(o) = origin.get() else {
            return text.len();
        };
        let row = (f32::from(p.y - o.y) / line_h).floor().max(0.0) as usize;
        let mut start = 0;
        for (i, line) in text.split('\n').enumerate() {
            if i == row || start + line.len() >= text.len() {
                let family: gpui::SharedString = crate::assets::SANS.into();
                return start
                    + crate::drawing_panels::nearest_byte(window, line, &family, size, p.x - o.x);
            }
            start += line.len() + 1;
        }
        text.len()
    };
    let lines = {
        let st = state.clone();
        let at = byte_at.clone();
        let st2 = state.clone();
        div()
            .id("note-editor-text")
            .relative()
            .child(probe)
            .child(lines)
            .cursor(gpui::CursorStyle::IBeam)
            .on_mouse_down(gpui::MouseButton::Left, move |ev, window, cx| {
                cx.stop_propagation();
                let i = at(ev.position, window);
                let (count, shift) = (ev.click_count, ev.modifiers.shift);
                st.update(cx, |s, cx| {
                    if let Some(d) = s.drawing_mut() {
                        d.field_click(i, count, shift);
                    }
                    cx.notify();
                })
            })
            .on_mouse_move(move |ev, window, cx| {
                if ev.pressed_button != Some(gpui::MouseButton::Left) {
                    return;
                }
                let i = byte_at(ev.position, window);
                st2.update(cx, |s, cx| {
                    if let Some(d) = s.drawing_mut() {
                        d.field_drag(i);
                    }
                    cx.notify();
                })
            })
    };
    div()
        .absolute()
        .left(px(x - 6.))
        .top(px(y - 4.))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(4.))
        .child(
            div()
                .px(px(5.))
                .py(px(2.))
                .rounded(crate::kit::radius(4.))
                .bg(c(t.drawing.paper))
                .border_1()
                .border_color(c(t.ui.accent))
                .text_size(px(size))
                .line_height(px(size * 1.3))
                .text_color(c(t.drawing.annotation_text))
                .relative()
                // a field may say more lines than it takes to type (a hole's
                // callout): none of them shows beside what is typed
                .when(covers[1] > line_h * typed as f32, |d| {
                    d.min_w(px(covers[0] + 12.)).min_h(px(covers[1] + 10.))
                })
                .child(crate::drawing_panels::edit_probe(e))
                .child(lines),
        )
        .children(crate::drawing_panels::suggestion_list(state, t, e, 340.))
}
