//! A drawing's panels: the left pane's three tabs (Outliner, Models, Styles), the floating sketch dock centred on the canvas's left
//! edge, the bottom-left panel (the running tool's steps and options, or what is
//! selected), the lost references banner, the dialogs, and the drawing's command
//! bar (its tools on the part bar's grid, in each tab's layout: `bar_layout`,
//! drawn by `command_bar::tool_grid`). Every button is a registry command; key
//! hints come from the keymap, so a remapped key shows.

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::controls::{Segment, Tone, chosen, segmented};
use crate::drawing_edit::PAPER;
use crate::drawing_edit::{
    Dialog, DimMode, DrawingEditor, DropAt, ExportFormat, Field, LeftTab, Node, RowSort, Sel,
    StyleKind, Tool,
};
use crate::kit::{
    OverView as _, TextFit as _, Tooltip, c, chord_label, command, float_shadow, ic, key_hint,
};
use crate::style_chips;
use crate::targets::Named as _;
use cad_core::units::Quantity;
use cad_drawing::model::{
    AnnKind, DimKind, HiddenLines, Orient, Placement, TangentEdges, TextAlign, ViewKind, ViewScale,
};
use cad_drawing::standard::{Paper, Projection, Standard};
use cad_drawing::style::role;
use cad_theme::{Rgba, Theme};
use cad_words::Shown;
use cad_words::ui::drawing_panels as words;
use cad_words::ui::drawing_symbols as symbol_words;
use gpui::{
    AnyElement, App, Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, PathBuilder, Stateful, StatefulInteractiveElement, Styled, Window, canvas, div,
    point, px,
};
use serde_json::{Value, json};

/// A size on the paper as the panels show it, through the one way a value
/// reads (`drawing_edit::PAPER`, millimetres as ISO 128 gives them).
fn paper(v: f64) -> String {
    PAPER.show(v, Quantity::Length).to_string()
}

/// Its number alone.
fn paper_number(v: f64) -> String {
    PAPER.number(v, Quantity::Length).to_string()
}

/// A sheet's size: `420 × 297 mm`.
fn sheet_size(w: f64, h: f64) -> String {
    format!("{} × {}", paper_number(w), paper(h))
}

fn stop(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// The keys bound to `command` where the drawing is now, as shown.
pub fn keys(state: &AppState, command: &str) -> Option<String> {
    let here = state.keymap.keys_for(command, Some(state.key_context()));
    let base = state.keymap.keys_for(command, Some("drawing"));
    here.first().or(base.first()).map(|k| chord_label(k))
}

/// A floating dock or panel over the canvas: flat, its border alone sets
/// it off (no shadow, one background for all of them).
pub(crate) fn pane(t: &Theme) -> Div {
    div()
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border))
        .rounded(crate::kit::radius(10.))
        .on_mouse_down(MouseButton::Left, stop)
        .on_mouse_down(MouseButton::Right, stop)
        .over_view()
}

/// A section's heading in a panel: the one heading (`kit::heading`,
/// sentence case).
pub(crate) fn label(t: &Theme, text: impl Into<gpui::SharedString>) -> Div {
    crate::kit::heading(t, text)
}

/// A row of a panel: its label left, its control right.
pub(crate) fn row(t: &Theme, name: &str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(10.))
        .min_h(crate::kit::dense(30.))
        .child(
            div()
                .w(crate::kit::dense(96.))
                .flex_none()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(name.to_owned()),
        )
        .child(div().flex_1().min_w_0().child(control))
}

/// One of several (`controls::segmented`, the drawing panels' subtle
/// tone): each option runs its command with its args; `chosen` is the one
/// that holds now, if any, and a click on it changes nothing.
pub(crate) fn seg(
    state: &Entity<AppState>,
    t: &Theme,
    id: &str,
    options: Vec<(String, &'static str, Value)>,
    chosen: Option<usize>,
) -> Div {
    let st = state.clone();
    let mut segments = Vec::with_capacity(options.len());
    let mut commands = Vec::with_capacity(options.len());
    let cmd = options.first().map_or("", |o| o.1);
    for (i, (label, cmd, args)) in options.into_iter().enumerate() {
        segments.push(Segment::new(i, label));
        commands.push((cmd, args));
    }
    let el = segmented(
        id.to_owned(),
        t,
        Tone::Subtle,
        segments,
        chosen.as_ref(),
        move |i, _, cx| {
            if Some(i) == chosen {
                return;
            }
            let (cmd, args) = commands[i].clone();
            st.update(cx, |s, cx| {
                s.run(cmd, args);
                cx.notify();
            });
        },
    );
    crate::kit::unless_refused(id.to_owned(), cmd, el, t)
}

/// A panel row's on/off: the shared switch (`controls::switch`), running `cmd` with `args` when flipped.
pub(crate) fn toggle(
    state: &Entity<AppState>,
    t: &Theme,
    id: &str,
    on: bool,
    cmd: &'static str,
    args: Value,
) -> impl IntoElement {
    let st = state.clone();
    let el = crate::controls::switch(id.to_owned(), t, on, move |_, _, cx| {
        st.update(cx, |s, cx| {
            s.run(cmd, args.clone());
            cx.notify();
        })
    });
    crate::kit::unless_refused(id.to_owned(), cmd, el, t)
}

/// The shared small button (`controls::small_button`) running `cmd`.
pub(crate) fn small_button(
    state: &Entity<AppState>,
    t: &Theme,
    id: &str,
    text: &str,
    cmd: &'static str,
    args: Value,
) -> impl IntoElement {
    let el = crate::controls::small_button(id.to_owned(), t, text.to_owned(), true)
        .on_click(command(state, cmd, args));
    crate::kit::unless_refused(id.to_owned(), cmd, el, t)
}

/// A text or number field: click to type, the caret where clicked (numbers
/// and names start selected), drag or Shift-click to select, double-click a
/// word, Tab to the next field. A number field reads right-aligned with
/// spinners and steps with ↑↓.
#[allow(clippy::too_many_arguments)]
pub(crate) fn input(
    state: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    field: Field,
    args: Value,
    shown: String,
    note: Option<String>,
    mono: bool,
) -> impl IntoElement {
    input_with(state, t, e, field, args, shown, note, mono, None)
}

/// [`input`] with a placeholder: what an empty field takes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn input_with(
    state: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    field: Field,
    args: Value,
    shown: String,
    note: Option<String>,
    mono: bool,
    placeholder: Option<String>,
) -> impl IntoElement {
    let editing = e.editing.as_ref().filter(|x| x.target == field);
    let number = field.number().is_some() || field.is_scale();
    // a number as it is kept or as `paper` shows it, with the language's mark
    let shown = match field.takes_number() {
        true => Shown::new(cad_words::kept_number(&shown)).to_string(),
        false => shown,
    };
    let args_for_presets = args.clone();
    e.tab_order
        .borrow_mut()
        .push((e.tab_group.get(), args.clone()));
    let id = gpui::SharedString::from(format!("input-{}", args));
    let key = id.clone();
    let size = if mono { 11.5 } else { 12.0 };
    let family: gpui::SharedString = if mono {
        MONO.into()
    } else {
        crate::assets::SANS.into()
    };
    // where the text starts on screen, so a click finds its character
    let origin: std::rc::Rc<std::cell::Cell<Option<gpui::Point<gpui::Pixels>>>> =
        Default::default();
    let text_now = editing
        .map(|x| x.shown().into_owned())
        .unwrap_or_else(|| shown.clone());
    let byte_at = {
        let family = family.clone();
        let origin = origin.clone();
        let text = text_now.clone();
        move |x: gpui::Pixels, window: &mut Window| -> usize {
            match origin.get() {
                Some(o) => nearest_byte(window, &text, &family, size, x - o.x),
                None => text.len(),
            }
        }
    };
    let mut el = div()
        .id(id)
        .relative()
        .h(crate::kit::dense(26.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .text_size(px(size))
        .font_family(family.clone())
        .text_color(c(t.ui.text_strong))
        .overflow_hidden()
        .cursor(gpui::CursorStyle::IBeam);
    let mut body = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .overflow_hidden();
    if number {
        body = body.justify_end();
    }
    // the text's left edge, measured as it is laid out
    let probe = {
        let origin = origin.clone();
        gpui::canvas(move |b, _, _| origin.set(Some(b.origin)), |_, _, _, _| {})
            .w(crate::kit::dense(0.))
            .h(crate::kit::dense(0.))
    };
    match editing {
        Some(fe) => {
            el = el.border_color(c(t.ui.accent)).child(edit_probe(e));
            body = body.child(probe).child(typed_text(t, fe));
            // a press moves the caret (Shift extends, two a word, three
            // all); dragging selects
            let st = state.clone();
            let at = byte_at.clone();
            el = el.on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                cx.stop_propagation();
                let i = at(ev.position.x, window);
                let (count, shift) = (ev.click_count, ev.modifiers.shift);
                st.update(cx, |s, cx| {
                    if let Some(d) = s.drawing_mut() {
                        d.field_click(i, count, shift);
                    }
                    cx.notify();
                })
            });
            let st = state.clone();
            let at = byte_at.clone();
            el = el.on_mouse_move(move |ev, window, cx| {
                if ev.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let i = at(ev.position.x, window);
                st.update(cx, |s, cx| {
                    if let Some(d) = s.drawing_mut() {
                        d.field_drag(i);
                    }
                    cx.notify();
                })
            });
        }
        None => {
            el = el
                .border_color(c(t.ui.border))
                .hover(|s| s.border_color(c(t.ui.border_strong)));
            let empty = shown.is_empty();
            body = body.child(probe).child(
                div()
                    .truncate()
                    .text_color(c(if empty {
                        t.ui.text_faint
                    } else {
                        t.ui.text_strong
                    }))
                    .child(if empty {
                        placeholder.clone().unwrap_or_else(|| " ".to_owned())
                    } else {
                        shown
                    }),
            );
            // a press starts typing, the caret where it was
            let st = state.clone();
            let at = byte_at.clone();
            let select = field.selects_on_entry();
            el = el.on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                let mut a = args.clone();
                if !select && !empty {
                    a["caret"] = json!(at(ev.position.x, window));
                    a["count"] = json!(ev.click_count);
                }
                st.update(cx, |s, cx| {
                    s.commit_typing();
                    s.run("drawing.edit", a);
                    cx.notify();
                })
            });
        }
    }
    el = el.child(body);
    // a scale also offers the standard scales
    let mut preset_list = Vec::new();
    if field.is_scale() {
        let name = format!("presets-{}", field_key(&field));
        let now = editing
            .map(|x| x.text.clone())
            .unwrap_or_else(|| text_now.clone());
        let st = state.clone();
        let key = name.clone();
        el = el.child(
            div()
                .id(gpui::SharedString::from(format!("{name}-btn")))
                .w(crate::kit::dense(18.))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .border_l_1()
                .border_color(c(t.ui.border))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .cursor(gpui::CursorStyle::PointingHand)
                .child(ic("chevron-down", 10., t.ui.text_muted))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        s.commit_typing();
                        if let Some(d) = s.drawing_mut() {
                            d.dropdown_keyed = false;
                            d.dropdown_keyed = false;
                            d.dropdown = if d.dropdown.as_deref() == Some(key.as_str()) {
                                None
                            } else {
                                Some(key.clone())
                            };
                        }
                        cx.notify();
                    })
                }),
        );
        if e.dropdown.as_deref() == Some(name.as_str()) {
            let items = cad_drawing::standard::Scale::PRESETS
                .iter()
                .map(|sc| {
                    let text = sc.to_string();
                    let mut a = args_for_presets.clone();
                    a["value"] = json!(text);
                    PopItem {
                        checked: text == now.trim(),
                        text,
                        cmd: "drawing.field_value",
                        args: a,
                        lead: None,
                        separator: false,
                        disabled: false,
                        bar: None,
                    }
                })
                .collect();
            preset_list = popup(state, t, e, &name, None, items, false, 28., true);
        }
    }
    if number {
        el = el.child(spinners(state, t, &field));
    }
    let list = editing
        .filter(|fe| !fe.suggest_closed && !matches!(fe.target, Field::Note(_)))
        .and_then(|_| suggestion_list(state, t, e, 300.));
    let el = div()
        .relative()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .child(el)
        .children(preset_list)
        .children(list.map(|l| {
            gpui::deferred(
                div().absolute().top(px(28.)).left_0().child(
                    gpui::anchored()
                        .snap_to_window_with_margin(gpui::Edges::all(px(8.)))
                        .child(l),
                ),
            )
            .priority(5)
        }))
        .children(note.map(|n| {
            div()
                .text_size(px(10.5))
                .text_color(c(t.ui.text_faint))
                .truncate()
                .child(n)
        }));
    crate::kit::unless_refused(key, "drawing.edit", el, t)
}

/// Records where a field being typed in is drawn (see
/// [`DrawingEditor::in_edit_box`]): an empty layer over its box.
pub fn edit_probe(e: &DrawingEditor) -> impl IntoElement {
    let boxes = e.edit_boxes.clone();
    gpui::canvas(
        move |b, _, _| {
            boxes.borrow_mut().push([
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ])
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// How wide one line of `text` is, as drawn in `family` at `size`.
pub fn text_width(
    window: &Window,
    text: &str,
    family: &gpui::SharedString,
    size: f32,
) -> gpui::Pixels {
    let run = gpui::TextRun {
        len: text.len(),
        font: gpui::Font {
            family: family.clone(),
            ..crate::assets::ui_font()
        },
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
        letter_spacing: None,
    };
    window
        .text_system()
        .shape_line(text.to_owned().into(), px(size), &[run])
        .width()
}

/// The character boundary of one line of `text` nearest `dx` pixels from
/// its start, as drawn in `family` at `size` (so a click puts the caret
/// where it landed).
pub fn nearest_byte(
    window: &mut Window,
    text: &str,
    family: &gpui::SharedString,
    size: f32,
    dx: gpui::Pixels,
) -> usize {
    let width = |i: usize| text_width(window, &text[..i], family, size);
    let stops: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();
    // widths grow with the boundary: halve to the nearest
    let (mut lo, mut hi) = (0usize, stops.len() - 1);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if width(stops[mid]) < dx {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo > 0 && (dx - width(stops[lo - 1])) < (width(stops[lo]) - dx) {
        lo -= 1;
    }
    stops[lo]
}

/// A line style list for an annotation, each style drawn as it looks;
/// Inherit takes `role`'s.
fn line_style_picker(
    state_entity: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    aid: u32,
    current: Option<String>,
    role_name: &str,
) -> impl IntoElement {
    let st = &e.drawing.styles;
    let ink = t.drawing.line;
    let set = |v: &str| json!({ "target": "line", "ann": aid, "prop": "style", "value": v });
    let mut opts = vec![DdOption {
        text: words::inherit_role_name(&role_name).to_string(),
        cmd: "drawing.set",
        args: set("inherit"),
        lead: Some(style_chips::line(&st.line(role_name), ink).into_any_element()),
    }];
    for x in &st.lines {
        opts.push(DdOption {
            lead: Some(style_chips::line(&st.line(&x.name), ink).into_any_element()),
            cmd: "drawing.set",
            args: set(&x.name),
            text: x.name.clone(),
        });
    }
    let shown = current
        .clone()
        .unwrap_or_else(|| words::inherit_role_name(&role_name).to_string());
    let lead = style_chips::line(&st.line(current.as_deref().unwrap_or(role_name)), ink)
        .into_any_element();
    let name = format!("line-style-{aid}");
    dropdown_rich(state_entity, t, e, &name, shown, Some(lead), opts)
}

/// An anchor's element as a person reads it: its kind and the view it
/// is in ("edge in Drawing View1"), never the engine's numbering
/// (decision 5); a drawing sketch's line or point by its place in the
/// sketch.
fn anchor_name(e: &cad_core::ids::ElementName, view: Option<&str>) -> String {
    let kind = match cad_drawing::sketch_geo::parse(e) {
        Some((_, true, i)) => return words::sketch_line_i(&(i + 1)).to_string(),
        Some((_, false, i)) => return words::sketch_point_i(&(i + 1)).to_string(),
        None => crate::app_state::pick_noun(&[e]).to_string(),
    };
    match view {
        Some(v) => words::kind_in_v(&kind, &v).to_string(),
        None => words::kind_alone(&kind).to_string(),
    }
}

/// The name of the view an annotation is placed in, for its anchors'.
fn anchor_view(d: &cad_drawing::model::Drawing, at: Placement) -> Option<&str> {
    match at {
        Placement::View(v) => d.view(v).map(|v| v.name.as_str()),
        _ => None,
    }
}

/// Its first letter a capital: a name that starts a row.
fn capitalised(s: String) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => s,
    }
}

/// The spinners: a 14 px column of ▲ and ▼ at a number field's right, each a step
/// (Shift ten).
fn spinners(state: &Entity<AppState>, t: &Theme, field: &Field) -> impl IntoElement {
    let half = |up: bool| {
        let st = state.clone();
        let field = field.clone();
        let fg = c(t.ui.text_faint);
        let (hover_bg, hover_fg) = (c(t.ui.bg_hover), c(t.ui.text_strong));
        div()
            .id(gpui::SharedString::from(format!(
                "spin-{}-{up}",
                field_key(&field)
            )))
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(fg)
            .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let o = b.origin;
                        let at = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
                        let mut p = PathBuilder::fill();
                        if up {
                            p.move_to(at(3., 0.));
                            p.line_to(at(6., 4.));
                            p.line_to(at(0., 4.));
                        } else {
                            p.move_to(at(0., 0.));
                            p.line_to(at(6., 0.));
                            p.line_to(at(3., 4.));
                        }
                        p.close();
                        if let Ok(path) = p.build() {
                            window.paint_path(path, fg);
                        }
                    },
                )
                .w(crate::kit::dense(6.))
                .h(crate::kit::dense(4.)),
            )
            .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                cx.stop_propagation();
                let shift = ev.modifiers.shift;
                st.update(cx, |s, cx| {
                    if let Some(d) = s.drawing_mut() {
                        d.spin(field.clone(), up, shift);
                    }
                    s.flush_drawings();
                    cx.notify();
                })
            })
    };
    div()
        .w(crate::kit::dense(14.))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(c(t.ui.border))
        .child(half(true).border_b_1().border_color(c(t.ui.border)))
        .child(half(false))
}

fn field_key(f: &Field) -> String {
    format!("{f:?}")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// The `{{` list while typing a text: each name in the accent's monospace with
/// its value and where it comes from, the highlighted row lit, every row
/// clickable, the list scrolling past 8.
pub fn suggestion_list(
    state: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    width: f32,
) -> Option<AnyElement> {
    let fe = e.editing.as_ref()?;
    if fe.suggest_closed {
        return None;
    }
    let suggestions = e.suggestions();
    if suggestions.is_empty() {
        return None;
    }
    let on = fe.suggestion.min(suggestions.len() - 1);
    let (list, scroll) = crate::controls::scroll_y("suggestions");
    let mut list = list
        .w(px(width))
        .max_h(crate::kit::dense(212.))
        .p(crate::kit::dense(4.))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 18.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(edit_probe(e));
    for (i, sg) in suggestions.iter().enumerate() {
        let st = state.clone();
        list = list.child(
            div()
                .id(gpui::SharedString::from(format!("suggest-{i}")))
                .flex()
                .items_center()
                .gap(crate::kit::dense(10.))
                .px(crate::kit::dense(8.))
                .h(crate::kit::dense(26.))
                .flex_none()
                .rounded(crate::kit::radius(5.))
                .bg(c(if i == on {
                    t.ui.accent_bg
                } else {
                    Rgba::default()
                }))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .text_size(px(12.))
                .font_family(crate::assets::SANS)
                .child(
                    div()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(c(t.ui.accent))
                        .child(format!("{{{{{}}}}}", sg.name)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text))
                        .child(if sg.value.is_empty() {
                            "—".to_owned()
                        } else {
                            sg.value.clone()
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(sg.source.clone()),
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        if let Some(d) = s.drawing_mut() {
                            d.pick_suggestion(i);
                        }
                        cx.notify();
                    })
                }),
        );
    }
    Some(crate::controls::with_thumb(list, scroll, false, t).into_any_element())
}

/// One choice in a drop-down: its text, what picking it runs, and an
/// optional picture before the text (a line type's dashes).
pub struct DdOption {
    pub text: String,
    pub cmd: &'static str,
    pub args: Value,
    pub lead: Option<AnyElement>,
}

/// A drop-down: the value, and when open, its options.
pub(crate) fn dropdown(
    state: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    name: &str,
    shown: String,
    options: Vec<(String, &'static str, Value)>,
) -> impl IntoElement {
    let options = options
        .into_iter()
        .map(|(text, cmd, args)| DdOption {
            text,
            cmd,
            args,
            lead: None,
        })
        .collect();
    dropdown_rich(state, t, e, name, shown, None, options)
}

/// A drop-down whose value and options may carry a picture. It behaves as
/// a Mac pop-up does: a click anywhere else or Esc closes it, the list
/// stays inside the window (opening over its button near the bottom), and
/// the current value is ticked.
fn dropdown_rich(
    state: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    name: &str,
    shown: String,
    shown_lead: Option<AnyElement>,
    options: Vec<DdOption>,
) -> impl IntoElement + use<> {
    let open = e.dropdown.as_deref() == Some(name);
    let st = state.clone();
    let key = name.to_owned();
    let cmd = options.first().map_or("", |o| o.cmd);
    let mut button = div()
        .id(gpui::SharedString::from(format!("dd-{name}")))
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if open { t.ui.accent } else { t.ui.border }))
        .text_size(px(12.))
        .text_color(c(t.ui.text_strong));
    if !open {
        button = button.hover(|s| s.border_color(c(t.ui.border_strong)));
    }
    let mut el = div().relative().child(
        button
            .children(shown_lead)
            .child(div().flex_1().truncate().child(shown.clone()))
            .child(ic("chevron-down", 12., t.ui.text_muted))
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    if let Some(d) = s.drawing_mut() {
                        d.dropdown_keyed = false;
                        d.dropdown = if d.dropdown.as_deref() == Some(key.as_str()) {
                            None
                        } else {
                            Some(key.clone())
                        };
                    }
                    cx.notify();
                })
            }),
    );
    if open {
        let items = options
            .into_iter()
            .map(|o| PopItem {
                checked: o.text == shown,
                text: o.text,
                // what is no value of its own stands apart from them
                separator: o.cmd != cmd,
                cmd: o.cmd,
                args: o.args,
                lead: o.lead,
                disabled: false,
                bar: None,
            })
            .collect();
        el = el.children(popup(state, t, e, name, None, items, false, 28., false));
    }
    crate::kit::unless_refused(format!("dd-{name}"), cmd, el, t)
}

/// One line of a pop-up list.
pub struct PopItem {
    pub text: String,
    pub cmd: &'static str,
    pub args: Value,
    pub lead: Option<AnyElement>,
    /// Ticked (the current value; a filter's shown sort).
    pub checked: bool,
    /// A rule above it.
    pub separator: bool,
    /// Shown, quiet, and does nothing (not built yet).
    pub disabled: bool,
    /// A command bar button under More: a right-click opens its size
    /// menu, as on the bar (`bar_layout`).
    pub bar: Option<(crate::bar_layout::BarTab, &'static str)>,
}

/// A pop-up list under its button (the caller's `relative` box), as a Mac
/// pop-up behaves: a click anywhere else or Esc closes it, and it stays
/// inside the window. `keep_open` lists (a filter's toggles) stay open as
/// they are clicked. `title` heads the list, as a section's heading.
#[allow(clippy::too_many_arguments)]
fn popup(
    state: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    name: &str,
    title: Option<&str>,
    items: Vec<PopItem>,
    keep_open: bool,
    top: f32,
    right: bool,
) -> Vec<AnyElement> {
    // a row, a rule with the room round it, the list's own edge, and the
    // tallest it gets before it scrolls
    const ROW: f32 = 26.;
    const RULE: f32 = 9.;
    const PAD: f32 = 4.;
    const LIST: f32 = 300.;
    // a click anywhere but the list closes it
    let close = state.clone();
    let backdrop = gpui::anchored().position(point(px(0.), px(0.))).child(
        div()
            .id(gpui::SharedString::from(format!("dd-{name}-away")))
            .w(crate::kit::dense(20000.))
            .h(crate::kit::dense(20000.))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                close.update(cx, |s, cx| {
                    if let Some(d) = s.drawing_mut() {
                        d.dropdown = None;
                        d.filter_open = false;
                    }
                    cx.notify();
                })
            })
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation()),
    );
    let (list, list_scroll) = crate::controls::scroll_y(format!("dd-{name}-list"));
    let mut list = list
        .min_w(px(if right { 160. } else { 180. }))
        .max_h(crate::kit::dense(LIST))
        .p(crate::kit::dense(PAD))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 18.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    if let Some(title) = title {
        list = list.child(
            div()
                .px(crate::kit::dense(8.))
                .pt(crate::kit::dense(4.))
                .pb(crate::kit::dense(6.))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_muted))
                .child(title.to_owned()),
        );
    }
    // the open list's choices, for ↑ ↓ and Enter
    *e.dropdown_items.borrow_mut() = items
        .iter()
        .map(|o| (o.cmd, o.args.clone(), o.checked))
        .collect();
    let hi = e.dropdown_hi.min(items.len().saturating_sub(1));
    // a long list opens at the row chosen, and follows the keyboard's
    let row = if e.dropdown_keyed {
        Some(hi)
    } else {
        items.iter().position(|o| o.checked)
    };
    if let Some(row) = row.filter(|r| *r < items.len()) {
        let mut at = e.dropdown_at.borrow_mut();
        if !at.as_ref().is_some_and(|(n, r)| n == name && *r == row) {
            *at = Some((name.to_owned(), row));
            let rules = |to: usize| items[..to].iter().filter(|o| o.separator).count();
            if e.dropdown_keyed {
                list_scroll.scroll_to_item(row + rules(row + 1) + usize::from(title.is_some()));
            } else {
                // in the middle, those next to it on both sides in sight
                let head = if title.is_some() { 28.0 } else { 0.0 };
                let top = |i: usize, rules: usize| head + i as f32 * ROW + rules as f32 * RULE;
                let [at, total, view] = [
                    top(row, rules(row + 1)),
                    top(items.len(), rules(items.len())) + 2.0 * PAD,
                    LIST,
                ]
                .map(|x| f32::from(crate::kit::dense(x)));
                let high = f32::from(crate::kit::dense(ROW));
                crate::controls::centre_in(&list_scroll, at, at + high, total, view);
            }
        }
    }
    for (i, o) in items.into_iter().enumerate() {
        if o.separator {
            list = list.child(
                div()
                    .my(crate::kit::dense((RULE - 1.) / 2.))
                    .mx(crate::kit::dense(4.))
                    .h(crate::kit::dense(1.))
                    .bg(c(t.ui.border)),
            );
        }
        let st = state.clone();
        let (cmd, args) = (o.cmd, o.args);
        let menu = o.bar.map(|bar| (state.clone(), bar));
        // the keyboard's row, lit as hover would be
        let lit = e.dropdown_keyed && i == hi;
        let disabled = o.disabled;
        let row_bg = if lit {
            c(t.ui.bg_hover)
        } else {
            gpui::transparent_black()
        };
        list = list.child(
            div()
                .id(gpui::SharedString::from(format!("dd-{name}-{i}")))
                .bg(row_bg)
                // full height: a long list scrolls rather than squeeze
                .flex_none()
                .h(crate::kit::dense(ROW))
                .pl(crate::kit::dense(8.))
                .pr(crate::kit::dense(6.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .rounded(crate::kit::radius(5.))
                .text_size(px(12.))
                .text_color(c(if o.checked {
                    t.ui.text_strong
                } else {
                    t.ui.text
                }))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .children(o.lead)
                .child(div().flex_1().truncate().child(o.text))
                .child(
                    div()
                        .w(crate::kit::dense(14.))
                        .flex_none()
                        .children(o.checked.then(|| ic("check", 12., t.ui.accent))),
                )
                .opacity(if o.disabled { 0.45 } else { 1.0 })
                .on_click(move |_, _, cx| {
                    if disabled {
                        return;
                    }
                    st.update(cx, |s, cx| {
                        if !keep_open && let Some(d) = s.drawing_mut() {
                            d.dropdown = None;
                        }
                        s.run(cmd, args.clone());
                        cx.notify();
                    })
                })
                .on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                    let Some((st, (tab, command))) = &menu else {
                        return;
                    };
                    cx.stop_propagation();
                    let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                    st.update(cx, |s, cx| {
                        if let Some(d) = s.drawing_mut() {
                            d.dropdown = None;
                        }
                        s.open_bar_menu(*tab, command, at);
                        cx.notify();
                    })
                }),
        );
    }
    let mut placed = div().absolute().top(px(top));
    placed = if right {
        placed.right_0()
    } else {
        placed.left_0().w_full()
    };
    let mut anchored = gpui::anchored().snap_to_window_with_margin(gpui::Edges::all(px(8.)));
    if right {
        anchored = anchored.anchor(gpui::Anchor::TopRight);
    }
    let placed =
        placed.child(anchored.child(crate::controls::with_thumb(list, list_scroll, false, t)));
    vec![
        gpui::deferred(backdrop).priority(3).into_any_element(),
        gpui::deferred(placed).priority(4).into_any_element(),
    ]
}

// --------------------------------------------------------------- left pane

/// Before the docks draw a drawing's panels each frame:
/// drawn first, so the fields drawn after say where they are; its fields
/// Tab among themselves (the Variables panel's name and value), the floating panels' among theirs.
pub fn begin_panels(state: &AppState) {
    if let Some(e) = state.drawing() {
        e.edit_boxes.borrow_mut().clear();
        e.tab_order.borrow_mut().retain(|(g, _)| *g != "left");
        e.tab_group.set("left");
        if e.dropdown.is_none() {
            e.dropdown_at.borrow_mut().take();
        }
    }
}

/// One of a drawing's panels, as its tab showed it.
pub fn panel_body(state_entity: &Entity<AppState>, state: &AppState, tab: LeftTab) -> AnyElement {
    let t = &state.theme;
    let Some(e) = state.drawing() else {
        return div().into_any_element();
    };
    match tab {
        LeftTab::Outliner => outliner(state_entity, state, e).into_any_element(),
        LeftTab::Models => models(state_entity, state, e).into_any_element(),
        LeftTab::Styles => {
            let (pane, scroll) = crate::controls::scroll_y("drawing-left-scroll");
            let pane = pane
                .flex_1()
                .min_h_0()
                .p(crate::kit::dense(6.))
                .child(styles(state_entity, state, e));
            crate::controls::with_thumb(pane, scroll, true, t).into_any_element()
        }
        LeftTab::Variables => {
            let (pane, scroll) = crate::controls::scroll_y("drawing-variables-scroll");
            let pane = pane
                .flex_1()
                .min_h_0()
                .child(variables(state_entity, state, e));
            crate::controls::with_thumb(pane, scroll, true, t).into_any_element()
        }
    }
}

