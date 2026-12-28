//! The sketch's GPUI overlays on the viewport: points, relation glyphs,
//! dimension values (click selects, double-click edits), the typed-value
//! fields of a tool and of a dimension, the snap marker and the "will be
//! added" relation badges, and the context toolbar next to a selection.
//! Lines, arrows and guides are drawn by the renderer (`viewport_scene`);
//! everything here is text or small shapes that GPUI draws crisply.

use crate::app_state::pane_sketches::PaneSketch;
use crate::app_state::{AppState, OpenDocument};
use crate::assets::MONO;
use crate::kit::{TextFit as _, Tooltip, c, command, float_shadow, ic, key_hint};
use crate::sketch_edit::{EditMode, Editor, relation_icon};
use crate::viewport_scene::{constraint_geos, dimension_color, own_color};
use cad_core::units::{Quantity, Vars};
use cad_sketch::dimension;
use cad_sketch::glyphs;
use cad_sketch::items::{self, SketchItem};
use cad_sketch::snap::SnapKind;
use cad_sketch::tools::{FieldKind, HandleKind, LabelTone, Preview};
use cad_sketch::{ConstraintId, Geometry, Point2, PointPos};
use cad_theme::{Rgba, Theme};
use cad_words::ui::sketch_overlay as words;
use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// Approximate width of mono 12px text (Plex Mono advances 0.6 em).
fn mono_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.6
}

fn stop(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// Where sketch points are on screen: a part's 3D camera or a drawing
/// sheet's 2D one (drawing sketches are part sketches).
struct View<'a> {
    at: &'a dyn Fn(Point2) -> Option<(f32, f32)>,
}

impl View<'_> {
    fn at(&self, p: Point2) -> Option<(f32, f32)> {
        (self.at)(p)
    }

    /// A unit screen direction for a sketch direction at `p`.
    fn dir(&self, p: Point2, d: Point2, upp: f64) -> (f32, f32) {
        let a = self.at(p);
        let b = self.at([p[0] + d[0] * upp * 10.0, p[1] + d[1] * upp * 10.0]);
        match (a, b) {
            (Some(a), Some(b)) => {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let l = (dx * dx + dy * dy).sqrt().max(1e-6);
                (dx / l, dy / l)
            }
            _ => (1.0, 0.0),
        }
    }
}

fn select_item(state: &Entity<AppState>, item: SketchItem, extend: bool, cx: &mut App) {
    state.update(cx, |s, cx| {
        s.run(
            "sketch.select",
            json!({ "items": [item], "extend": extend }),
        );
        cx.notify();
    });
}

/// Whether a relation's glyph shows: a subtle one (two points held
/// together) only while what it holds is selected or hovered, or while it
/// is hovered itself. Without that last, a glyph hovered took the hover
/// from its curve, so it went from the view at once, and a widget gone
/// never hears the pointer leave: its relation stayed hovered for good,
/// its lines lit, what lay under the pointer unlit.
pub fn glyph_shown(e: &Editor, g: &cad_sketch::glyphs::Glyph) -> bool {
    // what holds a curve hidden goes with it (Freeform's Curves)
    if e.constraint(g.constraint)
        .is_some_and(|c| e.model.touches_hidden(c))
    {
        return false;
    }
    if !g.subtle {
        return true;
    }
    let item = SketchItem::Constraint { id: g.constraint };
    let hovered = e.hovered();
    if hovered == Some(item) || e.is_selected(&item) {
        return true;
    }
    let hovered_geo = hovered.and_then(|h| h.geo());
    constraint_geos(e, g.constraint)
        .iter()
        .any(|x| e.selection.iter().any(|i| i.geo() == Some(*x)) || hovered_geo == Some(*x))
}

/// While a tool runs in Freeform, the points of the curves it holds, to
/// drag: their ends round as the Curves' points, their
/// control points square, the one under the pointer lit as what a press
/// drags, the one dragged where the pointer has it (`Editor::dragged_to`),
/// ahead of the build.
pub fn tweak_points(
    doc: &crate::app_state::OpenDocument,
    e: &Editor,
    theme: &Theme,
    w: f64,
    h: f64,
) -> Vec<AnyElement> {
    let at = |p: Point2| {
        let world = doc.sketch_to_world(p)?;
        let (x, y) = doc.camera.project(world, w, h)?;
        Some((x as f32, y as f32))
    };
    let cad = &theme.cad;
    let hovered = e.hovered();
    let dragged = e.dragged_to();
    let mut out = vec![];
    for (item, p) in doc.tweak_points() {
        let moving = dragged.filter(|(d, _)| *d == item);
        let Some((x, y)) = at(moving.map_or(p, |(_, to)| to)) else {
            continue;
        };
        let lit = moving.is_some() || hovered == Some(item);
        let color = if lit {
            cad.sketch_preselected
        } else {
            cad.sketch_under_constrained
        };
        let r = e.look.point_radius(lit) as f32;
        let pole = item.geo().is_some_and(|g| e.model.is_internal(g));
        out.push(
            div()
                .absolute()
                .left(px(x - r))
                .top(px(y - r))
                .size(px(2. * r))
                .rounded(px(if pole { 1. } else { r }))
                .bg(c(color))
                .into_any_element(),
        );
    }
    out
}

fn hover_item(state: &Entity<AppState>, item: Option<SketchItem>, cx: &mut App) {
    state.update(cx, |s, cx| {
        if s.sketch_hover_widget(item) {
            cx.notify();
        }
    });
}