pub fn left_pane(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    let t = &state.theme;
    let Some(e) = state.drawing() else {
        return div();
    };
    begin_panels(state); // the tab switch: the shared segmented control's pane tone
    let st = state_entity.clone();
    let track = segmented(
        "drawing-left-tabs",
        t,
        Tone::Pane,
        vec![
            Segment::new(LeftTab::Outliner, words::OUTLINER.text()),
            Segment::new(LeftTab::Models, words::MODELS.text()),
            Segment::new(LeftTab::Styles, words::STYLES.text()),
            Segment::new(LeftTab::Variables, words::VARIABLES.text()),
        ],
        Some(&e.left_tab),
        move |tab, _, cx| {
            let arg = match tab {
                LeftTab::Outliner => "outliner",
                LeftTab::Models => "models",
                LeftTab::Styles => "styles",
                LeftTab::Variables => "variables",
            };
            st.update(cx, |s, cx| {
                s.run("drawing.left_tab", json!({ "tab": arg }));
                cx.notify();
            });
        },
    )
    .flex_1();
    let body = panel_body(state_entity, state, e.left_tab);
    div()
        .w(px(state.settings.left_pane))
        .flex_none()
        .flex()
        .flex_col()
        .bg(c(t.ui.bg_surface))
        .rounded(crate::kit::radius(10.))
        .overflow_hidden()
        .child(
            div()
                .flex_none()
                .min_h(crate::kit::dense(40.))
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(6.))
                .flex()
                .items_center()
                .child(track),
        )
        .child(body)
}

/// The Variables tab: the drawing's variables as
/// a part's and an assembly's Variables tab lists theirs: a row a
/// variable, its name and what was typed (`=width/2` an expression), what
/// it comes to and how many texts use it, × to delete; + makes one, its
/// name typed first, Tab on to its value. Every text takes them as
/// `{{name}}`.
fn variables(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
) -> impl IntoElement {
    let t = &state.theme;
    let d = &e.drawing;
    let set =
        |prop: &str, value: Value| json!({ "target": "settings", "prop": prop, "value": value });
    let mut list = div().flex().flex_col().pb(crate::kit::dense(8.));
    list = list.child(
        div()
            .flex()
            .items_center()
            .h(crate::kit::dense(28.))
            .pl(crate::kit::dense(10.))
            .pr(crate::kit::dense(4.))
            .child(label(t, words::VARIABLES.text()).flex_1())
            .child(small_icon(
                state_entity,
                t,
                "dvar-new".into(),
                "plus",
                15.,
                words::NEW_VARIABLE.text().into(),
                "drawing.set",
                set("add_variable", Value::Null),
                false,
            )),
    );
    if d.variables.is_empty() {
        list = list
            .child(
                div()
                    .px(crate::kit::dense(10.))
                    .py(crate::kit::dense(6.))
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(c(t.ui.text_faint))
                    .child(words::NAMED_VALUES_FOR_ANY_TEXT_ON.text()),
            )
            .child(
                div()
                    .flex()
                    .px(crate::kit::dense(10.))
                    .pb(crate::kit::dense(6.))
                    .child(small_button(
                        state_entity,
                        t,
                        "dvar-new-empty",
                        words::NEW_VARIABLE.text(),
                        "drawing.set",
                        set("add_variable", Value::Null),
                    )),
            );
    }
    // what each comes to, as a sheet's text would show it
    let resolver = d
        .sheets
        .first()
        .map(|s| cad_drawing::layout::sheet_resolver(d, s, &e.system));
    for (i, v) in d.variables.iter().enumerate() {
        let uses = crate::drawing_edit::uses_of(d, &v.name);
        let shows = resolver
            .as_ref()
            .map(|r| r.render(&format!("{{{{{}}}}}", v.name)))
            .map(|r| (r.text, !r.problems.is_empty()))
            .unwrap_or_default();
        list = list.child(
            div()
                .flex()
                .flex_col()
                .gap(crate::kit::dense(3.))
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(6.))
                        .child(div().flex_1().min_w_0().child(input(
                            state_entity,
                            t,
                            e,
                            Field::VariableName(i),
                            json!({ "field": "variable_name", "index": i }),
                            v.name.clone(),
                            None,
                            false,
                        )))
                        .child(div().flex_1().min_w_0().child(input(
                            state_entity,
                            t,
                            e,
                            Field::VariableValue(i),
                            json!({ "field": "variable_value", "index": i }),
                            v.value.clone(),
                            None,
                            true,
                        )))
                        .child(small_icon(
                            state_entity,
                            t,
                            format!("dvar-rm-{i}"),
                            "x",
                            12.,
                            words::DELETE_VARIABLE.text().into(),
                            "drawing.set",
                            set("remove_variable", json!(i.to_string())),
                            true,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .gap(crate::kit::dense(8.))
                        .pl(crate::kit::dense(2.))
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(c(if shows.1 { t.ui.error } else { t.ui.text_muted }))
                                .child(if v.value.trim_start().starts_with('=') {
                                    format!("= {}", shows.0)
                                } else {
                                    String::new()
                                }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .child(words::uses_use_else(uses).to_string()),
                        ),
                ),
        );
    }
    list
}

/// A full-width button heading a tab (the part's New Material).
pub(crate) fn header_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    icon: &'static str,
    text: &'static str,
    tip: &'static str,
    cmd: Option<&'static str>,
) -> impl IntoElement {
    let theme = t.clone();
    let (hover_bg, hover_border) = (c(t.ui.bg_selected), c(t.ui.border_strong));
    let mut b = div()
        .id(id)
        .h(crate::kit::dense(32.))
        .flex()
        .items_center()
        .justify_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_hover))
        .border_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text_strong))
        .child(ic(icon, 15., t.ui.text_strong))
        .child(text)
        .tooltip(move |_, cx| Tooltip::view(tip, None, &theme, cx));
    b = match cmd {
        Some(cmd) => b
            .hover(move |s| s.bg(hover_bg).border_color(hover_border))
            .on_click(command(state_entity, cmd, Value::Null)),
        // not built yet: there, but quiet
        None => b.opacity(0.5),
    };
    if let Some(cmd) = cmd {
        b = crate::kit::unless_refused(id, cmd, b, t);
    }
    div().flex_none().p(crate::kit::dense(8.)).child(b)
}

pub(crate) fn divider(t: &Theme) -> Div {
    div()
        .flex_none()
        .mx(crate::kit::dense(4.))
        .h(crate::kit::dense(1.))
        .bg(c(t.ui.border))
}

/// One row of a tree, the same in the outliner, the Models tab and the
/// Styles tab: 26 px, 14 px a level, a chevron slot, an icon slot, the
/// name (or its rename field), what always follows the name, then a
/// trailing area where `meta` gives way to `actions` on hover.
pub(crate) struct TreeRow {
    /// Unique among the window's rows; also the hover group.
    pub(crate) key: String,
    pub(crate) depth: usize,
    /// Rows that open and close: whether closed, and what toggles them.
    pub(crate) chevron: Option<(bool, &'static str, Value)>,
    pub(crate) icon: AnyElement,
    pub(crate) label: String,
    /// Hidden (the name at 40%).
    pub(crate) dimmed: bool,
    /// Locked (the name in the secondary colour).
    pub(crate) secondary: bool,
    /// Lost references.
    pub(crate) error: bool,
    pub(crate) renaming: Option<crate::text_field::TextField>,
    /// Where the rename's field is in the state, for pressing and dragging
    /// in it (`field_mouse`).
    pub(crate) rename_buf: Option<crate::field_mouse::Buf>,
    pub(crate) selected: bool,
    /// What is selected, shown again here (a material under its other
    /// categories): the selection's colour, fainter.
    pub(crate) echo: bool,
    /// Lit by a pick elsewhere (a face of a body picked in the view): the accent the pick is lit in, as the feature tree
    /// lights the feature that made a picked face.
    pub(crate) related: bool,
    /// Lit from elsewhere.
    pub(crate) hovered: bool,
    /// Always shown after the name (a style chip, "default").
    pub(crate) suffix: Vec<AnyElement>,
    /// Shown until hovered (a count, a sheet's size).
    pub(crate) meta: Option<AnyElement>,
    /// Shown on hover, when selected, or when `keep_actions`; `actions_w`
    /// is the room they take, kept clear so the name stops short of them.
    pub(crate) actions: Vec<AnyElement>,
    pub(crate) actions_w: f32,
    pub(crate) keep_actions: bool,
    /// The pane's width, to tell when the name is clipped (its tooltip).
    pub(crate) pane_w: f32,
    /// Always shown at the end (Inherit's Apply; a hidden row's eye).
    pub(crate) pinned: Vec<AnyElement>,
    pub(crate) drop: Option<DropAt>,
    /// The row being dragged (40%).
    pub(crate) dragging: bool,
    /// Faint text after the name saying more of it, cut short before the
    /// name is, and the whole of it in its tooltip (a mate's two sides).
    pub(crate) detail: Option<(String, String)>,
    /// The detail at the row's right end, not beside the name (an
    /// assembly's own status).
    pub(crate) detail_end: bool,
    /// While renaming: the layer saying where the field is.
    pub(crate) probe: Option<AnyElement>,
    /// Said under the name in its tooltip, which then shows whether or not
    /// the name is cut short: what the row does not say beside the name (a
    /// body's part number that is only its name).
    pub(crate) tip: Option<String>,
}

impl TreeRow {
    pub(crate) fn new(key: String, depth: usize, icon: AnyElement, label: String) -> Self {
        TreeRow {
            key,
            depth,
            chevron: None,
            icon,
            label,
            dimmed: false,
            secondary: false,
            error: false,
            renaming: None,
            rename_buf: None,
            selected: false,
            echo: false,
            related: false,
            hovered: false,
            suffix: Vec::new(),
            meta: None,
            actions: Vec::new(),
            actions_w: 0.0,
            keep_actions: false,
            pane_w: crate::settings::LEFT_PANE.1,
            pinned: Vec::new(),
            drop: None,
            dragging: false,
            detail: None,
            detail_end: false,
            probe: None,
            tip: None,
        }
    }
}

pub(crate) fn tree_row(state_entity: &Entity<AppState>, t: &Theme, r: TreeRow) -> Stateful<Div> {
    let group = gpui::SharedString::from(r.key.clone());
    let mut row = div()
        .id(gpui::SharedString::from(format!("{}-row", r.key)))
        .group(group.clone())
        .relative()
        .flex()
        .items_center()
        .gap(crate::kit::dense(3.))
        .h(crate::kit::dense(26.))
        .mx(crate::kit::dense(4.))
        .my(crate::kit::dense(0.5))
        .pl(crate::kit::dense(4. + r.depth as f32 * 14.))
        .pr(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .text_size(px(12.5))
        .text_color(c(t.ui.text));
    row = if r.selected {
        row.bg(c(t.ui.bg_selected))
    } else if r.echo {
        let sel = t.ui.bg_selected;
        row.bg(c(sel.with_alpha(sel.a * 0.5)))
    } else if r.related {
        row.bg(c(t.ui.accent_bg))
    } else if r.hovered {
        row.bg(c(t.ui.bg_hover))
    } else {
        row.hover(|s| s.bg(c(t.ui.bg_hover)))
    };
    if r.dragging {
        row = row.opacity(0.4);
    }
    // the chevron slot (rows with children open and close from it)
    let mut chev = div()
        .id(gpui::SharedString::from(format!("{}-chev", r.key)))
        .w(crate::kit::dense(14.))
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .justify_center();
    if let Some((closed, cmd, args)) = r.chevron {
        chev = chev
            .child(ic(
                if closed {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                10.,
                t.ui.text_faint,
            ))
            .on_click(move |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Left, {
                let st = state_entity.clone();
                move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        s.run(cmd, args.clone());
                        cx.notify();
                    })
                }
            });
    }
    row = row.child(chev).child(
        div()
            .w(crate::kit::dense(20.))
            .flex_none()
            .flex()
            .justify_center()
            .child(r.icon),
    );
    match &r.renaming {
        Some(fe) => {
            let field = div()
                .flex_1()
                .min_w_0()
                .h(crate::kit::dense(20.))
                .px(crate::kit::dense(4.))
                .flex()
                .items_center()
                .overflow_hidden()
                .rounded(crate::kit::radius(4.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.accent))
                .text_color(c(t.ui.text_strong))
                .relative()
                .children(r.probe);
            // presses in the name stay in it (not the row's click): the
            // caret where it lands, a drag selecting (field_mouse)
            let field = match r.rename_buf {
                Some(b) => {
                    let mouse = crate::field_mouse::Mouse::new(
                        state_entity,
                        &fe.shown(),
                        crate::assets::SANS,
                        12.5,
                        b,
                        |_| {},
                    );
                    let el = field
                        .child(mouse.wrap(typed_text(t, fe)))
                        .id(gpui::SharedString::from(format!("{}-rename", r.key)));
                    mouse.on(el)
                }
                None => field
                    .child(typed_text(t, fe))
                    .id(gpui::SharedString::from(format!("{}-rename", r.key)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
            };
            row = row.child(field.on_click(|_, _, cx| cx.stop_propagation()));
        }
        None => {
            // roughly how wide the name may be, to offer the whole of it
            // only when it is cut short
            let room = r.pane_w
                - 8.0
                - 10.0
                - r.depth as f32 * 14.0
                - 14.0
                - 20.0
                - 6.0
                - r.suffix.len() as f32 * 24.0
                - r.actions_w.max(if r.meta.is_some() { 64.0 } else { 0.0 })
                - r.pinned.len() as f32 * 22.0;
            let clipped = r.label.chars().count() as f32 * 6.8 > room;
            let full = r.label.clone();
            let theme = t.clone();
            let fg = if r.error {
                t.ui.error
            } else if r.secondary {
                t.ui.text_muted
            } else if r.selected || r.echo {
                t.ui.text_strong
            } else {
                t.ui.text
            };
            let mut name = div()
                .id(gpui::SharedString::from(format!("{}-name", r.key)))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(fg))
                .child(r.label);
            // the whole name when it is clipped, and what the row says of it
            // only there
            let tip = r.tip;
            if clipped || tip.is_some() {
                name = name.tooltip(move |_, cx| {
                    Tooltip::why(full.clone(), None, tip.clone(), &theme, cx)
                });
            }
            if r.dimmed {
                name = name.opacity(0.4);
            }
            match r.detail {
                // the name asks for its own width, so what is beside it and
                // may shrink (a pill) gives way before it
                None => {
                    name.style().flex_basis = Some(gpui::Length::Auto);
                    row = row.child(name).children(r.suffix);
                }
                // the name and its detail side by side, the detail giving
                // way first, then the room up to the end
                Some((short, whole)) => {
                    // the name whole up to most of the row; the detail in
                    // what is left
                    let mut name = name.flex_none().max_w(gpui::relative(0.6));
                    name.style().flex_basis = Some(gpui::Length::Auto);
                    let theme = t.clone();
                    let mut detail = div()
                        .id(gpui::SharedString::from(format!("{}-detail", r.key)))
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(short)
                        .tooltip(move |_, cx| Tooltip::view(whole.clone(), None, &theme, cx));
                    detail.style().flex_shrink = Some(1.);
                    row = match r.detail_end {
                        false => row
                            .child(name)
                            .child(detail)
                            .children(r.suffix)
                            .child(div().flex_1()),
                        true => row
                            .child(name)
                            .children(r.suffix)
                            .child(div().flex_1())
                            .child(detail),
                    };
                }
            }
        }
    }
    // the trailing area: the meta until hovered, then the actions
    let mut end = div()
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_end()
        .gap(crate::kit::dense(4.))
        .h_full();
    if !r.actions.is_empty() {
        end = end.min_w(px(r.actions_w));
    }
    let shows_actions = r.selected || r.keep_actions;
    if let Some(m) = r.meta {
        let mut m = div()
            .flex()
            .items_center()
            .text_size(px(10.5))
            .text_color(c(t.ui.text_faint))
            .child(m);
        if !r.actions.is_empty() {
            m = if shows_actions {
                m.invisible()
            } else {
                m.group_hover(group.clone(), |s| s.invisible())
            };
        }
        end = end.child(m);
    }
    if !r.actions.is_empty() {
        let mut acts = div()
            .absolute()
            .right_0()
            .top_0()
            .h_full()
            .flex()
            .items_center()
            .gap(crate::kit::dense(1.))
            .children(r.actions);
        if !shows_actions {
            acts = acts.invisible().group_hover(group.clone(), |s| s.visible());
        }
        end = end.child(acts);
    }
    end = end.children(r.pinned);
    row = row.child(end);
    // where a dragged row would land
    let line = || {
        div()
            .absolute()
            .left_0()
            .right_0()
            .h(crate::kit::dense(2.))
            .bg(c(t.ui.accent))
    };
    match r.drop {
        Some(DropAt::Before) => row = row.child(line().top_0()),
        Some(DropAt::After) => row = row.child(line().bottom_0()),
        Some(DropAt::Into) => row = row.border_1().border_color(c(t.ui.accent)),
        None => {}
    }
    row
}

/// Where in a row the pointer is, for a drop: the top and bottom 28% before
/// and after, the middle into when the row takes things, halves otherwise.
pub(crate) fn drop_zone(y: f32, h: f32, into: bool) -> DropAt {
    if into {
        if y < h * 0.28 {
            DropAt::Before
        } else if y > h * 0.72 {
            DropAt::After
        } else {
            DropAt::Into
        }
    } else if y < h * 0.5 {
        DropAt::Before
    } else {
        DropAt::After
    }
}

/// An eye or padlock in a row: shown on hover; when set (hidden, locked)
/// it stays, so a hidden or locked row says so without hovering.
#[allow(clippy::too_many_arguments)]
pub(crate) fn row_toggle(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    icon: &'static str,
    tip: &'static str,
    on: bool,
    cmd: &'static str,
    args: Value,
) -> AnyElement {
    let theme = t.clone();
    let st = state_entity.clone();
    let group = gpui::SharedString::from(format!("{id}-g"));
    let hover_bg = c(t.ui.bg_selected);
    let key = id.clone();
    let el = div()
        .id(gpui::SharedString::from(id))
        .group(group.clone())
        .size(crate::kit::dense(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(4.))
        .hover(move |s| s.bg(hover_bg))
        .child(
            gpui::svg()
                .path(crate::assets::icon(icon))
                .size(crate::kit::icon_px(12.))
                .flex_none()
                .text_color(c(if on { t.ui.text } else { t.ui.text_faint }))
                .group_hover(group, {
                    let fg = c(t.ui.text_strong);
                    move |s| s.text_color(fg)
                }),
        )
        .tooltip(move |_, cx| Tooltip::view(tip, None, &theme, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            st.update(cx, |s, cx| {
                s.run(cmd, args.clone());
                cx.notify();
            })
        });
    crate::kit::unless_refused(key, cmd, el, t).into_any_element()
}

/// The drawing's outliner as `outline_drag` drags it: a sheet, a view or an
/// annotation by its `node_args`.
pub(crate) const DRAWING_ROWS: crate::outline_drag::Tree = crate::outline_drag::Tree {
    name: "drawing",
    over: "outline.drag_over",
    drop: "outline.move",
    now: drawing_drop_now,
    carrying: drawing_carrying,
    picked_up: drawing_picked_up,
};

fn drawing_drop_now(s: &AppState) -> Option<(Value, DropAt)> {
    let (n, at) = s.drawing()?.outline_drop?;
    Some((node_args(n), at))
}

fn drawing_carrying(s: &AppState) -> bool {
    s.drawing().is_some_and(|d| d.outline_dragging.is_some())
}

fn drawing_picked_up(s: &mut AppState, key: &Value) {
    let node = crate::drawing_state::parse_sel(key).and_then(crate::drawing_state::sel_node);
    if let (Some(n), Some(e)) = (node, s.drawing_mut()) {
        e.outline_dragging = Some(n);
    }
}

fn node_args(n: Node) -> Value {
    match n {
        Node::Sheet(s) => json!({ "sheet": s.0 }),
        Node::View(v) => json!({ "view": v.0 }),
        Node::Ann(a) => json!({ "ann": a.0 }),
    }
}

fn node_key(n: Node) -> String {
    match n {
        Node::Sheet(s) => format!("o-sheet-{}", s.0),
        Node::View(v) => format!("o-view-{}", v.0),
        Node::Ann(a) => format!("o-ann-{}", a.0),
    }
}

fn ann_icon(a: &cad_drawing::model::Annotation) -> &'static str {
    match &a.kind {
        AnnKind::Dimension(d) => match d.kind {
            DimKind::Radius => "d-rdim",
            DimKind::Diameter => "d-ddim",
            DimKind::Angle { .. } => "d-adim",
            DimKind::Linear { .. } => "d-dim",
        },
        AnnKind::Note(_) => "d-note",
        AnnKind::CentreMark { .. } => "d-centre",
        AnnKind::Centreline { .. } => "d-centreline",
        AnnKind::Intersection { .. } => "d-intersection",
        AnnKind::Bom(_) => "d-bom",
        AnnKind::Balloon(_) => "d-balloon",
        AnnKind::BendTable(_) => "bend-data",
        AnnKind::RevisionTable(_) => "d-revision-table",
        AnnKind::RevisionCloud(_) => "d-revision-cloud",
        AnnKind::RevisionMark(_) => "d-revision-mark",
        AnnKind::Symbol(s) => crate::drawing_symbols::icon_of(&s.what),
    }
}

/// A BOM's rows in its panel: each part's number and description typed
/// in place, its count.
fn bom_rows(
    state_entity: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    a: cad_drawing::model::AnnId,
    bom: &cad_drawing::model::Bom,
) -> Div {
    let d = &e.drawing;
    let link = d.model(bom.model);
    let rows = link
        .map(|l| cad_drawing::bom::rows(&l.components, &bom.cells, &bom.expanded))
        .unwrap_or_default();
    let mut col = div().flex().flex_col().gap(crate::kit::dense(2.));
    // the columns besides its four
    use cad_drawing::model::BomColumn;
    // before the parts: under a hundred of them nobody found it
    col = col.child(label(t, words::COLUMNS.text()));
    for (column, id, name) in [
        (BomColumn::Material, "material", words::MATERIAL.text()),
        (BomColumn::Mass, "mass", words::MASS_OF_ONE.text()),
    ] {
        let st = state_entity.clone();
        col = col.child(crate::kit::unless_refused(
            format!("bom-column-{id}"),
            "drawing.bom_column",
            crate::controls::switch_row(
                gpui::SharedString::from(format!("bom-column-{id}")),
                t,
                name,
                None,
                bom.columns.contains(&column),
                move |_, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("drawing.bom_column", json!({ "ann": a.0, "column": id }));
                        cx.notify();
                    })
                },
            ),
            t,
        ));
    }
    col = col.child(row(
        t,
        words::SPLIT_AFTER_ROWS.text(),
        input_with(
            state_entity,
            t,
            e,
            Field::BomRows(a),
            json!({ "field": "bom_rows", "ann": a.0 }),
            bom.rows_per_column
                .map(|n| n.to_string())
                .unwrap_or_default(),
            None,
            false,
            Some(words::NEVER_SPLIT.text().into()),
        ),
    ));
    col = col.child(div().pt(crate::kit::dense(8.)).child(label(
        t,
        match link {
            Some(l) => words::parts_of_label(&l.label).to_string(),
            None => words::PARTS.text().to_owned(),
        },
    )));
    if rows.is_empty() {
        col = col.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(words::THE_ASSEMBLY_IS_NOT_OPEN_THE.text()),
        );
    }
    // the parts of several bodies that went in whole, each to list its
    // bodies under it
    let several: Vec<(String, String, usize)> = rows
        .iter()
        .filter(|r| r.bodies > 0)
        .map(|r| (r.part.clone(), r.part_number.clone(), r.bodies))
        .collect();
    for r in rows {
        // a body's row under its part: the part's to say, never typed
        if r.sub.is_some() {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(6.))
                    .h(crate::kit::dense(24.))
                    .child(
                        div()
                            .w(crate::kit::dense(26.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_faint))
                            .child(r.number()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_muted))
                            .child(r.part_number.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_muted))
                            .child(r.description.clone()),
                    )
                    .child(
                        div()
                            .w(crate::kit::dense(26.))
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_muted))
                            .child(format!("×{}", r.qty)),
                    ),
            );
            continue;
        }
        let args = |column: u8| json!({ "field": "bom_cell", "ann": a.0, "part": r.part, "column": column });
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .child(
                    div()
                        .w(crate::kit::dense(18.))
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(r.item.to_string()),
                )
                .child(div().flex_1().min_w_0().child(input(
                    state_entity,
                    t,
                    e,
                    Field::BomCell(a, r.part.clone(), 1),
                    args(1),
                    r.part_number.clone(),
                    None,
                    false,
                )))
                .child(div().flex_1().min_w_0().child(input_with(
                    state_entity,
                    t,
                    e,
                    Field::BomCell(a, r.part.clone(), 2),
                    args(2),
                    r.description.clone(),
                    None,
                    false,
                    Some(words::DESCRIPTION.text().into()),
                )))
                .child(
                    div()
                        .w(crate::kit::dense(26.))
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(format!("×{}", r.qty)),
                ),
        );
    }
    if !several.is_empty() {
        col = col.child(
            div()
                .pt(crate::kit::dense(8.))
                .child(label(t, words::EXPAND_INTO_BODIES.text())),
        );
        for (part, number, n) in several {
            let on = bom.expanded.contains(&part);
            let st = state_entity.clone();
            let arg = part.clone();
            col = col.child(crate::kit::unless_refused(
                format!("bom-expand-{part}"),
                "drawing.bom_expand",
                crate::controls::switch_row(
                    gpui::SharedString::from(format!("bom-expand-{part}")),
                    t,
                    words::number_n_bodies(&n, &number).to_string(),
                    None,
                    on,
                    move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run("drawing.bom_expand", json!({ "ann": a.0, "part": arg }));
                            cx.notify();
                        })
                    },
                ),
                t,
            ));
        }
        col = col.child(
            div()
                .pt(crate::kit::dense(2.))
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_faint))
                .child(words::ONLY_THE_PARTS_OF_SEVERAL_BODIES.text()),
        );
    }
    col
}

/// An assembly view's hidden components (H on a component's line hides
/// it here), each shown back with its button, and the ghosts' switch.
fn assembly_view_rows(
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    e: &DrawingEditor,
    view: &cad_drawing::model::View,
) -> Div {
    let d = &e.drawing;
    let link = d.model(view.model);
    let name = |c: &cad_core::ids::ObjectName| {
        link.and_then(|l| l.components.iter().find(|x| &x.name == c))
            .map(|x| x.display.clone())
            .unwrap_or_else(|| c.to_string())
    };
    let mut col = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .child(label(t, words::HIDDEN_COMPONENTS.text()));
    if view.hidden_parts.is_empty() {
        col = col.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(crate::drawing_assembly::none_hidden(
                    state.key_label("drawing.toggle_hidden_lines"),
                )),
        );
        return col;
    }
    for (i, comp) in view.hidden_parts.iter().enumerate() {
        // the button its own width, not the row's
        col = col.child(row(
            t,
            &name(comp),
            div().flex().child(small_button(
                state_entity,
                t,
                &format!("v-show-part-{i}"),
                words::SHOW.text(),
                "drawing.show_part",
                json!({ "view": view.id.0, "component": comp.0 }),
            )),
        ));
    }
    col.child(row(
        t,
        words::GHOSTS.text(),
        toggle(
            state_entity,
            t,
            "v-ghosts",
            view.ghosts,
            "drawing.toggle_ghosts",
            json!({ "view": view.id.0 }),
        ),
    ))
}

/// A section of an assembly's components: each it cuts
/// with its hatch (the view's, or a style of its own) and the switch that
/// leaves it whole, as fasteners, shafts and pins usually are.
fn section_part_rows(
    state_entity: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    view: &cad_drawing::model::View,
) -> Div {
    let d = &e.drawing;
    let st = &d.styles;
    let ink = t.drawing.line;
    let parts = e.section_parts(view.id);
    let mut col = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .child(label(t, words::COMPONENTS_CUT.text()));
    if parts.is_empty() {
        return col.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(words::NONE_THE_SECTION_CROSSES_NO_COMPONENT.text()),
        );
    }
    col = col.child(
        div()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_faint))
            .child(words::SWITCH_ONE_OFF_TO_LEAVE_IT.text()),
    );
    let view_hatch = view
        .hatch
        .clone()
        .unwrap_or_else(|| cad_drawing::style::role::HATCH.to_owned());
    let above = match &view.kind {
        ViewKind::Section { parent, .. } => d
            .view(*parent)
            .map(|p| {
                if p.letter.is_empty() {
                    p.name.clone()
                } else {
                    format!("{0}-{0}", p.letter)
                }
            })
            .unwrap_or_default(),
        _ => String::new(),
    };
    for (i, part) in parts.iter().enumerate() {
        let args = |extra: Value| {
            let mut a = json!({ "view": view.id.0, "component": part.name.0 });
            if let (Some(a), Some(x)) = (a.as_object_mut(), extra.as_object()) {
                a.extend(x.clone());
            }
            a
        };
        let mut r = div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .min_h(crate::kit::dense(30.))
            .child(
                div()
                    .w(crate::kit::dense(96.))
                    .flex_none()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(c(if part.cut { t.ui.text } else { t.ui.text_muted }))
                    .child(part.display.clone()),
            );
        if part.cut {
            let shown = part
                .hatch
                .clone()
                .unwrap_or_else(|| words::inherit_view_hatch(&view_hatch).to_string());
            let lead = crate::style_chips::hatch(
                &st.hatch(part.hatch.as_deref().unwrap_or(&view_hatch)),
                ink,
                t.ui.text_faint,
            )
            .into_any_element();
            let options = std::iter::once(DdOption {
                text: words::inherit_view_hatch(&view_hatch).to_string(),
                cmd: "drawing.set_part_hatch",
                args: args(json!({})),
                lead: Some(
                    ic("chip-inherit", 20., t.ui.text_faint)
                        .h(crate::kit::dense(10.))
                        .into_any_element(),
                ),
            })
            .chain(st.hatches.iter().map(|h| {
                DdOption {
                    text: h.name.clone(),
                    cmd: "drawing.set_part_hatch",
                    args: args(json!({ "name": h.name })),
                    lead: Some(
                        crate::style_chips::hatch(&st.hatch(&h.name), ink, t.ui.text_faint)
                            .into_any_element(),
                    ),
                }
            }))
            .collect();
            r = r.child(div().flex_1().min_w_0().child(dropdown_rich(
                state_entity,
                t,
                e,
                &format!("v-part-hatch-{i}"),
                shown,
                Some(lead),
                options,
            )));
        } else {
            r = r.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .child(if part.whole_above {
                        words::whole_as_in_above(&above).to_string()
                    } else {
                        words::WHOLE.text().to_owned()
                    }),
            );
        }
        if !part.whole_above {
            r = r.child(toggle(
                state_entity,
                t,
                &format!("v-part-cut-{i}"),
                part.cut,
                "drawing.exclude_from_section",
                args(json!({ "cut": !part.cut })),
            ));
        }
        col = col.child(r);
    }
    col
}

fn view_icon(k: &ViewKind) -> &'static str {
    match k {
        ViewKind::Model { .. } => "d-view",
        ViewKind::Projected { .. } => "d-projected",
        ViewKind::Section { .. } => "d-section",
        ViewKind::Detail { .. } => "d-detail",
        ViewKind::Flat { .. } => "flat-pattern",
    }
}

/// What a view's row says after its name: what it shows.
fn view_sub(d: &cad_drawing::model::Drawing, v: &cad_drawing::model::View) -> String {
    match &v.kind {
        ViewKind::Model { orient } => orient.shown().to_owned(),
        ViewKind::Projected { dir, .. } if dir[0] != 0 && dir[1] != 0 => {
            words::ISOMETRIC.text().into()
        }
        ViewKind::Projected { parent, .. } => d
            .view(*parent)
            .map(|p| {
                words::from_trim_start_matches(&p.name.trim_start_matches("Drawing ")).to_string()
            })
            .unwrap_or_default(),
        ViewKind::Section { .. } | ViewKind::Detail { .. } => d.view_scale(v.id).to_string(),
        ViewKind::Flat { .. } => words::FLAT_PATTERN.text().into(),
    }
}

/// The same in the Outliner, with the configuration the view is set to, but on a view hanging from another, which goes with that
/// one's. In the Models panel its model's row has it.
fn outliner_view_sub(d: &cad_drawing::model::Drawing, v: &cad_drawing::model::View) -> String {
    let shows = view_sub(d, v);
    let own = matches!(v.kind, ViewKind::Model { .. } | ViewKind::Flat { .. });
    match d.model(v.model).and_then(|m| m.configuration_set()) {
        Some(c) if own => words::view_shows_configuration(&c, &shows).to_string(),
        _ => shows,
    }
}

/// The style a row's item names, as a chip after its name: only when one
/// is chosen over the inherited.
fn row_chip(t: &Theme, d: &cad_drawing::model::Drawing, it: Node) -> Option<AnyElement> {
    let st = &d.styles;
    let ink = t.drawing.line;
    match it {
        Node::Ann(a) => {
            let a = d.annotation(a)?;
            Some(match &a.kind {
                AnnKind::Dimension(x) => {
                    style_chips::dimension(&st.dim(x.style.as_ref()?), ink).into_any_element()
                }
                AnnKind::Note(n) => style_chips::font(&st.font(n.style.as_ref()?), t.ui.text_muted)
                    .into_any_element(),
                _ => style_chips::line(&st.line(a.line.as_ref()?), ink).into_any_element(),
            })
        }
        Node::View(v) => Some(
            style_chips::hatch(&st.hatch(d.view(v)?.hatch.as_ref()?), ink, t.ui.text_faint)
                .into_any_element(),
        ),
        Node::Sheet(_) => None,
    }
}

/// The Outliner tab: New Sheet, the filter, and the tree of sheets, views and
/// what is placed in them. A row selects (Shift or ⌘ adds), double-click or F2
/// renames, the eye hides and the padlock locks it and everything under it, and
/// rows drag: sheets to reorder, views to other sheets, notes and sketch
/// geometry between views and sheets.
fn outliner(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
) -> impl IntoElement {
    let t = &state.theme;
    let d = &e.drawing;
    let lost = e.lost();
    let filtering = !e.outline_filter.is_empty();
    // the filter: its own row under New Sheet, the popup under its button
    let mut fbtn = div()
        .id("outline-filter")
        .size(crate::kit::dense(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(4.))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic(
            "sliders",
            12.,
            if e.filter_open || filtering {
                t.ui.accent
            } else {
                t.ui.text_faint
            },
        ))
        .tooltip({
            let theme = t.clone();
            move |_, cx| Tooltip::view(words::FILTER_THE_OUTLINER.text(), None, &theme, cx)
        })
        .on_click(command(state_entity, "outline.filter", Value::Null))
        .into_any_element();
    let mut anchor = div().relative();
    if e.filter_open {
        let present: std::collections::BTreeSet<RowSort> = d
            .sheets
            .iter()
            .map(|s| Node::Sheet(s.id))
            .chain(d.views.iter().map(|v| Node::View(v.id)))
            .chain(d.annotations.iter().map(|a| Node::Ann(a.id)))
            .filter_map(|n| RowSort::of(d, n))
            .collect();
        let mut items: Vec<PopItem> = present
            .iter()
            .map(|k| PopItem {
                text: k.label().into(),
                cmd: "outline.filter",
                args: json!({ "sort": k.arg() }),
                lead: Some(ic(sort_icon(*k), 12., t.ui.text_muted).into_any_element()),
                checked: !e.outline_filter.contains(k),
                separator: false,
                disabled: false,
                bar: None,
            })
            .collect();
        items.push(PopItem {
            text: words::HIDE_CHILDREN.text().into(),
            cmd: "outline.filter",
            args: json!({ "children": true }),
            lead: Some(ic("chevron-down", 12., t.ui.text_muted).into_any_element()),
            checked: e.filter_children,
            separator: true,
            disabled: false,
            bar: None,
        });
        anchor = anchor.children(popup(
            state_entity,
            t,
            e,
            "outline-filter",
            Some(words::SHOW_IN_OUTLINER.text()),
            items,
            true,
            24.,
            true,
        ));
        fbtn = div()
            .rounded(crate::kit::radius(4.))
            .bg(c(t.ui.bg_hover))
            .child(fbtn)
            .into_any_element();
    }
    let filter_bar = div()
        .flex_none()
        .flex()
        .justify_end()
        .px(crate::kit::dense(4.))
        .py(crate::kit::dense(2.))
        .child(anchor.child(fbtn));

    let rows = e.outline_rows();
    let mut list = div().flex().flex_col().py(crate::kit::dense(4.));
    if e.opening.is_some() {
        // its file still being read: its sheets come with it
    } else if rows.is_empty() && d.sheets.is_empty() {
        list = list.child(
            div()
                .flex()
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(12.))
                .child(small_button(
                    state_entity,
                    t,
                    "outline-new-sheet-empty",
                    words::NEW_SHEET.text(),
                    "sheet.add",
                    Value::Null,
                )),
        );
    } else if rows.is_empty() {
        list = list.child(
            div()
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(12.))
                .text_size(px(11.5))
                .italic()
                .text_color(c(t.ui.text_faint))
                .child(words::EVERYTHING_IS_FILTERED_OUT.text()),
        );
    }
    let renaming = |n: Node| {
        e.editing
            .as_ref()
            .filter(|x| x.target == Field::ItemName(n))
            .cloned()
    };
    for r in rows {
        let n = r.node;
        let sel = DrawingEditor::sel_of(n);
        let (icon, meta, has_lost) = match n {
            Node::Sheet(s) => {
                let sh = d.sheet(s);
                (
                    "d-sheet",
                    // a template's own sheet is named for its paper and
                    // place already ("A3 landscape · First")
                    sh.filter(|sh| sh.own.is_none()).map(|sh| {
                        cad_words::app::clauses(sh.paper.short_name(), &sh.scale).to_string()
                    }),
                    false,
                )
            }
            Node::View(v) => {
                let vv = d.view(v);
                // one the engine could not draw is marked as an
                // annotation lost from it is
                let failed = e.view_failure(v).is_some();
                (
                    vv.map(|v| view_icon(&v.kind)).unwrap_or("d-view"),
                    if failed {
                        Some(words::COULD_NOT_BE_DRAWN.text().to_owned())
                    } else {
                        vv.map(|v| outliner_view_sub(d, v))
                    },
                    failed
                        || d.annotations
                            .iter()
                            .any(|a| a.placement == Placement::View(v) && lost.contains(&a.id)),
                )
            }
            Node::Ann(a) => (
                d.annotation(a).map(ann_icon).unwrap_or("d-note"),
                None,
                lost.contains(&a),
            ),
        };
        let hidden = d.is_hidden(n);
        let locked = d.is_locked(n);
        let own_hidden = d.own_hidden(n);
        let own_locked = d.own_locked(n);
        let args = node_args(n);
        let mut row = TreeRow::new(
            node_key(n),
            r.depth,
            ic(
                icon,
                13.,
                if has_lost {
                    t.ui.error
                } else {
                    t.ui.text_muted
                },
            )
            .into_any_element(),
            e.row_label(n),
        );
        if r.has_children {
            row.chevron = Some((
                e.outline_collapsed.contains(&n),
                "outline.toggle",
                args.clone(),
            ));
        }
        row.dimmed = hidden;
        row.secondary = locked;
        row.error = has_lost;
        row.renaming = renaming(n).map(|f| f.buf);
        row.rename_buf = Some(crate::field_mouse::drawing_buf());
        if row.renaming.is_some() {
            row.probe = Some(edit_probe(e).into_any_element());
        }
        row.selected = e.selection.contains(&sel);
        row.hovered = e.hover == Some(sel);
        row.suffix.extend(row_chip(t, d, n));
        if has_lost {
            row.suffix
                .push(ic("alert", 12., t.ui.error).into_any_element());
        }
        // what follows the name gives way to it: a long parent's name in
        // "from …" ends in …
        let meta_w = state.panel_w.get() * 0.35;
        row.meta = meta.map(|m| {
            div()
                .min_w_0()
                .max_w(px(meta_w))
                .truncate()
                .child(m)
                .into_any_element()
        });
        let key = node_key(n);
        let eye = row_toggle(
            state_entity,
            t,
            format!("{key}-eye"),
            if hidden { "hide" } else { "eye" },
            if own_hidden {
                words::SHOW.text()
            } else {
                words::HIDE.text()
            },
            !hidden,
            "outline.hide",
            args.clone(),
        );
        let lock = row_toggle(
            state_entity,
            t,
            format!("{key}-lock"),
            if locked { "lock" } else { "lock-open" },
            if own_locked {
                words::UNLOCK.text()
            } else {
                words::LOCK.text()
            },
            locked,
            "outline.lock",
            args.clone(),
        );
        row.pane_w = state.panel_w.get();
        if own_hidden || own_locked {
            // a set eye or padlock stays in sight, so a hidden or locked
            // row says so unhovered; the other keeps its place beside it
            let group = gpui::SharedString::from(key.clone());
            let selected = row.selected;
            let slot = |el: AnyElement, set: bool| {
                let d = div().child(el);
                if set || selected {
                    d
                } else {
                    d.invisible().group_hover(group.clone(), |s| s.visible())
                }
            };
            row.pinned.push(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(1.))
                    .child(slot(eye, own_hidden))
                    .child(slot(lock, own_locked))
                    .into_any_element(),
            );
        } else {
            row.actions = vec![eye, lock];
            row.actions_w = 41.0;
        }
        row.drop = e.outline_drop.filter(|x| x.0 == n).map(|x| x.1);
        row.dragging = e.outline_dragging == Some(n);
        let mut el = tree_row(state_entity, t, row);
        // clicks: one selects (⌘ adds or takes one, Shift every row of its
        // kind from the last clicked), two rename
        let st = state_entity.clone();
        let click_args = args.clone();
        el = el.on_click(move |ev, _, cx| {
            let c = crate::shell::row_click(ev.modifiers());
            let (extend, range) = (c.extends(), c.ranges());
            st.update(cx, |s, cx| {
                if ev.click_count() >= 2 {
                    let mut a = click_args.clone();
                    a["field"] = json!("item_name");
                    s.run("drawing.edit", a);
                } else {
                    let mut a = click_args.clone();
                    a["extend"] = json!(extend);
                    a["range"] = json!(range);
                    s.run("outline.select", a);
                }
                cx.notify();
            })
        });
        // its menu, as a part's tree row has
        let st = state_entity.clone();
        el = el.on_mouse_down(MouseButton::Right, move |ev, _, cx| {
            cx.stop_propagation();
            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
            st.update(cx, |s, cx| {
                s.open_drawing_menu(DrawingEditor::sel_of(n), at);
                cx.notify();
            });
        });
        // the canvas lights what the row is
        let st = state_entity.clone();
        let hover_args = args.clone();
        el = el.on_hover(move |on, _, cx| {
            let a = if *on { hover_args.clone() } else { Value::Null };
            st.update(cx, |s, cx| {
                s.run("drawing.hover", a);
                cx.notify();
            });
        });
        // dragging: the Outliner's one way
        let takes = matches!(n, Node::Sheet(_) | Node::View(_));
        let label = (d.can_drag(n) && e.editing.is_none()).then(|| e.row_label(n));
        el = crate::outline_drag::row(
            el,
            state_entity,
            t,
            DRAWING_ROWS,
            node_args(n),
            label,
            takes,
        );
        let name = format!("tree/{}", e.row_label(n));
        list = list.child(el.named(|| name));
    }
    let problems = e.layout().problems.len();
    if problems > 0 {
        list = list.child(
            div()
                .mt(crate::kit::dense(8.))
                .mx(crate::kit::dense(10.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .text_size(px(11.5))
                .text_color(c(t.ui.warning))
                .child(ic("alert", 13., t.ui.warning))
                .child(words::problems_text_else_could_not_be(problems).to_string()),
        );
    }
    let st = state_entity.clone();
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(header_button(
            state_entity,
            t,
            "outline-new-sheet",
            "plus",
            words::NEW_SHEET.text(),
            words::ADD_A_SHEET_AFTER_THE_LAST.text(),
            Some("sheet.add"),
        ))
        .child(divider(t))
        .child(filter_bar)
        .child({
            let (pane, scroll) = crate::controls::scroll_y(format!("drawing-outliner-{:?}", e.id));
            // a drop that missed every row forgets its target
            let pane = crate::outline_drag::forget_on_up(
                pane.flex_1().min_h_0().child(list),
                &st,
                DRAWING_ROWS,
            );
            crate::controls::with_thumb(pane, scroll, true, t)
        })
}

fn sort_icon(k: RowSort) -> &'static str {
    match k {
        RowSort::Sheet => "d-sheet",
        RowSort::View => "d-view",
        RowSort::Linear => "d-dim",
        RowSort::Angular => "d-adim",
        RowSort::Radial => "d-rdim",
        RowSort::Note => "d-note",
        RowSort::Centre => "d-centre",
        RowSort::Sketch => "line",
        RowSort::Bom => "d-bom",
    }
}

/// A row's Locate… (or Open) for a part that is away, in the warning
/// colour that says so: a drawing's model and an
/// assembly's component alike.
#[allow(clippy::too_many_arguments)]
pub(crate) fn locate_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    label: &'static str,
    why: &'static str,
    cmd: &'static str,
    args: Value,
) -> Stateful<Div> {
    let (hb, hf, hbo) = (
        c(t.ui.bg_selected),
        c(t.ui.text_strong),
        c(t.ui.border_strong),
    );
    let key = id.clone();
    let el = div()
        .id(gpui::SharedString::from(id))
        .flex_none()
        .h(crate::kit::dense(20.))
        .px(crate::kit::dense(6.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(3.))
        .rounded(crate::kit::radius(4.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.warning))
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c(t.ui.text))
        .child(ic("alert", 10., t.ui.warning))
        .child(label)
        .tooltip({
            let theme = t.clone();
            move |_, cx| Tooltip::view(why, None, &theme, cx)
        })
        .hover(move |s| s.bg(hb).text_color(hf).border_color(hbo))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(command(state_entity, cmd, args));
    crate::kit::unless_refused(key, cmd, el, t)
}

/// The Models tab: each model the drawing shows, with the views of it. A model
/// row says when its part is not open or has changed, and Add View starts a
/// view of it in a chosen direction; a view row centres the canvas on the
/// view. Selecting a model shows its properties (what `{{part_number}}` and
/// friends fill in).
fn models(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
) -> impl IntoElement {
    let t = &state.theme;
    let d = &e.drawing;
    let stale = !e.stale_views().is_empty();
    let mut list = div().flex().flex_col().py(crate::kit::dense(4.));
    if d.models.is_empty() || e.choosing_model {
        list = list
            .child(
                div()
                    .px(crate::kit::dense(8.))
                    .pt(crate::kit::dense(10.))
                    .pb(crate::kit::dense(6.))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .child(if d.models.is_empty() {
                        words::NO_MODELS_YET_ADD_A_PART.text()
                    } else {
                        words::ADD_A_PART_TO_DRAW_IT.text()
                    }),
            )
            .child(part_choices(state_entity, state, e, "models-part"));
    }
    for m in &d.models {
        let doc = e.models.get(&m.id);
        let missing = doc.is_some_and(|x| x.missing);
        let key = format!("m-model-{}", m.id.0);
        let popup_name = format!("add-view-{}", m.id.0);
        let open = e.dropdown.as_deref() == Some(popup_name.as_str());
        let mut row = TreeRow::new(
            key.clone(),
            0,
            ic(
                "part",
                13.,
                if missing {
                    t.ui.warning
                } else {
                    t.ui.text_muted
                },
            )
            .into_any_element(),
            m.label.clone(),
        );
        let views: Vec<_> = d.views.iter().filter(|v| v.model == m.id).collect();
        let closed = e.models_collapsed.contains(&m.id);
        if !views.is_empty() {
            row.chevron = Some((closed, "outline.toggle", json!({ "model": m.id.0 })));
        }
        row.selected = e.model_selected == Some(m.id);
        row.keep_actions = open;
        row.pane_w = state.panel_w.get();
        row.actions_w = 74.0;
        // the version of its part it shows, and a newer release (the
        // PDM), in sight beside the actions
        if !missing {
            row.suffix
                .extend(crate::pdm_refs_views::model_mark(state_entity, state, m.id));
        }
        // which of its part's configurations its views show, as a component's pill in an assembly: a click
        // lists the part's to pick from
        let lost = m.configuration_missing(!missing);
        if m.configurations.len() > 1 || lost {
            let name = if lost {
                match m.configuration_name.as_deref().filter(|n| !n.is_empty()) {
                    Some(n) => words::missing_n(&n).to_string(),
                    None => words::MISSING_CONFIGURATION.text().to_owned(),
                }
            } else {
                m.configuration_used()
                    .map(|c| c.name.clone())
                    .unwrap_or_default()
            };
            // the message's choice
            let what = if m.assembly { "assembly" } else { "part" };
            let tip = if lost {
                words::the_what_no_longer_has_the(&what).to_string()
            } else {
                words::its_views_show_the_what_s(&name, &what).to_string()
            };
            let model = m.id;
            row.suffix.push(crate::assembly_panels::pill_of(
                state_entity,
                t,
                &key,
                name,
                lost,
                state.menu.is_none().then_some(tip),
                format!("drawing/configuration/{}", m.label),
                move |s, at| s.open_model_configuration_menu(model, at),
            ));
        }
        // the part's state, always in sight when it needs attention
        let not_found = state.model_not_found(e.id, m.id);
        // Open or Locate… stays in sight while the part is away, and
        // says why
        row.keep_actions |= missing;
        if !missing && stale {
            row.pinned.push(status_icon(
                t,
                format!("{key}-stale"),
                "rebuild",
                t.ui.accent,
                words::THE_PART_CHANGED_ITS_VIEWS_ARE.text(),
            ));
        }
        // Add View and its directions
        let st = state_entity.clone();
        let pn = popup_name.clone();
        let mut add = div()
            .id(gpui::SharedString::from(format!("{key}-add")))
            .h(crate::kit::dense(20.))
            .px(crate::kit::dense(6.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(3.))
            .rounded(crate::kit::radius(4.))
            .bg(c(t.ui.bg_base))
            .border_1()
            .border_color(c(if open { t.ui.accent } else { t.ui.border }))
            .text_size(px(10.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c(t.ui.text_muted))
            .child(ic("plus", 10., t.ui.text_muted))
            .child(words::ADD_VIEW.text());
        if missing {
            // its part: opened from its file, or found again
            add = locate_button(
                state_entity,
                t,
                format!("{key}-locate"),
                if not_found {
                    words::LOCATE.text()
                } else {
                    words::OPEN.text()
                },
                if not_found {
                    words::THE_PARTS_FILE_WAS_NOT_FOUND.text()
                } else {
                    words::THE_PART_IS_NOT_OPEN_OPEN.text()
                },
                "drawing.locate_model",
                json!({ "model": m.id.0 }),
            );
        } else {
            let (hb, hf, hbo) = (
                c(t.ui.bg_selected),
                c(t.ui.text_strong),
                c(t.ui.border_strong),
            );
            add = add
                .hover(move |s| s.bg(hb).text_color(hf).border_color(hbo))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        if let Some(d) = s.drawing_mut() {
                            d.dropdown_keyed = false;
                            d.dropdown_keyed = false;
                            d.dropdown = if d.dropdown.as_deref() == Some(pn.as_str()) {
                                None
                            } else {
                                Some(pn.clone())
                            };
                        }
                        cx.notify();
                    })
                });
        }
        let mut add_wrap = div().relative().child(add);
        if open {
            let items = ORIENTATIONS
                .iter()
                .map(|o| PopItem {
                    text: o.shown().to_owned(),
                    cmd: "drawing.orientation",
                    args: json!({ "orient": o.name().to_lowercase(), "model": m.id.0 }),
                    lead: None,
                    checked: false,
                    separator: false,
                    disabled: false,
                    bar: None,
                })
                .collect();
            add_wrap = add_wrap.children(popup(
                state_entity,
                t,
                e,
                &popup_name,
                None,
                items,
                false,
                22.,
                true,
            ));
        }
        row.actions.push(add_wrap.into_any_element());
        let el = tree_row(state_entity, t, row).on_click(command(
            state_entity,
            "model.select",
            json!({ "model": m.id.0 }),
        ));
        list = list.child(el);
        if closed {
            continue;
        }
        for v in views {
            let n = Node::View(v.id);
            let mut row = TreeRow::new(
                format!("m-view-{}", v.id.0),
                1,
                ic(view_icon(&v.kind), 13., t.ui.text_faint).into_any_element(),
                v.name.clone(),
            );
            row.dimmed = d.is_hidden(n);
            row.pane_w = state.panel_w.get();
            row.selected = e.selection.contains(&Sel::View(v.id));
            row.hovered = e.hover == Some(Sel::View(v.id));
            row.meta = Some(
                div()
                    .grows_to_text()
                    .child(view_sub(d, v))
                    .into_any_element(),
            );
            let args = node_args(n);
            let st = state_entity.clone();
            let hover_args = args.clone();
            let click_args = args.clone();
            let el = tree_row(state_entity, t, row)
                .on_click(move |ev, _, cx| {
                    st.update(cx, |s, cx| {
                        if ev.click_count() >= 2 {
                            let mut a = click_args.clone();
                            a["field"] = json!("item_name");
                            s.run("drawing.edit", a);
                        } else {
                            s.run("outline.select", click_args.clone());
                            s.run("outline.frame", click_args.clone());
                        }
                        cx.notify();
                    })
                })
                .on_hover({
                    let st = state_entity.clone();
                    move |on, _, cx| {
                        let a = if *on { hover_args.clone() } else { Value::Null };
                        st.update(cx, |s, cx| {
                            s.run("drawing.hover", a);
                            cx.notify();
                        });
                    }
                });
            list = list.child(el);
        }
    }
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(header_button(
            state_entity,
            t,
            "models-add",
            "plus",
            words::ADD_MODEL.text(),
            if state.pdm.on() {
                words::ADD_A_PART_TO_THIS_DRAWING.text()
            } else {
                words::ADD_AN_OPEN_PART_TO_THIS.text()
            },
            Some("drawing.add_model"),
        ))
        .child(divider(t))
        .child({
            let (pane, scroll) = crate::controls::scroll_y(format!("drawing-models-{:?}", e.id));
            crate::controls::with_thumb(pane.flex_1().min_h_0().child(list), scroll, true, t)
        })
}

/// A small status icon with its explanation on hover.
fn status_icon(
    t: &Theme,
    id: String,
    icon: &'static str,
    color: Rgba,
    tip: &'static str,
) -> AnyElement {
    let theme = t.clone();
    div()
        .id(gpui::SharedString::from(id))
        .size(crate::kit::dense(20.))
        .flex()
        .items_center()
        .justify_center()
        .child(ic(icon, 12., color))
        .tooltip(move |_, cx| Tooltip::view(tip, None, &theme, cx))
        .into_any_element()
}

/// A style row being dragged in the Styles tab.
#[derive(Clone, Debug)]
pub struct StyleDrag {
    pub kind: StyleKind,
    pub name: String,
    pub folder: bool,
}

/// What follows the pointer while a style row is dragged.
pub struct StyleDragGhost {
    label: String,
    bg: Rgba,
    fg: Rgba,
    border: Rgba,
}

impl StyleDragGhost {
    pub(crate) fn new(label: String, t: &Theme) -> Self {
        StyleDragGhost {
            label,
            bg: t.ui.bg_elevated,
            fg: t.ui.text_strong,
            border: t.ui.border_strong,
        }
    }
}

impl gpui::Render for StyleDragGhost {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(crate::kit::dense(8.))
            .py(crate::kit::dense(3.))
            .rounded(crate::kit::radius(5.))
            .bg(c(self.bg))
            .border_1()
            .border_color(c(self.border))
            .text_size(px(12.))
            .text_color(c(self.fg))
            .child(self.label.clone())
    }
}

/// Text being typed: the selection lit, the caret where it is (taking no
/// room, so the text lays out as it is measured).
pub(crate) fn typed_text(t: &Theme, fe: &crate::text_field::TextField) -> Div {
    typed_lines(t, fe, 14.)
        .into_iter()
        .next()
        .unwrap_or_else(div)
}

/// Each line of a text being typed (a note's run over several), with its
/// part of the selection lit and the caret on its line.
pub fn typed_lines(t: &Theme, fe: &crate::text_field::TextField, caret_h: f32) -> Vec<Div> {
    typed_lines_toned(t, fe, caret_h, &[])
}

/// [`typed_lines`] with parts of the text in colours of their own
/// (`tones`: byte ranges in order, none overlapping), as an expression's
/// names are (`expression_view`).
pub fn typed_lines_toned(
    t: &Theme,
    fe: &crate::text_field::TextField,
    caret_h: f32,
    tones: &[(std::ops::Range<usize>, cad_theme::Rgba)],
) -> Vec<Div> {
    let sel = fe.selected();
    let caret = || {
        div()
            .relative()
            .w(crate::kit::dense(0.))
            .h(px(caret_h))
            .child(
                div()
                    .absolute()
                    .left(px(-0.75))
                    .top_0()
                    .w(crate::kit::dense(1.5))
                    .h(px(caret_h))
                    .bg(c(t.ui.accent)),
            )
    };
    let mut out = Vec::new();
    let mut start = 0;
    let shown = fe.shown();
    for line in shown.split('\n') {
        let end = start + line.len();
        let mut row = div().flex().items_center().grows_to_text();
        // cut points on this line: selection ends and the caret
        let mut cuts = vec![start, end];
        if let Some(r) = &sel {
            cuts.extend([r.start.clamp(start, end), r.end.clamp(start, end)]);
        }
        let caret_here = fe.caret >= start && fe.caret <= end;
        if caret_here {
            cuts.push(fe.caret);
        }
        for (r, _) in tones {
            cuts.extend([r.start.clamp(start, end), r.end.clamp(start, end)]);
        }
        cuts.sort_unstable();
        cuts.dedup();
        for w in cuts.windows(2) {
            let (a, b) = (w[0], w[1]);
            if caret_here && fe.caret == a {
                row = row.child(caret());
            }
            let mut piece = shown[a..b].to_owned();
            // a text's box leaves out the spaces it ends in, and what comes
            // after would be drawn over them: something of no width after
            // them, and they count
            if piece.ends_with(' ') {
                piece.push('\u{200b}');
            }
            let lit = sel.as_ref().is_some_and(|r| a >= r.start && b <= r.end);
            let mut part = div().child(piece);
            if lit {
                part = part.bg(c(t.ui.text_selection));
            }
            if let Some((_, tone)) = tones.iter().find(|(r, _)| a >= r.start && b <= r.end) {
                part = part.text_color(c(*tone));
            }
            row = row.child(part);
        }
        // no piece starts at the line's end: the caret goes after the last
        if caret_here && fe.caret == end {
            row = row.child(caret());
        }
        if line.is_empty() && !caret_here {
            row = row.child(" ");
        }
        out.push(row);
        start = end + 1;
    }
    out
}

/// One row of the Styles tab (a style, a folder, or Inherit): chevron slot, chip, name, then a count that gives way to the row's actions
/// on hover.
struct StyleRow {
    kind: StyleKind,
    /// The style's name, `folder:<name>`, or `inherit`.
    key: String,
    depth: usize,
    /// Folders: whether closed.
    chevron: Option<bool>,
    chip: AnyElement,
    label: String,
    /// What a double-click renames (built-ins and Inherit: nothing).
    rename: Option<Field>,
    selected: bool,
    /// Shown until hovered (a folder's count).
    meta: Option<String>,
    /// Always shown after the name ("default").
    suffix: Option<String>,
    /// Shown on hover or when selected.
    actions: Vec<AnyElement>,
    /// Always shown (Inherit's Apply).
    fixed: Vec<AnyElement>,
    drag: Option<StyleDrag>,
    click: Option<(&'static str, Value)>,
}

fn style_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    pane_w: f32,
    r: StyleRow,
) -> AnyElement {
    let key = format!("srow-{}-{}", r.kind.arg(), r.key);
    let renaming = e
        .editing
        .as_ref()
        .filter(|x| r.rename.as_ref() == Some(&x.target))
        .cloned();
    let drop = e
        .style_drop
        .as_ref()
        .filter(|d| d.0 == r.kind && d.1 == r.key)
        .map(|d| d.2);
    let mut tr = TreeRow::new(key, r.depth, r.chip, r.label);
    tr.chevron = r.chevron.map(|closed| {
        (
            closed,
            "style.toggle_folder",
            json!({ "kind": r.kind.arg(), "name": r.key.trim_start_matches("folder:") }),
        )
    });
    if renaming.is_some() {
        tr.probe = Some(edit_probe(e).into_any_element());
    }
    tr.renaming = renaming.map(|f| f.buf);
    tr.rename_buf = Some(crate::field_mouse::drawing_buf());
    tr.selected = r.selected;
    tr.drop = drop;
    if let Some(sfx) = r.suffix {
        let mut el = div()
            .flex_none()
            .text_size(px(10.5))
            .text_color(c(t.ui.text_faint))
            .child(sfx);
        // it gives way to the row's actions, as the count does
        if !r.actions.is_empty() {
            el = el.group_hover(gpui::SharedString::from(tr.key.clone()), |s| s.invisible());
            if r.selected {
                el = el.invisible();
            }
        }
        tr.suffix.push(el.into_any_element());
    }
    tr.meta = r.meta.map(|m| div().child(m).into_any_element());
    tr.actions_w = if r.actions.is_empty() { 0.0 } else { 44.0 };
    tr.actions = r.actions;
    tr.pinned = r.fixed;
    tr.pane_w = pane_w;
    let mut row = tree_row(state_entity, t, tr);
    // clicks: one selects, two rename
    let rename = r.rename.clone();
    let click = r.click.clone();
    let kind = r.kind;
    let key = r.key.clone();
    let st = state_entity.clone();
    row = row.on_click(move |ev, _, cx| {
        st.update(cx, |s, cx| {
            if ev.click_count() >= 2
                && let Some(f) = &rename
            {
                let (field, name) = match f {
                    Field::StyleName(_, n) => ("style_name", n.clone()),
                    Field::StyleFolder(_, n) => ("style_folder", n.clone()),
                    _ => return,
                };
                s.run(
                    "drawing.edit",
                    json!({ "field": field, "kind": kind.arg(), "name": name }),
                );
            } else if let Some((cmd, args)) = &click {
                s.run(cmd, args.clone());
            }
            cx.notify();
        })
    });
    // dragging: rows move among their own kind
    let target_is_folder = r.chevron.is_some();
    let mv = state_entity.clone();
    let row_key = key.clone();
    row = row.on_drag_move::<StyleDrag>(move |ev, _, cx| {
        if !ev.bounds.contains(&ev.event.position) {
            return;
        }
        let drag = ev.drag(cx).clone();
        if drag.kind != kind || (drag.folder && !target_is_folder) || row_key == "inherit" {
            return;
        }
        let y = f32::from(ev.event.position.y - ev.bounds.origin.y);
        let h = f32::from(ev.bounds.size.height).max(1.0);
        let at = if target_is_folder && !drag.folder {
            if y < h * 0.28 {
                "before"
            } else if y > h * 0.72 {
                "after"
            } else {
                "into"
            }
        } else if y < h * 0.5 {
            "before"
        } else {
            "after"
        };
        let me = if drag.folder {
            format!("folder:{}", drag.name)
        } else {
            drag.name.clone()
        };
        let want = (me != row_key).then(|| (row_key.clone(), at));
        mv.update(cx, |s, cx| {
            let now = s.drawing().and_then(|d| d.style_drop.clone());
            let same = match (&now, &want) {
                (Some((_, t, a)), Some((wt, wa))) => {
                    t == wt
                        && matches!(
                            (a, *wa),
                            (crate::drawing_edit::DropAt::Before, "before")
                                | (crate::drawing_edit::DropAt::Into, "into")
                                | (crate::drawing_edit::DropAt::After, "after")
                        )
                }
                (None, None) => true,
                _ => false,
            };
            if !same {
                let args = match &want {
                    Some((t, a)) => json!({ "kind": kind.arg(), "target": t, "at": a }),
                    None => Value::Null,
                };
                s.run("style.drag_over", args);
                cx.notify();
            }
        });
    });
    let dropper = state_entity.clone();
    row = row.on_drop::<StyleDrag>(move |drag, _, cx| {
        let args = json!({ "kind": drag.kind.arg(), "name": drag.name, "folder": drag.folder });
        dropper.update(cx, |s, cx| {
            s.run("style.move", args);
            cx.notify();
        });
    });
    let moves = crate::kit::refused("style.move").is_none();
    if let Some(d) = r.drag.filter(|_| moves) {
        let (bg, fg, border) = (t.ui.bg_elevated, t.ui.text_strong, t.ui.border_strong);
        row = row.on_drag(d, move |d, _, _, cx| {
            gpui::AppContext::new(cx, |_| StyleDragGhost {
                label: d.name.clone(),
                bg,
                fg,
                border,
            })
        });
    }
    row.into_any_element()
}