/// A value being typed in the view: its text as every expression field
/// shows it (`expression_view::value`: its names coloured, the caret
/// after it, or all of it lit while the next key types over it), the
/// unit, a caption below, the field's error in its place. A press in it
/// puts the caret where it lands, a drag selects.
/// `all_selected`: the click that opened it leaves it all selected (a
/// dimension just placed, under that click).
fn value_box(
    state: &Entity<AppState>,
    t: &Theme,
    typed: &crate::value_field::ValueField,
    vars: &[cad_core::document::Variable],
    unit: &str,
    said: String,
    all_selected: bool,
) -> gpui::Div {
    let error = typed.error.as_ref().map(crate::kit::Said::said);
    let field = div()
        .id("sketch-value-box")
        .flex()
        .items_center()
        .gap(px(2.))
        .h(px(26.))
        // growing to a long expression
        .min_w(px(96.))
        .px(px(8.))
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(if error.is_some() {
            t.ui.error
        } else {
            t.ui.border_focus
        }))
        .shadow(vec![
            gpui::BoxShadow::new(px(0.), px(0.), c(t.ui.accent_bg)).spread_radius(px(2.)),
        ])
        .font_family(MONO)
        .text_size(px(12.))
        .text_color(c(t.ui.text_strong))
        .cursor(gpui::CursorStyle::IBeam);
    let mut field = crate::field_mouse::ValueCaret::new(state, crate::field_mouse::sketch_buf())
        .in_view()
        .all_selected(all_selected)
        .on(
            field,
            typed.text(),
            crate::expression_view::value(t, typed, vars),
            MONO,
            12.,
        )
        .child(div().flex_1());
    if !unit.is_empty() {
        field = field.child(div().text_color(c(t.ui.text_faint)).child(unit.to_owned()));
    }
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(4.))
        .child(crate::variable_list_view::probe())
        .child(field)
        .child(
            caption(t)
                .text_color(c(if error.is_some() {
                    t.ui.error
                } else {
                    t.ui.text_muted
                }))
                .child(error.unwrap_or_else(|| said.into())),
        )
}

/// What is said under a value in the view.
fn caption(t: &Theme) -> gpui::Div {
    div()
        .px(px(4.))
        .py(px(1.))
        .rounded(crate::kit::radius(3.))
        .bg(c(t.cad.viewport_bg_bottom))
        .text_size(px(11.))
        .grows_to_text()
}

/// The values of an editor's dimensions, a double-click on one opening its
/// field: the sketcher's, or (`pane`, the sketch) those of a sketch a feature
/// being edited uses. The one typed into, if any, comes
/// back apart: over every mark, or a relation's by it covers what is typed
/// and takes its clicks.
#[allow(clippy::too_many_arguments)]
#[must_use]
fn dimension_values(
    state: &Entity<AppState>,
    e: &Editor,
    t: &Theme,
    v: &View<'_>,
    upp: f64,
    paper: bool,
    // the sketch, and whether its dimensions are faint
    pane: Option<(&PaneSketch, bool)>,
    out: &mut Vec<AnyElement>,
) -> Option<AnyElement> {
    let mut typed = None;
    let (pane, faint) = match pane {
        Some((p, faint)) => (Some(p), faint),
        None => (None, false),
    };
    let cad = &t.cad;
    let hovered = e.hovered();
    for (cons, spec) in e.dimensions() {
        let Some(layout) = e.dim_layout(cons, &spec, upp) else {
            continue;
        };
        let Some((x, y)) = v.at(layout.text_at) else {
            continue;
        };
        let id = cons.id;
        let item = SketchItem::Constraint { id };
        if let Some(edit) = e.dim_edit.as_ref().filter(|d| d.constraint == id) {
            let q = if spec.is_angle() {
                Quantity::Angle
            } else {
                Quantity::Length
            };
            let measured = e.units.number(cons.value.unwrap_or(0.0).abs(), q);
            let caption = if edit.fresh {
                words::measured_measured_applies_esc_keeps_it(measured).to_string()
            } else {
                words::APPLIES_ESC_CANCELS.text().to_owned()
            };
            // an expression of variables: what it comes to, as typed
            let caption = match crate::value_field::read(
                edit.field.text(),
                edit.field.kind,
                e.units,
                &Vars(&e.variables),
            ) {
                Ok(crate::value_field::Typed::Bound { value, .. }) => {
                    format!("= {} · {caption}", e.units.number(value, q))
                }
                _ => caption,
            };
            let unit = e.units.suffix(q);
            typed = Some(
                // just placed: its first value typed from scratch
                value_box(
                    state,
                    t,
                    &edit.field,
                    &e.variables,
                    &unit,
                    caption,
                    edit.fresh,
                )
                .absolute()
                .left(px(x - 48.))
                .top(px(y - 13.))
                .into_any_element(),
            );
            continue;
        }
        // driven by the part's variables: Σ before it
        let text = match &cons.expression {
            Some(_) => format!("Σ{}", dimension::label(&spec, e.units)),
            None => dimension::label(&spec, e.units).to_string(),
        };
        let color = dimension_color(t, e, id, cons.driving);
        let conflicting = color == cad.sketch_conflicting;
        let selected = e.is_selected(&item);
        let tw = mono_width(&text, 12.) + 8.;
        let st = state.clone();
        let hs = state.clone();
        let of = pane.map(|p| p.name.clone());
        let hover_of = of.clone();
        let mark = text.clone();
        let mut label = div()
            .id(match pane {
                Some(p) => SharedString::from(format!("dim-{}-{}", p.name, id.0)),
                None => SharedString::from(format!("dim-{}", id.0)),
            })
            .absolute()
            .left(px(x - tw / 2.))
            .top(px(y - 9.))
            .h(px(18.))
            .px(px(4.))
            .flex()
            .items_center()
            .rounded(crate::kit::radius(3.))
            .font_family(MONO)
            .text_size(px(12.))
            .cursor_pointer()
            .child(text)
            .children(pane.and_then(|_| crate::targets::mark(|| format!("dimension/{mark}"))))
            .on_mouse_down(
                MouseButton::Left,
                move |ev: &gpui::MouseDownEvent, _, cx: &mut App| {
                    // a feature's pane's: the press is the
                    // dimension's, before the region's under it; two open it
                    if let Some(sketch) = &of {
                        cx.stop_propagation();
                        if ev.click_count >= 2 {
                            let args = json!({ "sketch": sketch.to_string(), "constraint": id.0 });
                            st.update(cx, |s, cx| {
                                s.run("feature.edit_dimension", args);
                                cx.notify();
                            });
                        }
                        return;
                    }
                    // One press goes on to the view, which selects the
                    // dimension or drags its value (`Editor::hit`).
                    if ev.click_count >= 2 {
                        cx.stop_propagation();
                        st.update(cx, |s, cx| {
                            s.sketch_edit_dimension(id);
                            cx.notify();
                        });
                    }
                },
            );
        // on paper the drawing picks what it draws (`sketch_dim_under`)
        if !paper {
            label = label.on_hover(move |on: &bool, _: &mut Window, cx: &mut App| {
                let item = on.then_some(item);
                match &hover_of {
                    Some(sketch) => hs.update(cx, |s, cx| {
                        if s.pane_hover(sketch, item) {
                            cx.notify();
                        }
                    }),
                    None => hover_item(&hs, item, cx),
                }
            });
        }
        // on paper the drawing draws the dimension and lights it; this
        // only takes the double-click
        label = if paper {
            label.text_color(gpui::transparent_black())
        } else if selected {
            label.bg(c(cad.sketch_selected)).text_color(c(t.ui.bg_base))
        } else if hovered == Some(item) {
            label
                .bg(c(cad.viewport_bg_bottom))
                .border_1()
                .border_color(c(cad.sketch_preselected))
                .text_color(c(cad.sketch_preselected))
        } else if conflicting || color == cad.sketch_missing {
            label
                .bg(c(cad.viewport_bg_bottom))
                .border_1()
                .border_color(c(color))
                .text_color(c(color))
        } else {
            let text = if cons.driving {
                cad.sketch_dimension_text
            } else {
                cad.sketch_dimension_reference
            };
            let bg = cad.viewport_bg_bottom;
            if faint {
                label
                    .bg(c(bg.with_alpha(0.7)))
                    .text_color(c(text.with_alpha(0.45)))
            } else {
                label.bg(c(bg)).text_color(c(text))
            }
        };
        out.push(label.into_any_element());
        // why a feature's pane's did not open, under it
        if let Some((_, why)) = pane
            .and_then(|p| p.note.as_ref())
            .filter(|(of, _)| *of == id)
        {
            out.push(
                caption(t)
                    .absolute()
                    .left(px(x - tw / 2.))
                    .top(px(y + 13.))
                    .text_color(c(t.ui.text))
                    .child(why.to_string())
                    .into_any_element(),
            );
        }
    }
    typed
}