/// A small text button in a row ("Apply").
pub(crate) fn row_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    text: impl Into<gpui::SharedString>,
    tip: &'static str,
    cmd: &'static str,
    args: Value,
) -> AnyElement {
    let theme = t.clone();
    let st = state_entity.clone();
    let (accent, fg) = (c(t.ui.accent), c(t.ui.accent_fg));
    let key = id.clone();
    let el = div()
        .id(gpui::SharedString::from(id))
        .px(crate::kit::dense(6.))
        .h(crate::kit::dense(18.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(4.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .text_size(px(10.5))
        .text_color(c(t.ui.text_muted))
        .hover(move |s| s.bg(accent).border_color(accent).text_color(fg))
        .child(text.into())
        .tooltip(move |_, cx| Tooltip::view(tip, None, &theme, cx))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            st.update(cx, |s, cx| {
                s.run(cmd, args.clone());
                cx.notify();
            })
        });
    crate::kit::unless_refused(key, cmd, el, t).into_any_element()
}

/// A small icon button in a row or a section heading.
#[allow(clippy::too_many_arguments)]
pub(crate) fn small_icon(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    icon: &'static str,
    size: f32,
    tip: String,
    cmd: &'static str,
    args: Value,
    danger: bool,
) -> AnyElement {
    let theme = t.clone();
    let st = state_entity.clone();
    let hover_fg = if danger { t.ui.error } else { t.ui.text_strong };
    let group = gpui::SharedString::from(format!("{id}-g"));
    let key = id.clone();
    let el = div()
        .id(gpui::SharedString::from(id))
        .group(group.clone())
        .size(px(size + 8.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(5.))
        .hover(move |s| s.bg(c(theme.ui.bg_hover)))
        .child(
            gpui::svg()
                .path(crate::assets::icon(icon))
                .size(px(size * crate::kit::icon_size().factor()))
                .flex_none()
                .text_color(c(t.ui.text_muted))
                .group_hover(group, move |s| s.text_color(c(hover_fg))),
        )
        .tooltip({
            let theme = t.clone();
            move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx)
        })
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            st.update(cx, |s, cx| {
                s.run(cmd, args.clone());
                cx.notify();
            })
        });
    crate::kit::unless_refused(key, cmd, el, t).into_any_element()
}

/// The Styles tab: a section per kind, each with New and New Folder, an
/// Inherit row, and its styles and folders, each style with a live preview of
/// itself. Double-click renames; drag moves a style among its kind or into a
/// folder; Apply on hover puts the style on the selection when the selection
/// can take it.
fn styles(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
) -> impl IntoElement {
    let t = &state.theme;
    let pane_w = state.panel_w.get();
    let st = &e.drawing.styles;
    let standard = e.drawing.settings.standard;
    let ink = t.drawing.line;
    let mut out = div().flex().flex_col().pb(crate::kit::dense(8.));
    for (i, kind) in StyleKind::ALL.into_iter().enumerate() {
        if i > 0 {
            out = out.child(
                div()
                    .h(crate::kit::dense(1.))
                    .mx(crate::kit::dense(4.))
                    .my(crate::kit::dense(6.))
                    .bg(c(t.ui.border)),
            );
        }
        let (title, empty) = match kind {
            StyleKind::Line => (words::LINEWORK.text(), words::NO_LINE_STYLES.text()),
            StyleKind::Hatch => (words::HATCHING.text(), words::NO_HATCH_STYLES.text()),
            StyleKind::Font => (words::FONTS.text(), words::NO_FONT_STYLES.text()),
            StyleKind::Dimension => (words::DIMENSIONS.text(), words::NO_DIMENSION_STYLES.text()),
        };
        let k = kind.arg();
        out = out.child(
            div()
                .flex()
                .items_center()
                .h(crate::kit::dense(28.))
                .pl(crate::kit::dense(8.))
                .pr(crate::kit::dense(2.))
                .child(label(t, title).flex_1())
                .child(small_icon(
                    state_entity,
                    t,
                    format!("st-new-{k}"),
                    "plus",
                    15.,
                    words::new_noun(&kind.noun()).to_string(),
                    "style.new",
                    json!({ "kind": k }),
                    false,
                ))
                .child(small_icon(
                    state_entity,
                    t,
                    format!("st-newf-{k}"),
                    "folder-plus",
                    15.,
                    words::NEW_FOLDER.text().into(),
                    "style.new_folder",
                    json!({ "kind": k }),
                    false,
                )),
        );
        let takes = !crate::drawing_state::style_targets(e, kind).is_empty();
        // Inherit: the standard's values; its Apply clears a style
        out = out.child(style_row(
            state_entity,
            t,
            e,
            pane_w,
            StyleRow {
                kind,
                key: "inherit".into(),
                depth: 0,
                chevron: None,
                chip: ic("chip-inherit", 20., t.ui.text_faint)
                    .h(crate::kit::dense(10.))
                    .into_any_element(),
                label: words::INHERIT.text().into(),
                rename: None,
                selected: false,
                meta: None,
                suffix: None,
                actions: vec![],
                fixed: if takes {
                    vec![row_button(
                        state_entity,
                        t,
                        format!("st-apply-{k}-inherit"),
                        words::APPLY.text(),
                        words::CLEAR_THE_STYLE_FROM_THE_SELECTION.text(),
                        "style.apply",
                        json!({ "kind": k, "name": Value::Null }),
                    )]
                } else {
                    vec![]
                },
                drag: None,
                click: None,
            },
        ));
        let entries = st.entries(kind);
        let folders: Vec<String> = st.folders_of(kind).map(str::to_owned).collect();
        let style_of = |name: &str, folder: Option<&str>, depth: usize| {
            let builtin = cad_drawing::style::Styles::is_builtin(standard, kind, name);
            let chip = match kind {
                StyleKind::Line => crate::style_chips::line(&st.line(name), ink).into_any_element(),
                StyleKind::Hatch => {
                    crate::style_chips::hatch(&st.hatch(name), ink, t.ui.text_faint)
                        .into_any_element()
                }
                StyleKind::Font => {
                    crate::style_chips::font(&st.font(name), t.ui.text_muted).into_any_element()
                }
                StyleKind::Dimension => {
                    crate::style_chips::dimension(&st.dim(name), ink).into_any_element()
                }
            };
            let selected = e.style_selected.as_ref() == Some(&(kind, name.to_owned()));
            let suffix = (kind == StyleKind::Dimension && name == st.dim_default)
                .then(|| words::DEFAULT_TAG.text().to_owned());
            let _ = folder;
            StyleRow {
                kind,
                key: name.to_owned(),
                depth,
                chevron: None,
                chip,
                label: name.to_owned(),
                rename: (!builtin).then(|| Field::StyleName(kind, name.to_owned())),
                selected,
                meta: None,
                suffix,
                actions: if takes {
                    vec![row_button(
                        state_entity,
                        t,
                        format!("st-apply-{k}-{name}"),
                        words::APPLY.text(),
                        words::APPLY_TO_THE_SELECTION.text(),
                        "style.apply",
                        json!({ "kind": k, "name": name }),
                    )]
                } else {
                    vec![]
                },
                fixed: vec![],
                drag: (!builtin).then(|| StyleDrag {
                    kind,
                    name: name.to_owned(),
                    folder: false,
                }),
                click: Some(("style.select", json!({ "kind": k, "name": name }))),
            }
        };
        let in_folder = |f: &Option<String>| f.as_ref().is_some_and(|f| folders.contains(f));
        for (name, f) in &entries {
            if !in_folder(f) {
                out = out.child(style_row(
                    state_entity,
                    t,
                    e,
                    pane_w,
                    style_of(name, None, 0),
                ));
            }
        }
        for f in &folders {
            let closed = e.style_collapsed.contains(&(kind, f.clone()));
            let kids: Vec<&String> = entries
                .iter()
                .filter(|x| x.1.as_deref() == Some(f.as_str()))
                .map(|x| &x.0)
                .collect();
            out = out.child(style_row(
                state_entity,
                t,
                e,
                pane_w,
                StyleRow {
                    kind,
                    key: format!("folder:{f}"),
                    depth: 0,
                    chevron: Some(closed),
                    chip: ic("d-folder", 13., t.ui.text_muted).into_any_element(),
                    label: f.clone(),
                    rename: Some(Field::StyleFolder(kind, f.clone())),
                    selected: false,
                    meta: Some(kids.len().to_string()),
                    suffix: None,
                    actions: vec![small_icon(
                        state_entity,
                        t,
                        format!("st-delf-{k}-{f}"),
                        "trash",
                        12.,
                        words::DELETE_FOLDER_ITS_STYLES_STAY.text().into(),
                        "style.delete_folder",
                        json!({ "kind": k, "name": f }),
                        true,
                    )],
                    fixed: vec![],
                    drag: Some(StyleDrag {
                        kind,
                        name: f.clone(),
                        folder: true,
                    }),
                    click: None,
                },
            ));
            if !closed {
                for name in kids {
                    out = out.child(style_row(
                        state_entity,
                        t,
                        e,
                        pane_w,
                        style_of(name, Some(f), 1),
                    ));
                }
            }
        }
        if entries.is_empty() && folders.is_empty() {
            out = out.child(
                div()
                    .px(crate::kit::dense(10.))
                    .py(crate::kit::dense(6.))
                    .italic()
                    .text_size(px(10.5))
                    .text_color(c(t.ui.text_faint))
                    .child(empty),
            );
        }
    }
    // a drag let go anywhere else leaves no indicator behind
    let clear = state_entity.clone();
    out.id("styles-tab")
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            clear.update(cx, |s, cx| {
                if s.drawing().is_some_and(|d| d.style_drop.is_some()) {
                    s.run("style.drag_over", Value::Null);
                    cx.notify();
                }
            })
        })
}

// ----------------------------------------------------------- command bar

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawingTab {
    Views,
    Annotate,
    Sheet,
    View,
}

/// A command bar button: command, icon, label.
type BarButton = (&'static str, &'static str, &'static str);

/// The tab's primary action and its tools.
pub fn tab_items(
    tab: DrawingTab,
    template: bool,
) -> (
    &'static str,
    &'static str,
    &'static str,
    Vec<Option<BarButton>>,
) {
    let b = |cmd, icon, label| Some((cmd, icon, label));
    // a sheet template's own tab: no model, so no Views;
    // its fields, words, pictures and symbol, and its sheets
    if template {
        return match tab {
            DrawingTab::Views | DrawingTab::Annotate => (
                "template.field",
                "d-field",
                words::FIELD.text(),
                vec![
                    b("annotate.note", "d-note", words::NOTE.text()),
                    b("template.picture", "d-picture", words::PICTURE.text()),
                    b(
                        "template.symbol",
                        "d-symbol",
                        words::PROJECTION_SYMBOL.text(),
                    ),
                ],
            ),
            DrawingTab::Sheet => (
                "template.add_sheet",
                "d-add-sheet",
                words::NEW_SHEET.text(),
                vec![
                    b(
                        "sheet.properties",
                        "d-props",
                        words::SHEET_PROPERTIES.text(),
                    ),
                    b(
                        "template.properties",
                        "d-format",
                        words::TEMPLATE_PROPERTIES.text(),
                    ),
                    b(
                        "drawing.properties",
                        "d-drawing",
                        words::DRAWING_PROPERTIES.text(),
                    ),
                ],
            ),
            DrawingTab::View => ("view.fit", "fit", words::ZOOM_TO_FIT.text(), vec![]),
        };
    }
    match tab {
        DrawingTab::Views => (
            "drawing.model_view",
            "d-view",
            words::MODEL_VIEW.text(),
            vec![
                b("drawing.standard_3_view", "d-std3", words::_3_VIEWS.text()),
                b(
                    "drawing.projected_view",
                    "d-projected",
                    words::PROJECTED.text(),
                ),
                b("drawing.section_view", "d-section", words::SECTION.text()),
                b("drawing.detail_view", "d-detail", words::DETAIL.text()),
                b(
                    "drawing.flat_view",
                    "flat-pattern",
                    words::FLAT_PATTERN_2.text(),
                ),
                b("drawing.break", "d-brk", words::BREAK.text()),
            ],
        ),
        DrawingTab::Annotate => (
            "annotate.smart_dimension",
            "d-dim",
            words::AUTOMODE_DIMENSION.text(),
            vec![
                b("annotate.radius", "d-rdim", words::RADIUS.text()),
                b("annotate.diameter", "d-ddim", words::DIAMETER.text()),
                b("annotate.angle", "d-adim", words::ANGLE.text()),
                None,
                b("annotate.note", "d-note", words::NOTE.text()),
                b(
                    "annotate.hole_callout",
                    "d-hole",
                    words::HOLE_CALLOUT.text(),
                ),
                b(
                    "annotate.centre_mark",
                    "d-centre",
                    words::CENTRE_MARK.text(),
                ),
                b(
                    "annotate.centreline",
                    "d-centreline",
                    words::CENTRELINE.text(),
                ),
                b(
                    "annotate.intersection",
                    "d-intersection",
                    words::INTERSECTION.text(),
                ),
                b("annotate.balloon", "d-balloon", words::BALLOON.text()),
                b(
                    "annotate.auto_balloon",
                    "d-auto-balloon",
                    words::AUTO_BALLOON.text(),
                ),
                None,
                b(
                    "annotate.geometric_tolerance",
                    "d-tolerance",
                    symbol_words::GEOMETRIC_TOLERANCE.text(),
                ),
                b(
                    "annotate.datum_feature",
                    "d-datum",
                    symbol_words::DATUM_FEATURE.text(),
                ),
                b(
                    "annotate.weld_symbol",
                    "d-weld",
                    symbol_words::WELD_SYMBOL.text(),
                ),
                b(
                    "annotate.surface_finish",
                    "d-surface-finish",
                    symbol_words::SURFACE_FINISH.text(),
                ),
                None,
                b("annotate.bom", "d-bom", words::BILL_OF_MATERIALS.text()),
                b("annotate.bend_table", "bend-data", words::BEND_TABLE.text()),
                None,
                b(
                    "annotate.new_revision",
                    "d-new-revision",
                    words::NEW_REVISION.text(),
                ),
                b(
                    "annotate.revision_table",
                    "d-revision-table",
                    words::REVISION_TABLE.text(),
                ),
                b(
                    "annotate.revision_cloud",
                    "d-revision-cloud",
                    words::REVISION_CLOUD.text(),
                ),
                b(
                    "annotate.revision_mark",
                    "d-revision-mark",
                    words::REVISION_MARK.text(),
                ),
            ],
        ),
        DrawingTab::Sheet => (
            "sheet.add",
            "d-add-sheet",
            words::NEW_SHEET.text(),
            vec![
                b("sheet.template", "d-format", words::SHEET_TEMPLATE.text()),
                b(
                    "sheet.properties",
                    "d-props",
                    words::SHEET_PROPERTIES.text(),
                ),
                b(
                    "drawing.properties",
                    "d-drawing",
                    words::DRAWING_PROPERTIES.text(),
                ),
                None,
                b("file.export_drawing", "d-export-i", words::EXPORT.text()),
                b("file.print", "d-print", words::PRINT.text()),
                // its own icon, small (a sheet with its title block
                // coming out): a small button is known by its icon alone
                b(
                    "file.print_sheet",
                    "d-print-sheet",
                    words::PRINT_SHEET.text(),
                ),
            ],
        ),
        DrawingTab::View => (
            "view.fit",
            "fit",
            words::ZOOM_TO_FIT.text(),
            vec![
                b(
                    "drawing.toggle_hidden_lines",
                    "d-hidden",
                    words::HIDDEN_LINES.text(),
                ),
                b(
                    "drawing.toggle_tangent_edges",
                    "d-tangent",
                    words::TANGENT_EDGES.text(),
                ),
            ],
        ),
    }
}

/// Which tool a command starts, to light its button.
fn running(e: &DrawingEditor, cmd: &str) -> bool {
    match (&e.tool, cmd) {
        (Some(Tool::ModelView { .. }), "drawing.model_view") => true,
        (Some(Tool::FlatView { .. }), "drawing.flat_view") => true,
        (Some(Tool::Projected { .. }), "drawing.projected_view") => true,
        (Some(Tool::Section { .. }), "drawing.section_view") => true,
        (Some(Tool::Detail { .. }), "drawing.detail_view") => true,
        (Some(Tool::Note { .. }), "annotate.note") => true,
        (Some(Tool::HoleCallout { .. }), "annotate.hole_callout") => true,
        (Some(Tool::CentreMark), "annotate.centre_mark") => true,
        (Some(Tool::Centreline { .. }), "annotate.centreline") => true,
        (Some(Tool::Intersection { .. }), "annotate.intersection") => true,
        (Some(Tool::Reattach { .. }), "annotate.reattach") => true,
        (Some(Tool::Balloon { .. }), "annotate.balloon") => true,
        (Some(Tool::AutoBalloon), "annotate.auto_balloon") => true,
        (Some(Tool::Dimension { mode, .. }), c) => matches!(
            (mode, c),
            (DimMode::Smart, "annotate.smart_dimension")
                | (DimMode::Aligned, "annotate.aligned")
                | (DimMode::Radius, "annotate.radius")
                | (DimMode::Diameter, "annotate.diameter")
                | (DimMode::Angle, "annotate.angle")
        ),
        (_, "sheet.template") => matches!(e.dialog, Some(Dialog::SheetTemplate(_))),
        (_, "file.export_drawing") => matches!(e.dialog, Some(Dialog::Export(_))),
        (_, "drawing.properties") => matches!(e.dialog, Some(Dialog::Properties)),
        _ => false,
    }
}

fn not_built(cmd: &str) -> bool {
    matches!(cmd, "drawing.break")
}

/// The tray of the drawing's command bar (`command_bar::render` draws it
/// as a part's, at the left): a running tool's OK and Cancel (decision
/// 2: the panel's title names the tool), else the tab's main action.
pub fn bar_actions(state: &AppState) -> Vec<crate::command_bar::Action> {
    let Some(e) = state.drawing() else {
        return Vec::new();
    };
    if e.tool.is_some() || e.sketch_tool.is_some() {
        return crate::command_bar::finish_actions_with(
            "drawing.done",
            "drawing.cancel",
            crate::command_bar::OK_KEYS.text().into(),
            Some(words::ESC.text().into()),
        );
    }
    bar_start(state)
}

/// What the bar starts things with on the drawing's tab showing, no tool
/// running.
pub fn bar_start(state: &AppState) -> Vec<crate::command_bar::Action> {
    use crate::command_bar::Action;
    let Some(e) = state.drawing() else {
        return Vec::new();
    };
    // the tab showing's: the row's first when the user hid
    // the drawing's, none on one of the user's own
    let tab = match state.bar_tab() {
        Some(crate::bar_layout::BarTab::Own(_)) => return Vec::new(),
        Some(t) => crate::app_bar_custom::drawing_tab_of(t).unwrap_or(state.drawing_tab),
        None => state.drawing_tab,
    };
    let (primary, icon, label, _) = tab_items(tab, e.is_template_doc());
    vec![Action {
        command: primary,
        icon,
        label: label.into(),
        keys: keys(state, primary),
        primary: true,
        why: None,
    }]
}

/// The showing drawing tab's tools as the bar offers them, lit while
/// their tool runs; `command_bar::items` lays them out.
pub fn bar_offered(state: &AppState) -> Vec<crate::bar_layout::Item> {
    bar_offered_on(state, state.drawing_tab)
}

/// What `tab` of the drawing showing offers (`bar_offered`'s, for any of
/// its tabs: customising).
pub fn bar_offered_on(state: &AppState, tab: DrawingTab) -> Vec<crate::bar_layout::Item> {
    let Some(e) = state.drawing() else {
        return Vec::new();
    };
    let (_, _, _, items) = tab_items(tab, e.is_template_doc());
    items
        .into_iter()
        .map(|i| match i {
            None => crate::bar_layout::Item::Separator,
            Some((cmd, icon, text)) => {
                // Standard 3 View lays out an empty sheet
                let laid_out = cmd == "drawing.standard_3_view"
                    && e.current_sheet()
                        .is_some_and(|s| e.standard_3_refusal(s).is_some());
                // a flat needs a sheet metal part open, a bend table a flat
                let flat_waits = match cmd {
                    "drawing.flat_view" => flat_view_waits(state),
                    "annotate.bend_table" if e.flat_views().is_empty() => Some(NO_FLAT_VIEW.text()),
                    "annotate.new_revision" => e.no_new_revision().map(|w| w.text()),
                    _ => None,
                };
                crate::bar_layout::Item::Button {
                    command: cmd,
                    icon,
                    label: text,
                    active: running(e, cmd),
                    primary: false,
                    // a tool running never greys another: a click keeps it,
                    // then starts (it waited)
                    disabled: not_built(cmd) || laid_out || flat_waits.is_some(),
                    // decision 3: one word for a stub
                    note: if not_built(cmd) {
                        Some(crate::command_bar::NOT_BUILT.text().into())
                    } else if laid_out {
                        Some(STANDARD_3_LAID_OUT.text().into())
                    } else {
                        flat_waits.map(Into::into)
                    },
                    size: crate::bar_layout::Size::Large,
                }
            }
        })
        .collect()
}

/// Why Bend Table waits: nothing of the drawing lies flat.
const NO_FLAT_VIEW: cad_words::Msg = words::ADD_A_FLAT_PATTERN_VIEW_FIRST;

/// Why Flat Pattern waits, if it does: its part is an assembly, lost, has
/// no sheet metal, or its sheet metal is still being read from its file
/// since its tab closed. A drawing with
/// no model yet does not grey it: a click says to add one.
fn flat_view_waits(state: &AppState) -> Option<&'static str> {
    state.drawing()?.model_for_new_view()?;
    state.sheet_bodies_or().err().map(|(_, why)| why.text())
}

/// Why Standard 3 View waits on a sheet with views.
const STANDARD_3_LAID_OUT: cad_words::Msg = words::THIS_SHEET_HAS_VIEWS_ALREADY_STANDARD;

/// A sheet template's own tab's tabs: no Views.
pub const TEMPLATE_TABS: [(DrawingTab, cad_words::Msg); 3] = [
    (DrawingTab::Annotate, words::ANNOTATE),
    (DrawingTab::Sheet, words::SHEET),
    (DrawingTab::View, words::VIEW),
];

/// The drawing's tabs, as the bar's tab row shows them.
pub const TABS: [(DrawingTab, cad_words::Msg); 4] = [
    (DrawingTab::Views, words::VIEWS),
    (DrawingTab::Annotate, words::ANNOTATE),
    (DrawingTab::Sheet, words::SHEET),
    (DrawingTab::View, words::VIEW),
];

// ------------------------------------------------------- canvas overlays

/// Everything that floats over the canvas.
pub fn canvas_overlays(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    t: &Theme,
) -> Vec<AnyElement> {
    // the part sketcher's docks: its tools always, the rest
    // while a sketch is at work
    let editor = e
        .sketch
        .as_ref()
        .filter(|_| e.sketch_active())
        .map(|h| &h.editor);
    let mut out = crate::sketch_docks::docks_for(state_entity, state, editor, e.sketch_tool, t);
    let snap = editor.and_then(|e| crate::sketch_docks::snap_bar(state_entity, state, e, t));
    out.extend(crate::view_banners::stack(Vec::from_iter(snap), (0., 0.)));
    // fields register their Tab order as they are drawn; the left pane's
    // are its own, drawn before (`left_pane`)
    e.tab_order.borrow_mut().retain(|(g, _)| *g == "left");
    e.tab_group.set("panel");
    // a sketch tool's pane (Insert Sketch Entity's list, Text's words, a
    // pattern's boxes) or a sketch entity's, as a part's sketch shows it
    if e.tool.is_none()
        && let Some(ed) = editor
        && ed.pane().is_some()
    {
        out.extend(crate::sketch_pane::pane(state_entity, state, ed));
    }
    if let Some(p) = panel(state_entity, state, e, t) {
        // never taller than the canvas: a long panel (a sheet's fields)
        // scrolls, and stops below the banner of one only looked at
        let top = crate::pdm_doc_views::banner_reach(state).max(12.);
        let room = (state.canvas_size.1 as f32 - top - 12.).max(160.);
        out.push(
            div()
                .absolute()
                .left(px(66.))
                .bottom(px(12.))
                // as wide as its edge was dragged
                .w(crate::feature_overlay::panel_width(
                    state,
                    crate::settings::ToolPanel::Drawing,
                ))
                .max_h(px(room))
                .flex()
                .flex_col()
                // the panel scrolls; the sheet under it does not
                .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                .child({
                    let (pane, scroll) = crate::controls::scroll_y("drawing-panel-scroll");
                    let pane = pane
                        .max_h(px(room))
                        .rounded(crate::kit::radius(10.))
                        .child(p);
                    crate::controls::with_thumb(pane, scroll, false, t)
                })
                .child(crate::feature_overlay::panel_edge(
                    state_entity,
                    state,
                    crate::settings::ToolPanel::Drawing,
                ))
                .into_any_element(),
        );
    }
    // a part the drawing shows that is closed (or was not found): its
    // views stop updating and what is placed on them waits for it, said
    // where they are, with Open
    let closed = e.closed_models();
    let mut top = 12.;
    for (m, name) in &closed {
        let not_found = state.model_not_found(e.id, *m);
        let (said, action) = if not_found {
            (
                words::name_was_not_found(&name).to_string(),
                words::LOCATE.text(),
            )
        } else {
            (words::name_is_closed(&name).to_string(), words::OPEN.text())
        };
        out.push(
            div()
                .absolute()
                .top(px(top))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    pane(t)
                        .h(crate::kit::dense(36.))
                        .max_w(px(720.))
                        .px(crate::kit::dense(12.))
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(10.))
                        .bg(c(t.ui.bg_elevated))
                        .text_size(px(12.5))
                        .child(ic("alert", 15., t.ui.warning))
                        .child(
                            div()
                                .flex_none()
                                .text_color(c(t.ui.text_strong))
                                .child(said),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(c(t.ui.text_muted))
                                .child(words::ITS_VIEWS_STOP_UPDATING_AND_DIMENSIONS.text()),
                        )
                        .child(small_button(
                            state_entity,
                            t,
                            &format!("closed-open-{}", m.0),
                            action,
                            "drawing.locate_model",
                            json!({ "model": m.0 }),
                        )),
                )
                .into_any_element(),
        );
        top += 44.;
    }
    // geometry gone, to re-attach; and what a display state only hides, which
    // is not
    let (lost, hidden) = e.lost_and_hidden();
    for (n, text, gone) in [
        (
            lost.len(),
            words::n_annotation_else_lost_their_model(lost.len()),
            true,
        ),
        (
            hidden.len(),
            words::n_annotations_on_hidden(hidden.len()),
            false,
        ),
    ] {
        if n == 0 {
            continue;
        }
        let id = if gone { "lost-show" } else { "hidden-show" };
        let mut row = pane(t)
            .h(crate::kit::dense(36.))
            .px(crate::kit::dense(12.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(10.))
            .bg(c(t.ui.bg_elevated))
            .text_size(px(12.5))
            .child(if gone {
                ic("alert", 15., t.ui.error)
            } else {
                ic("eye", 15., t.ui.text_muted)
            })
            .child(
                div()
                    .text_color(c(t.ui.text_strong))
                    .child(text.to_string()),
            )
            .child(small_button(
                state_entity,
                t,
                id,
                if e.show_lost {
                    words::HIDE_THEM.text()
                } else {
                    words::SHOW_THEM.text()
                },
                "drawing.show_lost",
                Value::Null,
            ));
        if gone {
            row = row.child(small_button(
                state_entity,
                t,
                "lost-reattach",
                words::RE_ATTACH.text(),
                "annotate.reattach",
                Value::Null,
            ));
        }
        out.push(
            div()
                .absolute()
                .top(px(top))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(row)
                .into_any_element(),
        );
        top += 44.;
    }
    if let Some(dialog) = &e.dialog {
        e.tab_group.set("dialog");
        out.push(dialog_view(state_entity, state, e, t, dialog).into_any_element());
        e.tab_group.set("panel");
    }
    out
}

pub(crate) fn panel_shell(t: &Theme, icon: &'static str, title: String, sub: String) -> Div {
    panel_shell_with(t, icon, title, sub, None)
}

/// A panel whose header also carries a control (a style's Delete).
pub(crate) fn panel_shell_with(
    t: &Theme,
    icon: &'static str,
    title: String,
    sub: String,
    extra: Option<AnyElement>,
) -> Div {
    pane(t)
        .p(crate::kit::dense(12.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.))
        .text_size(px(12.5))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(ic(icon, 16., t.ui.accent))
                // text in its box: a long view or
                // part name ends in …, the title before the subtitle
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(title),
                )
                .child(
                    div()
                        .min_w_0()
                        .max_w(px(140.))
                        .truncate()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(sub),
                )
                .children(extra),
        )
}

pub(crate) fn key_row(
    state: &AppState,
    t: &Theme,
    items: Vec<(&'static str, &'static str)>,
) -> Div {
    let mut row = div()
        .flex()
        .flex_wrap()
        .gap(crate::kit::dense(10.))
        .pt(crate::kit::dense(6.))
        .border_t_1()
        .border_color(c(t.ui.border));
    for (cmd, what) in items {
        // a key that does nothing here is not shown
        if crate::kit::refused(cmd).is_some() {
            continue;
        }
        let k = match cmd {
            "escape" => Some(words::ESC.text().to_owned()),
            "tab" => Some(words::TAB.text().to_owned()),
            // Enter and right-click are OK (decision 2)
            "rmb" => Some(crate::command_bar::OK_KEYS.to_string()),
            c => keys(state, c),
        };
        let Some(k) = k else { continue };
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(5.))
                .text_size(px(11.))
                .text_color(c(t.ui.text_muted))
                .child(
                    div()
                        .px(crate::kit::dense(5.))
                        .rounded(crate::kit::radius(3.))
                        .border_1()
                        .border_color(c(t.ui.border_strong))
                        .child(key_hint(k, t.ui.text, 10.5)),
                )
                .child(what),
        );
    }
    row
}

fn steps_list(t: &Theme, steps: Vec<(String, bool)>) -> Div {
    // done steps ticked, the one now (the first not done) lit, the rest
    // waiting
    let now = steps.iter().position(|s| !s.1);
    let mut list = div().flex().flex_col().gap(crate::kit::dense(5.));
    for (i, (text, done)) in steps.into_iter().enumerate() {
        let current = now == Some(i);
        let (bg, fg, border) = if done {
            (t.ui.accent_bg, t.ui.accent, t.ui.accent_bg)
        } else if current {
            (t.ui.accent, t.ui.accent_fg, t.ui.accent)
        } else {
            (t.ui.bg_base, t.ui.text_faint, t.ui.border_strong)
        };
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(
                    div()
                        .size(crate::kit::dense(18.))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(c(bg))
                        .border_1()
                        .border_color(c(border))
                        .text_color(c(fg))
                        .child(if done {
                            "✓".to_owned()
                        } else {
                            (i + 1).to_string()
                        }),
                )
                .child(
                    div()
                        .text_color(c(if done {
                            t.ui.text_muted
                        } else if current {
                            t.ui.text_strong
                        } else {
                            t.ui.text_faint
                        }))
                        .font_weight(if current {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .child(text),
                ),
        );
    }
    list
}

/// The bottom-left panel: the tool's, else the selection's, else the
/// style's.
fn panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    t: &Theme,
) -> Option<Div> {
    if let Some(tool) = &e.tool {
        return Some(tool_panel(state_entity, state, e, t, tool));
    }
    // New Sheet in a template's tab, asking
    if let Some(c) = &e.new_sheet {
        return Some(crate::template_views::new_sheet_panel(
            state_entity,
            state,
            e,
            c,
        ));
    }
    // a sketch at work: the part sketcher's panel; a tool's or
    // an entity's own pane in its place (`canvas_overlays`)
    if e.sketch_active()
        && let Some(h) = &e.sketch
        && h.editor.pane().is_none()
    {
        // (its footer is a part sketch's, about Exit and Discard; drawings
        // are modeless)
        let (what, sections, _) = crate::sketch_panel::sections(state_entity, state, &h.editor);
        let owner = match h.of {
            cad_drawing::sketches::SketchOf::View(v) => e
                .drawing
                .view(v)
                .map(|v| v.name.clone())
                .unwrap_or_default(),
            cad_drawing::sketches::SketchOf::Sheet(s) => e
                .drawing
                .sheet(s)
                .map(|s| s.name.clone())
                .unwrap_or_default(),
        };
        let mut p = panel_shell(
            t,
            "sketch",
            words::SKETCH.text().into(),
            words::in_owner_what(&owner, &what).to_string(),
        );
        for sec in sections {
            p = p.child(sec);
        }
        return Some(sketch_dimension_rows(p, state_entity, state, t, e, h));
    }
    if let Some(sel) = e.selection.first().copied() {
        // a line selected shows its view's panel
        let sel = match sel {
            Sel::Edge(v, _) | Sel::Ghost(v, _) => Sel::View(v),
            s => s,
        };
        return selection_panel(state_entity, state, e, t, sel);
    }
    if let Some((kind, name)) = &e.style_selected {
        return Some(style_panel(state_entity, state, e, t, *kind, name));
    }
    if let Some(m) = e.model_selected {
        return model_panel(state_entity, e, t, m);
    }
    None
}

/// A model chosen in the Models tab: its part, and the properties that
/// fill `{{part_number}}`, `{{material}}` and the like in any text.
fn model_panel(
    state_entity: &Entity<AppState>,
    e: &DrawingEditor,
    t: &Theme,
    m: cad_drawing::model::ModelId,
) -> Option<Div> {
    let link = e.drawing.models.iter().find(|x| x.id == m)?;
    let missing = e.models.get(&m).is_some_and(|x| x.missing);
    let views = e.drawing.views.iter().filter(|v| v.model == m).count();
    let mut p = panel_shell(
        t,
        "part",
        link.label.clone(),
        words::views_view_else_else2(if missing { "yes" } else { "no" }, views).to_string(),
    )
    .child(label(t, words::PROPERTIES.text()));
    for (key, name) in [
        ("part_number", words::PART_NUMBER.text()),
        ("material", words::MATERIAL.text()),
        ("mass", words::MASS.text()),
        ("description", words::DESCRIPTION.text()),
    ] {
        let value = link.properties.get(key).cloned().unwrap_or_default();
        // what the part says of itself shows faint until typed over: its bodies' material, its mass, the PDM's
        // part number and description
        let own = link
            .part_names
            .iter()
            .find(|n| n.name == key && !n.former)
            .map(|n| n.value.to_string())
            .filter(|v| !v.is_empty());
        p = p.child(row(
            t,
            name,
            input_with(
                state_entity,
                t,
                e,
                Field::ModelProperty(m, key.into()),
                json!({ "field": "model_property", "model": m.0, "name": key }),
                value,
                None,
                false,
                own,
            ),
        ));
    }
    Some(
        p.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(words::ANY_TEXT_CAN_USE_THESE_FAINT.text()),
        ),
    )
}

/// [`seg`] from options that each say whether they hold (at most one
/// does: `controls::chosen`).
fn seg_flags(
    state: &Entity<AppState>,
    t: &Theme,
    id: &str,
    options: Vec<(String, &'static str, Value, bool)>,
) -> Div {
    let flags: Vec<bool> = options.iter().map(|o| o.3).collect();
    let options = options.into_iter().map(|(l, c, a, _)| (l, c, a)).collect();
    seg(state, t, id, options, chosen(&flags))
}

/// [`chip_row`] from options that each say whether they hold.
fn chip_row_flags(
    state: &Entity<AppState>,
    t: &Theme,
    title: &str,
    id: &str,
    chips: Vec<(String, &'static str, Value, bool)>,
) -> Div {
    let flags: Vec<bool> = chips.iter().map(|o| o.3).collect();
    let chips = chips.into_iter().map(|(l, c, a, _)| (l, c, a)).collect();
    chip_row(state, t, title, id, chips, chosen(&flags))
}

fn chip_row(
    state: &Entity<AppState>,
    t: &Theme,
    title: &str,
    id: &str,
    chips: Vec<(String, &'static str, Value)>,
    chosen: Option<usize>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(4.))
        .child(label(t, title.to_owned()))
        .child(seg(state, t, id, chips, chosen))
}

fn tool_panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    t: &Theme,
    tool: &Tool,
) -> Div {
    let icon = match tool {
        Tool::ModelView { .. } if e.wants_model == Some("drawing.standard_3_view") => "d-std3",
        Tool::ModelView { .. } if e.wants_model.is_some() => "flat-pattern",
        Tool::ModelView { .. } => "d-view",
        Tool::FlatView { .. } => "flat-pattern",
        Tool::Projected { .. } => "d-projected",
        Tool::Section { .. } => "d-section",
        Tool::Detail { .. } => "d-detail",
        Tool::Dimension { mode, .. } => match mode {
            DimMode::Horizontal => "d-hdim",
            DimMode::Vertical => "d-vdim",
            DimMode::Radius => "d-rdim",
            DimMode::Diameter => "d-ddim",
            DimMode::Angle => "d-adim",
            _ => "d-dim",
        },
        Tool::Note { .. } | Tool::Leader { .. } => "d-note",
        Tool::HoleCallout { .. } => "d-hole",
        Tool::CentreMark => "d-centre",
        Tool::Centreline { .. } => "d-centreline",
        Tool::Intersection { .. } => "d-intersection",
        Tool::Reattach { .. } => "d-reattach",
        Tool::Balloon { .. } => "d-balloon",
        Tool::AutoBalloon => "d-auto-balloon",
        Tool::Revision(r) => r.icon(),
        Tool::Symbol(s) => s.icon(),
        Tool::Grab(..) => "d-view",
        Tool::TemplateMark { kind, .. } => match kind {
            crate::template_docs::MarkTool::Field => "d-field",
            crate::template_docs::MarkTool::Picture(_) => "d-picture",
            crate::template_docs::MarkTool::Symbol => "d-symbol",
        },
    };
    // the title names the tool; what it takes is its boxes, one per
    // input, as a part's tools show theirs Re-attach names what it
    // re-attaches ("Re-attach 25")
    let title = match tool {
        Tool::Reattach { ann, .. } => match e
            .layout()
            .annotations
            .get(ann)
            .and_then(|i| i.text.as_deref())
        {
            Some(text) if !text.is_empty() => words::re_attach_text(&text).to_string(),
            _ => tool.title(),
        },
        // it asks for the part on behalf of the tool that waits for one
        Tool::ModelView { .. } if e.wants_model.is_some() => state
            .commands
            .get(e.wants_model.unwrap_or_default())
            .map_or_else(|| tool.title(), |c| c.title().to_string()),
        _ => tool.title(),
    };
    let mut p = panel_shell(t, icon, title, String::new());
    let inputs = e.tool_inputs();
    // (a flat's one step is where it goes, said under them)
    if inputs.is_empty()
        && !matches!(
            tool,
            Tool::ModelView { .. } | Tool::FlatView { .. } | Tool::Revision(_)
        )
    {
        p = p.child(steps_list(t, e.steps()));
    }
    for input in inputs {
        p = p.child(input_box(state_entity, t, input));
    }
    // what a click does once the boxes are filled: where it goes
    if let Some(next) = e.tool_next().filter(|_| !matches!(tool, Tool::Grab(..))) {
        p = p.child(crate::pick_box::waiting_row(t, next));
    }
    let null = Value::Null;
    match tool {
        Tool::ModelView { .. } if e.drawing.models.is_empty() => {
            p = p.child(part_choices(state_entity, state, e, "mv-part"));
        }
        Tool::ModelView { orient } => {
            // which model it shows, when the drawing has several
            if e.drawing.models.len() > 1 {
                let now = e.model_for_new_view();
                p = p.child(chip_row_flags(
                    state_entity,
                    t,
                    words::MODEL.text(),
                    "mv-model",
                    e.drawing
                        .models
                        .iter()
                        .map(|m| {
                            (
                                m.label.clone(),
                                "drawing.orientation",
                                json!({ "orient": orient.name().to_lowercase(), "model": m.id.0 }),
                                now == Some(m.id),
                            )
                        })
                        .collect(),
                ));
            }
            p = p.child(orientation_tiles(state_entity, e, t, *orient));
            p = p.child(key_row(
                state,
                t,
                vec![(
                    "model_view.next_orientation",
                    words::NEXT_ORIENTATION.text(),
                )],
            ));
        }
        // what it keeps, and the keys for its candidates
        Tool::Reattach { .. } => {
            p = p.child(row(
                t,
                words::KEEPS.text(),
                words::ITS_PLACE_STYLE_AND_TEXT.text(),
            ));
            let mut keys = vec![];
            if e.reattach_choice().is_some_and(|(_, _, n)| n > 1) {
                keys.push(("reattach.next_candidate", words::NEXT_CANDIDATE.text()));
            }
            keys.push(("escape", words::LEAVE_LOST.text()));
            p = p.child(key_row(state, t, keys));
        }
        Tool::Projected { aligned, .. } => {
            p = p.child(chip_row(
                state_entity,
                t,
                words::ALIGNMENT.text(),
                "proj-align",
                vec![
                    (
                        words::ALIGNED.text().into(),
                        "projected.toggle_alignment",
                        null.clone(),
                    ),
                    (
                        words::FREE.text().into(),
                        "projected.toggle_alignment",
                        null.clone(),
                    ),
                ],
                chosen(&[*aligned, !*aligned]),
            ));
            p = p.child(key_row(
                state,
                t,
                vec![("projected.toggle_alignment", words::ALIGNED_FREE.text())],
            ));
        }
        Tool::Section { aligned, .. } => {
            p = p.child(chip_row(
                state_entity,
                t,
                words::ALIGNMENT.text(),
                "sec-align",
                vec![
                    (
                        words::ALIGNED.text().into(),
                        "section.toggle_alignment",
                        null.clone(),
                    ),
                    (
                        words::FREE.text().into(),
                        "section.toggle_alignment",
                        null.clone(),
                    ),
                ],
                chosen(&[*aligned, !*aligned]),
            ));
            // the keys this step takes
            if matches!(tool, Tool::Section { b: Some(_), .. }) {
                p = p.child(key_row(
                    state,
                    t,
                    vec![
                        ("section.flip", words::FLIP_VIEWING_SIDE.text()),
                        ("section.toggle_alignment", words::ALIGNED_FREE.text()),
                    ],
                ));
            }
        }
        Tool::Detail { .. } => {
            p = p.child(row(
                t,
                words::SCALE.text(),
                div()
                    .text_color(c(t.ui.text))
                    .child(words::_2_THE_SOURCE_VIEW.text()),
            ));
        }
        Tool::Dimension {
            mode,
            align,
            place,
            arrows_out,
            diameter,
            ..
        } => {
            let m = |x: DimMode| *mode == x;
            p = p.child(chip_row(
                state_entity,
                t,
                words::MEASURE_AS.text(),
                "dim-measure",
                vec![
                    (
                        words::AUTOMODE.text().into(),
                        "dimension.measure_smart",
                        null.clone(),
                    ),
                    (
                        words::HORIZONTAL.text().into(),
                        "dimension.measure_horizontal",
                        null.clone(),
                    ),
                    (
                        words::VERTICAL.text().into(),
                        "dimension.measure_vertical",
                        null.clone(),
                    ),
                    (
                        words::ALIGNED.text().into(),
                        "dimension.measure_aligned",
                        null.clone(),
                    ),
                ],
                chosen(&[
                    m(DimMode::Smart),
                    m(DimMode::Horizontal),
                    m(DimMode::Vertical),
                    m(DimMode::Aligned),
                ]),
            ));
            // Four settings independent of each other, each a button that
            // changes its own: not a one-of choice.
            let text = match align {
                TextAlign::Parallel => words::TEXT_PARALLEL.text(),
                TextAlign::Perpendicular => words::TEXT_PERPENDICULAR.text(),
                TextAlign::Horizontal => words::TEXT_HORIZONTAL.text(),
            };
            let placed = match place {
                cad_drawing::model::TextPlace::Inline => words::TEXT_INLINE.text(),
                cad_drawing::model::TextPlace::Offset => words::TEXT_OFFSET.text(),
            };
            let arrows = if *arrows_out {
                words::ARROWS_OUTSIDE.text()
            } else {
                words::ARROWS_INSIDE.text()
            };
            let circles = if *diameter {
                words::CIRCLES.text()
            } else {
                words::CIRCLES_R.text()
            };
            p = p.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::dense(4.))
                    .child(label(t, words::OPTIONS.text().to_owned()))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(crate::kit::dense(4.))
                            .child(small_button(
                                state_entity,
                                t,
                                "dim-opt-text",
                                text,
                                "dimension.cycle_text",
                                null.clone(),
                            ))
                            .child(small_button(
                                state_entity,
                                t,
                                "dim-opt-place",
                                placed,
                                "dimension.toggle_text_place",
                                null.clone(),
                            ))
                            .child(small_button(
                                state_entity,
                                t,
                                "dim-opt-arrows",
                                arrows,
                                "dimension.flip_arrows",
                                null.clone(),
                            ))
                            .child(small_button(
                                state_entity,
                                t,
                                "dim-opt-circles",
                                circles,
                                "dimension.toggle_diameter",
                                null.clone(),
                            )),
                    ),
            );
            // only the keys that change what is about to be placed
            let about =
                e.cursor
                    .and_then(|p| e.dimension_preview(p))
                    .and_then(|(_, k, _)| match k {
                        AnnKind::Dimension(dd) => Some(dd.kind),
                        _ => None,
                    });
            let keys: Vec<(&'static str, &'static str)> = match about {
                Some(DimKind::Linear { .. }) => vec![
                    ("dimension.measure_horizontal", words::KEY_HORIZONTAL.text()),
                    ("dimension.measure_vertical", words::KEY_VERTICAL.text()),
                    ("dimension.measure_aligned", words::KEY_ALIGNED.text()),
                    ("dimension.cycle_text", words::KEY_TEXT.text()),
                    ("dimension.toggle_text_place", words::INLINE_OFFSET.text()),
                    ("dimension.flip_arrows", words::KEY_ARROWS.text()),
                ],
                Some(DimKind::Radius | DimKind::Diameter) => vec![
                    ("dimension.toggle_diameter", words::R.text()),
                    ("dimension.cycle_text", words::KEY_TEXT.text()),
                    ("dimension.flip_arrows", words::KEY_ARROWS.text()),
                    ("dimension.far_side", words::FAR_SIDE.text()),
                ],
                Some(DimKind::Angle { .. }) => vec![
                    ("dimension.reflex", words::KEY_REFLEX.text()),
                    ("dimension.cycle_text", words::KEY_TEXT.text()),
                    ("dimension.flip_arrows", words::KEY_ARROWS.text()),
                ],
                None => vec![],
            };
            if !keys.is_empty() {
                p = p.child(key_row(state, t, keys));
            }
        }
        Tool::Revision(r) => {
            p = crate::drawing_revision_views::tool(state_entity, t, e, r, p);
        }
        Tool::Symbol(_) => {
            p = crate::drawing_symbol_views::form(state_entity, t, e, None, p);
        }
        // a note with no leader to the model: Tab chooses where it lives
        Tool::Note {
            tip: None | Some((_, _, None)),
            ..
        } => {
            p = p.child(key_row(
                state,
                t,
                vec![(
                    "note.toggle_placement",
                    words::IN_THE_VIEW_ON_THE_SHEET.text(),
                )],
            ));
        }
        _ => {}
    }
    // [Cancel] [OK], as every tool's panel ends: the tray's two, Esc's and
    // Enter's or a right-click's
    p.child(finish_buttons(state_entity, t))
}

/// A running drawing tool's input as its pick box: what
/// was picked into it, each with its × (`drawing.tool_unpick`), ringed
/// while clicks go into it, a click on it sending them there again
/// (`drawing.tool_input`), a lost reference lit as such.
fn input_box(
    state_entity: &Entity<AppState>,
    t: &Theme,
    input: crate::drawing_edit::ToolInput,
) -> Div {
    use crate::pick_box::{PickEntry, pick_box};
    let id = input.id;
    let entries = input.entries;
    let locked = crate::kit::refused("drawing.tool_input").is_some();
    let b = pick_box(format!("tool-box-{id}"))
        .active(input.active)
        .empty(input.waiting, input.idle)
        .target(move |s| {
            s.run("drawing.tool_input", json!({ "input": id }));
        })
        .entries(entries.len(), |i| {
            let x = &entries[i];
            let mut row = PickEntry::new(id, i, x.label.clone());
            if let Some(why) = &x.lost {
                row = row
                    .state(crate::picks::lost_because(why.clone()))
                    .lost_word("lost");
            }
            if x.removable {
                row = row.remove_cmd("drawing.tool_unpick", json!({ "input": id, "index": i }));
            }
            row
        })
        .looked(locked);
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(4.))
        .child(label(t, input.title))
        .child(b.render(state_entity, t))
}

/// A tool panel's foot: [Cancel] [OK], the tray's
/// `drawing.cancel` and `drawing.done`.
fn finish_buttons(state_entity: &Entity<AppState>, t: &Theme) -> Div {
    div()
        .flex()
        .justify_end()
        .gap(crate::kit::dense(8.))
        .pt(crate::kit::dense(6.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(secondary_button(
            state_entity,
            t,
            "tool-cancel",
            cad_words::app::CANCEL.text(),
            "drawing.cancel",
            Value::Null,
        ))
        .child(primary_button(
            state_entity,
            t,
            "tool-ok",
            cad_words::app::OK.text(),
            "drawing.done",
            Value::Null,
        ))
}

/// Orientation tiles drawn from the model's real projections.
/// The open parts, to pick the one a blank drawing shows (the Models tab
/// and Model View): a click adds it as the drawing's model.
/// The open parts a drawing can add: those it does not show yet.
fn part_choices(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    id: &str,
) -> Div {
    // Insert Components' rows (`insert_list`): one look, each open file's
    // branch and version beside it
    use crate::insert_list::{OpenChoice, action_row, nothing_open, open_row};
    let shown: Vec<_> = e.models.values().map(|m| m.doc).collect();
    let mut list = div().flex().flex_col().gap(crate::kit::dense(2.));
    let open: Vec<_> = state
        .documents
        .iter()
        .enumerate()
        .filter(|(_, d)| !shown.contains(&d.id))
        .collect();
    if open.is_empty() {
        list = list.child(nothing_open(
            state,
            words::NOTHING_OPEN_TO_DRAW_OPEN_A.text(),
        ));
    }
    for (i, doc) in open {
        let label = doc.state.label.clone();
        list = list.child(open_row(
            state_entity,
            state,
            OpenChoice {
                doc: doc.id,
                name: format!("{id}/{label}"),
                label,
                assembly: doc.state.assembly.is_some(),
                refused: None,
                command: "drawing.add_model",
                args: json!({ "part": i }),
                id: format!("{id}-{i}"),
                arguments: None,
            },
        ));
    }
    // a part from a file, open or not
    list = list.child(action_row(
        state_entity,
        state,
        format!("{id}-file"),
        "folder",
        words::FROM_A_FILE.text().into_any_element(),
        "drawing.add_model",
        json!({ "from_file": true }),
        format!("{id}/file"),
    ));
    // a part from the PDM, in its library's dialog, while it is on
    // (Insert Components' From the PDM)
    if state.pdm.on() {
        list = list.child(action_row(
            state_entity,
            state,
            format!("{id}-pdm"),
            "server",
            state
                .with_key(words::FROM_IMBREX.text(), "pdm.insert")
                .into_any_element(),
            "pdm.insert",
            Value::Null,
            format!("{id}/pdm"),
        ));
    }
    list
}

/// The orientations a model view can take, as Add View and a view's
/// Orientation list them (the six standard
/// directions, then isometric).
const ORIENTATIONS: [Orient; 7] = [
    Orient::Front,
    Orient::Back,
    Orient::Top,
    Orient::Bottom,
    Orient::Left,
    Orient::Right,
    Orient::ISO,
];

fn orientation_tiles(
    state_entity: &Entity<AppState>,
    e: &DrawingEditor,
    t: &Theme,
    current: Orient,
) -> Div {
    let mut grid = div().flex().flex_wrap().gap(crate::kit::dense(6.));
    let model = e.model_for_new_view();
    for o in Orient::PICKER {
        let on = o == current;
        let proj = model.and_then(|m| e.tile(m, &o.frame())).cloned();
        let line = t.drawing.line;
        let name = match o {
            Orient::Iso { .. } => "iso",
            other => other.name(),
        }
        .to_lowercase();
        let tile = div()
            .id(gpui::SharedString::from(format!("tile-{name}")))
            .w(crate::kit::dense(72.))
            .flex()
            .flex_col()
            .items_center()
            .gap(crate::kit::dense(3.))
            .p(crate::kit::dense(4.))
            .rounded(crate::kit::radius(7.))
            .border_1()
            .border_color(c(if on { t.ui.accent } else { t.ui.border }))
            .bg(c(if on { t.ui.accent_bg } else { t.ui.bg_base }))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let Some(r) = &proj else { return };
                        let (min, max) = (r.bounds[0], r.bounds[1]);
                        let (w, h) = (
                            f64::from(bounds.size.width) - 6.0,
                            f64::from(bounds.size.height) - 6.0,
                        );
                        let k =
                            (w / (max[0] - min[0]).max(1e-6)).min(h / (max[1] - min[1]).max(1e-6));
                        let cx0 = f64::from(bounds.origin.x) + f64::from(bounds.size.width) / 2.0;
                        let cy0 = f64::from(bounds.origin.y) + f64::from(bounds.size.height) / 2.0;
                        let mid = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
                        let mut path = PathBuilder::stroke(px(1.0));
                        for cv in r.curves.iter().filter(|c| c.visible) {
                            let pts = cad_drawing::geom::flatten(&cv.curve, 0.5 / k.max(1e-6));
                            for (i, p) in pts.iter().enumerate() {
                                let q = point(
                                    px((cx0 + (p[0] - mid[0]) * k) as f32),
                                    px((cy0 - (p[1] - mid[1]) * k) as f32),
                                );
                                if i == 0 {
                                    path.move_to(q);
                                } else {
                                    path.line_to(q);
                                }
                            }
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, c(line));
                        }
                    },
                )
                .w(crate::kit::dense(62.))
                .h(crate::kit::dense(46.)),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(c(if on { t.ui.accent } else { t.ui.text_muted }))
                    .child(o.shown()),
            )
            .on_click(command(
                state_entity,
                "drawing.orientation",
                json!({ "orient": name }),
            ));
        grid = grid.child(crate::kit::unless_refused(
            format!("tile-{name}"),
            "drawing.orientation",
            tile,
            t,
        ));
    }
    grid
}

/// Which of its model's display states `view` can show, for its panel and its
/// menu: each with its id and whether it shows, the first of them following its
/// parent view or the model's default; `None` where there is nothing to choose.
pub(crate) fn state_choices(
    d: &cad_drawing::model::Drawing,
    view: &cad_drawing::model::View,
) -> Option<Vec<(String, Option<u32>, bool)>> {
    let states = &d.model(view.model)?.states;
    if states.len() < 2 || matches!(view.kind, ViewKind::Detail { .. } | ViewKind::Flat { .. }) {
        return None;
    }
    let own = view
        .display_state
        .filter(|id| states.iter().any(|s| s.id == *id));
    // what it shows with none of its own
    let followed = match view.kind.parent().and_then(|p| d.state_of(p)) {
        Some(s) => words::name_as_the_parent_view(&s.name).to_string(),
        None => states
            .iter()
            .find(|s| s.default)
            .map(|s| words::name_the_default_state(&s.name).to_string())
            .unwrap_or_default(),
    };
    let mut out = vec![(followed, None, own.is_none())];
    out.extend(
        states
            .iter()
            .map(|s| (s.name.clone(), Some(s.id), own == Some(s.id))),
    );
    Some(out)
}

/// Which exploded view of its assembly `view` can show, as [`state_choices`]:
/// none where the assembly has none and the view is set to none.
pub(crate) fn exploded_choices(
    d: &cad_drawing::model::Drawing,
    view: &cad_drawing::model::View,
) -> Option<Vec<(String, Option<u32>, bool)>> {
    use cad_drawing::model::ASSEMBLED;
    let all = &d.model(view.model)?.exploded;
    if matches!(view.kind, ViewKind::Detail { .. } | ViewKind::Flat { .. })
        || (all.is_empty() && d.exploded_set(view.id).is_none())
    {
        return None;
    }
    let name = |id: Option<u32>| match id.filter(|id| *id != ASSEMBLED) {
        None => words::ASSEMBLED.text().to_string(),
        Some(id) => match all.iter().find(|x| x.id == id) {
            Some(x) => x.name.clone(),
            None => words::EXPLODED_VIEW_DELETED.text().to_string(),
        },
    };
    let mut out = vec![];
    let own = match view.kind.parent() {
        Some(p) => {
            let as_parent = words::name_as_the_parent_view(&name(d.exploded_set(p))).to_string();
            out.push((as_parent, None, view.exploded.is_none()));
            view.exploded
        }
        None => Some(view.exploded.unwrap_or(ASSEMBLED)),
    };
    let gone = own.filter(|id| *id != ASSEMBLED && !all.iter().any(|x| x.id == *id));
    out.extend(
        std::iter::once(ASSEMBLED)
            .chain(all.iter().map(|x| x.id))
            .chain(gone)
            .map(|id| (name(Some(id)), Some(id), own == Some(id))),
    );
    Some(out)
}