/// Show Me How's outline's dimension values and relation glyphs, faint in
/// the guide's colour, never clicked: what the user is
/// to add, as the sketch will show it.
pub fn outline_marks(doc: &OpenDocument, t: &Theme, w: f64, h: f64) -> Vec<AnyElement> {
    let (Some(e), Some(o)) = (
        doc.guide_outline_editor.as_ref(),
        doc.guide_outline.as_ref(),
    ) else {
        return vec![];
    };
    let [origin, x, y, _] = o.frame;
    let at = |q: Point2| {
        let (x, y) = doc.camera.project(origin + x * q[0] + y * q[1], w, h)?;
        Some((x as f32, y as f32))
    };
    let v = View { at: &at };
    let upp = doc.camera.units_per_pixel(h);
    let held = guide_held(doc, o);
    let mark = t.ui.show_me;
    let ground = t.cad.viewport_bg_bottom.with_alpha(0.7);
    let mut out = vec![];
    for (cons, spec) in e.dimensions().filter(|(c, _)| !held.contains(&c.id)) {
        let Some(layout) = e.dim_layout(cons, &spec, upp) else {
            continue;
        };
        let Some((x, y)) = v.at(layout.text_at) else {
            continue;
        };
        let text = dimension::label(&spec, e.units).to_string();
        let tw = mono_width(&text, 12.) + 8.;
        out.push(
            div()
                .absolute()
                .left(px(x - tw / 2.))
                .top(px(y - 9.))
                .h(px(18.))
                .px(px(4.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(3.))
                .border_1()
                .border_color(c(mark.with_alpha(0.45)))
                .bg(c(ground))
                .font_family(MONO)
                .text_size(px(12.))
                .text_color(c(mark.with_alpha(0.85)))
                .child(text)
                .into_any_element(),
        );
    }
    for g in glyphs::layout(&e.model) {
        if g.subtle || held.contains(&g.constraint) {
            continue;
        }
        let Some((x, y)) = v.at(g.at) else { continue };
        let (ax, ay) = v.dir(g.at, g.away, upp);
        let (lx, ly) = v.dir(g.at, g.along, upp);
        let k = g.slot as f32 * 21.;
        let (gx, gy) = (x + ax * 15. + lx * (k + 4.), y + ay * 15. + ly * (k + 4.));
        out.push(
            div()
                .absolute()
                .left(px(gx - 9.))
                .top(px(gy - 9.))
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(3.))
                .border_1()
                .border_color(c(mark.with_alpha(0.45)))
                .bg(c(ground))
                .child(ic(relation_icon(g.kind), 12., mark.with_alpha(0.85)))
                .into_any_element(),
        );
    }
    out
}

/// The outline's relations and dimensions the sketch open holds already
/// (`show_me::held`): drawn no more.
pub fn guide_held(
    doc: &OpenDocument,
    o: &crate::show_me::Outline,
) -> std::collections::BTreeSet<ConstraintId> {
    match (doc.editor.as_ref(), doc.session()) {
        (Some(e), Some(s)) => crate::show_me::held(o, &e.model.state, &s.frame),
        _ => Default::default(),
    }
}

/// The dimensions of the sketches a feature being edited uses, over the view.
pub fn pane_dimensions(
    state: &Entity<AppState>,
    doc: &OpenDocument,
    theme: &Theme,
    w: f64,
    h: f64,
) -> Vec<AnyElement> {
    let mut out = vec![];
    let upp = doc.camera.units_per_pixel(h);
    let mut typed = None;
    for p in &doc.pane_sketches {
        let [o, x, y, _] = p.frame;
        let at = |q: Point2| {
            let (x, y) = doc.camera.project(o + x * q[0] + y * q[1], w, h)?;
            Some((x as f32, y as f32))
        };
        let v = View { at: &at };
        let pane = Some((p, !doc.pane_full(p)));
        let of = dimension_values(state, &p.editor, theme, &v, upp, false, pane, &mut out);
        typed = typed.or(of);
    }
    out.extend(typed);
    out
}

pub fn overlay(
    state: &Entity<AppState>,
    keymap: &cad_commands::Keymap,
    doc: &OpenDocument,
    e: &Editor,
    theme: &Theme,
    w: f64,
    h: f64,
) -> Layers {
    let at = |p: Point2| {
        let world = doc.sketch_to_world(p)?;
        let (x, y) = doc.camera.project(world, w, h)?;
        Some((x as f32, y as f32))
    };
    overlay_on(
        state,
        keymap,
        e,
        theme,
        &at,
        (w as f32, h as f32),
        doc.camera.units_per_pixel(h),
        false,
    )
}