fn selection_panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    t: &Theme,
    sel: Sel,
) -> Option<Div> {
    let d = &e.drawing;
    let n = e.selection.len();
    let more = if n > 1 {
        words::n_more(&(n - 1)).to_string()
    } else {
        String::new()
    };
    match sel {
        Sel::View(v) => {
            let view = d.view(v)?;
            let vid = v.0;
            let set = |prop: &str, value: Value| json!({ "target": "view", "view": vid, "prop": prop, "value": value });
            let model = d.model(view.model);
            let label = model.map(|m| m.label.clone()).unwrap_or_default();
            let mut p = panel_shell(
                t,
                view_icon(&view.kind),
                format!("{}{more}", view.name),
                match model.and_then(|m| m.configuration_set()) {
                    Some(c) => words::view_of_model_configuration(&c, &label).to_string(),
                    None => words::view_of_model(&label).to_string(),
                },
            );
            if let ViewKind::Model { orient } = view.kind {
                // the seven Add View offers, in its order: a Back, Bottom
                // or Left view shows lit and can be set back
                let opts = ORIENTATIONS
                    .into_iter()
                    .map(|o| {
                        let key = match o {
                            Orient::Iso { .. } => "iso".to_owned(),
                            other => other.name().to_lowercase(),
                        };
                        (
                            o.shown().to_owned(),
                            "drawing.set",
                            set("orient", json!(key)),
                        )
                    })
                    .collect();
                p = p.child(row(
                    t,
                    words::ORIENTATION.text(),
                    dropdown(
                        state_entity,
                        t,
                        e,
                        "v-orient",
                        orient.shown().to_owned(),
                        opts,
                    ),
                ));
            }
            // which of its model's display states it shows, a model of one
            // having none to pick from
            if let Some(choices) = state_choices(d, view) {
                let shown = choices
                    .iter()
                    .find(|c| c.2)
                    .map(|c| c.0.clone())
                    .unwrap_or_default();
                let opts = choices
                    .into_iter()
                    .map(|(name, id, _)| (name, "drawing.set", set("display_state", json!(id))))
                    .collect();
                p = p.child(row(
                    t,
                    words::DISPLAY_STATE.text(),
                    dropdown(state_entity, t, e, "v-display-state", shown, opts),
                ));
            }
            // which of its exploded views, and its lines
            if let Some(choices) = exploded_choices(d, view) {
                let shown = choices
                    .iter()
                    .find(|c| c.2)
                    .map(|c| c.0.clone())
                    .unwrap_or_default();
                let mut opts: Vec<_> = choices
                    .into_iter()
                    .map(|(name, id, _)| (name, "drawing.set", set("exploded", json!(id))))
                    .collect();
                let on = d.exploded_of(v);
                if let Some(x) = on {
                    opts.push((
                        words::EDIT_IN_ASSEMBLY.text().into(),
                        "drawing.open_model",
                        json!({ "view": vid, "exploded": x.id }),
                    ));
                }
                p = p.child(row(
                    t,
                    words::EXPLODED_VIEW.text(),
                    dropdown(state_entity, t, e, "v-exploded", shown, opts),
                ));
                if on.is_some() {
                    let lines = d.shows_explode_lines(v);
                    p = p.child(row(
                        t,
                        words::EXPLODE_LINES.text(),
                        toggle(
                            state_entity,
                            t,
                            "v-explode-lines",
                            lines,
                            "drawing.set",
                            set("explode_lines", json!(!lines)),
                        ),
                    ));
                }
            }
            let scale_shown = d.view_scale(v).to_string();
            p = p.child(row(
                t,
                words::SCALE.text(),
                div()
                    .flex()
                    .gap(crate::kit::dense(6.))
                    .child(seg(
                        state_entity,
                        t,
                        "v-scale",
                        // the parent's only where there is one
                        std::iter::once((
                            words::SHEET.text().into(),
                            "drawing.set",
                            set("scale", json!("sheet")),
                        ))
                        .chain(view.kind.parent().map(|_| {
                            (
                                words::PARENT.text().into(),
                                "drawing.set",
                                set("scale", json!("parent")),
                            )
                        }))
                        .collect(),
                        chosen(&[
                            view.scale == ViewScale::Sheet,
                            view.scale == ViewScale::Parent,
                        ]),
                    ))
                    // as wide as 1:1000 with its list's arrow
                    .child(div().flex_none().w(crate::kit::dense(98.)).child(input(
                        state_entity,
                        t,
                        e,
                        Field::ViewScale(v),
                        json!({ "field": "view_scale", "view": vid }),
                        scale_shown,
                        None,
                        true,
                    ))),
            ));
            // turned on the sheet, counter-clockwise
            p = p.child(row(
                t,
                words::TURN.text(),
                div().w(crate::kit::dense(80.)).child(input(
                    state_entity,
                    t,
                    e,
                    Field::ViewTurn(v),
                    json!({ "field": "view_turn", "view": vid }),
                    format!("{}°", crate::drawing_edit::number_text(view.turn)),
                    None,
                    true,
                )),
            ));
            // with several views selected, a choice is lit only where they
            // all agree (Mixed otherwise); an edit reaches them all
            let picked: Vec<&cad_drawing::model::View> = e
                .selection
                .iter()
                .filter_map(|x| match x {
                    Sel::View(w) => d.view(*w),
                    _ => None,
                })
                .collect();
            let picked = if picked.is_empty() {
                vec![view]
            } else {
                picked
            };
            // a flat pattern: the body it lays flat, chosen among the
            // part's sheet metal; nothing hidden in it
            let flat = match &view.kind {
                ViewKind::Flat { body } => Some(body.clone()),
                _ => None,
            };
            if let Some(body) = &flat {
                let bodies = state.drawing_sheet_bodies().unwrap_or_default();
                let shown = bodies
                    .iter()
                    .find(|(b, _)| b == body)
                    .map(|(_, l)| l.clone())
                    .unwrap_or_else(|| body.to_string());
                let control: AnyElement = if bodies.len() > 1 {
                    dropdown(
                        state_entity,
                        t,
                        e,
                        "v-flat-body",
                        shown,
                        bodies
                            .iter()
                            .map(|(b, l)| (l.clone(), "drawing.set", set("flat_body", json!(b.0))))
                            .collect(),
                    )
                    .into_any_element()
                } else {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text))
                        .child(shown)
                        .into_any_element()
                };
                p = p.child(row(t, words::LAYS_FLAT.text(), control));
            }
            let hl = |x: HiddenLines| picked.iter().all(|v| v.hidden_lines == x);
            if flat.is_none() {
                p = p.child(row(
                    t,
                    words::HIDDEN_LINES_2.text(),
                    seg(
                        state_entity,
                        t,
                        "v-hidden",
                        vec![
                            (
                                words::REMOVED.text().into(),
                                "drawing.set",
                                set("hidden_lines", json!("removed")),
                            ),
                            (
                                words::SHOWN.text().into(),
                                "drawing.set",
                                set("hidden_lines", json!("visible")),
                            ),
                            (
                                words::WIREFRAME.text().into(),
                                "drawing.set",
                                set("hidden_lines", json!("wireframe")),
                            ),
                        ],
                        chosen(&[
                            hl(HiddenLines::Removed),
                            hl(HiddenLines::Visible),
                            hl(HiddenLines::Wireframe),
                        ]),
                    ),
                ));
                let tg = |x: TangentEdges| picked.iter().all(|v| v.tangent == x);
                p = p.child(row(
                    t,
                    words::TANGENT_EDGES_2.text(),
                    seg(
                        state_entity,
                        t,
                        "v-tangent",
                        vec![
                            (
                                words::STYLED.text().into(),
                                "drawing.set",
                                set("tangent", json!("font")),
                            ),
                            (
                                words::AS_VISIBLE.text().into(),
                                "drawing.set",
                                set("tangent", json!("visible")),
                            ),
                            (
                                words::REMOVED.text().into(),
                                "drawing.set",
                                set("tangent", json!("removed")),
                            ),
                        ],
                        chosen(&[
                            tg(TangentEdges::Font),
                            tg(TangentEdges::Visible),
                            tg(TangentEdges::Removed),
                        ]),
                    ),
                ));
            }
            if let Some(parent) = view.kind.parent().and_then(|p| d.view(p))
                && !matches!(view.kind, ViewKind::Detail { .. })
            {
                p = p.child(row(
                    t,
                    words::ALIGNED_WITH.text(),
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(c(if view.aligned {
                                    t.ui.text
                                } else {
                                    t.ui.text_faint
                                }))
                                .child(if view.aligned {
                                    parent.name.clone()
                                } else {
                                    "free".into()
                                }),
                        )
                        .child(toggle(
                            state_entity,
                            t,
                            "v-aligned",
                            view.aligned,
                            "drawing.set",
                            set("aligned", json!(!view.aligned)),
                        )),
                ));
            }
            // a section's or detail's source, and a section's direction
            // (flipped after placing, it is cut again)
            match &view.kind {
                ViewKind::Section { parent, .. } => {
                    let from = d.view(*parent).map(|x| x.name.clone()).unwrap_or_default();
                    p = p.child(row(
                        t,
                        words::CUT_FROM.text(),
                        div()
                            .flex()
                            .items_center()
                            .gap(crate::kit::dense(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(c(t.ui.text))
                                    .child(from),
                            )
                            .child(small_button(
                                state_entity,
                                t,
                                "v-flip",
                                words::FLIP.text(),
                                "drawing.set",
                                set("flip", json!(true)),
                            )),
                    ));
                }
                ViewKind::Detail { parent, .. } => {
                    let from = d.view(*parent).map(|x| x.name.clone()).unwrap_or_default();
                    p = p.child(row(
                        t,
                        words::ENLARGES.text(),
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(c(t.ui.text))
                            .child(from),
                    ));
                }
                _ => {}
            }
            if matches!(
                view.kind,
                ViewKind::Section { .. } | ViewKind::Detail { .. }
            ) {
                p = p.child(row(
                    t,
                    words::LETTER.text(),
                    div()
                        .flex()
                        .gap(crate::kit::dense(8.))
                        .items_center()
                        .child(dropdown(
                            state_entity,
                            t,
                            e,
                            "v-letter",
                            view.letter.clone(),
                            (0..12)
                                .map(cad_drawing::standard::letter)
                                .filter(|l| {
                                    *l == view.letter || !d.views.iter().any(|x| &x.letter == l)
                                })
                                .map(|l| (l.clone(), "drawing.set", set("letter", json!(l))))
                                .collect(),
                        )),
                ));
            }
            p = p.child(row(
                t,
                words::LABEL.text(),
                toggle(
                    state_entity,
                    t,
                    "v-label",
                    view.show_label,
                    "drawing.set",
                    set("label", json!(!view.show_label)),
                ),
            ));
            p = p.child(row(
                t,
                words::POSITION.text(),
                div()
                    .font_family(MONO)
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(
                        Shown::new(format!(
                            "{}, {}",
                            PAPER.number(view.at[0], Quantity::Length).kept(),
                            PAPER.show(view.at[1], Quantity::Length).kept()
                        ))
                        .to_string(),
                    ),
            ));
            p = p.child(row(
                t,
                words::LOCKED.text(),
                toggle(
                    state_entity,
                    t,
                    "v-lock",
                    view.locked,
                    "drawing.set",
                    set("locked", json!(!view.locked)),
                ),
            ));
            // an assembly's view: what is hidden in it (H), shown back as
            // ghosts or one by one
            if d.model(view.model).is_some_and(|m| m.assembly) {
                p = p.child(assembly_view_rows(state_entity, state, t, e, view));
                // a section of it: what it cuts, each component's hatch,
                // and those it leaves whole
                if matches!(view.kind, ViewKind::Section { .. }) {
                    p = p.child(section_part_rows(state_entity, t, e, view));
                }
            }
            // H on a component's line hides it, on a ghost shows it
            let h = if e.selection.iter().any(|s| matches!(s, Sel::Ghost(..))) {
                words::SHOW_COMPONENT.text()
            } else if e
                .selection
                .iter()
                .any(|s| matches!(s, Sel::Edge(w, k) if e.curve_component(*w, *k).is_some()))
            {
                words::HIDE_COMPONENT.text()
            } else {
                words::HIDDEN_LINES_3.text()
            };
            // a flat pattern hides nothing: H has no lines to show there
            let mut keys = vec![("drawing.grab", words::KEY_MOVE.text())];
            if flat.is_none() {
                keys.push(("drawing.toggle_hidden_lines", h));
            }
            keys.push(("edit.delete", words::KEY_DELETE.text()));
            p = p.child(key_row(state, t, keys));
            Some(p)
        }
        Sel::Ann(a) => {
            let ann = d.annotation(a)?;
            let info = e.layout().annotations.get(&a);
            let place = crate::drawing_edit::placement_text(d, ann.placement);
            let aid = a.0;
            let lost = e.lost().contains(&a);
            let mut p = panel_shell(
                t,
                ann_icon(ann),
                format!(
                    "{}{more}",
                    match ann.kind {
                        AnnKind::Symbol(_) => Some(e.row_label(Node::Ann(a))),
                        _ => None,
                    }
                    .or_else(|| info
                        .and_then(|i| i.text.clone())
                        .map(|s| s.lines().next().unwrap_or("").to_owned())
                        .filter(|s| !s.is_empty()))
                    .unwrap_or_else(|| ann.kind_name().to_owned())
                ),
                match ann.kind {
                    AnnKind::RevisionTable(_) if e.imbrex => {
                        cad_words::ui::drawing_revisions::FROM_IMBREX.text().into()
                    }
                    // the title says what they are
                    AnnKind::RevisionTable(_)
                    | AnnKind::RevisionCloud(_)
                    | AnnKind::RevisionMark(_)
                    | AnnKind::Symbol(_) => place.to_string(),
                    _ => cad_words::app::clauses(&ann.kind_name(), &place).to_string(),
                },
            );
            // a balloon whose component is gone: nothing to re-attach to
            let balloon = matches!(ann.kind, AnnKind::Balloon(_));
            if lost && info.is_some_and(|i| i.state_hides) {
                p = p.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .p(crate::kit::dense(8.))
                        .rounded(crate::kit::radius(7.))
                        .bg(c(t.ui.error_bg))
                        .child(ic("alert", 14., t.ui.error))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(c(t.ui.text))
                                .child(words::WHAT_IT_IS_ON_IS_HIDDEN.text()),
                        ),
                );
            } else if lost && balloon {
                p = p.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .p(crate::kit::dense(8.))
                        .rounded(crate::kit::radius(7.))
                        .bg(c(t.ui.error_bg))
                        .child(ic("alert", 14., t.ui.error))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(c(t.ui.text))
                                .child(words::ITS_COMPONENT_IS_GONE_FROM_THE.text()),
                        ),
                );
            } else if lost {
                p = p.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .p(crate::kit::dense(8.))
                        .rounded(crate::kit::radius(7.))
                        .bg(c(t.ui.error_bg))
                        .child(ic("alert", 14., t.ui.error))
                        .child(div().flex_1().min_w_0().text_color(c(t.ui.text)).child(
                            match ann.kind {
                                AnnKind::Dimension(_) => {
                                    words::WHAT_IT_MEASURED_IS_GONE_FROM.text()
                                }
                                _ => words::WHAT_IT_POINTED_TO_IS_GONE.text(),
                            },
                        ))
                        .child(small_button(
                            state_entity,
                            t,
                            "a-reattach",
                            words::RE_ATTACH.text(),
                            "annotate.reattach",
                            Value::Null,
                        )),
                );
            }
            for (_, problem) in e
                .layout()
                .problems
                .iter()
                .filter(|(o, _)| *o == cad_drawing::display::Owner::Annotation(a))
            {
                p = p.child(problem_row(t, problem));
            }
            match &ann.kind {
                AnnKind::Bom(bom) => {
                    p = p.child(bom_rows(state_entity, t, e, a, bom));
                }
                AnnKind::Balloon(b) => {
                    let link = match ann.placement {
                        cad_drawing::model::Placement::View(v) => {
                            d.view(v).and_then(|v| d.model(v.model))
                        }
                        _ => None,
                    };
                    let comp = link
                        .and_then(|l| l.components.iter().find(|c| c.name == b.component))
                        .map(|c| c.display.clone())
                        .unwrap_or_else(|| words::component_gone(&b.component).to_string());
                    p = p.child(row(
                        t,
                        words::COMPONENT.text(),
                        div().text_size(px(12.)).child(comp),
                    ));
                }
                AnnKind::RevisionTable(table) => {
                    p = crate::drawing_revision_views::table(
                        state_entity,
                        state,
                        t,
                        e,
                        a,
                        table,
                        p,
                    );
                    return Some(p);
                }
                kind @ (AnnKind::RevisionCloud(_) | AnnKind::RevisionMark(_)) => {
                    p = crate::drawing_revision_views::mark(state_entity, state, t, e, a, kind, p);
                    return Some(p);
                }
                AnnKind::Symbol(_) => {
                    p = crate::drawing_symbol_views::form(state_entity, t, e, Some(a), p);
                    return Some(p.child(crate::drawing_symbol_views::keys(state, t)));
                }
                // a bend table: the flat pattern view it lists, by name
                AnnKind::BendTable(bt) => {
                    let of = d
                        .view(bt.view)
                        .map(|v| v.name.clone())
                        .unwrap_or_else(|| words::A_VIEW_SINCE_DELETED.text().into());
                    p = p.child(row(
                        t,
                        words::LISTS.text(),
                        div().min_w_0().truncate().text_size(px(12.)).child(of),
                    ));
                }
                AnnKind::Dimension(dim) => {
                    let set = |prop: &str, value: Value| json!({ "target": "dimension", "ann": aid, "prop": prop, "value": value });
                    // with several dimensions selected every choice reaches
                    // them all; one they differ on is Mixed (lit nowhere)
                    let all: Vec<&cad_drawing::model::Dimension> = e
                        .selection
                        .iter()
                        .filter_map(|x| match x {
                            Sel::Ann(b) => d.annotation(*b),
                            _ => None,
                        })
                        .filter_map(|x| match &x.kind {
                            AnnKind::Dimension(y) => Some(y),
                            _ => None,
                        })
                        .collect();
                    let all = if all.is_empty() { vec![dim] } else { all };
                    // what it measures: each anchor, re-pickable
                    let view = anchor_view(d, ann.placement);
                    let anchor_name = |e: &cad_core::ids::ElementName| anchor_name(e, view);
                    for (i, x) in dim.anchors.iter().enumerate() {
                        let what = capitalised(match x.at {
                            cad_drawing::model::AnchorAt::Centre => {
                                words::centre_of_element(&anchor_name(&x.element)).to_string()
                            }
                            cad_drawing::model::AnchorAt::Silhouette => {
                                words::outline_of_element(&anchor_name(&x.element)).to_string()
                            }
                            cad_drawing::model::AnchorAt::Quadrant(k) => {
                                words::k_point_of_element(
                                    &anchor_name(&x.element),
                                    // the message's choice
                                    ["right", "top", "left", "bottom"][usize::from(k % 4)],
                                )
                                .to_string()
                            }
                            cad_drawing::model::AnchorAt::Start => {
                                words::start_of_element(&anchor_name(&x.element)).to_string()
                            }
                            cad_drawing::model::AnchorAt::End => {
                                words::end_of_element(&anchor_name(&x.element)).to_string()
                            }
                            _ => anchor_name(&x.element),
                        });
                        p = p.child(row(
                            t,
                            if i == 0 { words::MEASURES.text() } else { "" },
                            div()
                                .flex()
                                .items_center()
                                .gap(crate::kit::dense(8.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .text_color(c(t.ui.text))
                                        .child(what),
                                )
                                .child(small_button(
                                    state_entity,
                                    t,
                                    &format!("a-repick-{i}"),
                                    words::RE_PICK.text(),
                                    "annotate.reattach",
                                    json!({ "ann": aid, "index": i }),
                                )),
                        ));
                    }
                    let value = info.and_then(|i| i.value).map(|v| {
                        let unit = if matches!(dim.kind, DimKind::Angle { .. }) {
                            "°".to_owned()
                        } else {
                            format!(" {}", d.units().suffix(Quantity::Length))
                        };
                        // an override is said where the value is
                        let whose = if cad_drawing::layout::overridden(d, dim) {
                            words::THE_MODELS_NOT_SHOWN.text()
                        } else {
                            words::FROM_THE_MODEL.text()
                        };
                        format!(
                            "{}{unit} · {whose}",
                            Shown::new(cad_drawing::vars::format_number(v, 3, true))
                        )
                    });
                    let overridden = cad_drawing::layout::overridden(d, dim);
                    p = p.child(row(
                        t,
                        words::VALUE.text(),
                        div()
                            .text_color(c(if overridden { t.ui.warning } else { t.ui.text }))
                            .child(value.unwrap_or_else(|| "—".into())),
                    ));
                    p = dimension_rows(
                        p,
                        state_entity,
                        state,
                        t,
                        e,
                        DimRows {
                            all: all.iter().map(|x| (*x).clone()).collect(),
                            dim: dim.clone(),
                            set: &set,
                            text_field: (
                                Field::DimText(a),
                                json!({ "field": "dim_text", "ann": aid }),
                            ),
                            tol_field: (
                                Field::DimTolerance(a),
                                json!({ "field": "dim_tolerance", "ann": aid }),
                            ),
                            shown: info.and_then(|i| i.text.clone()),
                            resolved: match e.layout().annotations.get(&a).and_then(|i| i.resolved)
                            {
                                Some(DimKind::Linear { measure }) => Some(measure),
                                _ => None,
                            },
                            key: aid.to_string(),
                            direction: true,
                        },
                    );
                }
                AnnKind::Note(note) => {
                    let set = |prop: &str, value: Value| json!({ "target": "note", "ann": aid, "prop": prop, "value": value });
                    // the text, all of it: a click types in place on the sheet
                    let mut lines = div()
                        .id("n-text")
                        .min_h(crate::kit::dense(26.))
                        .px(crate::kit::dense(8.))
                        .py(crate::kit::dense(5.))
                        .flex()
                        .flex_col()
                        .gap(crate::kit::dense(2.))
                        .rounded(crate::kit::radius(6.))
                        .bg(c(t.ui.bg_base))
                        .border_1()
                        .border_color(c(t.ui.border))
                        .hover(|s| s.border_color(c(t.ui.border_strong)))
                        .cursor(gpui::CursorStyle::IBeam)
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_strong))
                        .on_click(command(
                            state_entity,
                            "drawing.edit",
                            json!({ "field": "note", "ann": aid }),
                        ));
                    // as it is typed on the sheet, not as it was
                    let typed = e
                        .editing
                        .as_ref()
                        .filter(|x| x.target == Field::Note(a))
                        .map(|x| x.buf.text.to_string());
                    let text = typed.as_deref().unwrap_or(&note.text);
                    let all: Vec<&str> = text.lines().collect();
                    for l in all.iter().take(6) {
                        lines = lines.child(div().truncate().child(if l.is_empty() {
                            " ".to_owned()
                        } else {
                            (*l).to_owned()
                        }));
                    }
                    if all.len() > 6 {
                        lines = lines.child(
                            div()
                                .text_color(c(t.ui.text_faint))
                                .child(words::count_more_lines(&(all.len() - 6)).to_string()),
                        );
                    }
                    let lines = crate::kit::unless_refused("n-text", "drawing.edit", lines, t);
                    p = p.child(row(t, words::TEXT.text(), lines));
                    // the font style, each shown as it reads
                    let st = &d.styles;
                    let fonts = st.entries(StyleKind::Font);
                    let current = note
                        .style
                        .clone()
                        .unwrap_or_else(|| words::INHERIT.text().into());
                    let mut opts = vec![DdOption {
                        text: words::INHERIT.text().into(),
                        cmd: "drawing.set",
                        args: set("style", json!("inherit")),
                        lead: Some(ic("chip-inherit", 14., t.ui.text_muted).into_any_element()),
                    }];
                    for (name, _) in fonts {
                        opts.push(DdOption {
                            lead: Some(
                                style_chips::font(&st.font(&name), t.ui.text_muted)
                                    .into_any_element(),
                            ),
                            args: set("style", json!(name)),
                            cmd: "drawing.set",
                            text: name,
                        });
                    }
                    p = p.child(row(
                        t,
                        words::FONT.text(),
                        dropdown_rich(
                            state_entity,
                            t,
                            e,
                            &format!("n-font-{aid}"),
                            current,
                            None,
                            opts,
                        ),
                    ));
                    let inherited = st.font(note.style.as_deref().unwrap_or(role::TEXT)).height;
                    p = p.child(row(
                        t,
                        words::SIZE.text(),
                        input_with(
                            state_entity,
                            t,
                            e,
                            Field::NoteHeight(a),
                            json!({ "field": "note_height", "ann": aid }),
                            note.height.map(paper).unwrap_or_default(),
                            None,
                            true,
                            Some(words::inherit_inherited(&paper(inherited)).to_string()),
                        ),
                    ));
                    use cad_drawing::model::{Corner, NoteAlign};
                    p = p.child(row(
                        t,
                        words::ALIGN.text(),
                        seg_flags(
                            state_entity,
                            t,
                            "n-align",
                            [
                                (words::LEFT.text(), "left", NoteAlign::Left),
                                (words::CENTRE.text(), "center", NoteAlign::Center),
                                (words::RIGHT.text(), "right", NoteAlign::Right),
                            ]
                            .into_iter()
                            .map(|(l, arg, v)| {
                                (
                                    l.to_owned(),
                                    "drawing.set",
                                    set("align", json!(arg)),
                                    note.align == v,
                                )
                            })
                            .collect(),
                        ),
                    ));
                    if !note.leaders.is_empty() {
                        // where the leaders meet the box
                        let corners = [
                            (words::AUTO_FACING_THE_TIP.text(), "auto", None),
                            (words::TOP_LEFT.text(), "top_left", Some(Corner::TopLeft)),
                            (words::TOP_RIGHT.text(), "top_right", Some(Corner::TopRight)),
                            (
                                words::BOTTOM_LEFT.text(),
                                "bottom_left",
                                Some(Corner::BottomLeft),
                            ),
                            (
                                words::BOTTOM_RIGHT.text(),
                                "bottom_right",
                                Some(Corner::BottomRight),
                            ),
                        ];
                        let shown = corners
                            .iter()
                            .find(|c| c.2 == note.corner)
                            .map(|c| c.0)
                            .unwrap_or(words::AUTO_FACING_THE_TIP.text())
                            .to_owned();
                        p = p.child(row(
                            t,
                            words::LEADER.text(),
                            dropdown(
                                state_entity,
                                t,
                                e,
                                &format!("n-corner-{aid}"),
                                shown,
                                corners
                                    .iter()
                                    .map(|c| {
                                        (c.0.to_owned(), "drawing.set", set("corner", json!(c.1)))
                                    })
                                    .collect(),
                            ),
                        ));
                    }
                    let n = note.leaders.len();
                    p = p.child(row(
                        t,
                        &words::leaders(&n).to_string(),
                        div()
                            .flex()
                            .items_center()
                            .gap(crate::kit::dense(6.))
                            .child(toggle(
                                state_entity,
                                t,
                                "n-leaders",
                                !note.hide_leaders && n > 0,
                                "drawing.set",
                                set("hide_leaders", json!(!note.hide_leaders)),
                            ))
                            .child(small_button(
                                state_entity,
                                t,
                                "n-add-leader",
                                words::ADD.text(),
                                "note.add_leader",
                                Value::Null,
                            ))
                            .children((n > 1).then(|| {
                                small_button(
                                    state_entity,
                                    t,
                                    "n-remove-leader",
                                    words::REMOVE_LAST.text(),
                                    "drawing.set",
                                    set("remove_leader", json!(true)),
                                )
                            })),
                    ));
                    p = p.child(row(
                        t,
                        words::BORDER.text(),
                        toggle(
                            state_entity,
                            t,
                            "n-border",
                            note.border,
                            "drawing.set",
                            set("border", json!(!note.border)),
                        ),
                    ));
                }
                AnnKind::CentreMark { .. } | AnnKind::Centreline { .. } => {
                    p = p.child(row(
                        t,
                        words::LINE_STYLE.text(),
                        line_style_picker(state_entity, t, e, aid, ann.line.clone(), role::CENTRE),
                    ));
                }
                AnnKind::Intersection { a, b } => {
                    p = p
                        .child(row(
                            t,
                            words::WHERE.text(),
                            div().child(capitalised(
                                words::element_and_placement_meet_carried_on(
                                    &anchor_name(&a.element, None),
                                    &(anchor_name(&b.element, anchor_view(d, ann.placement))),
                                )
                                .to_string(),
                            )),
                        ))
                        .child(row(
                            t,
                            words::LINE_STYLE.text(),
                            line_style_picker(
                                state_entity,
                                t,
                                e,
                                aid,
                                ann.line.clone(),
                                role::ANNOTATION,
                            ),
                        ));
                }
            }
            if ann.anchors().is_empty() {
                let in_view = matches!(ann.placement, Placement::View(_));
                // its name alone: the panel's top says what that means
                let place = match ann.placement {
                    Placement::View(v) => d.view(v).map(|v| v.name.clone()),
                    Placement::Sheet(s) => d.sheet(s).map(|s| s.name.clone()),
                }
                .unwrap_or_default();
                p = p.child(row(
                    t,
                    words::BELONGS_TO.text(),
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(c(t.ui.text))
                                .child(place),
                        )
                        // a Bill of Materials hangs on the sheet
                        .children((!matches!(ann.kind, AnnKind::Bom(_))).then(|| {
                            small_button(
                                state_entity,
                                t,
                                "a-move",
                                if in_view {
                                    words::MOVE_TO_SHEET.text()
                                } else {
                                    words::MOVE_INTO_VIEW.text()
                                },
                                "drawing.set",
                                json!({ "target": "placement", "ann": aid, "prop": "placement" }),
                            )
                        })),
                ));
            }
            p = p.child(key_row(
                state,
                t,
                vec![
                    ("edit.delete", words::KEY_DELETE.text()),
                    ("escape", words::KEY_DESELECT.text()),
                ],
            ));
            Some(p)
        }
        // shown as its view (panel() maps it)
        Sel::Edge(v, _) | Sel::Ghost(v, _) | Sel::Vertex(v, _) => {
            selection_panel(state_entity, state, e, t, Sel::View(v))
        }
        // a title block's cell clicked on the sheet: the Sheet panel, its
        // field lit
        Sel::Field(s, _) => selection_panel(state_entity, state, e, t, Sel::Sheet(s)),
        // a template's own field, picture or symbol
        Sel::Mark(s, m) => crate::template_views::mark_panel(state_entity, state, e, s, m),
        Sel::Sheet(s) if d.sheet(s).is_some_and(|x| x.own.is_some()) => {
            crate::template_views::template_sheet_panel(state_entity, state, e, s)
        }
        Sel::Sheet(s) => {
            let sheet = d.sheet(s)?;
            let sid = s.0;
            let set = |prop: &str, value: Value| json!({ "target": "sheet", "sheet": sid, "prop": prop, "value": value });
            let mut p = panel_shell(t, "d-sheet", sheet.name.clone(), words::SHEET.text().into());
            let size = sheet.size();
            p = p.child(row(
                t,
                words::NAME.text(),
                input(
                    state_entity,
                    t,
                    e,
                    Field::SheetName(s),
                    json!({ "field": "sheet_name", "sheet": sid }),
                    sheet.name.clone(),
                    None,
                    false,
                ),
            ));
            // which numbered sheet it is in exports and {{sheet_number}},
            // wherever it sits on the canvas
            let count = d.sheets.len();
            if let Some(i) = d.sheet_index(s)
                && count > 1
            {
                p = p.child(row(
                    t,
                    words::NUMBER.text(),
                    dropdown(
                        state_entity,
                        t,
                        e,
                        "s-number",
                        words::i_of_count(&count, &(i + 1)).to_string(),
                        (1..=count)
                            .map(|k| (format!("{k}"), "drawing.set", set("number", json!(k))))
                            .collect(),
                    ),
                ));
            }
            // the sheet's template first: it says which papers it can be
            p = p.child(crate::template_views::template_row(
                state_entity,
                state,
                e,
                s,
            ));
            let papers = sheet.template.as_deref().and_then(|k| d.papers_of(k));
            match &papers {
                // the app's own, or none: any paper, either way up, Custom
                // set below
                None => {
                    let offered: Vec<Paper> = Paper::ALL
                        .into_iter()
                        .filter(|p| *p != Paper::Custom)
                        .collect();
                    p = p.child(row(
                        t,
                        words::SIZE.text(),
                        dropdown(
                            state_entity,
                            t,
                            e,
                            "s-size",
                            cad_words::app::clauses(
                                sheet.paper.name(),
                                &sheet_size(size[0], size[1]),
                            )
                            .to_string(),
                            offered
                                .into_iter()
                                .map(|p| {
                                    let l = p.landscape();
                                    (
                                        cad_words::app::clauses(p.name(), &sheet_size(l[0], l[1]))
                                            .to_string(),
                                        "drawing.set",
                                        set("paper", json!(p.label())),
                                    )
                                })
                                .collect(),
                        ),
                    ));
                }
                // a template's: each paper it draws, the way up it draws it
                Some(fits) => {
                    p = p.child(row(
                        t,
                        words::SIZE.text(),
                        dropdown(
                            state_entity,
                            t,
                            e,
                            "s-size",
                            cad_words::app::clauses(
                                sheet.paper.name(),
                                &sheet_size(size[0], size[1]),
                            )
                            .to_string(),
                            fits.iter()
                                .map(|f| {
                                    let sz = f.size();
                                    let mut args = set("paper", json!(f.paper.label()));
                                    if let Some(o) = args.as_object_mut() {
                                        o.insert("orientation".into(), json!(f.orientation.id()));
                                        if let Some(c) = f.custom {
                                            o.insert("custom".into(), json!(c));
                                        }
                                    }
                                    (
                                        cad_words::app::clauses(
                                            cad_words::drawing::standard::paper_way(
                                                f.paper.name(),
                                                f.orientation.id(),
                                            ),
                                            &sheet_size(sz[0], sz[1]),
                                        )
                                        .to_string(),
                                        "drawing.set",
                                        args,
                                    )
                                })
                                .collect(),
                        ),
                    ));
                }
            }
            if papers.is_none() {
                p = p.child(row(
                    t,
                    words::CUSTOM.text(),
                    input(
                        state_entity,
                        t,
                        e,
                        Field::CustomSize(s),
                        json!({ "field": "custom_size", "sheet": sid }),
                        format!("{} × {}", size[0], size[1]),
                        Some(
                            words::width_height_in_suffix(&PAPER.suffix(Quantity::Length))
                                .to_string(),
                        ),
                        true,
                    ),
                ));
            }
            // a template that draws this paper one way up only: that way,
            // said, not a choice that would leave the sheet without one
            let fit_now = d.fit_of(s);
            let ways: Vec<cad_drawing::standard::Orientation> = match (&papers, fit_now) {
                (Some(fits), Some(now)) => fits
                    .iter()
                    .filter(|f| {
                        f.paper == now.paper
                            && cad_drawing::template::Fit {
                                orientation: f.orientation,
                                ..now
                            }
                            .same_paper(f)
                    })
                    .map(|f| f.orientation)
                    .collect(),
                _ => Vec::new(),
            };
            if papers.is_some() && ways.len() < 2 {
                let title = sheet
                    .template
                    .as_deref()
                    .and_then(|k| d.templates.get(k))
                    .map(|c| c.title.clone())
                    .unwrap_or_default();
                let shown = ways.first().copied().unwrap_or(sheet.orientation);
                p = p.child(row(
                    t,
                    words::ORIENTATION.text(),
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(match shown {
                            cad_drawing::standard::Orientation::Landscape => {
                                words::LANDSCAPE.text()
                            }
                            cad_drawing::standard::Orientation::Portrait => words::PORTRAIT.text(),
                        })
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_faint))
                                .child(
                                    words::title_draws_label_shown_only(
                                        sheet.paper.name(),
                                        shown.id(),
                                        &title,
                                    )
                                    .to_string(),
                                ),
                        ),
                ));
            } else {
                p = p.child(row(
                    t,
                    words::ORIENTATION.text(),
                    seg(
                        state_entity,
                        t,
                        "s-orient",
                        vec![
                            (
                                words::LANDSCAPE.text().into(),
                                "drawing.set",
                                set("orientation", json!("landscape")),
                            ),
                            (
                                words::PORTRAIT.text().into(),
                                "drawing.set",
                                set("orientation", json!("portrait")),
                            ),
                        ],
                        chosen(&[
                            sheet.orientation == cad_drawing::standard::Orientation::Landscape,
                            sheet.orientation == cad_drawing::standard::Orientation::Portrait,
                        ]),
                    ),
                ));
            }
            p = p.child(row(
                t,
                words::SCALE.text(),
                input(
                    state_entity,
                    t,
                    e,
                    Field::SheetScale(s),
                    json!({ "field": "sheet_scale", "sheet": sid }),
                    sheet.scale.to_string(),
                    Some(words::VIEWS_AT_THE_SHEETS_SCALE_FOLLOW.text().into()),
                    true,
                ),
            ));
            for (_, problem) in e
                .layout()
                .problems
                .iter()
                .filter(|(o, _)| *o == cad_drawing::display::Owner::Format(s))
            {
                p = p.child(problem_row(t, problem));
            }
            if let Some(f) = d.sheet_format(s) {
                if !f.fields.is_empty() {
                    p = p.child(label(t, words::TITLE_BLOCK.text()).mt(crate::kit::dense(4.)));
                    // a template's: what is typed is the drawing's, the
                    // cells the template's, changed in its own file
                    if let Some(copy) = sheet.template.as_deref().and_then(|k| d.templates.get(k)) {
                        p = p.child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_faint))
                                .child(
                                    words::the_values_are_this_drawings_the(&copy.title)
                                        .to_string(),
                                ),
                        );
                    }
                }
                let r = cad_drawing::layout::sheet_resolver(d, sheet, &e.system);
                // the cell clicked on the sheet
                let lit = e.selection.iter().find_map(|x| match x {
                    Sel::Field(ss, i) if *ss == s => Some(*i as usize),
                    _ => None,
                });
                for (k, field) in f.fields.into_iter().enumerate() {
                    let value = sheet
                        .fields
                        .get(&field.name)
                        .cloned()
                        .unwrap_or(field.default.clone());
                    let shows = r.render(&format!("{{{{{}}}}}", field.name)).text;
                    let note = (value.contains("{{")).then(|| shows.clone());
                    let line = row(
                        t,
                        &title_case(&field.label),
                        input(
                            state_entity,
                            t,
                            e,
                            Field::SheetField(s, field.name.clone()),
                            json!({ "field": "sheet_field", "sheet": sid, "name": field.name }),
                            value,
                            note,
                            value_is_mono(&field.default),
                        ),
                    );
                    p = p.child(if lit == Some(k) {
                        line.px(crate::kit::dense(4.))
                            .mx(crate::kit::dense(-4.))
                            .rounded(crate::kit::radius(6.))
                            .bg(c(t.ui.accent_bg))
                    } else {
                        line
                    });
                }
            }
            p = p.child(key_row(
                state,
                t,
                vec![
                    ("sheet.previous", words::PREVIOUS_SHEET.text()),
                    ("sheet.next", words::NEXT_SHEET.text()),
                    ("edit.delete", words::KEY_DELETE.text()),
                ],
            ));
            Some(p)
        }
    }
}

/// Text that could not be filled in, and why.
fn problem_row(t: &Theme, problem: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(8.))
        .py(crate::kit::dense(6.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.warning_bg))
        .child(ic("alert", 13., t.ui.warning))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .text_color(c(t.ui.text))
                .child(words::its_text_problem(&problem).to_string()),
        )
}

fn value_is_mono(v: &str) -> bool {
    v.contains("{{")
}

fn title_case(label: &str) -> String {
    let lower = label.to_lowercase();
    let mut cs = lower.chars();
    match cs.next() {
        Some(f) => f.to_uppercase().collect::<String>() + cs.as_str(),
        None => String::new(),
    }
}

/// ISO 128's line widths as a row of choices under a width field; the
/// current one lit, "Inherit" when the style sets none.
fn width_presets(
    state_entity: &Entity<AppState>,
    t: &Theme,
    now: f64,
    inherited: bool,
    set: impl Fn(Value) -> Value,
) -> impl IntoElement {
    const ISO: [f64; 8] = [0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1.0, 1.4];
    let row = div().flex().flex_wrap().gap(crate::kit::dense(3.));
    let mut row = crate::kit::unless_refused("width-presets", "drawing.set", row, t);
    let chip = |id: String, text: String, on: bool, args: Value| {
        let st = state_entity.clone();
        div()
            .id(gpui::SharedString::from(id))
            .h(crate::kit::dense(20.))
            .px(crate::kit::dense(6.))
            .flex()
            .items_center()
            .rounded(crate::kit::radius(4.))
            .text_size(px(10.5))
            .font_family(MONO)
            .text_color(c(if on { t.ui.accent_fg } else { t.ui.text_muted }))
            .bg(c(if on { t.ui.accent } else { t.ui.bg_base }))
            .border_1()
            .border_color(c(if on { t.ui.accent } else { t.ui.border }))
            .hover(|s| s.border_color(c(t.ui.border_strong)))
            .child(text)
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("drawing.set", args.clone());
                    cx.notify();
                })
            })
    };
    for w in ISO {
        let on = !inherited && (now - w).abs() < 1e-9;
        row = row.child(chip(format!("w-{w}"), format!("{w}"), on, set(json!(w))));
    }
    row.child(chip(
        "w-inherit".into(),
        words::INHERIT.text().into(),
        inherited,
        set(Value::Null),
    ))
}

fn style_panel(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    t: &Theme,
    kind: StyleKind,
    name: &str,
) -> Div {
    let d = &e.drawing;
    let st = &d.styles;
    let kind_arg = match kind {
        StyleKind::Line => "line",
        StyleKind::Hatch => "hatch",
        StyleKind::Font => "font",
        StyleKind::Dimension => "dimension",
    };
    let set = |prop: &str, value: Value| json!({ "target": "style", "kind": kind_arg, "name": name, "prop": prop, "value": value });
    // a number the style does not set itself shows what it inherits, faint, as
    // "Inherit (…)"; clearing a number inherits again
    let num = |which: &str, shown: String, note: Option<String>| {
        let own = st.sets(kind, name, which);
        input_with(
            state_entity,
            t,
            e,
            Field::StyleNumber(
                kind,
                name.to_owned(),
                match which {
                    "width" => "width",
                    "dash_scale" => "dash_scale",
                    "angle" => "angle",
                    "spacing" => "spacing",
                    "alternate_angle" => "alternate_angle",
                    "height" => "height",
                    "width_factor" => "width_factor",
                    "text_height" => "text_height",
                    "arrow_length" => "arrow_length",
                    "arrow_width" => "arrow_width",
                    "gap" => "gap",
                    "overshoot" => "overshoot",
                    _ => "precision",
                },
            ),
            json!({ "field": "style_number", "kind": kind_arg, "name": name, "which": which }),
            if own { shown.clone() } else { String::new() },
            note,
            true,
            (!own).then(|| words::inherit_shown(&shown).to_string()),
        )
    };
    // every style named in a list shows what it looks like
    let ink = t.drawing.line;
    let chip = |n: &str| -> AnyElement {
        match kind {
            StyleKind::Line => crate::style_chips::line(&st.line(n), ink).into_any_element(),
            StyleKind::Hatch => {
                crate::style_chips::hatch(&st.hatch(n), ink, t.ui.text_faint).into_any_element()
            }
            StyleKind::Font => {
                crate::style_chips::font(&st.font(n), t.ui.text_muted).into_any_element()
            }
            StyleKind::Dimension => {
                crate::style_chips::dimension(&st.dim(n), ink).into_any_element()
            }
        }
    };
    let bases = |names: Vec<String>| -> Vec<DdOption> {
        std::iter::once(DdOption {
            text: words::INHERIT_THE_STANDARD.text().to_owned(),
            cmd: "drawing.set",
            args: set("based_on", json!("inherit")),
            lead: Some(
                ic("chip-inherit", 20., t.ui.text_faint)
                    .h(crate::kit::dense(10.))
                    .into_any_element(),
            ),
        })
        .chain(names.into_iter().filter(|n| n != name).map(|n| DdOption {
            lead: Some(chip(&n)),
            args: set("based_on", json!(n)),
            text: n,
            cmd: "drawing.set",
        }))
        .collect()
    };
    let line_options = |prop: &'static str| -> Vec<DdOption> {
        st.lines
            .iter()
            .map(|x| DdOption {
                text: x.name.clone(),
                cmd: "drawing.set",
                args: set(prop, json!(x.name)),
                lead: Some(crate::style_chips::line(&st.line(&x.name), ink).into_any_element()),
            })
            .collect()
    };
    let (icon, sub) = match kind {
        StyleKind::Line => ("d-linework", words::LINE_STYLE.text()),
        StyleKind::Hatch => ("d-hatch", words::HATCH_STYLE.text()),
        StyleKind::Font => ("d-font", words::FONT_STYLE.text()),
        StyleKind::Dimension => ("d-dim", words::DIMENSION_STYLE.text()),
    };
    let builtin = cad_drawing::style::Styles::is_builtin(d.settings.standard, kind, name);
    // the standard's styles can be changed but not renamed or deleted
    let delete = (!builtin).then(|| {
        small_icon(
            state_entity,
            t,
            "st-panel-delete".into(),
            "trash",
            13.,
            words::DELETE_STYLE_WHAT_USES_IT_INHERITS.text().into(),
            "style.delete",
            Value::Null,
            true,
        )
    });
    let mut p = panel_shell_with(t, icon, name.to_owned(), sub.into(), delete);
    p = p.child(row(
        t,
        words::NAME.text(),
        if builtin {
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .child(div().text_color(c(t.ui.text)).child(name.to_owned()))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(c(t.ui.text_faint))
                        .child(words::THE_STANDARDS.text()),
                )
                .into_any_element()
        } else {
            input(
                state_entity,
                t,
                e,
                Field::StyleName(kind, name.to_owned()),
                json!({ "field": "style_name", "kind": kind_arg, "name": name }),
                name.to_owned(),
                None,
                false,
            )
            .into_any_element()
        },
    ));
    match kind {
        StyleKind::Line => {
            let raw = st
                .lines
                .iter()
                .find(|x| x.name == name)
                .cloned()
                .unwrap_or_default();
            let l = st.line(name);
            p = p.child(row(
                t,
                words::BASED_ON.text(),
                dropdown_rich(
                    state_entity,
                    t,
                    e,
                    "st-base",
                    raw.based_on
                        .clone()
                        .unwrap_or_else(|| words::INHERIT_THE_STANDARD.text().into()),
                    Some(raw.based_on.as_deref().map(&chip).unwrap_or_else(|| {
                        ic("chip-inherit", 20., t.ui.text_faint)
                            .h(crate::kit::dense(10.))
                            .into_any_element()
                    })),
                    bases(st.lines.iter().map(|x| x.name.clone()).collect()),
                ),
            ));
            p = p.child(row(
                t,
                words::WIDTH.text(),
                div()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::dense(4.))
                    .child(num("width", paper(l.width), None))
                    .child(width_presets(
                        state_entity,
                        t,
                        l.width,
                        raw.width.is_none(),
                        |w| set("width", w),
                    )),
            ));
            let ink = t.drawing.line;
            p = p.child(row(
                t,
                words::TYPE.text(),
                dropdown_rich(
                    state_entity,
                    t,
                    e,
                    "st-type",
                    l.line_type.shown().into(),
                    Some(crate::style_chips::line_type(l.line_type, ink).into_any_element()),
                    cad_drawing::style::LineType::ALL
                        .into_iter()
                        .map(|x| DdOption {
                            text: x.shown().to_owned(),
                            cmd: "drawing.set",
                            args: set("line_type", json!(x.label())),
                            lead: Some(crate::style_chips::line_type(x, ink).into_any_element()),
                        })
                        .collect(),
                ),
            ));
            // its colour: the theme's unless set, a drafting
            // palette, or any #rrggbb typed
            let swatch = |rgb: Option<[u8; 3]>| -> AnyElement {
                match rgb {
                    Some([r, g, b]) => div()
                        .size(crate::kit::dense(14.))
                        .rounded(crate::kit::radius(3.))
                        .border_1()
                        .border_color(c(t.ui.border_strong))
                        .bg(gpui::rgb(
                            (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
                        ))
                        .into_any_element(),
                    None => ic("chip-inherit", 20., t.ui.text_faint)
                        .h(crate::kit::dense(10.))
                        .into_any_element(),
                }
            };
            let own = raw.color.as_deref().and_then(cad_drawing::style::parse_rgb);
            let named = cad_drawing::style::LINE_COLOURS
                .iter()
                .find(|(_, hex)| cad_drawing::style::parse_rgb(hex) == own)
                .map(|(n, _)| n.text().to_owned());
            let shown = match (&raw.color, named) {
                (None, _) => words::THE_THEMES.text().to_owned(),
                (Some(_), Some(n)) => n,
                (Some(h), None) => h.clone(),
            };
            let mut options = vec![DdOption {
                text: words::THE_THEMES.text().into(),
                cmd: "drawing.set",
                args: set("color", json!("inherit")),
                lead: Some(swatch(None)),
            }];
            options.extend(
                cad_drawing::style::LINE_COLOURS
                    .iter()
                    .map(|(n, hex)| DdOption {
                        text: n.text().into(),
                        cmd: "drawing.set",
                        args: set("color", json!(hex)),
                        lead: Some(swatch(cad_drawing::style::parse_rgb(hex))),
                    }),
            );
            p = p.child(row(
                t,
                words::COLOUR.text(),
                div()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::dense(4.))
                    .child(dropdown_rich(
                        state_entity,
                        t,
                        e,
                        "st-color",
                        shown,
                        Some(swatch(own)),
                        options,
                    ))
                    .child(input_with(
                        state_entity,
                        t,
                        e,
                        Field::StyleColor(kind, name.to_owned()),
                        json!({ "field": "style_color", "kind": kind_arg, "name": name }),
                        raw.color.clone().unwrap_or_default(),
                        None,
                        false,
                        Some("#rrggbb".to_owned()),
                    )),
            ));
            p = p.child(row(
                t,
                words::DASH_SCALE.text(),
                num("dash_scale", format!("{}", l.dash_scale), None),
            ));
            p = p.child(row(
                t,
                words::DXF_LAYER.text(),
                div()
                    .font_family(MONO)
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text))
                    .child(l.layer.clone()),
            ));
            p = p.child(row(
                t,
                words::EXPORT.text(),
                toggle(
                    state_entity,
                    t,
                    "st-export",
                    l.export,
                    "drawing.set",
                    set("export", json!(!l.export)),
                ),
            ));
            let users = st.line_users(name);
            p = p.child(row(
                t,
                words::USED_BY.text(),
                div()
                    .text_color(c(t.ui.text_muted))
                    .child(if users.is_empty() {
                        role_users(name)
                    } else {
                        users.join(cad_words::app::LIST_SEPARATOR.text())
                    }),
            ));
        }
        StyleKind::Hatch => {
            let raw = st
                .hatches
                .iter()
                .find(|x| x.name == name)
                .cloned()
                .unwrap_or_default();
            let h = st.hatch(name);
            p = p.child(row(
                t,
                words::BASED_ON.text(),
                dropdown_rich(
                    state_entity,
                    t,
                    e,
                    "st-base",
                    raw.based_on
                        .clone()
                        .unwrap_or_else(|| words::INHERIT_THE_STANDARD.text().into()),
                    Some(raw.based_on.as_deref().map(&chip).unwrap_or_else(|| {
                        ic("chip-inherit", 20., t.ui.text_faint)
                            .h(crate::kit::dense(10.))
                            .into_any_element()
                    })),
                    bases(st.hatches.iter().map(|x| x.name.clone()).collect()),
                ),
            ));
            let ink = t.drawing.line;
            let like = |pattern| cad_drawing::style::Hatch {
                pattern,
                ..h.clone()
            };
            p = p.child(row(
                t,
                words::PATTERN.text(),
                dropdown_rich(
                    state_entity,
                    t,
                    e,
                    "st-pattern",
                    h.pattern.label().into(),
                    Some(crate::style_chips::hatch(&h, ink, t.ui.text_faint).into_any_element()),
                    cad_drawing::style::HatchPattern::ALL
                        .into_iter()
                        .map(|x| DdOption {
                            text: x.label().to_owned(),
                            cmd: "drawing.set",
                            args: set("pattern", json!(format!("{x:?}"))),
                            lead: Some(
                                crate::style_chips::hatch(&like(x), ink, t.ui.text_faint)
                                    .into_any_element(),
                            ),
                        })
                        .collect(),
                ),
            ));
            p = p.child(row(
                t,
                words::ANGLE.text(),
                num("angle", format!("{}°", h.angle), None),
            ));
            p = p.child(row(
                t,
                words::SPACING.text(),
                num("spacing", paper(h.spacing), None),
            ));
            p = p.child(row(
                t,
                words::LINE.text(),
                dropdown_rich(
                    state_entity,
                    t,
                    e,
                    "st-hline",
                    h.line.clone(),
                    Some(crate::style_chips::line(&st.line(&h.line), ink).into_any_element()),
                    line_options("line"),
                ),
            ));
            p = p.child(row(
                t,
                words::NEXT_PART.text(),
                num(
                    "alternate_angle",
                    format!("+{}°", h.alternate_angle),
                    Some(words::HOW_THE_NEXT_PART_OF_AN.text().into()),
                ),
            ));
            p = p.child(row(
                t,
                words::MATERIAL.text(),
                div()
                    .text_color(c(t.ui.text))
                    .child(raw.material.unwrap_or_else(|| words::ANY.text().into())),
            ));
        }
        StyleKind::Font => {
            let raw = st
                .fonts
                .iter()
                .find(|x| x.name == name)
                .cloned()
                .unwrap_or_default();
            let f = st.font(name);
            p = p.child(row(
                t,
                words::BASED_ON.text(),
                dropdown_rich(
                    state_entity,
                    t,
                    e,
                    "st-base",
                    raw.based_on
                        .clone()
                        .unwrap_or_else(|| words::INHERIT_THE_STANDARD.text().into()),
                    Some(raw.based_on.as_deref().map(&chip).unwrap_or_else(|| {
                        ic("chip-inherit", 20., t.ui.text_faint)
                            .h(crate::kit::dense(10.))
                            .into_any_element()
                    })),
                    bases(st.fonts.iter().map(|x| x.name.clone()).collect()),
                ),
            ));
            p = p.child(row(
                t,
                words::FAMILY.text(),
                div()
                    .text_color(c(t.ui.text))
                    .child(cad_drawing::text::FONT_FAMILY),
            ));
            p = p.child(row(
                t,
                words::HEIGHT.text(),
                num(
                    "height",
                    paper(f.height),
                    Some(words::CAPITAL_HEIGHT_ISO_3098_H.text().into()),
                ),
            ));
            p = p.child(row(
                t,
                words::WIDTH.text(),
                num("width_factor", format!("{}", f.width_factor), None),
            ));
            p = p.child(row(
                t,
                words::CASE.text(),
                seg(
                    state_entity,
                    t,
                    "st-case",
                    vec![
                        (
                            words::AS_TYPED.text().into(),
                            "drawing.set",
                            set("case", json!("as_typed")),
                        ),
                        (
                            words::UPPER.text().into(),
                            "drawing.set",
                            set("case", json!("upper")),
                        ),
                    ],
                    chosen(&[
                        f.case == cad_drawing::style::TextCase::AsTyped,
                        f.case == cad_drawing::style::TextCase::Upper,
                    ]),
                ),
            ));
            p = p.child(row(
                t,
                words::EMBED_IN_PDF.text(),
                toggle(
                    state_entity,
                    t,
                    "st-embed",
                    f.embed,
                    "drawing.set",
                    set("embed", json!(!f.embed)),
                ),
            ));
            p = p.child(
                div()
                    .p(crate::kit::dense(8.))
                    .rounded(crate::kit::radius(6.))
                    .bg(c(t.drawing.paper))
                    .text_color(c(t.drawing.annotation_text))
                    .text_size(px((f.height as f32 * 4.0).clamp(11.0, 22.0)))
                    .child(if f.case == cad_drawing::style::TextCase::Upper {
                        words::_20_THRU_0_1_45.text()
                    } else {
                        words::_20_THRU_0_1_45_2.text()
                    }),
            );
        }
        StyleKind::Dimension => {
            let raw = st
                .dims
                .iter()
                .find(|x| x.name == name)
                .cloned()
                .unwrap_or_default();
            let x = st.dim(name);
            p = p.child(row(
                t,
                words::BASED_ON.text(),
                dropdown_rich(
                    state_entity,
                    t,
                    e,
                    "st-base",
                    raw.based_on
                        .clone()
                        .unwrap_or_else(|| words::INHERIT_THE_STANDARD.text().into()),
                    Some(raw.based_on.as_deref().map(&chip).unwrap_or_else(|| {
                        ic("chip-inherit", 20., t.ui.text_faint)
                            .h(crate::kit::dense(10.))
                            .into_any_element()
                    })),
                    bases(st.dims.iter().map(|x| x.name.clone()).collect()),
                ),
            ));
            p = p.child(row(
                t,
                words::TEXT_HEIGHT.text(),
                num("text_height", paper(x.text_height), None),
            ));
            p = p.child(row(
                t,
                words::ARROWS.text(),
                dropdown_rich(
                    state_entity,
                    t,
                    e,
                    "st-arrow",
                    x.arrow.label().to_owned(),
                    Some(crate::style_chips::dimension(&x, t.drawing.line).into_any_element()),
                    cad_drawing::style::Arrow::ALL
                        .into_iter()
                        .map(|a| DdOption {
                            text: a.label().to_owned(),
                            cmd: "drawing.set",
                            args: set("arrow", json!(format!("{a:?}"))),
                            lead: Some(
                                crate::style_chips::dimension(
                                    &cad_drawing::style::Dim {
                                        arrow: a,
                                        ..x.clone()
                                    },
                                    t.drawing.line,
                                )
                                .into_any_element(),
                            ),
                        })
                        .collect(),
                ),
            ));
            p = p.child(row(
                t,
                words::ARROW_LENGTH.text(),
                num("arrow_length", paper(x.arrow_length), None),
            ));
            p = p.child(row(
                t,
                words::GAP.text(),
                num(
                    "gap",
                    paper(x.gap),
                    Some(words::BETWEEN_THE_OBJECT_AND_AN_EXTENSION.text().into()),
                ),
            ));
            p = p.child(row(
                t,
                words::OVERSHOOT.text(),
                num("overshoot", paper(x.overshoot), None),
            ));
            p = p.child(row(
                t,
                words::PRECISION.text(),
                // set by no style down the chain: the drawing's
                num(
                    "precision",
                    format!("{}", x.precision.unwrap_or(d.settings.precision)),
                    x.precision
                        .is_none()
                        .then(|| words::THE_DRAWINGS_PRECISION.text().into()),
                ),
            ));
            p = p.child(row(
                t,
                words::TRAILING_ZEROS.text(),
                seg(
                    state_entity,
                    t,
                    "st-zeros",
                    vec![
                        (
                            words::OFF.text().into(),
                            "drawing.set",
                            set("trim_zeros", json!(true)),
                        ),
                        (
                            words::SHOWN.text().into(),
                            "drawing.set",
                            set("trim_zeros", json!(false)),
                        ),
                    ],
                    chosen(&[x.trim_zeros, !x.trim_zeros]),
                ),
            ));
            p = p.child(row(
                t,
                words::LINE.text(),
                dropdown_rich(
                    state_entity,
                    t,
                    e,
                    "st-dline",
                    x.line.clone(),
                    Some(crate::style_chips::line(&st.line(&x.line), ink).into_any_element()),
                    line_options("line"),
                ),
            ));
            let is_default = st.dim_default == name;
            p = p.child(row(
                t,
                words::DEFAULT.text(),
                toggle(
                    state_entity,
                    t,
                    "st-default",
                    is_default,
                    "drawing.set",
                    set("default", json!(true)),
                ),
            ));
        }
    }
    p.child(key_row(
        state,
        t,
        vec![
            ("edit.duplicate", words::KEY_DUPLICATE.text()),
            ("escape", words::KEY_CLOSE.text()),
        ],
    ))
}

/// Who draws with a role's line style.
fn role_users(name: &str) -> String {
    match name {
        role::VISIBLE => words::VISIBLE_EDGES_IN_EVERY_VIEW.text().into(),
        role::HIDDEN => words::HIDDEN_EDGES_WHERE_VIEWS_SHOW_THEM.text().into(),
        role::TANGENT => words::TANGENT_EDGES_HATCHING.text().into(),
        role::CENTRE => words::CENTRE_MARKS_AND_CENTRELINES.text().into(),
        role::CUT => words::SECTION_CUT_LINES.text().into(),
        role::SKETCH => words::SKETCH_GEOMETRY.text().into(),
        role::ANNOTATION => words::DIMENSIONS_LEADERS_NOTES.text().into(),
        role::FORMAT | role::FORMAT_THIN => words::THE_SHEETS_BORDER_AND_TITLE_BLOCK.text().into(),
        role::EXPLODE => words::EXPLODED_VIEWS_LINES.text().into(),
        role::BEND_UP => words::FLAT_PATTERNS_BEND_LINES_FOLDING_UP.text().into(),
        role::BEND_DOWN => words::FLAT_PATTERNS_BEND_LINES_FOLDING_DOWN.text().into(),
        _ => words::NOTHING_YET.text().into(),
    }
}

// ----------------------------------------------------------------- dialogs

/// A dialog `width` wide, narrower where the window is: New Drawing and
/// Sheet Template (1400) ran edge to edge in a 1400 window and off both
/// sides of a narrower one, their buttons with them.
pub(crate) fn modal(t: &Theme, title: &str, width: f32) -> Div {
    div()
        .children(crate::targets::mark_region(|| "dialog".into()))
        .w(px(width))
        .max_w_full()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(12.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 12., 40.))
        .on_mouse_down(MouseButton::Left, stop)
        .text_size(px(12.5))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(title.to_owned()),
        )
}

pub(crate) fn backdrop(t: &Theme, inner: impl IntoElement) -> Div {
    let mut shade = t.ui.bg_window;
    shade.a = 0.55;
    div()
        .children(crate::targets::mark_region(|| "dialog/away".into()))
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(c(shade))
        // nothing behind a dialog hovers, clicks or scrolls
        .occlude()
        .on_mouse_down(MouseButton::Left, stop)
        .child(
            // a dialog taller than the canvas scrolls (Drawing Properties
            // with its variables), with room round it for its shadow
            {
                let (pane, scroll) = crate::controls::scroll_y("dialog-scroll");
                // never wider than the window either (`modal`)
                crate::controls::with_thumb(
                    pane.max_h_full().max_w_full().p(px(40.)).child(inner),
                    scroll,
                    false,
                    t,
                )
                .max_w_full()
            },
        )
}