/// A sketch's overlay in two layers: its marks (points,
/// relation glyphs, dimension values, what a tool draws, snap markers), which
/// the view's docks cover as they cover its curves, and what is typed into or
/// clicked by the pointer (a tool's values, the toolbar by the selection),
/// over everything.
pub struct Layers {
    pub marks: Vec<AnyElement>,
    pub top: Vec<AnyElement>,
}

impl Layers {
    /// Both, the marks under: where nothing lies between them.
    pub fn all(self) -> Vec<AnyElement> {
        let mut out = self.marks;
        out.extend(self.top);
        out
    }
}

/// How near two glyphs of the model's held curves are drawn as one: a third of
/// a glyph.
const PILE: f32 = 6.;

/// Where each glyph of a curve held on the model is drawn, by its place and its
/// icon, one a [`PILE`]: a whole model projected has thousands,
/// most of them all but under another like it seen from afar, and each is as
/// much to draw. Counted from `from`, a point that moves with the sketch, so
/// the same ones show while the view is moved.
struct Piles {
    from: (f32, f32),
    taken: HashSet<(i32, i32, &'static str)>,
}

impl Piles {
    fn new(from: Option<(f32, f32)>) -> Self {
        Self {
            from: from.unwrap_or_default(),
            taken: HashSet::new(),
        }
    }