/// Save As…: the Mac save panel chooses where the export goes. A command, as
/// every action is: `drawing.export_run {"save_as": true}` asks for the
/// panel, its answer runs the export.
fn save_as_button(state: &Entity<AppState>, t: &Theme) -> impl IntoElement {
    div()
        .id("ex-save-as")
        .h(crate::kit::dense(30.))
        .px(crate::kit::dense(12.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(7.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .text_color(c(t.ui.text_strong))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(words::SAVE_AS.text())
        .on_click(command(
            state,
            "drawing.export_run",
            json!({ "save_as": true }),
        ))
}

/// A dialog's other button (Cancel, Close): the primary's size, outlined.
pub(crate) fn secondary_button(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: &str,
    cmd: &'static str,
    args: Value,
) -> impl IntoElement {
    let el = div()
        .id(id)
        .h(crate::kit::dense(30.))
        .px(crate::kit::dense(14.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(7.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .text_color(c(t.ui.text))
        .font_weight(FontWeight::MEDIUM)
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .grows_to_text()
        .child(text.to_owned())
        .on_click(command(state, cmd, args));
    crate::kit::unless_refused(id, cmd, el, t)
}

pub(crate) fn primary_button(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: &str,
    cmd: &'static str,
    args: Value,
) -> impl IntoElement {
    let el = div()
        .id(id)
        .h(crate::kit::dense(30.))
        .px(crate::kit::dense(14.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.accent))
        .text_color(c(t.ui.accent_fg))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.opacity(0.92))
        .child(text.to_owned())
        .on_click(command(state, cmd, args));
    crate::kit::unless_refused(id, cmd, el, t)
}

/// A dialog's main button that waits: greyed, its click doing nothing, its
/// tooltip saying why (`why` none: [`primary_button`]).
pub(crate) fn primary_button_waits(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: &str,
    cmd: &'static str,
    args: Value,
    why: Option<String>,
) -> gpui::AnyElement {
    let Some(why) = why else {
        return primary_button(state, t, id, text, cmd, args).into_any_element();
    };
    let theme = t.clone();
    let title = text.to_owned();
    div()
        .id(id)
        .h(crate::kit::dense(30.))
        .px(crate::kit::dense(14.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.accent))
        .text_color(c(t.ui.accent_fg))
        .font_weight(FontWeight::SEMIBOLD)
        .opacity(0.45)
        .child(text.to_owned())
        .tooltip(move |_, cx| {
            crate::kit::Tooltip::why(title.clone(), None, Some(why.clone()), &theme, cx)
        })
        .into_any_element()
}

fn dialog_view(
    state_entity: &Entity<AppState>,
    state: &AppState,
    e: &DrawingEditor,
    t: &Theme,
    dialog: &Dialog,
) -> AnyElement {
    if let Dialog::SheetTemplate(choice) = dialog {
        return crate::template_views::sheet_template_dialog(state_entity, state, e, choice);
    }
    let d = &e.drawing;
    let close = || {
        secondary_button(
            state_entity,
            t,
            "dlg-close",
            words::CLOSE.text(),
            "drawing.close_dialog",
            Value::Null,
        )
    };
    let body = match dialog {
        Dialog::Properties => {
            let s = &d.settings;
            let set = |prop: &str, value: Value| json!({ "target": "settings", "prop": prop, "value": value });
            let mut m = modal(t, words::DRAWING_PROPERTIES.text(), 560.)
                .child(row(
                    t,
                    words::NAME.text(),
                    input(
                        state_entity,
                        t,
                        e,
                        Field::DrawingText("name"),
                        json!({ "field": "drawing_text", "which": "name" }),
                        d.name.clone(),
                        None,
                        false,
                    ),
                ))
                .child(row(
                    t,
                    words::STANDARD.text(),
                    seg(
                        state_entity,
                        t,
                        "dp-std",
                        vec![
                            (
                                words::ISO.text().into(),
                                "drawing.set",
                                set("standard", json!("iso")),
                            ),
                            (
                                words::ANSI.text().into(),
                                "drawing.set",
                                set("standard", json!("ansi")),
                            ),
                        ],
                        chosen(&[s.standard == Standard::Iso, s.standard == Standard::Ansi]),
                    ),
                ))
                .child(row(
                    t,
                    words::PROJECTION.text(),
                    seg(
                        state_entity,
                        t,
                        "dp-proj",
                        vec![
                            (
                                words::FIRST_ANGLE.text().into(),
                                "drawing.set",
                                set("projection", json!("first")),
                            ),
                            (
                                words::THIRD_ANGLE.text().into(),
                                "drawing.set",
                                set("projection", json!("third")),
                            ),
                        ],
                        chosen(&[
                            s.projection == Projection::First,
                            s.projection == Projection::Third,
                        ]),
                    ),
                ))
                .child(row(
                    t,
                    words::UNITS.text(),
                    dropdown(
                        state_entity,
                        t,
                        e,
                        "dp-units",
                        s.units.label().into(),
                        cad_core::units::LengthUnit::ALL
                            .into_iter()
                            .map(|u| {
                                (
                                    u.label().to_owned(),
                                    "drawing.set",
                                    set("units", json!(u.suffix())),
                                )
                            })
                            .collect(),
                    ),
                ))
                .child(row(
                    t,
                    cad_words::ui::app_units::MASS.text(),
                    dropdown(
                        state_entity,
                        t,
                        e,
                        "dp-mass",
                        s.mass
                            .map_or(cad_words::ui::app_units::AUTOMATIC.text(), |u| u.label())
                            .into(),
                        crate::app_units::mass_choices()
                            .into_iter()
                            .map(|(label, key, _)| {
                                (
                                    label.to_owned(),
                                    "drawing.set",
                                    set("mass_unit", json!(key)),
                                )
                            })
                            .collect(),
                    ),
                ))
                .child(row(
                    t,
                    words::PRECISION.text(),
                    seg_flags(
                        state_entity,
                        t,
                        "dp-prec",
                        (0..=3u8)
                            .map(|k| {
                                (
                                    format!("{:.*}", k as usize, 0.0),
                                    "drawing.set",
                                    set("precision", json!(k.to_string())),
                                    s.precision == k,
                                )
                            })
                            .collect(),
                    ),
                ))
                .child(label(t, words::DIMENSION_TEXT.text()).mt(crate::kit::dense(4.)));
            for (which, name, value) in [
                ("linear_text", words::LINEAR.text(), &s.linear_text),
                ("angle_text", words::ANGULAR.text(), &s.angle_text),
                ("radius_text", words::RADIUS.text(), &s.radius_text),
                ("diameter_text", words::DIAMETER.text(), &s.diameter_text),
            ] {
                m = m.child(row(
                    t,
                    name,
                    input(
                        state_entity,
                        t,
                        e,
                        Field::DrawingText(match which {
                            "linear_text" => "linear_text",
                            "angle_text" => "angle_text",
                            "radius_text" => "radius_text",
                            _ => "diameter_text",
                        }),
                        json!({ "field": "drawing_text", "which": which }),
                        value.clone(),
                        None,
                        true,
                    ),
                ));
            }
            // the drawing's variables have their own panel, as a part's
            m = m.child(
                div()
                    .mt(crate::kit::dense(4.))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .child(words::VARIABLES_FOR_ANY_TEXT_AS_ARE.text()),
            );
            m.child(div().flex().justify_end().child(close()))
        }
        Dialog::Export(choice) => {
            let opt = |k: &str, v: bool| json!({ k: v });
            let f = |x: ExportFormat| choice.format == x;
            let n = if choice.all_sheets { d.sheets.len() } else { 1 };
            let mut m = modal(t, words::EXPORT_DRAWING.text(), 520.)
                .child(row(
                    t,
                    words::FORMAT.text(),
                    seg(
                        state_entity,
                        t,
                        "ex-fmt",
                        vec![
                            (
                                words::PDF.text().into(),
                                "drawing.export_option",
                                json!({ "format": "pdf" }),
                            ),
                            (
                                words::SVG.text().into(),
                                "drawing.export_option",
                                json!({ "format": "svg" }),
                            ),
                            (
                                words::DXF.text().into(),
                                "drawing.export_option",
                                json!({ "format": "dxf" }),
                            ),
                        ],
                        chosen(&[
                            f(ExportFormat::Pdf),
                            f(ExportFormat::Svg),
                            f(ExportFormat::Dxf),
                        ]),
                    ),
                ))
                .children((d.sheets.len() > 1).then(|| {
                    row(
                        t,
                        words::SHEETS.text(),
                        seg(
                            state_entity,
                            t,
                            "ex-sheets",
                            vec![
                                (
                                    words::all_count(&d.sheets.len()).to_string(),
                                    "drawing.export_option",
                                    opt("all_sheets", true),
                                ),
                                (
                                    words::THIS_SHEET.text().into(),
                                    "drawing.export_option",
                                    opt("all_sheets", false),
                                ),
                            ],
                            chosen(&[choice.all_sheets, !choice.all_sheets]),
                        ),
                    )
                }))
                .child(row(
                    t,
                    words::BLACK_ON_WHITE.text(),
                    toggle(
                        state_entity,
                        t,
                        "ex-mono",
                        choice.monochrome,
                        "drawing.export_option",
                        opt("monochrome", !choice.monochrome),
                    ),
                ))
                .child(row(
                    t,
                    words::TEXT_AS_OUTLINES.text(),
                    toggle(
                        state_entity,
                        t,
                        "ex-outlines",
                        choice.outlines,
                        "drawing.export_option",
                        opt("outlines", !choice.outlines),
                    ),
                ))
                // a DXF keeps its weights as layers, whatever is chosen
                // (`export/dxf.rs`): its row says so, and the rows under the
                // pointer stay where they are
                .child(row(
                    t,
                    words::ISO_LINE_WEIGHTS.text(),
                    if choice.format == ExportFormat::Dxf {
                        div()
                            .text_color(c(t.ui.text_faint))
                            .child(words::EACH_KIND_OF_LINE_ON_ITS_LAYER.text())
                            .into_any_element()
                    } else {
                        toggle(
                            state_entity,
                            t,
                            "ex-weights",
                            choice.weights,
                            "drawing.export_option",
                            opt("weights", !choice.weights),
                        )
                        .into_any_element()
                    },
                ))
                .child(export_preview(e, t, choice));
            let what = match choice.format {
                ExportFormat::Pdf => words::one_pdf_n_page_else(n).to_string(),
                ExportFormat::Svg => words::n_svg_file_else(n).to_string(),
                ExportFormat::Dxf => words::one_dxf_n_sheet_else_side(n).to_string(),
            };
            m = m.child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .child({
                        let dir = crate::file_views::home_relative(&state.drawing_export_dir(e.id));
                        words::writes_what_in_dir_or(&dir, &what).to_string()
                    }),
            );
            // written off the UI thread
            if choice.exporting {
                m = m.child(
                    div()
                        .p(crate::kit::dense(8.))
                        .rounded(crate::kit::radius(7.))
                        .bg(c(t.ui.bg_elevated))
                        .text_color(c(t.ui.text_muted))
                        .child(words::WRITING.text()),
                );
            }
            if let Some(w) = &choice.written {
                m = m.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .p(crate::kit::dense(8.))
                        .rounded(crate::kit::radius(7.))
                        .bg(c(t.ui.accent_bg))
                        .child(ic("check", 14., t.ui.success))
                        .child(
                            // a long path ends in … (text stays in its box)
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(c(t.ui.text))
                                .child(words::written_w(w.clone()).render().into_owned()),
                        ),
                );
            }
            m.child(
                div()
                    .flex()
                    .justify_end()
                    .gap(crate::kit::dense(8.))
                    .child(close())
                    .child(save_as_button(state_entity, t))
                    .child(primary_button(
                        state_entity,
                        t,
                        "ex-run",
                        words::EXPORT.text(),
                        "drawing.export_run",
                        Value::Null,
                    )),
            )
        }
        Dialog::SheetTemplate(_) => unreachable!("drawn above"),
        // a sheet template's own tab: what the pickers
        // list it as
        Dialog::TemplateProperties => modal(t, words::TEMPLATE_PROPERTIES.text(), 520.)
            .child(row(
                t,
                words::TITLE.text(),
                input(
                    state_entity,
                    t,
                    e,
                    Field::TemplateText("title"),
                    json!({ "field": "template_text", "which": "title" }),
                    d.name.clone(),
                    None,
                    false,
                ),
            ))
            .child(row(
                t,
                words::DESCRIPTION.text(),
                input(
                    state_entity,
                    t,
                    e,
                    Field::TemplateText("description"),
                    json!({ "field": "template_text", "which": "description" }),
                    d.description.clone(),
                    Some(words::WHAT_IT_IS_FOR_AS_NEW.text().into()),
                    false,
                ),
            ))
            // what REV says until the drawing is released
            .child(row(
                t,
                words::REV_IN_A_DRAFT.text(),
                input(
                    state_entity,
                    t,
                    e,
                    Field::TemplateText("draft"),
                    json!({ "field": "template_text", "which": "draft" }),
                    d.draft_word(None),
                    None,
                    false,
                ),
            ))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(words::ITS_STANDARD_UNITS_DIMENSION_TEXT_STYLES.text()),
            )
            .child(div().flex().justify_end().child(close())),
        Dialog::ShareTemplate { .. } => {
            let org = state
                .pdm
                .org_name()
                .unwrap_or(words::YOUR_ORGANISATION.text())
                .to_owned();
            let next = e
                .template
                .as_ref()
                .and_then(|doc| doc.pdm.as_ref())
                .map(|(_, r)| r + 1)
                .unwrap_or(1);
            modal(t, words::SAVE_REVISION.text(), 520.)
                .child(
                    div().text_color(c(t.ui.text_strong)).child(
                        words::save_name_as_revision_next_for(&d.name, &next, &org).to_string(),
                    ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::EVERYONE_GETS_IT_IN_NEW_DRAWING.text()),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(crate::kit::dense(8.))
                        .child(secondary_button(
                            state_entity,
                            t,
                            "share-cancel",
                            cad_words::app::CANCEL.text(),
                            "drawing.close_dialog",
                            Value::Null,
                        ))
                        .child(primary_button(
                            state_entity,
                            t,
                            "share-go",
                            words::SAVE_REVISION.text(),
                            "template.share_ok",
                            Value::Null,
                        )),
                )
        }
    };
    backdrop(t, body).into_any_element()
}

/// The export's first sheet, drawn from the display list (what will be
/// written), black on white.
fn export_preview(
    e: &DrawingEditor,
    t: &Theme,
    choice: &crate::drawing_edit::ExportChoice,
) -> impl IntoElement {
    let sheet = e.layout().sheets.first().cloned();
    let mono = choice.monochrome;
    let theme = t.clone();
    let border = t.ui.border;
    div()
        .h(crate::kit::dense(220.))
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(border))
        .overflow_hidden()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Some(s) = &sheet else { return };
                    let (w, h) = (f64::from(bounds.size.width), f64::from(bounds.size.height));
                    let k = ((w - 20.0) / s.size[0]).min((h - 20.0) / s.size[1]);
                    let ox = f64::from(bounds.origin.x) + (w - s.size[0] * k) / 2.0;
                    let oy = f64::from(bounds.origin.y) + (h - s.size[1] * k) / 2.0;
                    let q =
                        |p: [f64; 2]| point(px((ox + p[0] * k) as f32), px((oy + p[1] * k) as f32));
                    window.paint_quad(gpui::fill(
                        gpui::Bounds::from_corners(q([0.0, 0.0]), q(s.size)),
                        c(Rgba::rgb(1.0, 1.0, 1.0)),
                    ));
                    let paper_rgba = |ink: Ink| -> Rgba {
                        let [r, g, b] = cad_drawing::export::paper_rgb(ink, mono);
                        Rgba::rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
                    };
                    let paper_color = |ink: Ink| c(paper_rgba(ink));
                    let _ = &theme;
                    for item in &s.items {
                        match item {
                            cad_drawing::display::Item::Stroke(st) => {
                                let mut path =
                                    PathBuilder::stroke(px((st.width * k).max(0.6) as f32));
                                for (i, p) in st.points.iter().enumerate() {
                                    if i == 0 {
                                        path.move_to(q(*p));
                                    } else {
                                        path.line_to(q(*p));
                                    }
                                }
                                if let Ok(p) = path.build() {
                                    window.paint_path(p, paper_color(st.ink));
                                }
                            }
                            cad_drawing::display::Item::Fill(f) => {
                                let mut path = PathBuilder::fill();
                                for ring in &f.rings {
                                    for (i, p) in ring.iter().enumerate() {
                                        if i == 0 {
                                            path.move_to(q(*p));
                                        } else {
                                            path.line_to(q(*p));
                                        }
                                    }
                                    path.close();
                                }
                                if let Ok(p) = path.build() {
                                    window.paint_path(p, paper_color(f.ink));
                                }
                            }
                            cad_drawing::display::Item::Text(tx) => {
                                // text as a light bar at preview size
                                let b = tx.bounds();
                                window.paint_quad(gpui::fill(
                                    gpui::Bounds::from_corners(q(b.min), q(b.max)),
                                    c(paper_rgba(tx.ink).with_alpha(0.35)),
                                ));
                            }
                            // a logo as a light box, as text is a bar
                            cad_drawing::display::Item::Picture(pic) => {
                                window.paint_quad(gpui::fill(
                                    gpui::Bounds::from_corners(q(pic.rect.min), q(pic.rect.max)),
                                    c(paper_rgba(pic.ink).with_alpha(0.2)),
                                ));
                            }
                        }
                    }
                },
            )
            .size_full(),
        )
}

use cad_drawing::display::Ink;

/// A drawing sketch's selected dimensions read on paper as a view's do:
/// the same rows, setting their look.
fn sketch_dimension_rows(
    p: Div,
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    e: &DrawingEditor,
    h: &crate::drawing_sketch::HostedSketch,
) -> Div {
    use cad_protocol::sketch::ConstraintKind as K;
    use cad_sketch::items::SketchItem;
    let ed = &h.editor;
    if ed.tool.is_some() || !matches!(ed.mode, crate::sketch_edit::EditMode::Select) {
        return p;
    }
    let cons: Vec<&cad_sketch::Constraint> = ed
        .selection
        .iter()
        .filter_map(|i| match i {
            SketchItem::Constraint { id } => ed.constraint(*id),
            _ => None,
        })
        .filter(|c| c.is_dimension() && !ed.model.is_lock(c))
        .collect();
    if cons.is_empty() || cons.len() != ed.selection.len() {
        return p;
    }
    let align = match e.drawing.settings.standard {
        Standard::Iso => TextAlign::Parallel,
        Standard::Ansi => TextAlign::Horizontal,
    };
    let looks = e.drawing.sketch(h.of).map(|s| &s.looks);
    let dim_of = |c: &cad_sketch::Constraint| {
        looks
            .and_then(|l| l.get(&c.id.0))
            .cloned()
            .unwrap_or_default()
            .dimension(c.kind, align)
    };
    let first = cons[0];
    let Some(dim) = dim_of(first) else {
        return p;
    };
    let all: Vec<_> = cons.iter().filter_map(|c| dim_of(c)).collect();
    let of = serde_json::to_value(h.of).unwrap_or_default();
    let id = first.id.0;
    let set = move |prop: &str, v: Value| json!({ "target": "sketch_dimension", "sketch": of, "id": id, "prop": prop, "value": v });
    // a direction is a different dimension: one at a time, between two
    // points or along a line
    let direction = cons.len() == 1
        && matches!(first.kind, K::Distance | K::DistanceX | K::DistanceY)
        && cad_sketch::dimension::DimSpec::from_constraint(first)
            .map(|mut s| {
                s.kind = K::DistanceX;
                s
            })
            .and_then(|s| cad_sketch::dimension::measure(&ed.model, &s))
            .is_some();
    let owner = cad_drawing::display::Owner::SketchDim(h.of, id);
    let shown = e.layout().sheet(h.sheet).and_then(|sd| {
        sd.items.iter().find_map(|i| match i {
            cad_drawing::display::Item::Text(x) if x.owner == owner => Some(x.text.clone()),
            _ => None,
        })
    });
    let sketch = serde_json::to_value(h.of).unwrap_or_default();
    // a section as the sketch panel's above it, the rows a view
    // dimension's
    let sec = crate::properties::section(t)
        .mx(crate::kit::dense(0.))
        .child(crate::properties::heading(t, words::ON_PAPER.text()));
    let sec = dimension_rows(
        sec,
        state_entity,
        state,
        t,
        e,
        DimRows {
            all,
            dim,
            set: &set,
            text_field: (
                Field::SketchDimText(h.of, id),
                json!({ "field": "sketch_dim_text", "sketch": sketch, "id": id }),
            ),
            tol_field: (
                Field::SketchDimTolerance(h.of, id),
                json!({ "field": "sketch_dim_tolerance", "sketch": sketch, "id": id }),
            ),
            shown,
            resolved: None,
            key: format!("s{id}"),
            direction,
        },
    );
    p.child(sec)
}

/// What a dimension's panel rows set: a view's (an annotation) or a
/// drawing sketch's (its look). The same rows for both.
struct DimRows<'a> {
    /// Every one being edited (several selected), as dimensions.
    all: Vec<cad_drawing::model::Dimension>,
    dim: cad_drawing::model::Dimension,
    set: &'a dyn Fn(&str, Value) -> Value,
    text_field: (Field, Value),
    tol_field: (Field, Value),
    /// The text it shows now.
    shown: Option<String>,
    /// What a linear one measures, as laid out (an Auto one's choice).
    resolved: Option<cad_drawing::model::Measure>,
    /// For ids.
    key: String,
    /// Whether it may change direction (a sketch's measuring a point to a
    /// line, or several at once, may not).
    direction: bool,
}

/// A model dimension's text: Text before and Text after
/// its value, and its Override value: blank
/// shows what the model measures; set, the value is drawn underlined and
/// said to be overridden here.
fn override_rows(
    mut p: Div,
    state_entity: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    a: cad_drawing::model::AnnId,
    shown: Option<String>,
) -> Div {
    let d = &e.drawing;
    let aid = a.0;
    let text = |f: Field| crate::drawing_state::field_text(e, &f);
    p = p.child(row(
        t,
        words::TEXT_BEFORE.text(),
        input(
            state_entity,
            t,
            e,
            Field::DimBefore(a),
            json!({ "field": "dim_before", "ann": aid }),
            text(Field::DimBefore(a)),
            None,
            true,
        ),
    ));
    p = p.child(row(
        t,
        words::TEXT_AFTER.text(),
        input(
            state_entity,
            t,
            e,
            Field::DimAfter(a),
            json!({ "field": "dim_after", "ann": aid }),
            text(Field::DimAfter(a)),
            shown,
            true,
        ),
    ));
    let Some(AnnKind::Dimension(dim)) = d.annotation(a).map(|x| &x.kind) else {
        return p;
    };
    let measured = e
        .layout()
        .annotations
        .get(&a)
        .and_then(|i| i.value)
        .map(|v| Shown::new(cad_drawing::vars::format_number(v, 3, true)));
    let overridden = cad_drawing::layout::overridden(d, dim);
    let note = if dim.value_override.is_some() {
        Some(words::OVERRIDDEN_DRAWN_UNDERLINED.text().to_owned())
    } else if overridden {
        Some(words::ITS_TEXT_SHOWS_NO_MEASURED_VALUE.text().to_owned())
    } else {
        None
    };
    p.child(row(
        t,
        words::OVERRIDE_VALUE.text(),
        input_with(
            state_entity,
            t,
            e,
            Field::DimOverride(a),
            json!({ "field": "dim_override", "ann": aid }),
            text(Field::DimOverride(a)),
            note,
            true,
            Some(match measured {
                Some(m) => words::m_the_models(m).to_string(),
                None => words::THE_MODELS.text().into(),
            }),
        ),
    ))
}

/// A dimension's rows from what kind it is to its style: direction, Ø or
/// R, arrow side, angle side, text, tolerance, count, precision, text
/// alignment and place, arrows and style.
fn dimension_rows(
    mut p: Div,
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    e: &DrawingEditor,
    r: DimRows,
) -> Div {
    let d = &e.drawing;
    let set = |prop: &str, v: Value| (r.set)(prop, v);
    let all: Vec<&cad_drawing::model::Dimension> = r.all.iter().collect();
    let all = if all.is_empty() { vec![&r.dim] } else { all };
    let dim = &r.dim;
    fn same<T: PartialEq + Copy>(
        all: &[&cad_drawing::model::Dimension],
        f: impl Fn(&cad_drawing::model::Dimension) -> T,
    ) -> Option<T> {
        let v = f(all[0]);
        all.iter().all(|x| f(x) == v).then_some(v)
    }
    // what kind: a linear's direction, Ø or R, an angle or
    // its reflex
    let opt = |label: &str, prop: &str, v: Value, on: bool| {
        (label.to_owned(), "drawing.set", set(prop, v), on)
    };
    match dim.kind {
        DimKind::Linear { .. } if r.direction => {
            use cad_drawing::model::Measure;
            let m = same(&all, |x| match x.kind {
                DimKind::Linear { measure } => Some(measure),
                _ => None,
            })
            .flatten();
            p = p.child(row(
                t,
                words::DIRECTION.text(),
                seg_flags(
                    state_entity,
                    t,
                    "a-measure",
                    vec![
                        opt(
                            words::HORIZONTAL.text(),
                            "measure",
                            json!("horizontal"),
                            m == Some(Measure::Horizontal),
                        ),
                        opt(
                            words::VERTICAL.text(),
                            "measure",
                            json!("vertical"),
                            m == Some(Measure::Vertical),
                        ),
                        opt(
                            words::ALIGNED.text(),
                            "measure",
                            json!("aligned"),
                            m == Some(Measure::Aligned),
                        ),
                    ],
                ),
            ));
        }
        DimKind::Radius | DimKind::Diameter => {
            let k = same(&all, |x| x.kind);
            p = p.child(row(
                t,
                words::KIND.text(),
                seg_flags(
                    state_entity,
                    t,
                    "a-radial",
                    vec![
                        opt(
                            words::DIAMETER_2.text(),
                            "radial",
                            json!("diameter"),
                            k == Some(DimKind::Diameter),
                        ),
                        opt(
                            words::R_RADIUS.text(),
                            "radial",
                            json!("radius"),
                            k == Some(DimKind::Radius),
                        ),
                    ],
                ),
            ));
            let far = same(&all, |x| x.far_side);
            p = p.child(row(
                t,
                words::ARROW_SIDE.text(),
                seg_flags(
                    state_entity,
                    t,
                    "a-far",
                    vec![
                        opt(
                            words::NEAR.text(),
                            "far_side",
                            json!(false),
                            far == Some(false),
                        ),
                        opt(
                            words::FAR_SIDE_2.text(),
                            "far_side",
                            json!(true),
                            far == Some(true),
                        ),
                    ],
                ),
            ));
        }
        DimKind::Angle { .. } => {
            let r = same(&all, |x| {
                matches!(x.kind, DimKind::Angle { reflex: true, .. })
            });
            p = p.child(row(
                t,
                words::ANGLE.text(),
                seg_flags(
                    state_entity,
                    t,
                    "a-reflex",
                    vec![
                        opt(
                            words::INSIDE.text(),
                            "reflex",
                            json!(false),
                            r == Some(false),
                        ),
                        // its key only where the key does it
                        opt(
                            &state.with_key(words::REFLEX.text(), "dimension.reflex"),
                            "reflex",
                            json!(true),
                            r == Some(true),
                        ),
                    ],
                ),
            ));
        }
        DimKind::Linear { .. } => {}
    }
    let shown = r.shown.clone().map(|s| words::shows_s(&s).to_string());
    // blank while it follows the drawing, which the placeholder names
    let inherited = cad_drawing::layout::inherited_text(d, dim.kind);
    if let Field::DimText(a) = r.text_field.0 {
        // a model's dimension: text either side of its value, the value
        // the model's unless overridden in a field of its own, never text
        // to type over
        p = override_rows(p, state_entity, t, e, a, shown);
    } else {
        p = p.child(row(
            t,
            words::TEXT.text(),
            input_with(
                state_entity,
                t,
                e,
                r.text_field.0.clone(),
                r.text_field.1.clone(),
                dim.text.clone(),
                shown,
                true,
                Some(words::inherited_inherited(&inherited).to_string()),
            ),
        ));
    }
    let tol = crate::drawing_state::field_text(e, &r.tol_field.0);
    p = p.child(row(
        t,
        words::TOLERANCE.text(),
        input(
            state_entity,
            t,
            e,
            r.tol_field.0.clone(),
            r.tol_field.1.clone(),
            tol,
            Some(words::_0_1_FOR_OR_0_1.text().into()),
            true,
        ),
    ));
    // the style's precision named, as Inherit (0.00)
    let style_name = dim
        .style
        .clone()
        .unwrap_or_else(|| d.styles.dim_default.clone());
    // what it takes unset: its style's decimals, or the drawing's
    // Precision when the style sets none
    let style = d.styles.dim(&style_name);
    let (inherited, _) = cad_drawing::layout::number_format(d, dim.kind, None, &style);
    let whose = match (dim.kind, style.precision) {
        (DimKind::Linear { .. } | DimKind::Radius | DimKind::Diameter, Some(_)) => {
            words::STYLE.text()
        }
        _ => words::DRAWING.text(),
    };
    let prec = same(&all, |x| x.precision);
    let mut opts: Vec<(String, &'static str, Value, bool)> = vec![(
        cad_words::app::with_aside(&inherited, whose).to_string(),
        "drawing.set",
        set("precision", json!("")),
        prec == Some(None),
    )];
    for k in 0..=3u8 {
        opts.push((
            k.to_string(),
            "drawing.set",
            set("precision", json!(k.to_string())),
            prec == Some(Some(k)),
        ));
    }
    p = p.child(row(
        t,
        words::PRECISION.text(),
        seg_flags(state_entity, t, "a-prec", opts),
    ));
    // a linear dimension's text runs along its line or across it,
    // in the line or above it; horizontal on the sheet is a
    // choice only where that is neither (an aligned one, a
    // radius, an angle)
    let measure = |x: &cad_drawing::model::Dimension| {
        use cad_drawing::model::Measure;
        let DimKind::Linear { measure } = x.kind else {
            return None;
        };
        let resolved = || r.resolved;
        Some(match measure {
            Measure::Auto => resolved().unwrap_or(Measure::Aligned),
            m => m,
        })
    };
    let linear = matches!(dim.kind, DimKind::Linear { .. });
    let square = matches!(
        measure(dim),
        Some(cad_drawing::model::Measure::Horizontal | cad_drawing::model::Measure::Vertical)
    );
    let al = same(&all, |x| match measure(x) {
        Some(m) => x.align.on(m),
        None => x.align,
    });
    let mut aligns = vec![opt(
        words::PARALLEL.text(),
        "align",
        json!("parallel"),
        al == Some(TextAlign::Parallel),
    )];
    if linear {
        aligns.push(opt(
            words::PERPENDICULAR.text(),
            "align",
            json!("perpendicular"),
            al == Some(TextAlign::Perpendicular),
        ));
    }
    if !square {
        aligns.push(opt(
            words::HORIZONTAL.text(),
            "align",
            json!("horizontal"),
            al == Some(TextAlign::Horizontal),
        ));
    }
    p = p.child(row(
        t,
        words::TEXT.text(),
        seg_flags(state_entity, t, "a-align", aligns),
    ));
    if linear {
        use cad_drawing::model::TextPlace;
        let pl = same(&all, |x| x.place);
        p = p.child(row(
            t,
            "",
            seg_flags(
                state_entity,
                t,
                "a-place",
                vec![
                    opt(
                        words::INLINE.text(),
                        "place",
                        json!("inline"),
                        pl == Some(TextPlace::Inline),
                    ),
                    opt(
                        words::OFFSET.text(),
                        "place",
                        json!("offset"),
                        pl == Some(TextPlace::Offset),
                    ),
                ],
            ),
        ));
    }
    let out = same(&all, |x| x.arrows_out);
    p = p.child(row(
        t,
        words::ARROWS.text(),
        seg_flags(
            state_entity,
            t,
            "a-arrows",
            vec![
                opt(
                    words::INSIDE.text(),
                    "arrows_out",
                    json!(false),
                    out == Some(false),
                ),
                opt(
                    &state.with_key(words::OUTSIDE.text(), "dimension.flip_arrows"),
                    "arrows_out",
                    json!(true),
                    out == Some(true),
                ),
            ],
        ),
    ));
    // the style, each shown by its arrows
    let st = &d.styles;
    let shown_style = if same(&all, |x| x.style.is_some()).is_some()
        && all.iter().all(|x| x.style == dim.style)
    {
        style_name.clone()
    } else {
        words::MIXED.text().into()
    };
    let opts = st
        .dims
        .iter()
        .map(|x| DdOption {
            lead: Some(style_chips::dimension(&st.dim(&x.name), t.drawing.line).into_any_element()),
            cmd: "drawing.set",
            args: set("style", json!(x.name)),
            text: x.name.clone(),
        })
        .collect();
    p = p.child(row(
        t,
        words::STYLE.text(),
        dropdown_rich(
            state_entity,
            t,
            e,
            &format!("a-style-{}", r.key),
            shown_style,
            Some(style_chips::dimension(&st.dim(&style_name), t.drawing.line).into_any_element()),
            opts,
        ),
    ));
    p
}