    /// Whether the glyph `icon` at `(x, y)` is the first there.
    fn first(&mut self, (x, y): (f32, f32), icon: &'static str) -> bool {
        let cell = |v: f32, from: f32| ((v - from) / PILE).floor() as i32;
        self.taken
            .insert((cell(x, self.from.0), cell(y, self.from.1), icon))
    }
}

/// The marks to draw of `marks`, all of one size and opaque: of those at one
/// place (a corner's ends), the last alone, which covers the others.
fn uncovered<T>(marks: Vec<((f32, f32), T)>) -> Vec<((f32, f32), T)> {
    let place = |(x, y): (f32, f32)| ((x * 4.).round() as i32, (y * 4.).round() as i32);
    let mut last: HashMap<(i32, i32), usize> = HashMap::new();
    for (i, (at, _)) in marks.iter().enumerate() {
        last.insert(place(*at), i);
    }
    (marks.into_iter().enumerate())
        .filter(|(i, (at, _))| last.get(&place(*at)) == Some(i))
        .map(|(_, m)| m)
        .collect()
}

/// Whether anything within `room` of `(x, y)` is in a view of `size`.
fn in_view((x, y): (f32, f32), size: (f32, f32), room: f32) -> bool {
    x > -room && y > -room && x < size.0 + room && y < size.1 + room
}

/// The overlay for an editor whose sketch points reach the screen through
/// `at`, `upp` sketch units a pixel, in a view of `size` pixels: a part's
/// viewport or a drawing's canvas. On paper (`paper`) the drawing draws a dimension's value
/// itself: its label here is only where to click, lit when hovered or
/// selected.
pub fn overlay_on(
    state: &Entity<AppState>,
    keymap: &cad_commands::Keymap,
    e: &Editor,
    theme: &Theme,
    at: &dyn Fn(Point2) -> Option<(f32, f32)>,
    size: (f32, f32),
    upp: f64,
    paper: bool,
) -> Layers {
    let t = theme;
    let cad = &t.cad;
    let v = View { at };
    let mut out: Vec<AnyElement> = vec![];
    let classes = e.classify();
    let hovered = e.hovered();

    // ---- dimension values
    let typed = dimension_values(state, e, t, &v, upp, paper, None, &mut out);

    // ---- the dimension Automode Dimension would place (on paper the
    // drawing lays it out in its dimension style)
    if !paper
        && let Some(spec) = e.dimension_preview()
        && let Some(cursor) = e.cursor
        && let Some(layout) = dimension::layout(&e.model, &spec, cursor, upp)
        && let Some((x, y)) = v.at(layout.text_at)
    {
        let text = dimension::label(&spec, e.units).to_string();
        let tw = mono_width(&text, 12.) + 8.;
        out.push(
            div()
                .absolute()
                .left(px(x - tw / 2.))
                .top(px(y - 9.))
                .h(px(18.))
                .px(px(4.))
                .rounded(crate::kit::radius(3.))
                .bg(c(cad.viewport_bg_bottom))
                .border_1()
                .border_color(c(cad.sketch_dimension))
                .font_family(MONO)
                .text_size(px(12.))
                .text_color(c(cad.sketch_dimension_text))
                .child(text)
                .into_any_element(),
        );
    }

    // ---- relation glyphs
    // each glyph its own element: a relation has one by each curve it
    // ties, often in the same slot, and two elements of one id share one
    // hover, which the two then took from each other every frame (the app
    // froze with the pointer on one: an offset's line parallel to its
    // curve)
    let mut nth: HashMap<ConstraintId, usize> = HashMap::new();
    let tips = std::rc::Rc::new(t.clone());
    let mut piles = Piles::new(v.at([0.0, 0.0]));
    for g in glyphs::layout(&e.model) {
        let n = {
            let k = nth.entry(g.constraint).or_insert(0);
            *k += 1;
            *k - 1
        };
        if !glyph_shown(e, &g) {
            continue;
        }
        let Some((x, y)) = v.at(g.at) else { continue };
        let (ax, ay) = v.dir(g.at, g.away, upp);
        let (lx, ly) = v.dir(g.at, g.along, upp);
        let k = g.slot as f32 * 21.;
        let (gx, gy) = (x + ax * 15. + lx * (k + 4.), y + ay * 15. + ly * (k + 4.));
        if !in_view((gx, gy), size, 9.) {
            continue;
        }
        let item = SketchItem::Constraint { id: g.constraint };
        let solve = &e.model.state.solve;
        // one the solver cannot read is as bad as one that conflicts
        // (it showed as if it held)
        let bad =
            solve.conflicting.contains(&g.constraint) || solve.malformed.contains(&g.constraint);
        // one the others already hold: as any other, faded, never a
        // warning
        let redundant = !bad && crate::viewport_scene::is_redundant(solve, g.constraint);
        let base = if bad {
            cad.sketch_conflicting
        } else if redundant {
            let k = cad.sketch_constraint_glyph;
            k.with_alpha(k.a * crate::viewport_scene::REDUNDANT_FADE)
        } else {
            cad.sketch_constraint_glyph
        };
        let selected = e.is_selected(&item);
        let hot = hovered == Some(item);
        if let Some(hold) = g.held
            && !(bad || redundant || selected || hot)
            && !piles.first((gx, gy), crate::sketch_edit::hold_icon(hold))
        {
            continue;
        }
        let (bg, fg, border) = if selected {
            (cad.sketch_selected, t.ui.bg_base, cad.sketch_selected)
        } else if hot {
            (
                cad.viewport_bg_bottom,
                cad.sketch_preselected,
                cad.sketch_preselected,
            )
        } else {
            (cad.viewport_bg_bottom, base, base)
        };
        let st = state.clone();
        let hs = state.clone();
        // its words are made when its tooltip shows: made for every glyph of
        // every frame, they were most of a frame
        let ts = state.clone();
        let theme = tips.clone();
        let id = g.constraint;
        let tool_running =
            e.tool.is_some() || !matches!(e.mode, crate::sketch_edit::EditMode::Select);
        // a pattern's glyph: its kind's icon, and a double-click edits it
        let pattern = g.kind == cad_sketch::ConstraintKind::Pattern;
        let item_id = g.constraint.0;
        let icon = match (
            cad_sketch::tools::pattern::step_of_tie(&e.model, g.constraint)
                .and_then(|s| e.model.geometry(s))
                .map(|i| &i.geometry),
            g.held,
        ) {
            (Some(cad_sketch::Geometry::Arc { .. }), _) => "sketch-circular-pattern",
            // held on the model: crossing the plane or projected
            (_, Some(hold)) => crate::sketch_edit::hold_icon(hold),
            _ => e.constraint_icon(g.constraint, g.kind),
        };
        out.push(
            div()
                .id((
                    "glyph",
                    (g.constraint.0 as usize) << 12 | n.min(63) << 6 | g.slot.min(63),
                ))
                .absolute()
                .left(px(gx - 9.))
                .top(px(gy - 9.))
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(3.))
                .border_1()
                .border_color(c(border))
                .bg(c(bg))
                .cursor_pointer()
                .child(ic(icon, 12., fg))
                .children(crate::targets::mark(|| {
                    format!("glyph/{}", e.describe(id).0)
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    move |ev: &gpui::MouseDownEvent, _, cx: &mut App| {
                        // a running tool takes the press (a trim stroke
                        // may start on a glyph); else it selects it
                        if tool_running {
                            return;
                        }
                        cx.stop_propagation();
                        // a pattern's opens it in its pane again
                        if pattern && ev.click_count >= 2 {
                            st.update(cx, |s, cx| {
                                s.run("sketch.edit_pattern", json!({ "constraint": item_id }));
                                cx.notify();
                            });
                            return;
                        }
                        select_item(&st, item, ev.modifiers.shift, cx);
                    },
                )
                .on_hover(move |on: &bool, _: &mut Window, cx: &mut App| {
                    hover_item(&hs, on.then_some(item), cx);
                })
                .tooltip(move |_, cx| {
                    let (title, sub) = ts
                        .read(cx)
                        .pane_sketch_editor()
                        .map(|e| e.describe(id))
                        .unwrap_or_default();
                    Tooltip::view(
                        cad_words::app::clauses(&title, &sub).to_string(),
                        None,
                        &theme,
                        cx,
                    )
                })
                .into_any_element(),
        );
    }

    // ---- what Check Sketch or Exit found: a tag by each place (the
    // curves and a ring are drawn with the geometry)
    let mut tagged: Vec<(f32, f32)> = vec![];
    // where tags went (x, y, width): one that would cover another goes
    // below it
    let mut boxes: Vec<(f32, f32, f32)> = vec![];
    for f in &e.findings {
        let Some((x, y)) = v.at(f.at) else { continue };
        // one tag a place (a crossing found from both curves)
        if tagged
            .iter()
            .any(|(a, b)| (a - x).abs() < 4. && (b - y).abs() < 4.)
        {
            continue;
        }
        tagged.push((x, y));
        let text = match f.size {
            Some(d) => format!(
                "{} {}",
                f.problem.tag(),
                e.units.number(d, Quantity::Length)
            ),
            None => f.problem.tag().to_owned(),
        };
        let w = text.chars().count() as f32 * 6.2 + 10.;
        let (tx, mut ty) = (x + 10., y - 24.);
        while boxes
            .iter()
            .any(|(bx, by, bw)| tx < bx + bw && *bx < tx + w && (ty - by).abs() < 17.)
        {
            ty += 18.;
        }
        boxes.push((tx, ty, w));
        let bg = cad.viewport_bg_bottom;
        out.push(
            div()
                .absolute()
                .left(px(tx))
                .top(px(ty))
                .h(px(16.))
                .px(px(4.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(3.))
                .text_size(px(11.))
                .grows_to_text()
                .bg(c(bg.with_alpha(bg.a * 0.85)))
                .text_color(c(t.ui.warning))
                .child(text)
                .into_any_element(),
        );
    }

    // ---- points (ends, centres, control points; the origin is drawn by
    // the viewport), every one the same mark (`point_mark`) as big as
    // Settings' Point size (`SketchLook`), as every one picks within its
    // Point pick distance; those kept on what the model lost in its
    // colour, those kept on the model in the reference colour, as their
    // curves
    let lost = e.model.lost_copies();
    let held = e.model.held_copies();
    let lit = e.hovered_missing_copies();
    // those lit go on top: a point on another (a curve's end on its
    // control point, a corner's two ends) never hides the one lit
    let mut on_top = vec![];
    let mut marks: Vec<((f32, f32), Rgba)> = vec![];
    for (geo, pos, p) in items::pickable_points(&e.model) {
        let item = SketchItem::Point { geo, pos };
        // the origin too while a click would take it, or it is picked
        if geo.is_axis() && hovered != Some(item) && !e.is_selected(&item) {
            continue;
        }
        // a sketch entity's points only while they show;
        // its base point always
        if let Some(ent) = e.model.entity_of(geo)
            && geo != ent.base
            && !e.box_points_shown(ent)
        {
            continue;
        }
        let Some((x, y)) = v.at(p).filter(|at| in_view(*at, size, 24.)) else {
            continue;
        };
        let construction = e.model.geometry(geo).is_some_and(|g| g.construction);
        // opaque: a construction line is see-through, its points and a
        // curve's control points are not
        let mut color = own_color(
            t,
            classes.get(&geo).copied(),
            construction,
            lost.contains(&geo),
            held.contains(&geo),
        )
        .with_alpha(1.0);
        let mut shown_lit = true;
        if e.is_selected(&item) {
            color = cad.sketch_selected;
        } else if hovered == Some(item) || lit.contains(&geo) || e.hover_set.contains(&item) {
            color = cad.sketch_preselected;
        } else {
            shown_lit = false;
        }
        if shown_lit {
            on_top.push(point_mark(e, (x, y), true, color));
        } else {
            marks.push(((x, y), color));
        }
    }
    out.push(point_marks(e, uncovered(marks)));
    out.extend(on_top);
    // ---- the selected fillet round's radius handle
    if let Some((h, centre)) = e.round_handle() {
        let lit = e.rounding()
            || e.cursor.is_some_and(|q| {
                cad_sketch::geometry::distance(q, h) <= crate::sketch_edit::PICK_PX * e.px
            });
        out.extend(handle_mark(
            t,
            &v,
            HandleKind::Tension { from: centre },
            h,
            lit,
        ));
    }
    // ---- the selected text's turn handle
    if let Some(h) = e.turn_handle() {
        let lit = e.turning()
            || e.cursor.is_some_and(|q| {
                cad_sketch::geometry::distance(q, h) <= crate::sketch_edit::PICK_PX * e.px
            });
        out.extend(handle_mark(t, &v, HandleKind::Flip, h, lit));
    }

    // ---- a dragged point's snap and the relation dropping it adds
    if e.dragging()
        && let Some(snap) = &e.snap
    {
        out.extend(snap_marker(e, t, &v, snap));
        if let Some(kind) = cad_sketch::autoconstrain::snap_relation(&e.model, snap) {
            out.extend(relation_badge(t, &v, e.kind_icon(kind), snap.point, 0));
        }
    }

    // ---- a kept bridge selected: its handles while its relations
    // hold, on a plane too
    if e.tool.is_none() {
        for p in cad_sketch::tools::bridge::held_handles(&e.model, &e.selection) {
            if let Preview::Handle { kind, at, lit } = p {
                out.extend(handle_mark(t, &v, kind, at, lit));
            }
        }
    }

    // the marks drawn before a tool's values, once those begin
    let mut top_from: Option<Vec<AnyElement>> = None;
    // ---- tool: vertices, snap marker, badges, fields
    if let Some(tool) = &e.tool {
        let mut badges = 0;
        for p in &tool.out.preview {
            match p {
                // a point of what is drawn, marked as the sketch's points are
                Preview::Vertex(q) => {
                    if let Some(at) = v.at(*q) {
                        out.push(point_mark(e, at, false, cad.sketch_preview));
                    }
                }
                Preview::Snap(snap) => out.extend(snap_marker(e, t, &v, snap)),
                Preview::Relation { kind, at } => {
                    out.extend(relation_badge(t, &v, e.kind_icon(*kind), *at, badges));
                    badges += 1;
                }
                // a bridge's handles: a diamond to slide an
                // end, a grip at a tension arrow's tip (its shaft the renderer's),
                // a curled arrow to turn the way it leaves
                Preview::Handle { kind, at, lit } => {
                    out.extend(handle_mark(t, &v, *kind, *at, *lit));
                }
                Preview::Label { at, text, tone } => {
                    let Some((x, y)) = v.at(*at) else { continue };
                    let (color, mono) = match tone {
                        LabelTone::Along => (cad.pick_inputs[0], true),
                        LabelTone::Tension => (t.ui.warning, true),
                        LabelTone::Meet => (t.ui.text, false),
                    };
                    let label = div()
                        .absolute()
                        .left(px(x))
                        .top(px(y - 10.))
                        .h(px(20.))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .rounded(crate::kit::radius(4.))
                        .bg(c(cad.viewport_bg_bottom))
                        .text_size(px(11.5))
                        .text_color(c(color))
                        .grows_to_text()
                        .child(text.clone());
                    out.push(
                        if mono {
                            label.font_family(MONO)
                        } else {
                            label.font_weight(gpui::FontWeight::SEMIBOLD)
                        }
                        .into_any_element(),
                    );
                }
                Preview::Geometry { .. }
                | Preview::Remove(_)
                | Preview::Lit { .. }
                | Preview::Comb(_) => {}
            }
        }
        // what is typed, and the toolbar by the selection: over the docks
        top_from = Some(std::mem::take(&mut out));
        // a tool with a pane shows its values there
        let fields = if e.pane().is_some() {
            std::borrow::Cow::Borrowed(&[][..])
        } else {
            e.fields()
        };
        for (i, f) in fields.iter().enumerate() {
            let Some((x, y)) = v.at(f.at) else { continue };
            let q = match f.kind {
                FieldKind::Length => Quantity::Length,
                FieldKind::Angle => Quantity::Angle,
                FieldKind::Count | FieldKind::Factor | FieldKind::Percent => Quantity::Number,
            };
            let unit = match f.kind {
                FieldKind::Factor => "×".to_owned(),
                FieldKind::Percent => "%".to_owned(),
                _ => e.units.suffix(q),
            };
            let typing = e.entry.as_ref().filter(|en| en.field == i);
            if let Some(en) = typing {
                let next = fields
                    .get((i + 1) % fields.len())
                    .filter(|_| fields.len() > 1)
                    .map(|n| words::tab_label(n.label.clone()).to_string())
                    .unwrap_or_default();
                let snap = e
                    .snap_words()
                    .map(|d| format!(" · {d}"))
                    .unwrap_or_default();
                let snap = match crate::value_field::read(
                    en.value.text(),
                    en.value.kind,
                    e.units,
                    &Vars(&e.variables),
                ) {
                    Ok(crate::value_field::Typed::Bound { value, .. }) => {
                        format!(" · = {}{snap}", e.units.number(value, q))
                    }
                    _ => snap,
                };
                out.push(
                    value_box(
                        state,
                        t,
                        &en.value,
                        &e.variables,
                        &unit,
                        words::label_applies_next_snap(f.label, &next, &snap).to_string(),
                        false,
                    )
                    .absolute()
                    .left(px(x + 10.))
                    .top(px(y + 10.))
                    .into_any_element(),
                );
                continue;
            }
            let text = match f.kind {
                FieldKind::Length => e.units.number(f.value, q).to_string(),
                FieldKind::Angle => e.units.show(f.value, q).to_string(),
                FieldKind::Count => format!("{}", f.value.round()),
                FieldKind::Factor => format!("×{}", e.units.number(f.value, q)),
                FieldKind::Percent => format!("{}%", e.units.number(f.value, q)),
            };
            let focus = tool.focus == i && e.entry.is_none();
            let mut pill = div()
                .absolute()
                .left(px(x + 8.))
                .top(px(y + 8.))
                .h(px(18.))
                .px(px(5.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(crate::kit::radius(4.))
                .bg(c(cad.viewport_bg_bottom))
                .font_family(MONO)
                .text_size(px(11.5))
                .grows_to_text();
            if f.locked {
                pill = pill
                    .border_1()
                    .border_color(c(t.ui.accent))
                    .text_color(c(t.ui.accent))
                    .child(ic("lock", 11., t.ui.accent))
                    .child(text);
            } else {
                pill = pill
                    .text_color(c(if focus {
                        t.ui.text_strong
                    } else {
                        t.ui.text_muted
                    }))
                    .child(text);
                if focus && i == 0 {
                    pill = pill.child(key_hint(words::TYPE.text(), t.ui.text_faint, 10.5));
                }
            }
            out.push(pill.into_any_element());
        }
    }

    let (marks, mut top) = match top_from {
        Some(marks) => (marks, out),
        None => (out, vec![]),
    };
    // ---- context toolbar for the selection
    if e.tool.is_none()
        && e.dim_edit.is_none()
        && matches!(e.mode, EditMode::Select)
        && !e.selection.is_empty()
        && let Some(bar) = context_toolbar(state, keymap, e, t)
    {
        top.push(bar);
    }
    top.extend(typed);
    Layers { marks, top }
}

/// The marker of what a point snapped to: an end, a middle, a centre, a
/// quadrant, a curve.
fn snap_marker(
    e: &Editor,
    t: &Theme,
    v: &View,
    snap: &cad_sketch::snap::Snap,
) -> Option<AnyElement> {
    let icon = match snap.kind {
        SnapKind::Point {
            geo,
            pos: PointPos::Mid,
        } => match e.model.geometry(geo).map(|g| &g.geometry) {
            Some(Geometry::Line { .. }) => "snap-mid",
            _ => "snap-origin",
        },
        SnapKind::Point { .. } => "snap-end",
        SnapKind::Origin => "snap-origin",
        SnapKind::OnCurve { .. } => "snap-on",
        SnapKind::Quadrant { .. } => "snap-quadrant",
        _ => return None,
    };
    let (x, y) = v.at(snap.point)?;
    Some(
        div()
            .absolute()
            .left(px(x - 8.))
            .top(px(y - 8.))
            .child(ic(icon, 16., t.cad.sketch_snap))
            .into_any_element(),
    )
}

/// A point of the sketch, the one mark every point is drawn with (an end,
/// a centre, a control point, a point of what a tool draws): as big as
/// Settings' Point size (`SketchLook::point_radius`), larger hovered or
/// selected, a dot whatever point it is (a control point's too, never a
/// square).
fn point_mark(e: &Editor, (x, y): (f32, f32), lit: bool, color: Rgba) -> AnyElement {
    let r = e.look.point_radius(lit) as f32;
    div()
        .absolute()
        .left(px(x - r))
        .top(px(y - r))
        .size(px(2. * r))
        .rounded(px(r))
        .bg(c(color))
        .into_any_element()
}

/// Every point not lit ([`point_mark`]), in the order given, one element for
/// them all: they take no click of their own, and an element each was much of a
/// frame where a whole model is projected.
fn point_marks(e: &Editor, marks: Vec<((f32, f32), Rgba)>) -> AnyElement {
    let r = px(e.look.point_radius(false) as f32);
    gpui::canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            // one layer: they are not sorted against each other
            window.paint_layer(bounds, |window| {
                for ((x, y), color) in marks {
                    let at = bounds.origin + gpui::point(px(x) - r, px(y) - r);
                    let dot = gpui::Bounds::new(at, gpui::size(r * 2., r * 2.));
                    window.paint_quad(gpui::fill(dot, c(color)).corner_radii(r));
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// A handle of what a tool shapes (a bridge's): a diamond
/// to slide an end, a grip at a tension arrow's tip (its shaft the
/// renderer's), a curled arrow to turn the way it leaves, a ring on a short
/// track for a G2 or G3 tension (its track the renderer's), a G badge saying
/// how an end meets.
fn handle_mark(t: &Theme, v: &View, kind: HandleKind, at: Point2, lit: bool) -> Option<AnyElement> {
    let cad = &t.cad;
    let (x, y) = v.at(at)?;
    let hot = cad.sketch_preselected;
    match kind {
        HandleKind::Along { .. } => {
            let size = if lit { 12. } else { 9. };
            return Some(
                div()
                    .absolute()
                    .left(px(x - size / 2.))
                    .top(px(y - size / 2.))
                    .size(px(size))
                    .rounded_full()
                    .border_2()
                    .border_color(c(if lit { hot } else { t.ui.warning }))
                    .bg(c(cad.viewport_bg_bottom))
                    .into_any_element(),
            );
        }
        HandleKind::Meet { order } => {
            // the order's name as continuity is written, G0 to G3
            let g = ["G0", "G1", "G2", "G3"][usize::from(order.min(3))];
            return Some(
                div()
                    .absolute()
                    .left(px(x - 13.))
                    .top(px(y - 10.))
                    .h(px(20.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .rounded(crate::kit::radius(4.))
                    .border_1()
                    .border_color(c(if lit { hot } else { t.ui.border }))
                    .bg(c(if lit { hot } else { cad.viewport_bg_bottom }))
                    .text_size(px(11.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(c(if lit { t.ui.bg_base } else { t.ui.text }))
                    .grows_to_text()
                    .child(g)
                    .into_any_element(),
            );
        }
        _ => {}
    }
    let (icon, size, color) = match kind {
        HandleKind::Slide => (
            Some("handle-diamond"),
            if lit { 20. } else { 16. },
            if lit { hot } else { cad.pick_inputs[0] },
        ),
        HandleKind::Tension { .. } => (
            None,
            if lit { 11. } else { 8. },
            if lit { hot } else { t.ui.warning },
        ),
        HandleKind::Flip => (
            Some("handle-flip"),
            if lit { 20. } else { 17. },
            if lit { hot } else { t.ui.text },
        ),
        HandleKind::Along { .. } | HandleKind::Meet { .. } => return None,
    };
    let mark = div()
        .absolute()
        .left(px(x - size / 2.))
        .top(px(y - size / 2.));
    Some(
        match icon {
            Some(name) => mark.child(ic(name, size, color)),
            None => mark.size(px(size)).rounded_full().bg(c(color)),
        }
        .into_any_element(),
    )
}

/// The `n`th "will be added" badge of a relation at `at`.
fn relation_badge(
    t: &Theme,
    v: &View,
    icon: &'static str,
    at: Point2,
    n: usize,
) -> Option<AnyElement> {
    let (x, y) = v.at(at)?;
    let dx = 12. + n as f32 * 19.;
    Some(
        div()
            .absolute()
            .left(px(x + dx))
            .top(px(y - 28.))
            .size(px(17.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(3.))
            .bg(c(t.cad.sketch_snap))
            .child(ic(icon, 12., t.ui.bg_base))
            .into_any_element(),
    )
}

fn context_toolbar(
    state: &Entity<AppState>,
    keymap: &cad_commands::Keymap,
    e: &Editor,
    t: &Theme,
) -> Option<AnyElement> {
    let button =
        |id: (&'static str, usize), icon: &'static str, cmd: &'static str, title: String| {
            let theme = t.clone();
            let keys = state_keys(keymap, cmd);
            div()
                .id(id)
                .size(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(7.))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic(icon, 17., t.ui.text))
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(command(state, cmd, Value::Null))
                .tooltip(move |_, cx| Tooltip::view(title.clone(), keys.clone(), &theme, cx))
        };
    let mut bar = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 20.))
        .on_mouse_down(MouseButton::Left, stop);
    // what the selection offers, the right-click menu's list too
    let mut actions = e.selection_actions();
    if e.read_only {
        // only what looks at it (a comb, a chain's curves): the rest would
        // change it
        actions.relations.clear();
        actions
            .rest
            .retain(|a| !crate::pdm_docs::refused_to_look(a.command));
    }
    for (i, a) in actions.relations.iter().enumerate() {
        bar = bar.child(button(("ctx-rel", i), a.icon, a.command, a.title.clone()));
    }
    if !actions.relations.is_empty() {
        bar = bar.child(div().w(px(1.)).h(px(20.)).mx(px(3.)).bg(c(t.ui.border)));
    }
    for (i, a) in actions.rest.iter().enumerate() {
        bar = bar.child(button(("ctx", i), a.icon, a.command, a.title.clone()));
    }
    bar = bar.child(
        div()
            .pl(px(4.))
            .pr(px(8.))
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            .grows_to_text()
            .child(actions.count),
    );
    Some(bottom_centre(bar))
}

/// Bottom centre of the view, never over the geometry by the pointer,
/// where the next click (a shift-click to add) goes; above the solver's
/// dock (`sketch_docks`).
fn bottom_centre(bar: gpui::Div) -> AnyElement {
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(58.))
        .flex()
        .justify_center()
        .child(bar)
        .into_any_element()
}

/// A sketch command's key as the keymap has it in a sketch (the
/// toolbar shows only there), as a Mac user reads it.
fn state_keys(keymap: &cad_commands::Keymap, cmd: &str) -> Option<String> {
    keymap
        .keys_for(cmd, Some("sketch"))
        .first()
        .map(|k| crate::kit::chord_label(k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{
        Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, PointPos,
        SketchState,
    };

    #[test]
    fn held_glyphs_on_top_of_each_other_are_drawn_once() {
        let mut piles = Piles::new(Some((100.0, 100.0)));
        assert!(piles.first((200.0, 200.0), "project"));
        assert!(!piles.first((201.0, 201.0), "project"));
        // another kind there says something else
        assert!(piles.first((201.0, 201.0), "rel-pierce"));
        assert!(piles.first((220.0, 200.0), "project"));
        // the view moved: the same ones show
        let mut moved = Piles::new(Some((103.0, 104.0)));
        assert!(moved.first((203.0, 204.0), "project"));
        assert!(!moved.first((204.0, 205.0), "project"));
    }

    #[test]
    fn of_points_at_one_place_the_one_on_top_is_drawn() {
        let marks = vec![
            ((10.0, 10.0), 'a'),
            ((30.0, 10.0), 'b'),
            ((10.0, 10.0), 'c'),
        ];
        assert_eq!(
            uncovered(marks),
            vec![((30.0, 10.0), 'b'), ((10.0, 10.0), 'c')]
        );
    }

    #[test]
    fn a_subtle_glyph_stays_while_it_is_hovered_so_its_leave_is_heard() {
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        let joined = Constraint {
            id: ConstraintId(0),
            kind: ConstraintKind::Coincident,
            first: GeoRef {
                geo: GeoId(0),
                pos: PointPos::End,
            },
            second: Some(GeoRef {
                geo: GeoId(1),
                pos: PointPos::Start,
            }),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let mut e = Editor::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [10.0, 0.0], [10.0, 10.0]),
            ],
            constraints: vec![joined],
            ..Default::default()
        });
        let glyph = cad_sketch::glyphs::layout(&e.model)
            .into_iter()
            .find(|g| g.constraint == ConstraintId(0))
            .unwrap();
        assert!(glyph.subtle);
        assert!(!glyph_shown(&e, &glyph), "nothing hovered: hidden");
        e.hover = Some(SketchItem::Edge { geo: GeoId(0) });
        assert!(glyph_shown(&e, &glyph), "its line hovered: shown");
        // the pointer goes onto the glyph: the glyph is the hover now
        e.hover_widget = Some(SketchItem::Constraint {
            id: ConstraintId(0),
        });
        e.hover = None;
        assert!(
            glyph_shown(&e, &glyph),
            "still there, to hear the pointer leave"
        );
    }
}
